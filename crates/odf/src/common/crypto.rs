//! Password protected packages: one encrypted member per file (ODF 1.2) or one `encrypted-package` (ODF 1.4).

use crate::common::package::{MAX_MEMBER, Package, read_limited};
use crate::common::xml::{self, Element};
use aes::cipher::{BlockModeDecrypt, KeyIvInit, block_padding::NoPadding};
use aes_gcm::aead::Aead;
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine;
use flate2::read::DeflateDecoder;
use rt_core::{Error, Result};
use sha1::{Digest, Sha1};
use sha2::Sha256;

/// Bounds on the work a file may ask for before the password is checked.
const MAX_ITERATIONS: u64 = 5_000_000;
const MAX_TOTAL_ITERATIONS: u64 = 40_000_000;
const MAX_ARGON_MEMORY_KIB: u64 = 256 * 1024;
const MAX_ARGON_ITERATIONS: u64 = 10;
const MAX_ARGON_LANES: u64 = 8;

/// Reads a package and decrypts what its manifest says is encrypted.
pub fn open(bytes: &[u8], password: Option<&str>) -> Result<Package> {
    let mut package = Package::read(bytes)?;
    let Some(manifest) = package.get("META-INF/manifest.xml") else { return Ok(package) };
    let manifest = xml::parse("META-INF/manifest.xml", manifest)?;
    let encrypted: Vec<(&str, Option<u64>, &Element)> = manifest
        .elements()
        .filter_map(|e| {
            let size = e.attr("manifest:size").and_then(|s| s.parse().ok());
            Some((e.attr("manifest:full-path")?, size, e.child("manifest:encryption-data")?))
        })
        .collect();
    if encrypted.is_empty() {
        return Ok(package);
    }
    let password = password.ok_or(Error::PasswordRequired)?;
    if encrypted.len() > 1000 {
        return Err(Error::TooLarge("too many encrypted files".into()));
    }
    let mut budget = MAX_TOTAL_ITERATIONS;
    for (path, size, data) in encrypted {
        let Some(cipher) = package.files.get(path) else { continue };
        let plain = member(path, cipher, data, password, &mut budget)?;
        let limit = size.unwrap_or(MAX_MEMBER).min(MAX_MEMBER);
        let inflated = read_limited(DeflateDecoder::new(plain.as_slice()), limit, path).map_err(|e| match e {
            // Without a checksum, noise after decryption means the password was wrong.
            Error::Invalid { .. } => Error::WrongPassword,
            e => e,
        })?;
        if path == "encrypted-package" {
            let inner = Package::read(&inflated)?;
            return Ok(inner);
        }
        package.files.insert(path.to_owned(), inflated);
    }
    Ok(package)
}

/// Value of the attribute with this local name, in whatever namespace.
fn find<'a>(element: &'a Element, local: &str) -> Option<&'a str> {
    element.attrs.iter().find(|(k, _)| k.rsplit(':').next() == Some(local)).map(|(_, v)| v.as_str())
}

fn damaged(reason: &str) -> Error {
    Error::invalid("META-INF/manifest.xml", reason)
}

fn base64(text: Option<&str>) -> Result<Vec<u8>> {
    let text = text.ok_or_else(|| damaged("missing encryption value"))?;
    base64::engine::general_purpose::STANDARD.decode(text.trim()).map_err(|_| damaged("bad base64"))
}

fn number(element: &Element, name: &str, default: u64, max: u64) -> Result<u64> {
    let value = match find(element, name) {
        Some(v) => v.parse().map_err(|_| damaged("bad number"))?,
        None => default,
    };
    if value > max { Err(Error::TooLarge(format!("encryption asks for too much: {name}"))) } else { Ok(value) }
}

fn derive(data: &Element, password: &str, budget: &mut u64) -> Result<Vec<u8>> {
    let start = data.child("manifest:start-key-generation");
    let start_name = start.and_then(|s| find(s, "start-key-generation-name")).unwrap_or("SHA1");
    let start_key = if start_name.ends_with("sha256") || start_name == "SHA256" {
        Sha256::digest(password.as_bytes()).to_vec()
    } else {
        Sha1::digest(password.as_bytes()).to_vec()
    };
    let kdf = data.child("manifest:key-derivation").ok_or_else(|| damaged("no key derivation"))?;
    let salt = base64(find(kdf, "salt"))?;
    let size = number(kdf, "key-size", 16, 64)? as usize;
    let mut key = vec![0; size];
    if find(kdf, "key-derivation-name").is_some_and(|n| n.ends_with("argon2id")) {
        let memory = number(kdf, "argon2-memory", 65536, MAX_ARGON_MEMORY_KIB)?;
        let iterations = number(kdf, "argon2-iterations", 3, MAX_ARGON_ITERATIONS)?;
        let lanes = number(kdf, "argon2-lanes", 4, MAX_ARGON_LANES)?;
        *budget = budget.checked_sub(memory * iterations).ok_or_else(|| Error::TooLarge("encryption asks for too much work".into()))?;
        let params = argon2::Params::new(memory as u32, iterations as u32, lanes as u32, Some(size)).map_err(|_| damaged("argon2"))?;
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(&start_key, &salt, &mut key)
            .map_err(|_| damaged("argon2"))?;
    } else {
        let iterations = number(kdf, "iteration-count", 1024, MAX_ITERATIONS)?;
        *budget = budget.checked_sub(iterations).ok_or_else(|| Error::TooLarge("encryption asks for too much work".into()))?;
        pbkdf2::pbkdf2_hmac::<Sha1>(&start_key, &salt, iterations as u32, &mut key);
    }
    Ok(key)
}

/// Decrypts one member and checks it; the result is still compressed.
fn member(path: &str, cipher: &[u8], data: &Element, password: &str, budget: &mut u64) -> Result<Vec<u8>> {
    let algorithm = data.child("manifest:algorithm").ok_or_else(|| damaged("no algorithm"))?;
    let name = find(algorithm, "algorithm-name").unwrap_or_default();
    let key = derive(data, password, budget)?;
    let truncated = || Error::invalid(path, "truncated encrypted data");
    if name.ends_with("aes256-gcm") {
        // The vector is stored in front of the data, the tag behind it.
        let (iv, sealed) = cipher.split_at_checked(12).ok_or_else(truncated)?;
        let gcm = Aes256Gcm::new_from_slice(&key).map_err(|_| damaged("key size"))?;
        let nonce = Nonce::try_from(iv).map_err(|_| truncated())?;
        return gcm.decrypt(&nonce, sealed).map_err(|_| Error::WrongPassword);
    }
    let iv = base64(find(algorithm, "initialisation-vector"))?;
    let mut plain = cipher.to_vec();
    if name.ends_with("aes256-cbc") {
        let cbc = cbc::Decryptor::<aes::Aes256>::new_from_slices(&key, &iv).map_err(|_| damaged("key or vector size"))?;
        cbc.decrypt_padded::<NoPadding>(&mut plain).map_err(|_| truncated())?;
        // Padding: the last byte counts the bytes added.
        let padding = plain.last().copied().map_or(0, usize::from);
        if padding > 16 || padding > plain.len() {
            return Err(Error::WrongPassword);
        }
        plain.truncate(plain.len() - padding);
    } else if name == "Blowfish CFB" || name.ends_with("#blowfish") {
        let mut cfb =
            cfb_mode::BufDecryptor::<blowfish::Blowfish>::new_from_slices(&key, &iv).map_err(|_| damaged("key or vector size"))?;
        cfb.decrypt(&mut plain);
    } else {
        return Err(Error::Unsupported(format!("encryption algorithm {name}")));
    }
    if let Some(kind) = find(data, "checksum-type") {
        let head = plain.get(..1024).unwrap_or(&plain);
        let sum = if kind.to_ascii_lowercase().contains("sha256") { Sha256::digest(head).to_vec() } else { Sha1::digest(head).to_vec() };
        if sum != base64(find(data, "checksum"))? {
            return Err(Error::WrongPassword);
        }
    }
    Ok(plain)
}
