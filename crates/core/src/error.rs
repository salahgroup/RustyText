/// Error of any import, export or layout step.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("unsupported format: {0}")]
    Unsupported(String),
    /// The file is damaged; `part` names the archive member or the position.
    #[error("invalid file ({part}): {reason}")]
    Invalid { part: String, reason: String },
    #[error("password required")]
    PasswordRequired,
    #[error("wrong password")]
    WrongPassword,
    /// A limit against hostile files was reached (size, depth, count).
    #[error("file refused: {0}")]
    TooLarge(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

impl Error {
    pub fn invalid(part: impl Into<String>, reason: impl ToString) -> Self {
        Self::Invalid { part: part.into(), reason: reason.to_string() }
    }
}
