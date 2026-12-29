//! Files LibreOffice protected with the password `secret`, in the three schemes it writes.

use rt_core::Error;

const FILES: [(&str, &[u8]); 3] = [
    ("Blowfish, ODF 1.1", include_bytes!("data/encrypted-blowfish.odt")),
    ("AES-256-CBC, ODF 1.3", include_bytes!("data/encrypted-aes-cbc.odt")),
    ("Argon2id and AES-256-GCM, ODF 1.4", include_bytes!("data/encrypted-package.odt")),
];

#[test]
fn the_password_opens_every_scheme() {
    for (name, bytes) in FILES {
        assert!(matches!(rt_odf::read(bytes), Err(Error::PasswordRequired)), "{name}");
        assert!(matches!(rt_odf::read_with_password(bytes, "Secret"), Err(Error::WrongPassword)), "{name}");
        let doc = rt_odf::read_with_password(bytes, "secret").map(|d| d.plain_text()).unwrap_or_else(|e| format!("{name}: {e}"));
        assert!(doc.contains("A rich document") && doc.contains("Text in two columns."), "{name}: {doc}");
    }
}
