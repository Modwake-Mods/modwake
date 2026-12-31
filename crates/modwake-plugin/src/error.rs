use std::path::PathBuf;

use thiserror::Error;

use crate::permissions::Denied;

#[derive(Debug, Error)]
pub enum PluginError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid manifest {path}: {message}")]
    Manifest { path: PathBuf, message: String },
    #[error("unsupported schema version {found}, expected {expected}")]
    Schema { found: u32, expected: u32 },
    #[error(transparent)]
    Denied(#[from] Denied),
    #[error("script error: {0}")]
    Script(String),
    #[error("tool error: {0}")]
    Tool(String),
    #[error("{0} is not installed")]
    ToolMissing(String),
}

impl PluginError {
    pub(crate) fn io(path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            path: path.into(),
            source,
        }
    }
}
