//! Embeds the icon, version information and application manifest (the owner's FastTaskMgr pattern).
use std::{env, fs, path::PathBuf};

fn main() {
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    let version_file = manifest_dir.join("../../VERSION");
    println!("cargo:rerun-if-changed={}", version_file.display());
    // `MEDIAFORM_BUILD_VERSION` stands in for VERSION only for the update drill's "version N+1" build, which goes to
    // its own target folder (scripts\update-drill.ps1). Releases always take VERSION.
    println!("cargo:rerun-if-env-changed=MEDIAFORM_BUILD_VERSION");
    let version = env::var("MEDIAFORM_BUILD_VERSION")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .unwrap_or_else(|| fs::read_to_string(&version_file).expect("VERSION"))
        .trim()
        .to_string();
    let parts: Vec<u16> = version
        .split('.')
        .map(|p| p.parse().expect("numeric version part"))
        .collect();
    assert_eq!(parts.len(), 4, "VERSION must be x.y.z.w");
    println!("cargo:rustc-env=APP_VERSION={version}");

    let icon = manifest_dir.join("../../assets/MediaForm.ico");
    println!("cargo:rerun-if-changed={}", icon.display());
    let icon_line = if icon.is_file() {
        format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "/"))
    } else {
        String::new()
    };
    let comma = format!("{},{},{},{}", parts[0], parts[1], parts[2], parts[3]);
    let script = format!(
        r#"#pragma code_page(65001)
{icon_line}1 VERSIONINFO
FILEVERSION {comma}
PRODUCTVERSION {comma}
FILEOS 0x40004L
FILETYPE 0x1L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "MediaForm"
            VALUE "FileDescription", "MediaForm"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "MediaForm"
            VALUE "LegalCopyright", "MIT licence"
            VALUE "OriginalFilename", "MediaForm.exe"
            VALUE "ProductName", "MediaForm"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    );
    let rc = out_dir.join("app.rc");
    fs::write(&rc, script).unwrap();
    embed_resource::compile(&rc, embed_resource::NONE)
        .manifest_required()
        .unwrap();

    let manifest = manifest_dir.join("app.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}", manifest.display());
    println!("cargo:rustc-link-arg-bins=/MANIFESTUAC:NO");
}
