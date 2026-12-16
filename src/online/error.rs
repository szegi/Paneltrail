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

    /// The same kind of error, with where it happened in front of its message.
    pub fn context(self, place: impl std::fmt::Display) -> Self {
        let at = |message: String| format!("{place}: {message}");
        match self {
            Self::Network(message) => Self::Network(at(message)),
            Self::Unreadable(message) => Self::Unreadable(at(message)),
            Self::Source(message) => Self::Source(at(message)),
            Self::File(message) => Self::File(at(message)),
        }
    }
}

pub type Result<T> = std::result::Result<T, OnlineError>;

#[cfg(test)]
mod tests {
    use super::OnlineError;

    #[test]
    fn the_place_goes_in_front_and_the_kind_stays() {
        let error = OnlineError::Unreadable("not a picture".into()).context("Page 3");
        assert_eq!(
            error,
            OnlineError::Unreadable("Page 3: not a picture".into())
        );
    }
}
