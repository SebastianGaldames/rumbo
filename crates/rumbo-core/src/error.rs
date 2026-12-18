use std::fmt;

/// Errors from reading or writing a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The folder is not inside a Git repository.
    NotARepo,
    /// `git` could not be started (for example, it is not installed).
    Spawn(String),
    /// `git` ran and failed; holds its error output.
    Git(String),
    /// A hook of the repository (such as `pre-commit`) stopped the
    /// operation; holds what it printed.
    Hook(String),
    /// The repository could not be read; holds the reason.
    Read(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NotARepo => f.write_str("not a git repository"),
            Error::Spawn(e) => write!(f, "could not run git: {e}"),
            Error::Git(e) | Error::Hook(e) | Error::Read(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for Error {}
