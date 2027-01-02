//! Persistence: app directories, settings and the mod database.

mod dirs;
mod error;
mod history;
mod libraries;
mod mods;
mod settings;

pub use dirs::{AppDirs, DEFAULT_LIBRARY};
pub use error::StorageError;
pub use history::{ModState, Snapshot, TrashEntry};
pub use libraries::parked_key;
pub use mods::{ModStore, ScannedMod};
pub use settings::{
    permission_kind, ActiveInstance, ConflictsTab, CustomInstance, CustomLauncher, GameSettings, InstanceDetails, ModpackTarget, ModsView, Settings, SettingsStore, ViewMode,
    GAMES_REPO,
};
