use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{GameId, GameStatus};

/// What happens when two mods provide the same file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ConflictPolicy {
    /// The mod lower in the load order overwrites the ones above it.
    #[default]
    Priority,
    /// The mod higher in the load order keeps its files.
    First,
    /// Enabling a mod disables the enabled mods it conflicts with.
    Disable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum LauncherKind {
    Executable,
    /// Started through a store app (Steam, Epic Games Launcher, Ubisoft Connect).
    Steam,
    Epic,
    Ubisoft,
}

/// One way of starting a game.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LauncherInfo {
    pub id: String,
    pub name: String,
    pub kind: LauncherKind,
    /// Path relative to the game folder, for executables.
    pub executable: Option<String>,
    pub available: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum PermissionKind {
    Read,
    Write,
    Net,
    Exec,
    /// A built-in feature declared by the manifest that touches files outside the mods.
    Feature,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PermissionInfo {
    /// `read`, `write`, `net`, `exec`, or a feature id such as `feature:plugins`.
    pub id: String,
    pub kind: PermissionKind,
    /// Folders, hosts or tools the permission covers. They are granted together.
    pub targets: Vec<String>,
    pub description: String,
    /// The user's choice for this game.
    pub granted: bool,
    /// Blocked for every game in Settings › Permissions, whatever `granted` says.
    pub blocked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct StoreInfo {
    pub store: String,
    pub app_id: String,
    pub found: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IniValue {
    pub key: String,
    pub value: String,
}

/// An optional INI change declared by the plugin. Applying it is reversible.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IniTweakInfo {
    pub index: u32,
    pub file: String,
    pub section: String,
    pub description: Option<String>,
    pub values: Vec<IniValue>,
    pub applied: bool,
    /// False when the user revoked the permission this tweak needs.
    pub permitted: bool,
}

/// Everything the Manage game screen shows.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct GameDetails {
    pub id: GameId,
    pub name: String,
    pub plugin_version: Option<String>,
    pub plugin_author: Option<String>,
    pub plugin_dir: String,
    pub schema: u32,
    pub status: GameStatus,
    pub install_path: Option<String>,
    /// Where automatic detection found the game, if anywhere.
    pub detected_path: Option<String>,
    /// Folder chosen by the user, overriding detection.
    pub custom_path: Option<String>,
    pub stores: Vec<StoreInfo>,
    pub launchers: Vec<LauncherInfo>,
    /// Launcher picked by the user. `None` means automatic.
    pub launcher: Option<String>,
    /// Launcher used when the user did not pick one.
    pub default_launcher: String,
    pub default_args: Vec<String>,
    pub extra_args: String,
    /// Executable the user picked as the "Custom" launcher.
    pub custom_executable: Option<String>,
    /// Arguments of the custom launcher.
    pub custom_args: String,
    pub conflict_policy: ConflictPolicy,
    pub default_conflict_policy: ConflictPolicy,
    pub mods_directory: String,
    pub installers: Vec<String>,
    pub mod_types: Vec<String>,
    pub has_plugins: bool,
    pub ini_tweaks: Vec<IniTweakInfo>,
    pub permissions: Vec<PermissionInfo>,
    pub choices: Vec<ChoiceInfo>,
    pub auto_enable_plugins: bool,
    pub auto_sort_plugins: bool,
    /// Sorter declared by `[plugins.sort]`, such as `loot`.
    pub sorter: Option<String>,
    /// File types the system can open with Modwake for this game.
    pub file_associations: Vec<FileAssociation>,
}

/// A file type a plugin offers to open with Modwake.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FileAssociation {
    /// Without the dot.
    pub extension: String,
    pub name: String,
    /// Installs a modpack instead of a mod.
    pub modpack: bool,
    /// Name of the mod type it installs as, when the plugin fixes one.
    pub mod_type: Option<String>,
    /// The user turned it on.
    pub enabled: bool,
    /// Modwake can register file types on this system.
    pub supported: bool,
}

/// A question declared by the plugin (`[[choices]]`), with the user's answer.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChoiceInfo {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub options: Vec<ChoiceOption>,
    /// Mod type id picked, or `None` to ask every time.
    pub value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ChoiceOption {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum IssueSeverity {
    Warning,
    Error,
}

/// A problem found before starting the game.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LaunchIssue {
    pub severity: IssueSeverity,
    pub message: String,
}
