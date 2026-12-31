use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A game plugin file (`.esm`, `.esp`, `.esl`). Its order decides which record
/// wins inside the game, which is separate from the mod priority.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PluginFile {
    pub name: String,
    pub active: bool,
    /// Flagged as master or has the `.esm` extension. Loads before regular plugins.
    pub master: bool,
    /// Light plugin. Counts against the light limit instead of the full one.
    pub light: bool,
    /// Loaded by the game no matter what the list says.
    pub implicit: bool,
    pub masters: Vec<String>,
    /// Masters that are not present or not active.
    pub missing_masters: Vec<String>,
    /// Name of the mod that provides the file, `None` for game files.
    pub provider: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LoadOrder {
    pub plugins: Vec<PluginFile>,
    pub full_count: u32,
    pub light_count: u32,
    pub max_full: Option<u32>,
    pub max_light: Option<u32>,
    /// False when the permission to write the list file was revoked.
    pub writable: bool,
    pub list_file: Option<String>,
}

/// An order proposed by a sorter. Nothing is saved until the user applies it.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SortSuggestion {
    pub order: Vec<String>,
    /// Who sorted: `LOOT` or `Modwake`.
    pub sorter: String,
    /// Why the preferred sorter was not used, when it was not.
    pub note: Option<String>,
}
