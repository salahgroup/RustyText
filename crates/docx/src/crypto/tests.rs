use super::*;
use crate::{read, read_with_password};

const AGILE: &[u8] = include_bytes!("../../tests/data/agile-msoffcrypto.docx");
const STANDARD: &[u8] = include_bytes!("../../tests/data/standard-libreoffice.docx");

#[test]
fn both_schemes_open_with_their_password() {
    for (file, expected) in [(AGILE, "Secret: bonjour."), (STANDARD, "Secret: chiffrement réussi.")] {
        assert!(matches!(read(file), Err(Error::PasswordRequired)));
        assert!(matches!(read_with_password(file, "faux"), Err(Error::WrongPassword)));
        let text = read_with_password(file, "motdepasse é").map(|d| d.plain_text()).unwrap_or_default();
        assert!(text.starts_with(expected), "{text}");
    }
}

#[test]
fn damaged_containers_are_errors() {
    for file in [AGILE, STANDARD] {
        for length in [0, 8, 512, 1000, file.len() / 2] {
            assert!(decrypt(&file[..length], "motdepasse é").is_err());
        }
    }
}
