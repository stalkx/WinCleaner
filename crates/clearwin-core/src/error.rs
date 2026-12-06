use std::io;
use std::path::PathBuf;

/// Errors produced by the ClearWin engine.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("configuration error: {0}")]
    Config(String),

    #[error("filesystem error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: io::Error,
    },

    #[error("system information is unavailable: {0}")]
    System(String),

    #[error("startup change failed: {0}")]
    Startup(String),

    #[error("safety violation: {0}")]
    Safety(#[from] crate::safety::SafetyViolation),
}

pub type Result<T> = std::result::Result<T, CoreError>;

impl CoreError {
    pub fn io(path: impl Into<PathBuf>, source: io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
