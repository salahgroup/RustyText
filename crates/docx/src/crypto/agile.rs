use super::{Aes, bad, sized, utf16};
use crate::xml::{self, Element};
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use rt_core::{Error, Result};
use sha1::{Digest, Sha1};
use sha2::{Sha256, Sha384, Sha512};

/// Word uses 100 000; the specification allows ten million, which would hang a hostile file for minutes.
const MAX_SPIN: u32 = 1_000_000;
const BLOCK_INPUT: [u8; 8] = [0xfe, 0xa7, 0xd2, 0x76, 0x3b, 0x4b, 0x9e, 0x79];
const BLOCK_HASH: [u8; 8] = [0xd7, 0xaa, 0x0f, 0x6d, 0x30, 0x61, 0x34, 0x4e];
const BLOCK_KEY: [u8; 8] = [0x14, 0x6e, 0x0b, 0xe7, 0xab, 0xac, 0xd0, 0xd6];

#[derive(Clone, Copy)]
pub(super) enum Hash {
    Sha1,
    Sha256,
    Sha384,
    Sha512,
}

impl Hash {
    pub(super) fn digest(self, parts: &[&[u8]]) -> Vec<u8> {
        fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
            let mut hasher = D::new();
            parts.iter().for_each(|p| hasher.update(p));
            hasher.finalize().to_vec()
        }
        match self {
            Self::Sha1 => run::<Sha1>(parts),
            Self::Sha256 => run::<Sha256>(parts),
            Self::Sha384 => run::<Sha384>(parts),
            Self::Sha512 => run::<Sha512>(parts),
        }
    }
}

/// The `keyData` or `encryptedKey` element.
struct Keys<'a>(&'a Element);

impl Keys<'_> {
    fn text(&self, name: &str) -> Result<&str> {
        self.0.attr(name).ok_or_else(|| bad(format!("missing {name}")))
    }
    fn number(&self, name: &str) -> Result<u32> {
        self.text(name)?.parse().map_err(bad)
    }
    fn bytes(&self, name: &str) -> Result<Vec<u8>> {
        BASE64.decode(self.text(name)?).map_err(bad)
    }
    fn hash(&self) -> Result<Hash> {
        if !self.text("cipherAlgorithm")?.eq_ignore_ascii_case("AES") || self.text("cipherChaining")? != "ChainingModeCBC" {
            return Err(Error::Unsupported("encryption other than AES-CBC".into()));
        }
        match self.text("hashAlgorithm")? {
            "SHA1" | "SHA-1" => Ok(Hash::Sha1),
            "SHA256" | "SHA-256" => Ok(Hash::Sha256),
            "SHA384" | "SHA-384" => Ok(Hash::Sha384),
            "SHA512" | "SHA-512" => Ok(Hash::Sha512),
            other => Err(Error::Unsupported(format!("hash {other}"))),
        }
    }
}

/// Cuts or pads with `0x36` to the wanted length, as the specification asks for keys and IVs.
pub(super) fn fit(mut bytes: Vec<u8>, len: usize) -> Vec<u8> {
    bytes.resize(len, 0x36);
    bytes
}

fn iv(bytes: Vec<u8>) -> [u8; 16] {
    let mut out = [0x36; 16];
    out.iter_mut().zip(bytes).for_each(|(o, b)| *o = b);
    out
}

fn by_local_name<'a>(e: &'a Element, local: &str) -> Option<&'a Element> {
    if e.name.rsplit(':').next() == Some(local) {
        return Some(e);
    }
    e.elements().find_map(|c| by_local_name(c, local))
}

/// Checks the password and gives the key of the package.
fn secret_key(key: &Keys, password: &str, secret_len: usize) -> Result<Vec<u8>> {
    let (hash, salt, spin) = (key.hash()?, key.bytes("saltValue")?, key.number("spinCount")?);
    if spin > MAX_SPIN {
        return Err(Error::TooLarge(format!("password spin count {spin}")));
    }
    let mut h = hash.digest(&[&salt, &utf16(password)]);
    for i in 0..spin {
        h = hash.digest(&[&i.to_le_bytes(), &h]);
    }
    let key_len = key.number("keyBits")? as usize / 8;
    let open = |block: &[u8], name: &str| -> Result<Vec<u8>> {
        let mut data = key.bytes(name)?;
        Aes::new(&fit(hash.digest(&[&h, block]), key_len))?.decrypt(&mut data, Some(iv(salt.clone())));
        Ok(data)
    };
    let input = open(&BLOCK_INPUT, "encryptedVerifierHashInput")?;
    let expected = open(&BLOCK_HASH, "encryptedVerifierHashValue")?;
    let actual = hash.digest(&[input.get(..salt.len()).unwrap_or(&input)]);
    if expected.get(..actual.len()) != Some(&actual) {
        return Err(Error::WrongPassword);
    }
    let secret = open(&BLOCK_KEY, "encryptedKeyValue")?;
    Ok(secret.get(..secret_len).ok_or_else(|| bad("short key"))?.to_vec())
}

pub(super) fn decrypt(info: &[u8], package: &[u8], password: &str) -> Result<Vec<u8>> {
    let root = xml::parse(info, "EncryptionInfo")?;
    let data = Keys(by_local_name(&root, "keyData").ok_or_else(|| bad("no keyData"))?);
    let key = Keys(by_local_name(&root, "encryptedKey").ok_or_else(|| Error::Unsupported("certificate encryption".into()))?);
    let secret = secret_key(&key, password, data.number("keyBits")? as usize / 8)?;
    let (hash, salt, aes) = (data.hash()?, data.bytes("saltValue")?, Aes::new(&secret)?);
    let (size, encrypted) = sized(package)?;
    let mut out = encrypted.to_vec();
    for (index, segment) in (0u32..).zip(out.chunks_mut(4096)) {
        aes.decrypt(segment, Some(iv(hash.digest(&[&salt, &index.to_le_bytes()]))));
    }
    out.truncate(size);
    Ok(out)
}
