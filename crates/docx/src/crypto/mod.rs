//! Password protected packages (MS-OFFCRYPTO): an OLE container holding the encrypted ZIP.

mod agile;
mod standard;
#[cfg(test)]
mod tests;

use aes::cipher::{BlockCipherDecrypt, KeyInit};
use aes::{Aes128, Aes192, Aes256, Block};
use rt_core::{Error, Result};
use std::io::{Cursor, Read};

const MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const MAX_PACKAGE: u64 = 256 << 20;

/// True for an OLE compound file, which an OOXML file only is when encrypted (or when it is a binary `.doc`).
pub fn is_compound_file(bytes: &[u8]) -> bool {
    bytes.starts_with(&MAGIC)
}

fn bad(reason: impl ToString) -> Error {
    Error::invalid("encrypted package", reason)
}

fn stream(file: &mut cfb::CompoundFile<Cursor<&[u8]>>, name: &str, limit: u64) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    file.open_stream(name).map_err(bad)?.take(limit + 1).read_to_end(&mut data).map_err(bad)?;
    if data.len() as u64 > limit {
        return Err(Error::TooLarge(format!("stream {name}")));
    }
    Ok(data)
}

/// Gives back the ZIP package of an encrypted file.
pub fn decrypt(bytes: &[u8], password: &str) -> Result<Vec<u8>> {
    let mut file = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(bad)?;
    if !file.exists("EncryptionInfo") {
        return Err(Error::Unsupported("binary Word document or unknown encryption".into()));
    }
    let info = stream(&mut file, "EncryptionInfo", 1 << 20)?;
    let package = stream(&mut file, "EncryptedPackage", MAX_PACKAGE)?;
    let (version, body) = info.split_first_chunk::<8>().ok_or_else(|| bad("short header"))?;
    match (u16::from_le_bytes([version[0], version[1]]), u16::from_le_bytes([version[2], version[3]])) {
        (4, 4) => agile::decrypt(body, &package, password),
        (2..=4, 2) => standard::decrypt(body, &package, password),
        (a, b) => Err(Error::Unsupported(format!("encryption version {a}.{b}"))),
    }
}

/// The decrypted size stored before the encrypted blocks, and those blocks.
fn sized(package: &[u8]) -> Result<(usize, &[u8])> {
    let (size, data) = package.split_first_chunk::<8>().ok_or_else(|| bad("short package"))?;
    let size = usize::try_from(u64::from_le_bytes(*size)).map_err(bad)?;
    if size > data.len() {
        return Err(bad("size larger than the data"));
    }
    Ok((size, data))
}

/// Password as UTF-16 little endian, the form both schemes hash.
fn utf16(password: &str) -> Vec<u8> {
    password.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

enum Aes {
    Small(Aes128),
    Medium(Aes192),
    Large(Aes256),
}

impl Aes {
    fn new(key: &[u8]) -> Result<Self> {
        match key.len() {
            16 => Aes128::new_from_slice(key).map(Self::Small).map_err(bad),
            24 => Aes192::new_from_slice(key).map(Self::Medium).map_err(bad),
            32 => Aes256::new_from_slice(key).map(Self::Large).map_err(bad),
            n => Err(Error::Unsupported(format!("AES key of {n} bytes"))),
        }
    }

    fn block(&self, block: &mut Block) {
        match self {
            Self::Small(c) => c.decrypt_block(block),
            Self::Medium(c) => c.decrypt_block(block),
            Self::Large(c) => c.decrypt_block(block),
        }
    }

    /// Decrypts whole blocks in place; `chain` is the IV of CBC, `None` for ECB.
    fn decrypt(&self, data: &mut [u8], mut chain: Option<[u8; 16]>) {
        for chunk in data.as_chunks_mut::<16>().0 {
            let block: &mut Block = chunk.into();
            let cipher: [u8; 16] = (*block).into();
            self.block(block);
            if let Some(previous) = chain.as_mut() {
                block.iter_mut().zip(previous.iter()).for_each(|(b, p)| *b ^= p);
                *previous = cipher;
            }
        }
    }
}
