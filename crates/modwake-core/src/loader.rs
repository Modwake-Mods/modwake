use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A mod loader the plugin can install, as shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LoaderInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// Suggested to people who do not know which one to pick.
    pub recommended: bool,
    /// The program its installer needs, such as Java. `None`: nothing.
    pub runtime: Option<RuntimeInfo>,
}

/// A program a loader installer needs, and whether it is on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeInfo {
    pub id: String,
    pub name: String,
    /// Where it was found. `None`: not found.
    pub path: Option<String>,
    /// What to do when it is missing.
    pub missing: Option<String>,
}

/// One version in a list of game or loader versions, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct VersionChoice {
    pub version: String,
    pub stable: bool,
    /// The one to pick when the user does not know.
    pub recommended: bool,
}

/// A loader Modwake installed into an instance (or the game).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct InstalledLoader {
    /// Instance id, `default` for the game folder.
    pub instance: String,
    pub loader: String,
    pub loader_version: String,
    pub game_version: String,
    /// What the install made, such as the launcher version id.
    pub version_id: String,
    /// The steps ran: false when the version was already there.
    pub created: bool,
    /// The launcher entry Modwake added, as `file` and `/`-path.
    pub profile: Option<(String, String)>,
}
