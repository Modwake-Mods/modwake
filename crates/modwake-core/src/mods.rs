use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::GameId;

/// Metadata a plugin extracts from a mod folder.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ModMetadata {
    pub name: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ModEntry {
    #[ts(type = "number")]
    pub id: i64,
    pub game_id: GameId,
    pub folder: String,
    pub name: String,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub enabled: bool,
    pub priority: u32,
    #[ts(type = "number")]
    pub size_bytes: u64,
    /// Label of the mod type, such as the loader it was installed for.
    pub label: Option<ModLabel>,
    /// The original archive is kept, so the mod can be installed again with
    /// other options.
    pub reinstallable: bool,
    /// Where the mod was downloaded from or is published, for updates.
    pub origin: Option<ModOrigin>,
    /// A newer version found online.
    pub update: Option<ModUpdate>,
    /// The game's plugin does not recognise what is inside.
    pub unknown: bool,
    /// It cannot be turned on: it is unknown and the user does not allow those.
    pub blocked: bool,
}

/// A newer version of a mod, found online.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModUpdate {
    /// Empty when the provider has no version ids (Nexus Mods mod pages).
    pub version_id: String,
    pub version: String,
    /// Modwake can download it by itself; otherwise the mod page is opened.
    pub direct: bool,
}

/// Where a mod was downloaded from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ModOrigin {
    /// `modrinth` or `nexus`.
    pub provider: String,
    pub project_id: String,
    pub version_id: String,
    /// Version number as the catalog shows it.
    pub version: String,
    pub url: String,
    /// The exact version can be downloaded again (Reinstall).
    pub redownloadable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ModLabel {
    pub id: String,
    pub name: String,
    pub color: Option<String>,
}

/// What the user wrote about a mod in Properties, kept in `.modwake/meta.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct ModUserMeta {
    /// Replaces the name read from the mod.
    pub name: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub url: Option<String>,
    pub notes: String,
}

/// What came out of installing a Modwake package.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct PackageResult {
    /// Names of the installed mods.
    pub installed: Vec<String>,
    /// Mods with an installer or a question, answered one after another.
    pub waiting: u32,
    /// Folders that could not be installed.
    pub failed: Vec<String>,
}

/// A file or folder of a mod, for the Properties file tree.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ModFile {
    /// Relative path with `/` separators.
    pub path: String,
    pub dir: bool,
    #[ts(type = "number")]
    pub size: u64,
}

/// Everything the Properties dialog shows.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct ModProperties {
    pub entry: ModEntry,
    /// Values read from the mod itself, before the user's changes.
    pub metadata: ModMetadata,
    pub user: ModUserMeta,
    pub files: Vec<ModFile>,
    /// The file list was cut short because the mod is very large.
    pub truncated: bool,
    /// Where the mod is deployed, relative to the game folder when possible.
    pub deploys_to: String,
    /// Original archive, when kept.
    pub archive: Option<String>,
    #[ts(type = "number | null")]
    pub installed_at: Option<i64>,
}
