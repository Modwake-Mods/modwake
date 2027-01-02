//! Separators: named groups in a game's mods list. The frontend arranges
//! them; Modwake only keeps the layout, next to the game's mods.

use std::{
    fs,
    path::{Path, PathBuf},
};

use modwake_core::{GameId, Separator, SeparatorLayout};
use modwake_storage::ModState;

use crate::{
    error::{CommandError, CommandResult},
    state::AppState,
};

pub const FILE: &str = "separators.json";
/// The group of the mods the game's plugin does not recognise. The window
/// shows its name in the user's language until it is renamed.
const UNKNOWN_ID: &str = "sep-unknown";
const UNKNOWN_NAME: &str = "Unknown";
const MAX_SEPARATORS: usize = 500;
const MAX_ENTRIES: usize = 50_000;
const MAX_NAME: usize = 80;

fn path(state: &AppState, game: &GameId) -> PathBuf {
    state.dirs.profile_dir(game).join(FILE)
}

pub fn load(state: &AppState, game: &GameId) -> SeparatorLayout {
    fs::read_to_string(path(state, game))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn clean(mut layout: SeparatorLayout) -> CommandResult<SeparatorLayout> {
    if layout.separators.len() > MAX_SEPARATORS || layout.order.len() > MAX_ENTRIES {
        return Err(CommandError::Message("Too many separators.".into()));
    }
    for separator in &mut layout.separators {
        let valid = !separator.id.is_empty()
            && separator.id.len() <= 64
            && separator
                .id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !valid {
            return Err(CommandError::Message(
                "A separator has an invalid id.".into(),
            ));
        }
        let name: String = separator
            .name
            .trim()
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_NAME)
            .collect();
        separator.name = if name.is_empty() {
            "Separator".into()
        } else {
            name
        };
        separator.members.truncate(MAX_ENTRIES);
    }
    let known: Vec<String> = layout
        .separators
        .iter()
        .map(|s| format!("s:{}", s.id))
        .collect();
    layout
        .order
        .retain(|entry| entry.starts_with("m:") || known.contains(entry));
    Ok(layout)
}

pub fn save(state: &AppState, game: &GameId, layout: SeparatorLayout) -> CommandResult<()> {
    let layout = clean(layout)?;
    let file = path(state, game);
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let temp = file.with_extension("tmp");
    fs::write(
        &temp,
        serde_json::to_string_pretty(&layout).unwrap_or_default(),
    )?;
    fs::rename(&temp, &file)?;
    state.emit("separators-changed", game.clone());
    Ok(())
}

/// Copies the groups that hold any of `mods` to another library.
pub fn copy_for(from: &Path, to: &Path, mods: &[ModState]) -> CommandResult<()> {
    let Some(mut layout) = fs::read_to_string(from.join(FILE))
        .ok()
        .and_then(|text| serde_json::from_str::<SeparatorLayout>(&text).ok())
    else {
        return Ok(());
    };
    let kept = |folder: &str| mods.iter().any(|item| item.folder == folder);
    for separator in &mut layout.separators {
        separator.members.retain(|folder| kept(folder));
    }
    layout.separators.retain(|separator| !separator.members.is_empty());
    layout
        .order
        .retain(|entry| entry.strip_prefix("m:").is_none_or(kept));
    let layout = clean(layout)?;
    if layout.separators.is_empty() {
        return Ok(());
    }
    fs::create_dir_all(to)?;
    fs::write(
        to.join(FILE),
        serde_json::to_string_pretty(&layout).unwrap_or_default(),
    )?;
    Ok(())
}

/// Puts a mod in the group of the ones the plugin does not recognise, made
/// the first time it is needed.
pub fn add_unknown(state: &AppState, game: &GameId, folder: &str) -> CommandResult<()> {
    let layout = load(state, game);
    if !layout.separators.iter().any(|s| s.id == UNKNOWN_ID) {
        return add(state, game, layout, UNKNOWN_ID, UNKNOWN_NAME, &[folder.to_owned()]);
    }
    let mut layout = layout;
    for separator in &mut layout.separators {
        separator.members.retain(|member| member != folder);
        if separator.id == UNKNOWN_ID {
            separator.members.push(folder.to_owned());
        }
    }
    save(state, game, layout)
}

/// Adds a group holding `folders`, open. Used by modpacks, whose mods arrive
/// together at the end of the load order.
pub fn add_group(
    state: &AppState,
    game: &GameId,
    name: &str,
    folders: &[String],
) -> CommandResult<()> {
    if folders.is_empty() {
        return Ok(());
    }
    let id = format!(
        "sep-{}",
        state
            .unique_id()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "")
    );
    add(state, game, load(state, game), &id, name, folders)
}

fn add(
    state: &AppState,
    game: &GameId,
    mut layout: SeparatorLayout,
    id: &str,
    name: &str,
    folders: &[String],
) -> CommandResult<()> {
    layout.separators.push(Separator {
        id: id.to_owned(),
        name: name.to_owned(),
        collapsed: false,
        members: folders.to_vec(),
    });
    for separator in &mut layout.separators {
        if separator.id != id {
            separator.members.retain(|folder| !folders.contains(folder));
        }
    }
    let members: Vec<String> = folders.iter().map(|folder| format!("m:{folder}")).collect();
    layout.order.retain(|entry| !members.contains(entry));
    layout.order.push(format!("s:{id}"));
    layout.order.extend(members);
    save(state, game, layout)
}
