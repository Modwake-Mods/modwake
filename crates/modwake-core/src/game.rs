use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{GameId, LauncherInfo};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub enum LogoPin {
    #[default]
    BottomLeft,
    BottomCenter,
    UpperCenter,
    CenterCenter,
}

/// Steam's logo placement: a box of `width_pct` by `height_pct` of the banner,
/// pinned at `pinned_position`. The logo is fitted inside the box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct LogoPosition {
    pub pinned_position: LogoPin,
    pub width_pct: Option<f32>,
    pub height_pct: Option<f32>,
}

/// A named filter of the install dialog.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct FileType {
    pub name: String,
    /// Without the dot, lowercase.
    pub extensions: Vec<String>,
}

/// Absolute paths to the artwork of a game. Missing files are `None`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GameMedia {
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub header: Option<String>,
    pub library: Option<String>,
    pub logo: Option<String>,
    pub logo_position: LogoPosition,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum GameStatus {
    Ready,
    NotFound,
    MissingFiles { files: Vec<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct GameSummary {
    pub id: GameId,
    pub name: String,
    pub short_name: Option<String>,
    pub publisher: Option<String>,
    pub category: Option<String>,
    pub install_path: Option<String>,
    pub status: GameStatus,
    /// Loose file extensions accepted by "install mod", without the dot.
    pub extensions: Vec<String>,
    /// Named filters for loose files, declared by the plugin.
    pub file_types: Vec<FileType>,
    pub launchers: Vec<LauncherInfo>,
    /// Launcher used by the Play button.
    pub default_launcher: String,
    /// The game has a plugin load order (`[plugins]` in the manifest).
    pub has_plugins: bool,
    /// The plugin declares tools, so the Tools tab is shown.
    pub has_tools: bool,
    /// The plugin declares online sources, so the Explore tab is shown.
    pub has_sources: bool,
    /// Ids of the sites Explore can show for this game.
    pub catalogs: Vec<String>,
    pub active_profile: String,
    pub media: GameMedia,
    /// Tools the game needs are being downloaded; changes wait until they are in.
    pub preparing: bool,
    /// Made with Developer mode instead of coming from the games repository.
    pub unofficial: bool,
    /// The plugin declares `[instances]`: mods go to the chosen instance.
    pub uses_instances: bool,
    /// The instance in use, when the game has instances.
    pub instance: Option<InstanceInfo>,
    /// Mod loaders the plugin's catalogs know, lower case.
    pub loaders: Vec<String>,
    /// Where modpacks go: `ask`, `new` or `current`.
    #[ts(type = "\"ask\" | \"new\" | \"current\"")]
    pub modpack_target: String,
    /// Hide mods made for another loader than the instance's.
    pub hide_incompatible: bool,
    /// Enabled mods for another loader are not deployed.
    pub skip_incompatible: bool,
    /// The plugin can install mod loaders (`[[loaders]]`).
    pub has_loaders: bool,
    /// The game's page on Nexus Mods.
    pub nexus_url: Option<String>,
    /// The game's page on CurseForge.
    pub curseforge_url: Option<String>,
    /// The game's Steam Workshop, when it has one.
    pub workshop_url: Option<String>,
    /// The plugin brings a modding guide (`docs/en.md`).
    pub has_help: bool,
}

/// One copy of a game that mods can go to, such as a launcher profile or a
/// modpack folder. Only games whose plugin declares `[instances]` have them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase")]
pub struct InstanceInfo {
    /// `default` for the folder the plugin finds by itself.
    pub id: String,
    pub name: String,
    pub path: String,
    /// Launcher that made the instance, such as CurseForge.
    pub launcher: Option<String>,
    /// Game version, such as `1.20.1`.
    pub version: Option<String>,
    /// Mod loader, lower case, such as `forge` or `fabric`.
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    /// Loaders whose mods the instance runs. Empty when the loader is unknown.
    pub accepts: Vec<String>,
    /// How Modwake knows it: `default`, `detected` or `custom`.
    pub origin: String,
    /// Another app manages this folder and may change its mods.
    pub managed: bool,
    pub active: bool,
    /// The folder exists.
    pub exists: bool,
    /// Modwake installed the instance's loader, so it can remove it.
    #[serde(default)]
    pub loader_by_modwake: bool,
}
