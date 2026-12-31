use std::path::{Path, PathBuf};

use modwake_core::GameId;

const APP_DIR: &str = "Modwake";
const DEFAULT_PROFILE: &str = "default";

/// Layout of the per-user data directory.
#[derive(Debug, Clone)]
pub struct AppDirs {
    root: PathBuf,
}

impl AppDirs {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// `%APPDATA%/Modwake` on Windows, the platform equivalent elsewhere.
    pub fn default_location() -> Option<Self> {
        Some(Self::new(::dirs::data_dir()?.join(APP_DIR)))
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn plugins(&self) -> PathBuf {
        self.root.join("plugins")
    }

    /// Programs shared by several game plugins: `tools/<id>/tool.toml`.
    pub fn tools(&self) -> PathBuf {
        self.root.join("tools")
    }

    /// LOOT masterlists and preludes, cached per game.
    pub fn loot_dir(&self, game: &GameId) -> PathBuf {
        self.root.join("loot").join(game.as_str())
    }

    /// Files downloaded from online catalogs before they are installed.
    pub fn downloads(&self) -> PathBuf {
        self.root.join("downloads")
    }

    /// Original archives of installed mods, kept so they can be installed again.
    pub fn archives_dir(&self, game: &GameId) -> PathBuf {
        self.profile_dir(game).join("archives")
    }

    pub fn themes(&self) -> PathBuf {
        self.root.join("themes")
    }

    pub fn settings_file(&self) -> PathBuf {
        self.root.join("settings.json")
    }

    pub fn database_file(&self) -> PathBuf {
        self.root.join("modwake.db")
    }

    /// Where the mods of one game are kept for the active profile.
    pub fn profile_dir(&self, game: &GameId) -> PathBuf {
        self.root
            .join("profiles")
            .join(DEFAULT_PROFILE)
            .join(game.as_str())
    }

    /// The mods library of a game. Profiles share it; they differ in which
    /// mods are enabled and in what order.
    pub fn mods_dir(&self, game: &GameId) -> PathBuf {
        self.profile_dir(game).join("mods")
    }

    /// Removed or replaced mods, kept so a restore point can bring them back.
    pub fn trash_dir(&self, game: &GameId) -> PathBuf {
        self.profile_dir(game).join("trash")
    }

    /// Original values of INI keys changed by a tweak.
    pub fn ini_backup_file(&self, game: &GameId) -> PathBuf {
        self.profile_dir(game).join("ini-backup.json")
    }

    /// Files of the game folder that a mod replaced, kept to put them back.
    pub fn replaced_dir(&self, game: &GameId) -> PathBuf {
        self.profile_dir(game).join("replaced")
    }

    /// Answers about files that were already in the game folder.
    pub fn existing_file(&self, game: &GameId) -> PathBuf {
        self.profile_dir(game).join("existing-files.json")
    }

    /// Temporary extraction folder for archives being installed.
    pub fn staging(&self) -> PathBuf {
        self.root.join("staging")
    }
}
