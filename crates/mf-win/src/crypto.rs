//! Update trust primitives (plans/03-platform-release.md §8): SHA-256 and RSA PKCS#1 v1.5 signature
//! verification through the operating system's cryptography (CNG), so no cryptographic code ships in the app.
//! The only parsing done here is the public key's container (PEM and its DER structure), in bounds-checked safe
//! code. Ported from the owner's FastTaskMgr (`ftm-core/src/update/crypto.rs`) to the `windows` crate.

use std::io::Read;
use std::path::Path;

use windows::Win32::Security::Cryptography::{
    BCRYPT_ALG_HANDLE, BCRYPT_HASH_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS,
    BCRYPT_PAD_PKCS1, BCRYPT_PKCS1_PADDING_INFO, BCRYPT_RSA_ALGORITHM, BCRYPT_RSAPUBLIC_BLOB,
    BCRYPT_RSAPUBLIC_MAGIC, BCRYPT_SHA256_ALGORITHM, BCryptCloseAlgorithmProvider, BCryptCreateHash,
    BCryptDestroyHash, BCryptDestroyKey, BCryptExportKey, BCryptFinalizeKeyPair, BCryptFinishHash,
    BCryptGenerateKeyPair, BCryptHashData, BCryptImportKeyPair, BCryptOpenAlgorithmProvider, BCryptSignHash,
    BCryptVerifySignature,
};
use windows::core::PCWSTR;

const RSA_ENCRYPTION_OID: [u8; 9] = [0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];

struct Algorithm(BCRYPT_ALG_HANDLE);

impl Algorithm {
    fn open(id: PCWSTR) -> Option<Self> {
        let mut handle = BCRYPT_ALG_HANDLE::default();
        // SAFETY: an out-pointer to a local; the handle is closed in Drop.
        let status = unsafe {
            BCryptOpenAlgorithmProvider(
                &mut handle,
                id,
                PCWSTR::null(),
                BCRYPT_OPEN_ALGORITHM_PROVIDER_FLAGS(0),
            )
        };
        (status.is_ok() && !handle.is_invalid()).then_some(Self(handle))
    }
}

impl Drop for Algorithm {
    fn drop(&mut self) {
        // SAFETY: a handle this type opened.
        let _ = unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

struct Key(BCRYPT_KEY_HANDLE);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: a key this module created or imported.
        let _ = unsafe { BCryptDestroyKey(self.0) };
    }
}

/// An incremental SHA-256, for hashing a download as it streams to disk.
pub struct Sha256 {
    _algorithm: Algorithm,
    hash: BCRYPT_HASH_HANDLE,
}

impl Sha256 {
    pub fn new() -> Option<Self> {
        let algorithm = Algorithm::open(BCRYPT_SHA256_ALGORITHM)?;
        let mut hash = BCRYPT_HASH_HANDLE::default();
        // SAFETY: an out-pointer to a local; the provider manages the hash object.
        let status = unsafe { BCryptCreateHash(algorithm.0, &mut hash, None, None, 0) };
        (status.is_ok() && !hash.is_invalid()).then_some(Self {
            _algorithm: algorithm,
            hash,
        })
    }

    pub fn update(&mut self, data: &[u8]) {
        for chunk in data.chunks(u32::MAX as usize) {
            // SAFETY: a live hash handle and a borrowed slice.
            let _ = unsafe { BCryptHashData(self.hash, chunk, 0) };
        }
    }

    pub fn finish(self) -> Option<[u8; 32]> {
        let mut digest = [0u8; 32];
        // SAFETY: a live hash handle and a 32-byte output.
        unsafe { BCryptFinishHash(self.hash, &mut digest, 0) }
            .is_ok()
            .then_some(digest)
    }
}

impl Drop for Sha256 {
    fn drop(&mut self) {
        // SAFETY: a hash this type created.
        let _ = unsafe { BCryptDestroyHash(self.hash) };
    }
}

pub fn sha256(data: &[u8]) -> Option<[u8; 32]> {
    let mut hasher = Sha256::new()?;
    hasher.update(data);
    hasher.finish()
}

pub fn sha256_file(path: &Path) -> std::io::Result<[u8; 32]> {
    let unavailable = || std::io::Error::other("SHA-256 is unavailable");
    let mut hasher = Sha256::new().ok_or_else(unavailable)?;
    let mut file = std::fs::File::open(path)?;
    let mut buffer = vec![0u8; 128 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    hasher.finish().ok_or_else(unavailable)
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(DIGITS[(byte >> 4) as usize] as char);
        text.push(DIGITS[(byte & 0xF) as usize] as char);
    }
    text
}

/// Standard base64 with padding; whitespace is ignored. `None` on any other character.
pub fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    let mut padding = 0;
    for byte in text.bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                padding += 1;
                continue;
            }
            b' ' | b'\r' | b'\n' | b'\t' => continue,
            _ => return None,
        };
        if padding > 0 {
            return None; // data after padding
        }
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    (padding <= 2).then_some(out)
}

/// The DER bytes inside a PEM block.
pub fn pem_to_der(pem: &str) -> Option<Vec<u8>> {
    let body: String = pem
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("-----"))
        .collect();
    base64_decode(&body).filter(|der| !der.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RsaPublicKey {
    /// Big-endian, without leading zero bytes.
    pub modulus: Vec<u8>,
    pub exponent: Vec<u8>,
}

/// Reads one DER element: (tag, content, rest).
fn der_element(data: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = data.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first & 0x80 == 0 {
        (first as usize, rest)
    } else {
        let count = (first & 0x7F) as usize;
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let length = rest[..count]
            .iter()
            .fold(0usize, |length, byte| (length << 8) | *byte as usize);
        (length, &rest[count..])
    };
    (rest.len() >= length).then(|| (tag, &rest[..length], &rest[length..]))
}

fn der_integer(data: &[u8]) -> Option<(Vec<u8>, &[u8])> {
    let (tag, content, rest) = der_element(data)?;
    if tag != 0x02 || content.is_empty() {
        return None;
    }
    let first_significant = content
        .iter()
        .position(|byte| *byte != 0)
        .unwrap_or(content.len() - 1);
    Some((content[first_significant..].to_vec(), rest))
}

/// Parses an X.509 SubjectPublicKeyInfo holding an RSA key:
/// `SEQUENCE { SEQUENCE { rsaEncryption, NULL }, BIT STRING { SEQUENCE { n, e } } }`.
pub fn parse_public_key_der(der: &[u8]) -> Option<RsaPublicKey> {
    let (tag, info, _) = der_element(der)?;
    if tag != 0x30 {
        return None;
    }
    let (tag, algorithm, rest) = der_element(info)?;
    if tag != 0x30 {
        return None;
    }
    let (tag, oid, _) = der_element(algorithm)?;
    if tag != 0x06 || oid != RSA_ENCRYPTION_OID {
        return None;
    }
    let (tag, bits, _) = der_element(rest)?;
    // A BIT STRING starts with its count of unused bits, which must be zero here.
    if tag != 0x03 || bits.first() != Some(&0) {
        return None;
    }
    let (tag, key, _) = der_element(&bits[1..])?;
    if tag != 0x30 {
        return None;
    }
    let (modulus, rest) = der_integer(key)?;
    let (exponent, _) = der_integer(rest)?;
    (modulus.len() >= 256 && !exponent.is_empty() && exponent.len() <= 8)
        .then_some(RsaPublicKey { modulus, exponent })
}

fn import_public_key(algorithm: &Algorithm, key: &RsaPublicKey) -> Option<Key> {
    // BCRYPT_RSAKEY_BLOB header, then the exponent and the modulus, both big-endian.
    let mut blob = Vec::with_capacity(24 + key.exponent.len() + key.modulus.len());
    for field in [
        BCRYPT_RSAPUBLIC_MAGIC.0,
        (key.modulus.len() * 8) as u32,
        key.exponent.len() as u32,
        key.modulus.len() as u32,
        0,
        0,
    ] {
        blob.extend_from_slice(&field.to_le_bytes());
    }
    blob.extend_from_slice(&key.exponent);
    blob.extend_from_slice(&key.modulus);
    let mut handle = BCRYPT_KEY_HANDLE::default();
    // SAFETY: an out-pointer to a local and a borrowed blob.
    let status =
        unsafe { BCryptImportKeyPair(algorithm.0, None, BCRYPT_RSAPUBLIC_BLOB, &mut handle, &blob, 0) };
    (status.is_ok() && !handle.is_invalid()).then_some(Key(handle))
}

/// Verifies an RSA PKCS#1 v1.5 signature over the SHA-256 of `message`.
pub fn verify_rsa_sha256(key: &RsaPublicKey, message: &[u8], signature: &[u8]) -> bool {
    let Some(digest) = sha256(message) else {
        return false;
    };
    let Some(algorithm) = Algorithm::open(BCRYPT_RSA_ALGORITHM) else {
        return false;
    };
    let Some(handle) = import_public_key(&algorithm, key) else {
        return false;
    };
    let padding = BCRYPT_PKCS1_PADDING_INFO {
        pszAlgId: BCRYPT_SHA256_ALGORITHM,
    };
    // SAFETY: a live key, a padding structure that outlives the call, borrowed slices.
    let status = unsafe {
        BCryptVerifySignature(
            handle.0,
            Some((&padding as *const BCRYPT_PKCS1_PADDING_INFO).cast()),
            &digest,
            signature,
            BCRYPT_PAD_PKCS1,
        )
    };
    status.is_ok()
}

/// True when `signature` is a valid signature of the exact manifest bytes by the key in `public_key_pem`.
/// Fails closed: any malformed input is simply "not valid".
pub fn verify_manifest_signature(manifest: &[u8], signature: &[u8], public_key_pem: &str) -> bool {
    pem_to_der(public_key_pem)
        .and_then(|der| parse_public_key_der(&der))
        .is_some_and(|key| verify_rsa_sha256(&key, manifest, signature))
}

/// A throwaway key pair, for the self-check, the tests and the update drill: the public half and a signer.
pub struct TestKey {
    _algorithm: Algorithm,
    key: Key,
}

impl TestKey {
    pub fn generate(bits: u32) -> Option<Self> {
        let algorithm = Algorithm::open(BCRYPT_RSA_ALGORITHM)?;
        let mut handle = BCRYPT_KEY_HANDLE::default();
        // SAFETY: an out-pointer to a local.
        if unsafe { BCryptGenerateKeyPair(algorithm.0, &mut handle, bits, 0) }.is_err() || handle.is_invalid()
        {
            return None;
        }
        let key = Key(handle);
        // SAFETY: a key this function generated.
        unsafe { BCryptFinalizeKeyPair(key.0, 0) }
            .is_ok()
            .then_some(Self {
                _algorithm: algorithm,
                key,
            })
    }

    pub fn public_key(&self) -> Option<RsaPublicKey> {
        let mut size = 0u32;
        // SAFETY: a size query with no output buffer.
        let _ = unsafe { BCryptExportKey(self.key.0, None, BCRYPT_RSAPUBLIC_BLOB, None, &mut size, 0) };
        let mut blob = vec![0u8; size as usize];
        // SAFETY: an output buffer of the size the system reported.
        if unsafe {
            BCryptExportKey(
                self.key.0,
                None,
                BCRYPT_RSAPUBLIC_BLOB,
                Some(&mut blob),
                &mut size,
                0,
            )
        }
        .is_err()
        {
            return None;
        }
        let field = |index: usize| {
            blob.get(index * 4..index * 4 + 4)
                .map(|bytes| u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
        };
        let (exponent_length, modulus_length) = (field(2)?, field(3)?);
        let exponent = blob.get(24..24 + exponent_length)?.to_vec();
        let modulus = blob
            .get(24 + exponent_length..24 + exponent_length + modulus_length)?
            .to_vec();
        Some(RsaPublicKey { modulus, exponent })
    }

    pub fn sign(&self, message: &[u8]) -> Option<Vec<u8>> {
        let digest = sha256(message)?;
        let padding = BCRYPT_PKCS1_PADDING_INFO {
            pszAlgId: BCRYPT_SHA256_ALGORITHM,
        };
        let padding_ptr = Some((&padding as *const BCRYPT_PKCS1_PADDING_INFO).cast::<core::ffi::c_void>());
        let mut size = 0u32;
        // SAFETY: a size query; the padding structure outlives both calls.
        let _ = unsafe {
            BCryptSignHash(
                self.key.0,
                padding_ptr,
                &digest,
                None,
                &mut size,
                BCRYPT_PAD_PKCS1,
            )
        };
        let mut signature = vec![0u8; size as usize];
        // SAFETY: an output buffer of the reported size.
        unsafe {
            BCryptSignHash(
                self.key.0,
                padding_ptr,
                &digest,
                Some(&mut signature),
                &mut size,
                BCRYPT_PAD_PKCS1,
            )
        }
        .is_ok()
        .then(|| {
            signature.truncate(size as usize);
            signature
        })
    }
}

/// DER-encodes a public key as SubjectPublicKeyInfo and wraps it in PEM (tests, self-check and the drill).
pub fn encode_public_key_pem(key: &RsaPublicKey) -> String {
    fn element(tag: u8, content: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        match content.len() {
            length @ 0..=0x7F => out.push(length as u8),
            length @ 0x80..=0xFF => out.extend_from_slice(&[0x81, length as u8]),
            length => out.extend_from_slice(&[0x82, (length >> 8) as u8, length as u8]),
        }
        out.extend_from_slice(content);
        out
    }
    fn integer(value: &[u8]) -> Vec<u8> {
        // A leading zero keeps the value positive when its top bit is set.
        let mut content = Vec::with_capacity(value.len() + 1);
        if value.first().is_some_and(|byte| byte & 0x80 != 0) {
            content.push(0);
        }
        content.extend_from_slice(value);
        element(0x02, &content)
    }
    let rsa_key = element(0x30, &[integer(&key.modulus), integer(&key.exponent)].concat());
    let algorithm = element(
        0x30,
        &[element(0x06, &RSA_ENCRYPTION_OID), element(0x05, &[])].concat(),
    );
    let bit_string = element(0x03, &[vec![0u8], rsa_key].concat());
    let der = element(0x30, &[algorithm, bit_string].concat());
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut body = String::new();
    for chunk in der.chunks(3) {
        let bytes = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let combined = (bytes[0] as u32) << 16 | (bytes[1] as u32) << 8 | bytes[2] as u32;
        body.push(ALPHABET[(combined >> 18) as usize & 63] as char);
        body.push(ALPHABET[(combined >> 12) as usize & 63] as char);
        body.push(if chunk.len() > 1 {
            ALPHABET[(combined >> 6) as usize & 63] as char
        } else {
            '='
        });
        body.push(if chunk.len() > 2 {
            ALPHABET[combined as usize & 63] as char
        } else {
            '='
        });
    }
    let mut pem = String::from("-----BEGIN PUBLIC KEY-----\n");
    for line in body.as_bytes().chunks(64) {
        pem.push_str(&String::from_utf8_lossy(line));
        pem.push('\n');
    }
    pem.push_str("-----END PUBLIC KEY-----\n");
    pem
}

/// Signs with a fresh key and checks that the signature verifies and a tampered message does not.
pub fn self_test() -> bool {
    let manifest = br#"{"schemaVersion":1,"version":"1.2.3.4"}"#;
    let tampered = br#"{"schemaVersion":1,"version":"1.2.3.5"}"#;
    let Some(key) = TestKey::generate(2048) else {
        return false;
    };
    let (Some(public_key), Some(signature)) = (key.public_key(), key.sign(manifest)) else {
        return false;
    };
    let pem = encode_public_key_pem(&public_key);
    verify_manifest_signature(manifest, &signature, &pem)
        && !verify_manifest_signature(tampered, &signature, &pem)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_known_vectors() {
        assert_eq!(
            hex(&sha256(b"").unwrap()),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc").unwrap()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn base64_decodes_and_rejects_garbage() {
        assert_eq!(base64_decode("aGVsbG8=").unwrap(), b"hello");
        assert!(base64_decode("aGVs*G8=").is_none());
        assert!(base64_decode("aGVsbG8=x").is_none());
    }

    #[test]
    fn signatures_verify_and_tampering_is_detected() {
        assert!(self_test());
        let key = TestKey::generate(2048).unwrap();
        let other = TestKey::generate(2048).unwrap();
        let message = b"manifest bytes";
        let signature = key.sign(message).unwrap();
        let pem = encode_public_key_pem(&key.public_key().unwrap());
        let other_pem = encode_public_key_pem(&other.public_key().unwrap());
        assert!(verify_manifest_signature(message, &signature, &pem));
        assert!(!verify_manifest_signature(message, &signature, &other_pem));
        let mut bad = signature.clone();
        bad[10] ^= 1;
        assert!(!verify_manifest_signature(message, &bad, &pem));
    }

    #[test]
    fn malformed_keys_and_pem_fail_closed() {
        assert!(!verify_manifest_signature(b"x", b"y", "not a key"));
        assert!(!verify_manifest_signature(
            b"x",
            b"y",
            "-----BEGIN PUBLIC KEY-----\nAAAA\n-----END PUBLIC KEY-----"
        ));
    }
}
