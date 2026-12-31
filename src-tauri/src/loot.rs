//! Plugin sorting with libloot, the library behind LOOT, linked into Modwake.
//! The masterlist (LOOT's community rules) is downloaded from the URL the
//! game plugin declares, with its `net` permission, and cached per game.

use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use libloot::{Game, GameType};
use modwake_core::GameId;
use modwake_plugin::{Plugin, PluginSortSection};

use crate::{
    catalog::{agent, check_url, USER_AGENT},
    error::{CommandError, CommandResult},
    state::AppState,
};

/// A masterlist younger than this is used without asking the server.
const MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const MAX_LIST_SIZE: u64 = 32 * 1024 * 1024;

fn game_type(name: &str) -> Option<GameType> {
    Some(match name {
        "Oblivion" => GameType::Oblivion,
        "OblivionRemastered" => GameType::OblivionRemastered,
        "Skyrim" => GameType::Skyrim,
        "SkyrimSE" => GameType::SkyrimSE,
        "SkyrimVR" => GameType::SkyrimVR,
        "Fallout3" => GameType::Fallout3,
        "FalloutNV" => GameType::FalloutNV,
        "Fallout4" => GameType::Fallout4,
        "Fallout4VR" => GameType::Fallout4VR,
        "Morrowind" => GameType::Morrowind,
        "OpenMW" => GameType::OpenMW,
        "Starfield" => GameType::Starfield,
        _ => return None,
    })
}

fn is_fresh(path: &Path) -> bool {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|modified| SystemTime::now().duration_since(modified).ok())
        .is_some_and(|age| age < MAX_AGE)
}

/// Downloads `url` into `path` unless a fresh copy exists. When the download
/// fails an older copy is still used, so sorting works offline.
fn cached(state: &AppState, plugin: &Plugin, url: &str, path: &Path) -> CommandResult<PathBuf> {
    if is_fresh(path) {
        return Ok(path.to_path_buf());
    }
    match download(state, plugin, url, path) {
        Ok(()) => Ok(path.to_path_buf()),
        Err(err) if path.is_file() => {
            eprintln!("masterlist not updated, using the cached copy: {err}");
            Ok(path.to_path_buf())
        }
        Err(err) => Err(err),
    }
}

fn download(state: &AppState, plugin: &Plugin, url: &str, path: &Path) -> CommandResult<()> {
    check_url(state, plugin, url)?;
    let response = agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    let mut bytes = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(MAX_LIST_SIZE)
        .read_to_end(&mut bytes)?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let partial = path.with_extension("part");
    fs::write(&partial, &bytes)?;
    fs::rename(&partial, path)?;
    Ok(())
}

/// Sorts `names` (in their current order) with LOOT's rules. Nothing is
/// written: the caller decides whether to apply the order.
pub fn sort(
    state: &AppState,
    game: &GameId,
    plugin: &Plugin,
    sort: &PluginSortSection,
    game_dir: &Path,
    data_dir: &Path,
    list_file: &Path,
    names: &[String],
) -> CommandResult<Vec<String>> {
    let game_type = sort
        .game
        .as_deref()
        .and_then(game_type)
        .ok_or_else(|| CommandError::Sort(format!("unknown LOOT game {:?}", sort.game)))?;
    let masterlist_url = sort
        .masterlist
        .as_deref()
        .ok_or_else(|| CommandError::Sort("no masterlist URL".into()))?;

    let cache = state.dirs.loot_dir(game);
    let masterlist = cached(
        state,
        plugin,
        masterlist_url,
        &cache.join("masterlist.yaml"),
    )?;
    let prelude = match sort.prelude.as_deref() {
        Some(url) => Some(cached(state, plugin, url, &cache.join("prelude.yaml"))?),
        None => None,
    };

    // The local folder holds plugins.txt; Modwake already knows it from the manifest.
    let local = list_file.parent().unwrap_or(game_dir);
    let mut handle = Game::with_local_path(game_type, game_dir, local)
        .map_err(|err| CommandError::Sort(err.to_string()))?;
    {
        let database = handle.database();
        let mut database = database
            .write()
            .map_err(|err| CommandError::Sort(err.to_string()))?;
        match &prelude {
            Some(prelude) => database.load_masterlist_with_prelude(&masterlist, prelude),
            None => database.load_masterlist(&masterlist),
        }
        .map_err(|err| CommandError::Sort(err.to_string()))?;
    }
    if let Err(err) = handle.load_current_load_order_state() {
        eprintln!("LOOT could not read the load order state: {err}");
    }

    // Damaged or foreign files are left out instead of failing the whole sort.
    let paths: Vec<PathBuf> = names
        .iter()
        .map(|name| data_dir.join(name))
        .filter(|path| handle.is_valid_plugin(path))
        .collect();
    let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    handle
        .load_plugins(&refs)
        .map_err(|err| CommandError::Sort(err.to_string()))?;

    let loaded: Vec<&str> = names
        .iter()
        .map(String::as_str)
        .filter(|name| handle.plugin(name).is_some())
        .collect();
    handle
        .sort_plugins(&loaded)
        .map_err(|err| CommandError::Sort(err.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sorts a real game folder. Run with
    /// `MW_LOOT_GAME=<Fallout 4 folder> cargo test -p modwake loot -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn sorts_a_real_fallout4() {
        let Ok(game_dir) = std::env::var("MW_LOOT_GAME") else {
            return;
        };
        let game_dir = PathBuf::from(game_dir);
        let dir = tempfile::tempdir().unwrap();
        let fetch = |url: &str, name: &str| {
            let path = dir.path().join(name);
            let mut bytes = Vec::new();
            agent()
                .get(url)
                .header("User-Agent", USER_AGENT)
                .call()
                .unwrap()
                .into_body()
                .into_reader()
                .read_to_end(&mut bytes)
                .unwrap();
            fs::write(&path, bytes).unwrap();
            path
        };
        let masterlist = fetch(
            "https://raw.githubusercontent.com/loot/fallout4/v0.29/masterlist.yaml",
            "m.yaml",
        );
        let prelude = fetch(
            "https://raw.githubusercontent.com/loot/prelude/v0.29/prelude.yaml",
            "p.yaml",
        );
        let local = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap()).join("Fallout4");
        let mut handle = Game::with_local_path(GameType::Fallout4, &game_dir, &local).unwrap();
        handle
            .database()
            .write()
            .unwrap()
            .load_masterlist_with_prelude(&masterlist, &prelude)
            .unwrap();
        let data = game_dir.join("Data");
        let mut names: Vec<String> = fs::read_dir(&data)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| {
                [".esm", ".esp", ".esl"]
                    .iter()
                    .any(|ext| n.to_lowercase().ends_with(ext))
            })
            .collect();
        names.reverse();
        let paths: Vec<PathBuf> = names
            .iter()
            .map(|n| data.join(n))
            .filter(|p| handle.is_valid_plugin(p))
            .collect();
        println!("valid: {paths:?}");
        let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        handle.load_plugins(&refs).unwrap();
        let loaded: Vec<&str> = names
            .iter()
            .map(String::as_str)
            .filter(|n| handle.plugin(n).is_some())
            .collect();
        println!("before: {loaded:?}");
        println!("after:  {:?}", handle.sort_plugins(&loaded).unwrap());
    }
}
