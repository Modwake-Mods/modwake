use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use modwake_core::{ConflictPolicy, ExistingFiles, GameId, LinkMode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::error::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ViewMode {
    Grid,
    List,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ModsView {
    Grid,
    List,
    Priority,
    /// Large square icons.
    Tiles,
}

/// When the Conflicts tab of a game is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ConflictsTab {
    /// Only while some mods conflict.
    #[default]
    Auto,
    Always,
    Never,
}

/// Per game choices made on the Manage game screen.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct GameSettings {
    /// Launcher id picked by the user. `None` picks automatically.
    pub launcher: Option<String>,
    /// Extra command line arguments, appended to the plugin's own.
    pub extra_args: String,
    /// Permission kinds the user revoked for this game: `read`, `write`,
    /// `net`, `exec`, or a feature id such as `feature:plugins`. Older
    /// entries name one target (`read:{game}`) and revoke the whole kind.
    pub denied_permissions: Vec<String>,
    /// Overrides the plugin's default conflict policy.
    pub conflict_policy: Option<ConflictPolicy>,
    pub active_profile: Option<String>,
    /// Answers to the plugin's `[[choices]]`: choice id to mod type id.
    /// A missing entry means "ask every time".
    pub choices: BTreeMap<String, String>,
    /// Activate the plugins of a mod when it is deployed.
    pub auto_enable_plugins: bool,
    /// Sort the plugin list after every deployment.
    pub auto_sort_plugins: bool,
    /// The game's mods folder was checked once for mods Modwake does not manage.
    pub scanned: bool,
    /// The tools the game's mods need were offered once.
    pub tools_offered: bool,
    /// The instance mods go to, for games with `[instances]`. `None`: the
    /// folder the plugin finds by itself.
    pub instance: Option<ActiveInstance>,
    /// Folders the user added as instances.
    pub custom_instances: Vec<CustomInstance>,
    /// Profile of each instance, by instance id.
    pub instance_profiles: BTreeMap<String, String>,
    /// What the user corrected about an instance (name, version, loader),
    /// by instance id. Empty fields keep what Modwake found.
    pub instance_details: BTreeMap<String, InstanceDetails>,
    /// An executable the user picked to start the game, shown as the
    /// launcher "Custom".
    pub custom_launcher: Option<CustomLauncher>,
    /// Order the user gave the profiles. Profiles not listed go last, by name.
    pub profile_order: Vec<String>,
    /// Where a modpack goes, for games with instances.
    pub modpack_target: ModpackTarget,
    /// Hide mods made for another loader than the instance's.
    pub hide_incompatible: bool,
    /// Leave out of the deployment the enabled mods made for another loader
    /// than the instance's. Their switch stays on, for the instances that
    /// can run them.
    pub skip_incompatible: bool,
    /// Loaders Modwake installed, by instance.
    pub installed_loaders: Vec<modwake_core::InstalledLoader>,
    /// Extensions the system opens with Modwake for this game.
    pub file_associations: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct InstanceDetails {
    pub name: Option<String>,
    pub version: Option<String>,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
}

/// Where a modpack is installed: asked each time, always into a new
/// instance, or always into the instance in use.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum ModpackTarget {
    #[default]
    Ask,
    New,
    Current,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CustomLauncher {
    pub executable: String,
    /// Arguments, split like a command line. `{instance}` is the instance folder name.
    pub args: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct ActiveInstance {
    pub id: String,
    pub path: String,
    /// `[[launch.alternatives]]` id that starts this instance.
    pub launch: Option<String>,
    /// Folder name of the instance, for `{instance}` in launch arguments.
    pub folder: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct CustomInstance {
    pub id: String,
    pub name: String,
    pub path: String,
    pub version: Option<String>,
    pub loader: Option<String>,
    pub loader_version: Option<String>,
    /// Modwake created the folder (for a modpack, say).
    pub managed_by_modwake: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Settings {
    pub language: String,
    pub theme: String,
    pub games_view: ViewMode,
    pub mods_view: ModsView,
    pub link_mode: LinkMode,
    /// What to do with files already in the game folder where a mod goes.
    pub existing_files: ExistingFiles,
    /// Redeploy mods automatically after every change.
    pub auto_deploy: bool,
    pub conflicts_tab: ConflictsTab,
    pub favorites: Vec<GameId>,
    /// Install path chosen by the user, overriding automatic detection.
    pub game_paths: BTreeMap<GameId, String>,
    pub games: BTreeMap<GameId, GameSettings>,
    /// Permission kinds blocked for every game (`read`, `write`, `net`,
    /// `exec`, `feature`). Blocking does not change the per game choices.
    pub blocked_permissions: Vec<String>,
    /// Stores the user has; games are only looked for there. Empty means all.
    /// Ids: `steam`, `epic`, `gog`, `ubisoft`, and `paths` (other folders).
    pub stores: Vec<String>,
    /// Folders the user keeps games in, such as `D:\Games`. Each subfolder is
    /// checked for the files a game needs. Part of "other folders".
    pub game_folders: Vec<String>,
    /// Look for installed games in the background when Modwake starts.
    pub auto_scan_games: bool,
    /// Download the tools a game needs (such as SMAPI) without asking.
    pub auto_download_tools: bool,
    /// Open Nexus Mods "Mod manager download" (`nxm://`) links in Modwake.
    pub handle_nxm: bool,
    /// Personal Nexus Mods API key, needed to download from Nexus.
    pub nexus_api_key: Option<String>,
    /// Open `modrinth://` links in Modwake.
    pub handle_modrinth: bool,
    /// Open `curseforge://` install links in Modwake.
    pub handle_curseforge: bool,
    /// Personal CurseForge API key, needed to download from CurseForge.
    pub curseforge_api_key: Option<String>,
    /// Personal Steam Web API key, for more details of Workshop mods.
    pub steam_api_key: Option<String>,
    /// Look for newer versions of installed mods in the background.
    pub check_updates: bool,
    /// Look for a newer Modwake when it starts and download it in the
    /// background. It installs when the user says so, or at the next start.
    pub auto_update_app: bool,
    /// Shows the Developer page, where game plugins are made and exported.
    pub developer_mode: bool,
    /// Separators group mods in the mods list. Off: the list is flat.
    pub show_separators: bool,
    /// Removed mods are deleted at once instead of kept for undo.
    pub delete_permanently: bool,
    /// Mods the game's plugin does not recognise cannot be turned on.
    pub block_unknown_mods: bool,
}

/// The catalog of game plugins offered by Add game. Modwake only installs
/// game plugins from this repository.
pub const GAMES_REPO: &str =
    "https://raw.githubusercontent.com/Modwake-Mods/modwake-games/main/index.json";

/// Kind of a permission id: `net:api.example.com` is `net`, `feature:ini:0` is `feature`.
pub fn permission_kind(id: &str) -> &str {
    id.split(':').next().unwrap_or(id)
}

impl Settings {
    /// Whether every game is stopped from using permissions of this kind.
    pub fn is_blocked(&self, id: &str) -> bool {
        let kind = permission_kind(id);
        self.blocked_permissions.iter().any(|blocked| blocked == kind)
    }

    /// Whether the game may use the permission `id` (a kind, a kind with a
    /// target, or a feature id), counting global blocks.
    pub fn permits(&self, game: &GameId, id: &str) -> bool {
        if self.is_blocked(id) {
            return false;
        }
        let kind = permission_kind(id);
        let feature = kind == "feature";
        !self.game(game).denied_permissions.iter().any(|denied| {
            denied == id || (!feature && (denied == kind || permission_kind(denied) == kind))
        })
    }

    /// Ids to leave out of the game's sandbox: its own revocations plus the
    /// kinds blocked globally.
    pub fn denied(&self, game: &GameId) -> Vec<String> {
        let mut denied = self.game(game).denied_permissions;
        denied.extend(self.blocked_permissions.iter().cloned());
        denied
    }

    /// The settings of one game, or the defaults.
    pub fn game(&self, id: &GameId) -> GameSettings {
        self.games.get(id).cloned().unwrap_or_default()
    }

    pub fn game_mut(&mut self, id: &GameId) -> &mut GameSettings {
        self.games.entry(id.clone()).or_default()
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            theme: "default".into(),
            games_view: ViewMode::Grid,
            mods_view: ModsView::List,
            link_mode: LinkMode::default(),
            existing_files: ExistingFiles::default(),
            auto_deploy: true,
            conflicts_tab: ConflictsTab::default(),
            favorites: Vec::new(),
            game_paths: BTreeMap::new(),
            games: BTreeMap::new(),
            blocked_permissions: Vec::new(),
            stores: Vec::new(),
            game_folders: Vec::new(),
            auto_scan_games: true,
            auto_download_tools: true,
            handle_nxm: false,
            nexus_api_key: None,
            handle_modrinth: false,
            handle_curseforge: false,
            curseforge_api_key: None,
            steam_api_key: None,
            check_updates: true,
            auto_update_app: true,
            developer_mode: false,
            show_separators: true,
            delete_permanently: false,
            block_unknown_mods: true,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// A missing file yields the defaults. A corrupt one is an error, so the
    /// user's data is never silently replaced.
    pub fn load(&self) -> Result<Settings, StorageError> {
        match fs::read_to_string(&self.path) {
            Ok(text) => serde_json::from_str(&text).map_err(|source| StorageError::Json {
                path: self.path.clone(),
                source,
            }),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(err) => Err(StorageError::io(&self.path, err)),
        }
    }

    pub fn save(&self, settings: &Settings) -> Result<(), StorageError> {
        let json = serde_json::to_string_pretty(settings).map_err(|source| StorageError::Json {
            path: self.path.clone(),
            source,
        })?;
        write_atomic(&self.path, json.as_bytes())
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| StorageError::io(parent, err))?;
    }
    let temp = path.with_extension("tmp");
    fs::write(&temp, bytes).map_err(|err| StorageError::io(&temp, err))?;
    fs::rename(&temp, path).map_err(|err| StorageError::io(path, err))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults_and_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path().join("nested/settings.json"));
        assert_eq!(store.load().unwrap().theme, "default");

        let mut settings = Settings::default();
        settings.theme = "dark".into();
        settings.favorites.push(GameId::new("fallout4").unwrap());
        store.save(&settings).unwrap();

        let loaded = store.load().unwrap();
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.favorites.len(), 1);
    }

    #[test]
    fn partial_files_fall_back_per_field() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"theme":"dark"}"#).unwrap();
        let loaded = SettingsStore::new(path).load().unwrap();
        assert_eq!(loaded.theme, "dark");
        assert_eq!(loaded.games_view, ViewMode::Grid);
    }

    #[test]
    fn corrupt_files_are_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, "{ nope").unwrap();
        assert!(SettingsStore::new(path).load().is_err());
    }
}
