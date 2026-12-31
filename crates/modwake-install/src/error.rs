use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum InstallError {
    #[error("io error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid archive: {0}")]
    Archive(String),
    #[error("the archive contains an unsafe path: {0}")]
    UnsafePath(String),
    #[error("the archive is larger than the allowed {0} bytes once extracted")]
    TooLarge(u64),
    #[error("invalid FOMOD installer: {0}")]
    Fomod(String),
    #[error("this installer runs a C# script, which Modwake does not run for your safety")]
    ScriptedInstaller,
}

impl InstallError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
