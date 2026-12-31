//! File types the system opens with Modwake. Plugins only declare them
//! (`[[file_associations]]`); this module registers the ones the user turned
//! on, for this user account only, and turns a double click on such a file
//! into the same thing as Install mod.

use std::{path::Path, sync::Arc};

use modwake_core::{FileAssociation, GameId};
use modwake_plugin::{FileAssociationSection, OpensAs, Plugin};
use modwake_storage::Settings;
use serde::Serialize;

use crate::{
    error::{CommandError, CommandResult},
    state::{lock, AppState},
};

/// `modwake --open-file <game id> <path>`
const FLAG: &str = "--open-file";

/// A file the system asked Modwake to open. The window installs it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenedFile {
    pub game_id: GameId,
    pub path: String,
    pub modpack: bool,
    /// Mod type to use when several accept the file.
    pub mod_type: Option<String>,
}

fn declared<'a>(plugin: &'a Plugin, ext: &str) -> Option<&'a FileAssociationSection> {
    plugin
        .manifest
        .file_associations
        .iter()
        .find(|item| item.extension.eq_ignore_ascii_case(ext))
}

pub fn list(plugin: &Plugin, settings: &Settings) -> Vec<FileAssociation> {
    let enabled = settings.game(&plugin.manifest.game.id).file_associations;
    plugin
        .manifest
        .file_associations
        .iter()
        .map(|item| {
            let extension = item.extension.to_ascii_lowercase();
            FileAssociation {
                enabled: enabled.contains(&extension),
                name: item.name.clone(),
                modpack: item.opens == OpensAs::Modpack,
                mod_type: item
                    .mod_type
                    .as_deref()
                    .map(|id| crate::commands::mods::type_name(plugin, id)),
                supported: system::SUPPORTED,
                extension,
            }
        })
        .collect()
}

/// Turns one association on or off, in the system and in the settings.
pub fn set(state: &AppState, game: &GameId, ext: &str, on: bool) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let item = declared(&plugin, ext).ok_or_else(|| {
        CommandError::Message("The game's plugin does not open this kind of file.".into())
    })?;
    let ext = item.extension.to_ascii_lowercase();
    if on {
        register(game, &ext, &item.name)?;
    } else {
        unregister(game, &ext)?;
    }
    let mut settings = state.settings();
    let enabled = &mut settings.game_mut(game).file_associations;
    enabled.retain(|known| *known != ext);
    if on {
        enabled.push(ext);
    }
    state.persist_settings(&settings)
}

/// Registers the enabled ones again when Modwake starts, since its own
/// location may have changed with an update.
pub fn refresh(state: &AppState) {
    let settings = state.settings().clone();
    for plugin in state.plugins() {
        let game = &plugin.manifest.game.id;
        for ext in settings.game(game).file_associations {
            let result = match declared(&plugin, &ext) {
                Some(item) => register(game, &ext, &item.name),
                None => unregister(game, &ext),
            };
            if let Err(err) = result {
                eprintln!(".{ext} association not updated: {err}");
            }
        }
    }
}

/// Removes every association of a game that leaves Modwake.
pub fn forget(state: &AppState, game: &GameId) -> CommandResult<()> {
    let mut settings = state.settings();
    let enabled = std::mem::take(&mut settings.game_mut(game).file_associations);
    if enabled.is_empty() {
        return Ok(());
    }
    for ext in &enabled {
        unregister(game, ext)?;
    }
    state.persist_settings(&settings)
}

fn register(game: &GameId, ext: &str, name: &str) -> CommandResult<()> {
    let exe = std::env::current_exe()?;
    let command = format!("\"{}\" {FLAG} {game} \"%1\"", exe.display());
    system::register(&prog_id(game, ext), ext, name, &exe, &command).map_err(failed)
}

fn unregister(game: &GameId, ext: &str) -> CommandResult<()> {
    system::unregister(&prog_id(game, ext), ext).map_err(failed)
}

fn failed(err: String) -> CommandError {
    eprintln!("file association failed: {err}");
    CommandError::Message("The system did not let Modwake change which files it opens.".into())
}

fn prog_id(game: &GameId, ext: &str) -> String {
    format!("Modwake.{game}.{ext}")
}

/// Reads the command line of a double click. The game's plugin says how the
/// file is handled; anything it does not declare, or the user did not turn
/// on, is ignored.
fn from_args(state: &AppState, args: &[String]) -> Option<OpenedFile> {
    let at = args.iter().position(|arg| arg == FLAG)?;
    let game = GameId::new(args.get(at + 1)?.clone()).ok()?;
    let path = args.get(at + 2)?;
    let ext = Path::new(path).extension()?.to_str()?.to_ascii_lowercase();
    let plugin = state.plugin(&game).ok()?;
    let item = declared(&plugin, &ext)?;
    let on = state
        .settings()
        .game(&game)
        .file_associations
        .contains(&ext);
    (on && Path::new(path).is_file()).then(|| OpenedFile {
        game_id: game,
        path: path.clone(),
        modpack: item.opens == OpensAs::Modpack,
        mod_type: item.mod_type.clone(),
    })
}

/// Keeps the file for the window, which may still be loading, and tells it.
pub fn handle_args(state: &Arc<AppState>, args: &[String]) {
    if let Some(file) = from_args(state, args) {
        lock(&state.opened).push(file);
        state.emit("file-opened", ());
    } else if args.iter().any(|arg| arg == FLAG) {
        state.notice(
            "error",
            "Modwake could not open this file.",
            None,
        );
    }
}

#[cfg(windows)]
mod system {
    use std::path::Path;

    use windows_registry::CURRENT_USER;

    pub const SUPPORTED: bool = true;
    const CLASSES: &str = r"Software\Classes";
    /// The program that opened the files before, put back when turned off.
    const PREVIOUS: &str = "Modwake.Previous";

    pub fn register(
        prog_id: &str,
        ext: &str,
        name: &str,
        exe: &Path,
        command: &str,
    ) -> Result<(), String> {
        let work = || -> windows_registry::Result<()> {
            let class = CURRENT_USER.create(format!(r"{CLASSES}\{prog_id}"))?;
            class.set_string("", name)?;
            class
                .create("DefaultIcon")?
                .set_string("", format!("{},0", exe.display()))?;
            class
                .create(r"shell\open\command")?
                .set_string("", command)?;

            let extension = CURRENT_USER.create(format!(r"{CLASSES}\.{ext}"))?;
            let current = extension.get_string("").unwrap_or_default();
            if current != prog_id {
                if !current.is_empty() {
                    extension.set_string(PREVIOUS, &current)?;
                }
                extension.set_string("", prog_id)?;
            }
            extension.create("OpenWithProgids")?.set_string(prog_id, "")
        };
        work().map_err(|err| err.to_string())
    }

    pub fn unregister(prog_id: &str, ext: &str) -> Result<(), String> {
        let extension = CURRENT_USER
            .options()
            .read()
            .write()
            .open(format!(r"{CLASSES}\.{ext}"));
        // Without the key there is nothing left to undo.
        if let Ok(extension) = extension {
            if extension
                .get_string("")
                .is_ok_and(|current| current == prog_id)
            {
                let previous = extension.get_string(PREVIOUS).unwrap_or_default();
                let restored = if previous.is_empty() {
                    extension.remove_value("")
                } else {
                    extension.set_string("", &previous)
                };
                restored.map_err(|err| err.to_string())?;
            }
            let _ = extension.remove_value(PREVIOUS);
            if let Ok(known) = extension.options().read().write().open("OpenWithProgids") {
                let _ = known.remove_value(prog_id);
            }
        }
        let _ = CURRENT_USER.remove_tree(format!(r"{CLASSES}\{prog_id}"));
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Uses an extension nothing else has, and leaves nothing behind.
        #[test]
        fn gives_the_files_back_to_the_previous_program() {
            let ext = format!("mwtest{}", std::process::id());
            let key = format!(r"{CLASSES}\.{ext}");
            let id = format!("Modwake.test.{ext}");
            let extension = CURRENT_USER.create(&key).unwrap();
            extension.set_string("", "Other.Program").unwrap();

            // Twice, as every start does.
            for _ in 0..2 {
                register(
                    &id,
                    &ext,
                    "Test",
                    Path::new("modwake.exe"),
                    "modwake.exe \"%1\"",
                )
                .unwrap();
            }
            assert_eq!(extension.get_string("").unwrap(), id);
            unregister(&id, &ext).unwrap();
            assert_eq!(extension.get_string("").unwrap(), "Other.Program");
            assert!(CURRENT_USER.open(format!(r"{CLASSES}\{id}")).is_err());
            CURRENT_USER.remove_tree(&key).unwrap();
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::Path;

    pub const SUPPORTED: bool = false;

    pub fn register(_: &str, _: &str, _: &str, _: &Path, _: &str) -> Result<(), String> {
        Err("not supported on this system".into())
    }

    pub fn unregister(_: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
}
