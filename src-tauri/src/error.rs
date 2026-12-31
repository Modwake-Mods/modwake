use std::io;

use modwake_install::InstallError;
use modwake_plugin::PluginError;
use modwake_storage::StorageError;
use serde::{Serialize, Serializer};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CommandError {
    #[error("unknown game: {0}")]
    UnknownGame(String),
    #[error("unknown mod")]
    UnknownMod,
    #[error("{0} is not a supported mod file for this game")]
    UnsupportedFile(String),
    #[error("the game is not installed or its folder is unknown")]
    GameNotInstalled,
    #[error("the game was not found in any store")]
    GameNotDetected,
    #[error("the plugin declares an unsafe path: {0}")]
    UnsafePath(String),
    #[error("this game has no plugin load order")]
    NoPluginList,
    #[error("the permission {0:?} was revoked in Manage game")]
    PermissionRevoked(String),
    #[error("the installer session expired, run the installer again")]
    UnknownSession,
    #[error("unknown restore point")]
    UnknownRestorePoint,
    #[error("unknown launcher {0:?}")]
    UnknownLauncher(String),
    #[error("unknown INI tweak")]
    UnknownTweak,
    #[error("invalid profile name: use 1 to 48 characters")]
    InvalidProfileName,
    #[error("a profile named {0:?} already exists")]
    ProfileExists(String),
    #[error("unknown profile {0:?}")]
    UnknownProfile(String),
    #[error("the active profile cannot be deleted")]
    ActiveProfile,
    #[error("invalid theme name")]
    InvalidTheme,
    #[error("theme not allowed to load external resources")]
    ThemeExternalResource,
    #[error("mods are being deployed")]
    Deploying,
    #[error("the game's tools are being downloaded")]
    Preparing,
    /// A message written for the user by Modwake itself.
    #[error("{0}")]
    Message(String),
    #[error("unknown tool {0:?}")]
    UnknownTool(String),
    #[error("the original archive of this mod was not kept")]
    NoArchive,
    #[error("this game has no online source")]
    NoSource,
    #[error("CurseForge does not offer this game to other apps")]
    NotOffered,
    #[error("no version matches the filters")]
    NoVersion,
    #[error("network error: {0}")]
    Network(String),
    #[error(transparent)]
    Storage(#[from] StorageError),
    #[error(transparent)]
    Plugin(#[from] PluginError),
    #[error(transparent)]
    Install(#[from] InstallError),
    #[error(transparent)]
    Id(#[from] modwake_core::InvalidId),
    #[error("io error: {0}")]
    Io(#[from] io::Error),
    #[error("permission {0} is blocked for every game")]
    PermissionBlocked(String),
    #[error("LOOT could not sort: {0}")]
    Sort(String),
    #[error("internal error: {0}")]
    Internal(String),
}

impl CommandError {
    /// What the user reads. System details (error codes, paths, library
    /// messages) stay in the log; the interface gets a sentence that says
    /// what happened and what to do.
    pub fn user_message(&self) -> String {
        match self {
            Self::UnknownGame(_) => "This game is no longer available.".into(),
            Self::UnknownMod => "This mod no longer exists.".into(),
            Self::UnsupportedFile(path) => format!(
                "{} is not a mod file this game accepts.",
                file_name(path)
            ),
            Self::GameNotInstalled => "Locate the game folder in Manage game first.".into(),
            Self::GameNotDetected => {
                "The game was not found in your stores.".into()
            }
            Self::UnsafePath(_) => {
                "The game plugin tried to use a folder it may not touch.".into()
            }
            Self::NoPluginList => "This game has no plugin load order.".into(),
            Self::PermissionRevoked(_) => {
                "This needs a permission that is turned off in Manage game.".into()
            }
            Self::UnknownSession => "The installer was closed. Install the mod again.".into(),
            Self::UnknownRestorePoint => "That point in the history no longer exists.".into(),
            Self::UnknownLauncher(_) => "That launcher is not available any more.".into(),
            Self::UnknownTweak => "That INI setting is not available any more.".into(),
            Self::InvalidProfileName => "Use 1 to 48 characters for the profile name.".into(),
            Self::ProfileExists(name) => format!("A profile named {name} already exists."),
            Self::UnknownProfile(name) => format!("The profile {name} does not exist."),
            Self::ActiveProfile => "Switch to another profile before deleting this one.".into(),
            Self::InvalidTheme => "That theme name is not valid.".into(),
            Self::ThemeExternalResource => {
                "Themes may not load files from the internet.".into()
            }
            Self::Deploying => "Mods are being deployed. Wait until it finishes.".into(),
            Self::Message(text) => text.clone(),
            Self::Preparing => "The game's tools are being downloaded. Wait until it finishes.".into(),
            Self::UnknownTool(name) => format!("This game has no tool called {name}."),
            Self::NoArchive => {
                "The original archive of this mod was not kept.".into()
            }
            Self::NoSource => "This game has no online catalog.".into(),
            Self::NotOffered => "CurseForge does not offer this game to other apps.".into(),
            Self::NoVersion => {
                "No version matches the loader and game version.".into()
            }
            Self::Network(_) => {
                "The server did not answer. Check your connection.".into()
            }
            Self::Storage(err) => storage_message(err),
            Self::Plugin(err) => plugin_message(err),
            Self::Install(err) => install_message(err),
            Self::Id(_) => "That name contains characters that are not allowed.".into(),
            Self::Io(err) => io_message(err),
            Self::PermissionBlocked(_) => {
                "This permission is blocked in Settings › Permissions.".into()
            }
            Self::Sort(_) => {
                "LOOT could not sort the plugins.".into()
            }
            Self::Internal(_) => "Something went wrong. Try again.".into(),
        }
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

fn io_message(err: &io::Error) -> String {
    // 32 and 33: the file is open in another program (sharing and lock violations).
    if matches!(err.raw_os_error(), Some(32 | 33)) {
        return "A file is in use by another program. Close the game or that program and try again."
            .into();
    }
    // 112: ERROR_DISK_FULL
    if err.raw_os_error() == Some(112) {
        return "The disk is full.".into();
    }
    match err.kind() {
        io::ErrorKind::NotFound => "A file or folder Modwake needs could not be found.".into(),
        io::ErrorKind::PermissionDenied => {
            "Windows denied access to these files. Close the game and try again.".into()
        }
        io::ErrorKind::AlreadyExists => "Something with that name already exists.".into(),
        io::ErrorKind::StorageFull => "The disk is full.".into(),
        io::ErrorKind::InvalidData | io::ErrorKind::UnexpectedEof => {
            "A file is damaged and could not be read.".into()
        }
        _ => "A file could not be read or written.".into(),
    }
}

fn install_message(err: &InstallError) -> String {
    match err {
        InstallError::Io { source, .. } => io_message(source),
        InstallError::Archive(_) => {
            "This archive is damaged or is not a zip, 7z or rar file."
                .into()
        }
        InstallError::UnsafePath(_) => {
            "This archive is unsafe: it writes outside its own folder.".into()
        }
        InstallError::TooLarge(_) => "This archive is too large to unpack.".into(),
        InstallError::Fomod(_) => "The setup wizard inside this archive is broken.".into(),
        InstallError::ScriptedInstaller => {
            "Installers with C# scripts are not supported.".into()
        }
    }
}

fn storage_message(err: &StorageError) -> String {
    match err {
        StorageError::Io { source, .. } => io_message(source),
        StorageError::Json { .. } => "Modwake's settings file is damaged.".into(),
        StorageError::Database(_) => "Modwake could not update its database. Try again.".into(),
        StorageError::Id(_) => "A stored game name is not valid.".into(),
    }
}

fn plugin_message(err: &PluginError) -> String {
    match err {
        PluginError::Io { source, .. } => io_message(source),
        PluginError::Manifest { .. } | PluginError::Schema { .. } => {
            "The game plugin is not valid. Update or reinstall it.".into()
        }
        PluginError::Denied(_) => {
            "The game plugin does not have permission to do that."
                .into()
        }
        PluginError::Script(_) => "The game plugin's script failed.".into(),
        PluginError::Tool(_) => "A tool of this game did not run correctly.".into(),
        PluginError::ToolMissing(name) => format!("{name} is not installed."),
    }
}

impl Serialize for CommandError {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        eprintln!("command failed: {self}");
        serializer.serialize_str(&self.user_message())
    }
}

pub type CommandResult<T> = Result<T, CommandError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_details_do_not_reach_the_user() {
        let err = CommandError::Install(InstallError::Archive(
            "invalid Zip archive: Could not find EOCD".into(),
        ));
        let text = serde_json::to_string(&err).unwrap();
        assert!(!text.contains("EOCD"));
        assert!(text.contains("damaged"));

        let err = CommandError::Io(io::Error::from_raw_os_error(32));
        assert!(err.user_message().contains("in use"));
    }
}
