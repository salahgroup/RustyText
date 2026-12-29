use super::agile::Hash;
use super::{Aes, bad, sized, utf16};
use rt_core::{Error, Result};

const SPIN: u32 = 50_000;

fn take<'a>(data: &mut &'a [u8], len: usize) -> Result<&'a [u8]> {
    let (head, tail) = data.split_at_checked(len).ok_or_else(|| bad("short EncryptionInfo"))?;
    *data = tail;
    Ok(head)
}

fn number(data: &mut &[u8]) -> Result<u32> {
    let bytes = take(data, 4)?.try_into().map_err(bad)?;
    Ok(u32::from_le_bytes(bytes))
}

/// Key of ECMA-376 standard encryption (MS-OFFCRYPTO 2.3.4.7).
pub(super) fn derive(salt: &[u8], password: &str, len: usize) -> Vec<u8> {
    let mut h = Hash::Sha1.digest(&[salt, &utf16(password)]);
    for i in 0..SPIN {
        h = Hash::Sha1.digest(&[&i.to_le_bytes(), &h]);
    }
    let last = Hash::Sha1.digest(&[&h, &0u32.to_le_bytes()]);
    let spread = |fill: u8| {
        let mut buffer = [fill; 64];
        buffer.iter_mut().zip(&last).for_each(|(b, h)| *b ^= h);
        Hash::Sha1.digest(&[&buffer])
    };
    let mut key = spread(0x36);
    key.extend(spread(0x5c));
    key.truncate(len);
    key
}

pub(super) fn decrypt(mut info: &[u8], package: &[u8], password: &str) -> Result<Vec<u8>> {
    let header_len = number(&mut info)? as usize;
    let mut header = take(&mut info, header_len)?;
    take(&mut header, 8)?;
    let algorithm = number(&mut header)?;
    take(&mut header, 4)?;
    let key_len = number(&mut header)? as usize / 8;
    if !(0x660E..=0x6610).contains(&algorithm) {
        return Err(Error::Unsupported("standard encryption other than AES".into()));
    }
    let salt_len = number(&mut info)? as usize;
    let salt = take(&mut info, salt_len)?;
    let mut verifier = take(&mut info, 16)?.to_vec();
    take(&mut info, 4)?;
    let mut expected = take(&mut info, 32)?.to_vec();

    let aes = Aes::new(&derive(salt, password, key_len))?;
    aes.decrypt(&mut verifier, None);
    aes.decrypt(&mut expected, None);
    let actual = Hash::Sha1.digest(&[&verifier]);
    if expected.get(..actual.len()) != Some(&actual) {
        return Err(Error::WrongPassword);
    }
    let (size, encrypted) = sized(package)?;
    let mut out = encrypted.to_vec();
    aes.decrypt(&mut out, None);
    out.truncate(size);
    Ok(out)
}
