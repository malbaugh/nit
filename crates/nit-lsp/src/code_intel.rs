//! What a language server answers: places, and "not ready" as an answer of its own, so a server
//! still loading a project is never taken to mean "nothing found".

use serde::{Deserialize, Serialize};

/// A place in the review's checkout: a path relative to its root, a 1-based line and a 0-based
/// column in UTF-16 code units, as the page counts them. A definition outside the checkout (a
/// dependency, the standard library) has an absolute path and says which package it is in.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub line: u32,
    pub col: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outside: Option<crate::outside::Outside>,
}

impl Place {
    /// A place in the checkout.
    #[must_use]
    pub fn new(path: impl Into<String>, line: u32, col: u32) -> Self {
        Self {
            path: path.into(),
            line,
            col,
            outside: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer<T> {
    Found(T),
    /// The provider is starting, loading the project or too busy to answer in time: ask another
    /// one, and say so.
    NotReady,
    /// The provider cannot answer this (not installed, crashed, a file it does not serve), with
    /// why, for one line in the log.
    Unavailable(String),
}

impl<T> From<Result<T, Unanswered>> for Answer<T> {
    fn from(asked: Result<T, Unanswered>) -> Self {
        match asked {
            Ok(found) => Self::Found(found),
            Err(Unanswered::NotReady) => Self::NotReady,
            Err(Unanswered::Unavailable(why)) => Self::Unavailable(why),
        }
    }
}

/// Why a server gave no answer: [`Answer`] without its `Found`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Unanswered {
    /// Starting, loading, busy with a change in the project, or past the deadline: ask again
    /// soon.
    NotReady,
    Unavailable(String),
}

impl std::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotReady => f.write_str("no answer in time"),
            Self::Unavailable(why) => f.write_str(why),
        }
    }
}

/// A server busy with a change in the project (`ContentModified`, which rust-analyzer sends
/// while it indexes, or `ServerCancelled`) is not ready, not unable.
impl From<async_lsp::Error> for Unanswered {
    fn from(error: async_lsp::Error) -> Self {
        use async_lsp::ErrorCode;
        match error {
            async_lsp::Error::Response(r)
                if r.code == ErrorCode::CONTENT_MODIFIED
                    || r.code == ErrorCode::SERVER_CANCELLED =>
            {
                Self::NotReady
            }
            other => Self::Unavailable(other.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_lsp::{ErrorCode, ResponseError};

    #[test]
    fn a_busy_server_is_not_ready_and_any_other_error_is_unavailable() {
        let refused =
            |code| Unanswered::from(async_lsp::Error::Response(ResponseError::new(code, "no")));
        assert_eq!(refused(ErrorCode::CONTENT_MODIFIED), Unanswered::NotReady);
        assert_eq!(refused(ErrorCode::SERVER_CANCELLED), Unanswered::NotReady);
        assert!(matches!(
            refused(ErrorCode::METHOD_NOT_FOUND),
            Unanswered::Unavailable(_)
        ));
        assert!(matches!(
            Unanswered::from(async_lsp::Error::Eof),
            Unanswered::Unavailable(_)
        ));
    }
}
