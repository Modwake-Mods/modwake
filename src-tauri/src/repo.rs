//! The games repository: an `index.json` listing game plugins, each one a
//! folder `games/<id>/` next to it. Add game installs plugins from there,
//! and Modwake can look for the listed games on this computer.
//!
//! Every file is listed with its SHA-256; a file that does not match is
//! refused, so a changed or broken download never becomes a plugin.

use std::{
    collections::HashMap,
    fs,
    path::Path,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use modwake_core::{DownloadKind, DownloadState, GameId, RepoGame};
use serde::Deserialize;

use crate::{
    catalog::{agent, USER_AGENT},
    downloads,
    error::{CommandError, CommandResult},
    library,
    state::{lock, AppState},
    tooldl,
};

const CACHE_TIME: Duration = Duration::from_secs(60 * 60);
const MAX_INDEX: u64 = 8 * 1024 * 1024;
const MAX_FILE: u64 = 64 * 1024 * 1024;

#[derive(Debug, Clone, Deserialize)]
struct Index {
    schema: u32,
    games: Vec<IndexGame>,
}

#[derive(Debug, Clone, Deserialize)]
struct IndexGame {
    id: String,
    name: String,
    version: String,
    publisher: Option<String>,
    category: Option<String>,
    /// Paths inside the game folder, such as `media/icon.jpg`.
    icon: Option<String>,
    cover: Option<String>,
    #[serde(default)]
    stores: IndexStores,
    #[serde(default)]
    required_files: Vec<String>,
    /// Operating systems the plugin supports. Empty: all of them.
    #[serde(default)]
    platforms: Vec<String>,
    files: Vec<IndexFile>,
}

impl IndexGame {
    /// Plugins for other operating systems are not offered.
    fn runs_here(&self) -> bool {
        let os = modwake_plugin::current_platform();
        self.platforms.is_empty() || self.platforms.iter().any(|p| p == os)
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
struct IndexStores {
    steam: Option<String>,
    epic: Option<String>,
    gog: Option<String>,
    ubisoft: Option<String>,
    #[serde(default)]
    paths: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct IndexFile {
    path: String,
    sha256: String,
    size: u64,
}

static CACHE: Mutex<Option<(String, Instant, Arc<Index>)>> = Mutex::new(None);

/// Folder of the index URL, where `games/` lives.
fn base_url(index: &str) -> &str {
    index.rsplit_once('/').map_or(index, |(base, _)| base)
}

fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !path.contains(':')
        && path
            .split(['/', '\\'])
            .all(|part| !part.is_empty() && part != ".." && part != ".")
}

/// A value that changes on every run, to skip stale CDN copies.
fn fresh_stamp() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

fn index(refresh: bool) -> CommandResult<Arc<Index>> {
    let url = modwake_storage::GAMES_REPO.to_owned();
    if !refresh {
        if let Some((cached, at, index)) = lock(&CACHE).as_ref() {
            if *cached == url && at.elapsed() < CACHE_TIME {
                return Ok(Arc::clone(index));
            }
        }
    }
    // GitHub's CDN keeps files for a few minutes: a fresh query string gets
    // the index just pushed, matching the files fetched the same way.
    let index: Index = agent()
        .get(&format!("{url}?t={}", fresh_stamp()))
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?
        .body_mut()
        .with_config()
        .limit(MAX_INDEX)
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    if index.schema != 1 {
        return Err(CommandError::Message(
            "Update Modwake to add games.".into(),
        ));
    }
    let index = Arc::new(index);
    *lock(&CACHE) = Some((url, Instant::now(), Arc::clone(&index)));
    Ok(index)
}

fn media_url(base: &str, game: &IndexGame, path: Option<&String>) -> Option<String> {
    let path = path.filter(|p| safe_relative(p))?;
    Some(format!("{base}/games/{}/{path}", game.id))
}

fn found(state: &AppState, game: &IndexGame) -> bool {
    let settings = state.settings().clone();
    let lookup = library::GameLookup {
        steam: game.stores.steam.as_deref(),
        epic: game.stores.epic.as_deref(),
        gog: game.stores.gog.as_deref(),
        ubisoft: game.stores.ubisoft.as_deref(),
        registry: &[],
        paths: &game.stores.paths,
        required: &game.required_files,
    };
    library::find_game(&lookup, &settings).is_some()
}

/// Games of the repository, with what is installed. `scan` also looks for
/// each game on this computer, which takes longer.
pub fn games(state: &AppState, refresh: bool, scan: bool) -> CommandResult<Vec<RepoGame>> {
    let index = index(refresh)?;
    let base = base_url(modwake_storage::GAMES_REPO).to_owned();
    let installed: HashMap<String, String> = state
        .plugins()
        .iter()
        .map(|p| {
            (
                p.manifest.game.id.to_string(),
                p.manifest.game.version.clone().unwrap_or_default(),
            )
        })
        .collect();
    Ok(index
        .games
        .iter()
        .filter(|game| game.runs_here())
        .filter_map(|game| {
            let id = GameId::new(game.id.clone()).ok()?;
            let mut stores = Vec::new();
            if game.stores.steam.is_some() {
                stores.push("steam".to_owned());
            }
            if game.stores.gog.is_some() {
                stores.push("gog".to_owned());
            }
            Some(RepoGame {
                id,
                name: game.name.clone(),
                publisher: game.publisher.clone(),
                category: game.category.clone(),
                version: game.version.clone(),
                icon: media_url(&base, game, game.icon.as_ref()),
                cover: media_url(&base, game, game.cover.as_ref()),
                stores,
                installed: installed.get(&game.id).cloned(),
                found: scan && found(state, game),
            })
        })
        .collect())
}

/// Downloads and installs (or updates) the plugin of one game in the
/// background. Its tools are downloaded next.
pub fn install(state: &Arc<AppState>, id: &GameId) -> CommandResult<()> {
    // Always the current index: a cached one may name files changed since.
    let index = index(true)?;
    let game = index
        .games
        .iter()
        .find(|game| game.id == id.as_str() && game.runs_here())
        .cloned()
        .ok_or_else(|| CommandError::UnknownGame(id.to_string()))?;
    // A plugin made in Developer mode is never replaced behind the developer's back.
    if state
        .dirs
        .plugins()
        .join(id.as_str())
        .join(modwake_plugin::UNOFFICIAL_MARKER)
        .is_file()
    {
        return Err(CommandError::Message(format!(
            "You have an unofficial plugin with the id {id}. Delete it in Developer mode to install the official one."
        )));
    }
    let name = format!("Support for {}", game.name);
    if downloads::is_running(state, id, DownloadKind::Game, &name) {
        return Ok(());
    }
    let base = base_url(modwake_storage::GAMES_REPO).to_owned();
    let job = downloads::begin(
        state,
        id,
        DownloadKind::Game,
        &name,
        media_url(&base, &game, game.icon.as_ref()),
    );
    let id = id.clone();
    let shared = Arc::clone(state);
    downloads::spawn(state, job, move |state, job, dir| {
        install_files(state, job, dir, &base, &game)?;
        state.reload_plugins();
        state.emit("games-changed", id.clone());
        // Tools need the plugin, so they start once it is in.
        tooldl::ensure_auto(&shared, &id);
        Ok(())
    });
    Ok(())
}

fn install_files(
    state: &AppState,
    job: &str,
    dir: &Path,
    base: &str,
    game: &IndexGame,
) -> CommandResult<()> {
    let id =
        GameId::new(game.id.clone()).map_err(|_| CommandError::UnknownGame(game.id.clone()))?;
    let total: u64 = game.files.iter().map(|f| f.size).sum();
    downloads::update(state, job, |item| {
        item.state = DownloadState::Downloading;
        item.file_name = "plugin.toml".into();
        item.total = Some(total);
    });
    if !game.files.iter().any(|f| f.path == "plugin.toml") {
        return Err(CommandError::Message(
            "This game is listed without its plugin in the repository.".into(),
        ));
    }
    let staged = dir.join(id.as_str());
    let stamp = fresh_stamp();
    let mut received = 0u64;
    for file in &game.files {
        if !safe_relative(&file.path) || file.size > MAX_FILE {
            return Err(CommandError::UnsafePath(file.path.clone()));
        }
        let target = staged.join(&file.path);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        let url = format!(
            "{base}/games/{}/{}?t={stamp}",
            game.id,
            file.path.replace('\\', "/").replace(' ', "%20")
        );
        let mut bytes = Vec::with_capacity(usize::try_from(file.size).unwrap_or(0));
        use std::io::Read;
        agent()
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|err| CommandError::Network(err.to_string()))?
            .body_mut()
            .as_reader()
            .take(MAX_FILE + 1)
            .read_to_end(&mut bytes)?;
        fs::write(&target, &bytes)?;
        downloads::verify(&target, &file.sha256)?;
        received += bytes.len() as u64;
        downloads::update(state, job, |item| item.received = received);
    }
    downloads::update(state, job, |item| item.state = DownloadState::Installing);
    // The plugin must load before it replaces anything.
    modwake_plugin::Plugin::load_with(&staged, Some(&state.dirs.tools()))?;

    let target = state.dirs.plugins().join(id.as_str());
    let old = state.dirs.plugins().join(format!(".{}-old", id.as_str()));
    let _ = fs::remove_dir_all(&old);
    if target.exists() {
        fs::rename(&target, &old)?;
    }
    if let Err(err) = modwake_install::install_dir(&staged, &target) {
        let _ = fs::remove_dir_all(&target);
        if old.exists() {
            let _ = fs::rename(&old, &target);
        }
        return Err(err.into());
    }
    let _ = fs::remove_dir_all(&old);
    Ok(())
}

/// Looks for the repository's games on this computer and installs the
/// plugins of those found that are not installed yet. Returns their ids.
pub fn scan_and_install(state: &Arc<AppState>) -> CommandResult<Vec<GameId>> {
    let games = games(state, false, true)?;
    let mut added = Vec::new();
    for game in games
        .into_iter()
        .filter(|g| g.found && g.installed.is_none())
    {
        install(state, &game.id)?;
        added.push(game.id);
    }
    Ok(added)
}

/// At startup, when the user keeps "Find games automatically" on.
pub fn auto_scan(state: &Arc<AppState>) {
    if !state.settings().auto_scan_games {
        return;
    }
    let state = Arc::clone(state);
    thread::spawn(move || {
        if let Err(err) = scan_and_install(&state) {
            eprintln!("game scan failed: {err}");
        }
    });
}

/// Removes the plugin of a game. Its mods stay in the library, so adding the
/// game again brings them back; links in the game folder are removed first.
pub fn remove(state: &AppState, id: &GameId) -> CommandResult<()> {
    state.ensure_idle(id).or_else(|err| match err {
        CommandError::GameNotInstalled => Ok(()),
        other => Err(other),
    })?;
    state.plugin(id)?;
    crate::service::undeploy_all(state, id)?;
    crate::assoc::forget(state, id)?;
    fs::remove_dir_all(state.dirs.plugins().join(id.as_str()))?;
    state.reload_plugins();
    state.emit("games-changed", id.clone());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repository_paths_stay_inside() {
        assert!(safe_relative("media/icon.jpg"));
        assert!(!safe_relative("../plugin.toml"));
        assert!(!safe_relative("/etc/passwd"));
        assert!(!safe_relative("C:/x"));
        assert!(!safe_relative("a//b"));
        assert_eq!(
            base_url("https://x.dev/r/main/index.json"),
            "https://x.dev/r/main"
        );
    }

    /// Parses an index.json built by the games repository (`MW_INDEX`).
    #[test]
    #[ignore = "needs MW_INDEX"]
    fn parses_a_built_index() {
        let text = fs::read_to_string(std::env::var("MW_INDEX").expect("MW_INDEX")).expect("read");
        let index: Index = serde_json::from_str(&text).expect("parse");
        assert_eq!(index.schema, 1);
        assert!(index
            .games
            .iter()
            .all(|g| g.files.iter().any(|f| f.path == "plugin.toml")));
        assert!(index
            .games
            .iter()
            .all(|g| g.files.iter().all(|f| safe_relative(&f.path))));
    }
}
