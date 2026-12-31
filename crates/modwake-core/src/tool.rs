use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ToolInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// Whether the user can start it from the Tools tab.
    pub launchable: bool,
    pub version: Option<String>,
    /// Where to get it when it is missing.
    pub url: Option<String>,
    /// The executable exists.
    pub available: bool,
    pub source: ToolSource,
    /// How Modwake can get it, when the plugin says.
    pub download: Option<ToolDownloadMode>,
    /// A download of it is running.
    pub downloading: bool,
    /// Mods of the game need it.
    pub required: bool,
    /// Many mods need it.
    pub recommended: bool,
    /// Its project on mod sites, by site id.
    pub projects: BTreeMap<String, String>,
    /// Installed and turned on, but its files are not in the game folder.
    pub broken: bool,
    /// The mod Modwake installed it as, for tools linked into the game folder.
    #[ts(type = "number | null")]
    pub mod_id: Option<i64>,
    /// Whether that mod is enabled.
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ToolDownloadMode {
    /// Downloaded by Modwake from a direct link.
    Direct,
    /// The user downloads it from a page opened inside Modwake.
    Page,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ToolSource {
    /// Shipped inside the plugin.
    Plugin,
    /// Installed in the game folder, such as a script extender.
    Game,
    /// Shared by several games, from Modwake's tools folder.
    Shared,
}
