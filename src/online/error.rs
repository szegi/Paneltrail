//! What can go wrong when reading online, by kind. The message is what the user is shown.

/// An error of a repository, a source or a download.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum OnlineError {
    /// The site could not be reached, or answered with an error.
    #[error("{0}")]
    Network(String),
    /// The site or a package answered with something that is not what was asked for.
    #[error("{0}")]
    Unreadable(String),
    /// The source program failed, or broke the rules it runs by.
    #[error("{0}")]
    Source(String),
    /// A file on this computer could not be read or written.
    #[error("{0}")]
    File(String),
}

impl OnlineError {
    pub fn file(error: impl std::fmt::Display) -> Self {
        Self::File(error.to_string())
    }
}

impl From<OnlineError> for String {
    fn from(error: OnlineError) -> Self {
        error.to_string()
    }
}

pub type Result<T> = std::result::Result<T, OnlineError>;
