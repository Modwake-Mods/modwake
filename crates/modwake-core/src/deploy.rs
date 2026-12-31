use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// How a mod file is made visible inside the game folder.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum LinkMode {
    /// Falls back to a copy when the game is on another drive.
    #[default]
    Hardlink,
    Symlink,
    Copy,
}

/// What was actually created for a deployed file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    Hardlink,
    Symlink,
    Copy,
}

impl LinkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Hardlink => "hardlink",
            Self::Symlink => "symlink",
            Self::Copy => "copy",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "hardlink" => Some(Self::Hardlink),
            "symlink" => Some(Self::Symlink),
            "copy" => Some(Self::Copy),
            _ => None,
        }
    }
}

/// Size and modification time of a file, to recognise it later.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileStamp {
    pub len: u64,
    /// Nanoseconds since the Unix epoch.
    pub modified: i64,
}

/// A file Modwake placed in the game folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkRecord {
    pub target: PathBuf,
    pub source: PathBuf,
    pub kind: LinkKind,
    /// The file as Modwake left it. It tells the file is still Modwake's
    /// after the mod in the library was replaced (a reinstall or update).
    pub stamp: Option<FileStamp>,
    /// The file that was there before, kept to put it back when the mod
    /// leaves the game folder.
    pub backup: Option<PathBuf>,
}

/// What to do when a mod needs a path where another file already is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ExistingFiles {
    #[default]
    Ask,
    /// Leave the file there and skip the mod's.
    Ignore,
    /// Use the mod's file. The other one is kept and comes back when the
    /// mod is disabled.
    Overwrite,
}

/// The user's answer about one file that was already in the game folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ExistingChoice {
    Ignore,
    Overwrite,
    /// The file is a leftover of the mod itself: it becomes Modwake's again
    /// and nothing comes back when the mod is disabled.
    Adopt,
}

/// A file found where a mod needs to place its own.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExistingFile {
    pub path: String,
    /// Its content is the same as the mod's file.
    pub same: bool,
}

/// Where the files of a mod land relative to the plugin's mods directory.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Layout {
    /// Each mod keeps its own folder: `<dir>/<mod>/<file>`.
    #[default]
    Folder,
    /// Mod files are merged into the directory: `<dir>/<file>`.
    Merge,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeployReport {
    pub linked: u32,
    pub removed: u32,
    /// Files that were copied because linking was not possible.
    pub copied: u32,
    /// Paths left alone because something else already lives there.
    pub skipped: Vec<String>,
    /// Files already in the game folder the user has to decide about.
    #[serde(default)]
    pub existing: Vec<ExistingFile>,
    /// Mods turned off because they conflicted with the one being enabled.
    pub disabled: Vec<String>,
}
