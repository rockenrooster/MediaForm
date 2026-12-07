//! Signed updates from GitHub Releases (plans/03-platform-release.md §8), ported from the owner's FastTaskMgr
//! (`ftm-core/src/update/mod.rs`, spec `updater.md`). The trust boundary is the signed manifest, not the release
//! host: a release offers an installer, a small JSON manifest (version, URL, size, SHA-256) and a signature over
//! the exact manifest bytes. Nothing is enabled unless the signature verifies against the key compiled into the
//! app and the manifest agrees with the release; the installer's size and hash are checked while downloading and
//! again before it runs. Network, hashing, signature checks and starting the installer come from a `Platform`
//! (Windows code lives in `mf-win`; this crate has no `unsafe`).

use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Deserialize;

const REPOSITORY_OWNER: &str = "rockenrooster";
const REPOSITORY_NAME: &str = "MediaForm";
pub const SETUP_ASSET_NAME: &str = "MediaForm-Setup.exe";
pub const MANIFEST_ASSET_NAME: &str = "MediaForm-Setup.exe.manifest.json";
pub const MANIFEST_SIGNATURE_ASSET_NAME: &str = "MediaForm-Setup.exe.manifest.sig";
pub const INSTALLER_ARGUMENTS: &str = "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS";

/// The key release manifests are signed with (PLAN §7 O8: made once by the owner with
/// `scripts\new-signing-key.ps1`). Until it exists nothing verifies, so no update is ever offered.
pub const PUBLIC_KEY_PEM: &str = include_str!("public_key.pem");

/// A four-part version, as release tags use (`vX.Y.Z.W`).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Default)]
pub struct Version(pub [u32; 4]);

impl Version {
    /// Parses "1.2", "1.2.3" or "1.2.3.4", with an optional leading "v". Missing parts are zero.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let mut parts = [0u32; 4];
        let mut count = 0;
        for part in text.split('.') {
            if count == 4 {
                return None;
            }
            let part = part.trim();
            if part.is_empty() || !part.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            parts[count] = part.parse::<u32>().ok().filter(|v| *v <= i32::MAX as u32)?;
            count += 1;
        }
        (count >= 2).then_some(Version(parts))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}.{}", self.0[0], self.0[1], self.0[2], self.0[3])
    }
}

/// The version a MediaForm release tag names: only four-part `vX.Y.Z.W` (engine releases are ignored).
pub fn tag_version(tag: &str) -> Option<Version> {
    let rest = tag.strip_prefix('v')?;
    (rest.split('.').count() == 4 && rest.starts_with(|c: char| c.is_ascii_digit()))
        .then(|| Version::parse(rest))
        .flatten()
}

/// What the platform provides. The real one is HTTPS, CNG and the shell; tests substitute fixtures.
pub trait Platform: Send + Sync {
    /// Status code and body of a GET of a small resource.
    fn get(&self, url: &str) -> Result<(u32, Vec<u8>), String>;
    /// Streams `url` into `to`, reporting (bytes so far, total if known); returns the SHA-256 of what was written.
    fn download(
        &self,
        url: &str,
        to: &Path,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<[u8; 32], String>;
    fn sha256_file(&self, path: &Path) -> Result<[u8; 32], String>;
    /// True when `signature` signs exactly `manifest` with the key in `public_key_pem`.
    fn verify(&self, manifest: &[u8], signature: &[u8], public_key_pem: &str) -> bool;
    /// Starts the installer and returns; the app then quits.
    fn launch(&self, exe: &Path, arguments: &str) -> Result<(), String>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct CheckResult {
    pub current_version: Version,
    pub latest_version: Option<Version>,
    pub is_update_available: bool,
    /// A newer, trusted installer exists.
    pub can_download: bool,
    /// The latest installer is trusted and not older than this build: a portable copy may install it, but a
    /// downgrade is never offered.
    pub can_install: bool,
    pub release_url: Option<String>,
    pub download_url: Option<String>,
    pub size_bytes: i64,
    pub sha256: Option<String>,
    pub message: String,
}

impl CheckResult {
    fn without_release(current: Version, message: String) -> Self {
        CheckResult {
            current_version: current,
            latest_version: None,
            is_update_available: false,
            can_download: false,
            can_install: false,
            release_url: None,
            download_url: None,
            size_bytes: 0,
            sha256: None,
            message,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    #[serde(default)]
    schema_version: i64,
    #[serde(default)]
    version: String,
    #[serde(default)]
    tag: String,
    #[serde(default)]
    asset_name: String,
    #[serde(default)]
    download_url: String,
    #[serde(default)]
    sha256: String,
    #[serde(default)]
    size_bytes: i64,
    #[serde(default)]
    created_utc: String,
}

#[derive(Debug, Deserialize)]
struct Release {
    #[serde(default)]
    tag_name: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Option<Vec<Asset>>,
}

#[derive(Debug, Deserialize)]
struct Asset {
    #[serde(default)]
    name: String,
    #[serde(default)]
    browser_download_url: String,
    #[serde(default)]
    size: i64,
}

pub fn latest_release_api() -> String {
    format!("https://api.github.com/repos/{REPOSITORY_OWNER}/{REPOSITORY_NAME}/releases/latest")
}

/// Asks for the repository's latest release and decides what, if anything, may be installed.
pub fn check_release(p: &dyn Platform, api_url: &str, current: Version, public_key_pem: &str) -> CheckResult {
    let fail = |m: String| CheckResult::without_release(current, format!("The update check failed: {m}"));
    let release: Release = match p.get(api_url) {
        Ok((404, _)) => {
            return CheckResult::without_release(current, "No MediaForm release was found.".into());
        }
        Ok((s, body)) if (200..300).contains(&s) => match serde_json::from_slice(&body) {
            Ok(r) => r,
            Err(e) => return fail(e.to_string()),
        },
        Ok((s, _)) => return fail(format!("the release server answered with status {s}.")),
        Err(e) => return fail(e),
    };
    let Some(tag) = release
        .tag_name
        .clone()
        .filter(|_| !release.draft && !release.prerelease)
    else {
        return CheckResult::without_release(current, "No MediaForm release was found.".into());
    };
    let Some(latest) = tag_version(&tag) else {
        return CheckResult::without_release(current, "No MediaForm release was found.".into());
    };
    let assets = release.assets.unwrap_or_default();
    let select = |name: &str| assets.iter().find(|a| a.name.eq_ignore_ascii_case(name));
    let (setup, manifest_asset, signature_asset) = (
        select(SETUP_ASSET_NAME),
        select(MANIFEST_ASSET_NAME),
        select(MANIFEST_SIGNATURE_ASSET_NAME),
    );
    let is_update_available = latest > current;
    let mut result = CheckResult {
        current_version: current,
        latest_version: Some(latest),
        is_update_available,
        can_download: false,
        can_install: false,
        release_url: release.html_url,
        download_url: None,
        size_bytes: setup.map_or(0, |a| a.size),
        sha256: None,
        message: "MediaForm is up to date.".into(),
    };
    match (setup, manifest_asset, signature_asset) {
        (Some(setup), Some(m), Some(s)) => {
            match trusted_manifest(p, m, s, &tag, latest, setup, public_key_pem) {
                Ok(manifest) => {
                    result.sha256 = Some(manifest.sha256.trim().to_lowercase());
                    result.download_url = Some(manifest.download_url);
                    result.size_bytes = manifest.size_bytes;
                    result.can_install = latest >= current;
                    result.can_download = is_update_available;
                    if is_update_available {
                        result.message = format!("MediaForm {latest} is available.");
                    }
                }
                // Fail closed: a newer release with untrusted metadata is reported, never offered.
                Err(reason) if is_update_available => {
                    result.message = format!("An update was found, but it could not be verified: {reason}.")
                }
                Err(_) => {}
            }
        }
        _ if is_update_available => {
            result.message = "An update was found, but its signed files are missing.".into();
        }
        _ => {}
    }
    result
}

fn trusted_manifest(
    p: &dyn Platform,
    manifest_asset: &Asset,
    signature_asset: &Asset,
    tag: &str,
    version: Version,
    setup: &Asset,
    public_key_pem: &str,
) -> Result<Manifest, String> {
    let download = |url: &str| match p.get(url) {
        Ok((s, body)) if (200..300).contains(&s) => Ok(body),
        Ok((s, _)) => Err(format!("the release server answered with status {s}")),
        Err(e) => Err(e),
    };
    let bytes = download(&manifest_asset.browser_download_url)?;
    let signature = download(&signature_asset.browser_download_url)?;
    // The signature is checked before a single manifest value is trusted.
    if !p.verify(&bytes, &signature, public_key_pem) {
        return Err("the manifest signature is invalid".into());
    }
    let manifest: Manifest =
        serde_json::from_slice(&bytes).map_err(|_| "the manifest is empty".to_string())?;
    validate_manifest(&manifest, tag, version, setup)?;
    Ok(manifest)
}

fn validate_manifest(m: &Manifest, tag: &str, version: Version, setup: &Asset) -> Result<(), String> {
    if m.schema_version != 1 {
        return Err("the manifest schema version is unsupported".into());
    }
    if m.tag != tag {
        return Err("the manifest tag does not match the release".into());
    }
    if Version::parse(&m.version) != Some(version) {
        return Err("the manifest version does not match the release".into());
    }
    if m.asset_name != SETUP_ASSET_NAME {
        return Err("the manifest asset name is wrong".into());
    }
    if m.size_bytes <= 0 || m.size_bytes != setup.size {
        return Err("the manifest size does not match the release".into());
    }
    if !is_sha256_hex(m.sha256.trim()) {
        return Err("the manifest SHA-256 is malformed".into());
    }
    if !looks_like_timestamp(&m.created_utc) {
        return Err("the manifest time stamp is malformed".into());
    }
    if m.download_url != setup.browser_download_url || !is_expected_download_url(&m.download_url, tag) {
        return Err("the manifest download address is wrong".into());
    }
    Ok(())
}

fn is_sha256_hex(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The installer must come from this project's own release, over HTTPS.
fn is_expected_download_url(url: &str, tag: &str) -> bool {
    let expected = format!("{REPOSITORY_OWNER}/{REPOSITORY_NAME}/releases/download/{tag}/{SETUP_ASSET_NAME}");
    let Some(rest) = url
        .get(..8)
        .filter(|s| s.eq_ignore_ascii_case("https://"))
        .map(|_| &url[8..])
    else {
        return false;
    };
    match rest.split_once('/') {
        Some((host, path)) => host.eq_ignore_ascii_case("github.com") && path == expected,
        None => false,
    }
}

/// Accepts ISO 8601 date-times such as `2026-06-29T00:00:00.0000000Z`.
fn looks_like_timestamp(text: &str) -> bool {
    let b = text.trim().as_bytes();
    let digits = |r: std::ops::Range<usize>| b.get(r).is_some_and(|p| p.iter().all(u8::is_ascii_digit));
    let is = |i: usize, e: &[u8]| b.get(i).is_some_and(|x| e.contains(x));
    if !(digits(0..4)
        && is(4, b"-")
        && digits(5..7)
        && is(7, b"-")
        && digits(8..10)
        && is(10, b"Tt ")
        && digits(11..13)
        && is(13, b":")
        && digits(14..16))
    {
        return false;
    }
    let number = |r: std::ops::Range<usize>| {
        std::str::from_utf8(&b[r])
            .ok()
            .and_then(|p| p.parse::<u32>().ok())
            .unwrap_or(u32::MAX)
    };
    if !(1..=12).contains(&number(5..7))
        || !(1..=31).contains(&number(8..10))
        || number(11..13) > 23
        || number(14..16) > 59
    {
        return false;
    }
    let mut i = 16;
    if is(i, b":") {
        if !digits(i + 1..i + 3) || number(i + 1..i + 3) > 59 {
            return false;
        }
        i += 3;
        if is(i, b".") {
            i += 1;
            let start = i;
            while is(i, b"0123456789") {
                i += 1;
            }
            if i == start {
                return false;
            }
        }
    }
    match &b[i.min(b.len())..] {
        [] | [b'Z' | b'z'] => true,
        [b'+' | b'-', zone @ ..] => {
            zone.len() == 5 && zone[2] == b':' && zone[..2].iter().chain(&zone[3..]).all(u8::is_ascii_digit)
        }
        _ => false,
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[derive(Default)]
struct State {
    checking: bool,
    downloading: bool,
    progress: f64,
    last: Option<Arc<CheckResult>>,
}

/// Owns the update state; the interface only renders it. Checks and downloads block, so callers run them off the
/// UI thread and listen for status changes.
pub struct UpdateService {
    platform: Arc<dyn Platform>,
    api_url: String,
    public_key_pem: String,
    current: Version,
    updates_dir: PathBuf,
    state: Mutex<State>,
}

impl UpdateService {
    pub fn new(
        platform: Arc<dyn Platform>,
        api_url: String,
        public_key_pem: String,
        current: Version,
        updates_dir: PathBuf,
    ) -> Self {
        UpdateService {
            platform,
            api_url,
            public_key_pem,
            current,
            updates_dir,
            state: Mutex::new(State::default()),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn last(&self) -> Option<Arc<CheckResult>> {
        self.state().last.clone()
    }

    pub fn is_checking(&self) -> bool {
        self.state().checking
    }

    pub fn is_downloading(&self) -> bool {
        self.state().downloading
    }

    pub fn progress(&self) -> f64 {
        self.state().progress
    }

    /// One check; a second caller while one runs gets `None` (duplicate checks share the one in flight).
    pub fn check(&self) -> Option<Arc<CheckResult>> {
        {
            let mut s = self.state();
            if s.checking {
                return None;
            }
            s.checking = true;
        }
        let r = Arc::new(check_release(
            self.platform.as_ref(),
            &self.api_url,
            self.current,
            &self.public_key_pem,
        ));
        let mut s = self.state();
        s.checking = false;
        s.last = Some(r.clone());
        Some(r)
    }

    /// Downloads the trusted installer of the last check, verifying size and SHA-256 while streaming and again
    /// after the rename. Refuses without a trusted, installable result.
    pub fn download(&self) -> Result<PathBuf, String> {
        let result = self.last().ok_or("Check for updates first.")?;
        if !result.can_install {
            return Err("No trusted update is available.".into());
        }
        let url = result
            .download_url
            .clone()
            .ok_or("No trusted update is available.")?;
        let expected = result.sha256.clone().ok_or("No trusted update is available.")?;
        let _ = std::fs::create_dir_all(&self.updates_dir);
        let part = self.updates_dir.join(format!("{SETUP_ASSET_NAME}.download"));
        let done = self.updates_dir.join(SETUP_ASSET_NAME);
        let _ = std::fs::remove_file(&part);
        self.state().downloading = true;
        let size = result.size_bytes.max(1) as f64;
        let hashed = self.platform.download(&url, &part, &mut |got, _| {
            self.state().progress = (got as f64 / size).min(1.0);
        });
        self.state().downloading = false;
        let hashed = hashed.inspect_err(|_| {
            let _ = std::fs::remove_file(&part);
        })?;
        let len = std::fs::metadata(&part).map(|m| m.len() as i64).unwrap_or(-1);
        if len != result.size_bytes || hex(&hashed) != expected {
            let _ = std::fs::remove_file(&part);
            return Err("The downloaded installer does not match the signed manifest.".into());
        }
        let _ = std::fs::remove_file(&done);
        std::fs::rename(&part, &done).map_err(|e| e.to_string())?;
        self.verify_file(&done, &result)?;
        Ok(done)
    }

    fn verify_file(&self, path: &Path, result: &CheckResult) -> Result<(), String> {
        let len = std::fs::metadata(path).map(|m| m.len() as i64).unwrap_or(-1);
        let hash = self.platform.sha256_file(path)?;
        if len != result.size_bytes || Some(hex(&hash)) != result.sha256 {
            return Err("The installer changed after it was downloaded.".into());
        }
        Ok(())
    }

    /// Verifies the downloaded installer once more and starts it; the caller then quits.
    pub fn install(&self, setup: &Path) -> Result<(), String> {
        let result = self.last().ok_or("Check for updates first.")?;
        if !result.can_install {
            return Err("No trusted update is available.".into());
        }
        self.verify_file(setup, &result)?;
        self.platform.launch(setup, INSTALLER_ARGUMENTS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Fixture platform: canned responses; a "signature" is valid when it equals `sig:` + the manifest's length
    /// and the key is "good" (the real signature code is tested in mf-win).
    struct Fake {
        responses: HashMap<String, (u32, Vec<u8>)>,
        files: HashMap<String, Vec<u8>>,
    }

    impl Platform for Fake {
        fn get(&self, url: &str) -> Result<(u32, Vec<u8>), String> {
            self.responses
                .get(url)
                .cloned()
                .ok_or_else(|| "no route to host".to_string())
        }
        fn download(
            &self,
            url: &str,
            to: &Path,
            _: &mut dyn FnMut(u64, Option<u64>),
        ) -> Result<[u8; 32], String> {
            let body = self.files.get(url).ok_or("not found")?;
            std::fs::write(to, body).map_err(|e| e.to_string())?;
            Ok(fake_hash(body))
        }
        fn sha256_file(&self, path: &Path) -> Result<[u8; 32], String> {
            Ok(fake_hash(&std::fs::read(path).map_err(|e| e.to_string())?))
        }
        fn verify(&self, manifest: &[u8], signature: &[u8], key: &str) -> bool {
            key == "good" && signature == format!("sig:{}", manifest.len()).as_bytes()
        }
        fn launch(&self, _: &Path, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn fake_hash(data: &[u8]) -> [u8; 32] {
        let mut h = [0u8; 32];
        for (i, b) in data.iter().enumerate() {
            h[i % 32] = h[i % 32].wrapping_mul(31).wrapping_add(*b);
        }
        h
    }

    const API: &str = "https://api.github.com/repos/rockenrooster/MediaForm/releases/latest";

    fn setup_url(tag: &str) -> String {
        format!("https://github.com/rockenrooster/MediaForm/releases/download/{tag}/{SETUP_ASSET_NAME}")
    }

    fn release(tag: &str, setup: &[u8], edit: impl Fn(&mut serde_json::Value)) -> Fake {
        let mut manifest = serde_json::json!({
            "schemaVersion": 1, "version": tag.trim_start_matches('v'), "tag": tag, "assetName": SETUP_ASSET_NAME,
            "downloadUrl": setup_url(tag), "sha256": hex(&fake_hash(setup)), "sizeBytes": setup.len(),
            "createdUtc": "2026-12-07T10:00:00Z"
        });
        edit(&mut manifest);
        let m = serde_json::to_vec(&manifest).unwrap();
        let sig = format!("sig:{}", m.len()).into_bytes();
        let rel = serde_json::json!({
            "tag_name": tag, "html_url": "https://github.com/x", "draft": false, "prerelease": false,
            "assets": [
                { "name": SETUP_ASSET_NAME, "browser_download_url": setup_url(tag), "size": setup.len() },
                { "name": MANIFEST_ASSET_NAME, "browser_download_url": "https://m", "size": m.len() },
                { "name": MANIFEST_SIGNATURE_ASSET_NAME, "browser_download_url": "https://s", "size": sig.len() }
            ]
        });
        let mut responses = HashMap::new();
        responses.insert(API.to_string(), (200, serde_json::to_vec(&rel).unwrap()));
        responses.insert("https://m".to_string(), (200, m));
        responses.insert("https://s".to_string(), (200, sig));
        let mut files = HashMap::new();
        files.insert(setup_url(tag), setup.to_vec());
        Fake { responses, files }
    }

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn versions_and_tags() {
        assert!(v("1.2.3.4") > v("1.2.3"));
        assert_eq!(tag_version("v1.2.3.4"), Some(v("1.2.3.4")));
        assert_eq!(tag_version("engine-v0.42.0-mf1"), None);
        assert_eq!(tag_version("v1.2.3"), None);
        assert_eq!(Version::parse("1"), None);
    }

    #[test]
    fn a_newer_signed_release_is_offered_and_downloads() {
        let f = release("v0.2.0.0", b"installer", |_| {});
        let r = check_release(&f, API, v("0.1.0.0"), "good");
        assert!(
            r.can_download && r.can_install && r.is_update_available,
            "{}",
            r.message
        );
        let dir = std::env::temp_dir().join(format!("mf-update-test-{}", std::process::id()));
        let s = UpdateService::new(Arc::new(f), API.into(), "good".into(), v("0.1.0.0"), dir.clone());
        s.check();
        let path = s.download().expect("download");
        assert_eq!(std::fs::read(&path).unwrap(), b"installer");
        assert!(s.install(&path).is_ok());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn the_current_release_is_installable_but_no_downgrade_is_offered() {
        let f = release("v0.1.0.0", b"x", |_| {});
        let r = check_release(&f, API, v("0.1.0.0"), "good");
        assert!(r.can_install && !r.can_download && !r.is_update_available);
        let r = check_release(&f, API, v("0.2.0.0"), "good");
        assert!(!r.can_install && !r.can_download);
    }

    #[test]
    fn untrusted_metadata_is_reported_but_never_offered() {
        let current = v("0.1.0.0");
        let wrong_key = check_release(&release("v0.2.0.0", b"x", |_| {}), API, current, "other key");
        assert!(!wrong_key.can_download && wrong_key.message.contains("could not be verified"));
        let edits: Vec<Box<dyn Fn(&mut serde_json::Value)>> = vec![
            Box::new(|m| m["tag"] = "v0.3.0.0".into()),
            Box::new(|m| m["version"] = "0.3.0.0".into()),
            Box::new(|m| m["assetName"] = "Other.exe".into()),
            Box::new(|m| m["sizeBytes"] = 999.into()),
            Box::new(|m| m["sha256"] = "zz".into()),
            Box::new(|m| m["createdUtc"] = "yesterday".into()),
            Box::new(|m| m["downloadUrl"] = "https://example.com/MediaForm-Setup.exe".into()),
            Box::new(|m| m["schemaVersion"] = 2.into()),
        ];
        for e in edits {
            let r = check_release(&release("v0.2.0.0", b"x", e), API, current, "good");
            assert!(!r.can_download && !r.can_install, "accepted: {}", r.message);
        }
        // A changed byte in the signed manifest breaks the signature.
        let mut f = release("v0.2.0.0", b"x", |_| {});
        f.responses.get_mut("https://m").unwrap().1.push(b' ');
        assert!(!check_release(&f, API, current, "good").can_download);
    }

    #[test]
    fn server_problems_become_sentences_and_other_tags_are_ignored() {
        let mut f = release("v0.2.0.0", b"x", |_| {});
        f.responses.insert(API.into(), (500, vec![]));
        assert!(
            check_release(&f, API, v("0.1.0.0"), "good")
                .message
                .contains("status 500")
        );
        f.responses.insert(API.into(), (404, vec![]));
        assert!(
            check_release(&f, API, v("0.1.0.0"), "good")
                .message
                .contains("No MediaForm release")
        );
        let engine = release("engine-0.42-mf1", b"x", |_| {});
        assert!(!check_release(&engine, API, v("0.1.0.0"), "good").can_download);
    }

    #[test]
    fn a_tampered_download_is_refused() {
        let mut f = release("v0.2.0.0", b"installer", |_| {});
        f.files.insert(setup_url("v0.2.0.0"), b"installeR".to_vec());
        let dir = std::env::temp_dir().join(format!("mf-update-test-t-{}", std::process::id()));
        let s = UpdateService::new(Arc::new(f), API.into(), "good".into(), v("0.1.0.0"), dir.clone());
        assert!(s.download().is_err(), "no check yet");
        s.check();
        assert!(s.download().is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn timestamps() {
        assert!(looks_like_timestamp("2026-06-29T00:00:00.0000000Z"));
        assert!(looks_like_timestamp("2026-06-29T10:11+02:00"));
        assert!(!looks_like_timestamp("2026-13-01T00:00Z"));
        assert!(!looks_like_timestamp("June"));
    }
}
