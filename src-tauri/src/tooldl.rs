//! Tools a game plugin downloads by itself (`[tools.download]`), such as
//! SMAPI. Tools that live in the game folder are installed as a mod of the
//! plugin's chosen type, so they are linked like any mod and leave no trace
//! when removed. Other tools are unpacked into `<plugin>/tools/<id>`.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use modwake_core::{DownloadKind, DownloadState, GameId, GameStatus};
use modwake_install::{install_archive_keeping, install_dir, is_archive};
use modwake_plugin::{known_folders, ModTypeMatch, Plugin, ToolDownload};

use crate::{
    catalog::check_url,
    commands::mods::place,
    downloads,
    error::{CommandError, CommandResult},
    library, service,
    state::AppState,
};

/// A tool to download: its id, name and download section.
struct Wanted {
    id: String,
    name: String,
    download: ToolDownload,
    /// Unpack folder for plugin tools; `None` for game tools.
    dir: Option<PathBuf>,
}

/// Missing tools of the game. With `only_auto`, only those the plugin
/// marks to download without asking and that have a direct link.
fn missing(state: &AppState, plugin: &Plugin, only_auto: bool) -> Vec<Wanted> {
    let game_dir = library::install_path(plugin, &state.settings());
    let set = plugin.tool_set(game_dir.as_deref());
    let game = &plugin.manifest.game.id;
    let mut installed = installed_tools(state, game);
    // One turned on whose files are nowhere is downloaded again on request.
    if !only_auto {
        let broken = broken_tools(state, plugin);
        installed.retain(|id| !broken.contains(id));
    }
    set.list()
        .iter()
        .filter(|tool| !set.is_available(&tool.id))
        // A tool mod that is installed but not linked yet only needs a deployment.
        .filter(|tool| !installed.contains(&tool.id))
        .filter_map(|tool| {
            let download = tool.download.clone()?;
            if only_auto && !(download.auto && download.url.is_some()) {
                return None;
            }
            Some(Wanted {
                id: tool.id.clone(),
                name: tool.name.clone(),
                dir: tool.download_dir(),
                download,
            })
        })
        .collect()
}

/// Ids of tools installed as mods in the library.
fn installed_tools(state: &AppState, game: &GameId) -> Vec<String> {
    let Ok(entries) = fs::read_dir(state.dirs.mods_dir(game)) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| library::read_source(&entry.path()).tool)
        .collect()
}

/// Tools installed and turned on whose file is not in the game folder,
/// although everything is deployed.
pub fn broken_tools(state: &AppState, plugin: &Plugin) -> Vec<String> {
    let game = &plugin.manifest.game.id;
    let game_dir = library::install_path(plugin, &state.settings());
    let set = plugin.tool_set(game_dir.as_deref());
    let missing: Vec<String> = service::tool_mods(state, game)
        .unwrap_or_default()
        .into_iter()
        .filter(|(id, entry)| entry.enabled && !set.is_available(id))
        .map(|(id, _)| id)
        .collect();
    let settled = !missing.is_empty()
        && !state.deploys.is_busy(game)
        && service::deploy_status(state, game).is_ok_and(|status| status.pending == 0);
    if settled {
        missing
    } else {
        Vec::new()
    }
}

/// Downloads the game's missing automatic tools in the background, when the
/// user allows it and the game folder is known. The game is locked meanwhile.
pub fn ensure_auto(state: &Arc<AppState>, game: &GameId) {
    if !state.settings().auto_download_tools {
        return;
    }
    let Ok(plugin) = state.plugin(game) else {
        return;
    };
    let path = library::install_path(&plugin, &state.settings());
    if !matches!(library::status(&plugin, path.as_deref()), GameStatus::Ready) {
        return;
    }
    let wanted = missing(state, &plugin, true);
    if wanted.is_empty() || !state.set_preparing(game, true) {
        return;
    }
    let state = Arc::clone(state);
    let game = game.clone();
    thread::spawn(move || {
        for tool in wanted {
            let job = downloads::begin(&state, &game, DownloadKind::Tool, &tool.name, None);
            let dir = state.dirs.downloads().join(&job);
            let result = fs::create_dir_all(&dir)
                .map_err(CommandError::from)
                .and_then(|()| fetch_and_install(&state, &game, &tool, &job, &dir, None));
            finish(&state, &job, result);
            let _ = fs::remove_dir_all(&dir);
        }
        state.set_preparing(&game, false);
    });
}

/// Every game's automatic tools, at startup.
pub fn ensure_all(state: &Arc<AppState>) {
    for plugin in state.plugins() {
        ensure_auto(state, &plugin.manifest.game.id);
    }
}

fn finish(state: &AppState, job: &str, result: CommandResult<()>) {
    if let Err(err) = &result {
        eprintln!("tool download failed: {err}");
    }
    downloads::finish(state, job, result);
}

fn find(state: &AppState, game: &GameId, id: &str) -> CommandResult<Wanted> {
    let plugin = state.plugin(game)?;
    missing(state, &plugin, false)
        .into_iter()
        .find(|tool| tool.id == id)
        .ok_or_else(|| CommandError::UnknownTool(id.to_owned()))
}

/// The page the user downloads a tool from, when it has no direct link.
pub fn page(state: &AppState, game: &GameId, id: &str) -> CommandResult<Option<String>> {
    let tool = find(state, game, id)?;
    Ok(tool
        .download
        .url
        .is_none()
        .then_some(tool.download.page)
        .flatten())
}

/// Downloads one tool now, from the Tools tab.
pub fn start(state: &Arc<AppState>, game: &GameId, id: &str) -> CommandResult<()> {
    state.ensure_idle(game)?;
    let tool = find(state, game, id)?;
    if tool.download.url.is_none() {
        return Err(CommandError::UnknownTool(id.to_owned()));
    }
    if downloads::is_running(state, game, DownloadKind::Tool, &tool.name) {
        return Ok(());
    }
    let job = downloads::begin(state, game, DownloadKind::Tool, &tool.name, None);
    let game = game.clone();
    downloads::spawn(state, job, move |state, job, dir| {
        fetch_and_install(state, &game, &tool, job, dir, None)
    });
    Ok(())
}

/// Installs a file the user downloaded from the tool's page.
pub fn install_file(
    state: &Arc<AppState>,
    game: &GameId,
    id: &str,
    file: PathBuf,
) -> CommandResult<()> {
    let tool = find(state, game, id)?;
    let job = downloads::begin(state, game, DownloadKind::Tool, &tool.name, None);
    let game = game.clone();
    downloads::spawn(state, job, move |state, job, dir| {
        let result = fetch_and_install(state, &game, &tool, job, dir, Some(&file));
        let _ = fs::remove_file(&file);
        result
    });
    Ok(())
}

fn fetch_and_install(
    state: &AppState,
    game: &GameId,
    tool: &Wanted,
    job: &str,
    dir: &Path,
    file: Option<&Path>,
) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let download = &tool.download;
    let file = match file {
        Some(file) => {
            if let Some(expected) = &download.sha256 {
                downloads::verify(file, expected)?;
            }
            file.to_path_buf()
        }
        None => {
            let url = download
                .url
                .as_deref()
                .ok_or_else(|| CommandError::UnknownTool(tool.id.clone()))?;
            check_url(state, &plugin, url)?;
            downloads::fetch(state, job, url, dir, download.sha256.as_deref())?
        }
    };
    downloads::update(state, job, |item| item.state = DownloadState::Installing);

    let unpacked = dir.join("unpacked");
    // `bin` or `mods` alone at the top of the archive is the game's folder.
    let keep = known_folders(&plugin.manifest.mod_types);
    if is_packed(&file, download.extract.is_some() || download.root.is_some()) {
        install_archive_keeping(&file, &unpacked, &keep)?;
    } else {
        fs::create_dir_all(&unpacked)?;
        let name = file
            .file_name()
            .ok_or_else(|| CommandError::UnknownTool(tool.id.clone()))?;
        fs::copy(&file, unpacked.join(name))?;
    }
    let mut base = unpacked;
    if let Some(inner) = &download.extract {
        let archive = resolve(&base, inner).ok_or_else(|| missing_part(inner))?;
        let next = dir.join("inner");
        install_archive_keeping(&archive, &next, &keep)?;
        base = next;
    }
    if let Some(root) = &download.root {
        base = resolve(&base, root).ok_or_else(|| missing_part(root))?;
    }

    match &tool.dir {
        Some(target) => {
            let _ = fs::remove_dir_all(target);
            install_dir(&base, target)?;
        }
        None => install_game_tool(state, &plugin, game, tool, &base)?,
    }
    state.emit("tools-changed", game.clone());
    Ok(())
}

/// Whether a download has to be unpacked. Some addresses end without a file
/// name, so a plugin that names a part inside the file settles it.
fn is_packed(file: &Path, names_a_part: bool) -> bool {
    names_a_part || is_archive(file)
}

fn missing_part(path: &str) -> CommandError {
    CommandError::UnsupportedFile(format!("the download (no {path} inside)"))
}

/// Finds `relative` under `base`. A `*` part matches the only folder there,
/// or the first by name.
fn resolve(base: &Path, relative: &str) -> Option<PathBuf> {
    let mut path = base.to_path_buf();
    for part in relative.split(['/', '\\']).filter(|part| !part.is_empty()) {
        if part == "*" {
            let mut dirs: Vec<PathBuf> = fs::read_dir(&path)
                .ok()?
                .flatten()
                .map(|entry| entry.path())
                .filter(|p| p.is_dir())
                .collect();
            dirs.sort();
            path = dirs.into_iter().next()?;
        } else if part == ".." {
            return None;
        } else {
            path.push(part);
        }
    }
    path.exists().then_some(path)
}

fn install_game_tool(
    state: &AppState,
    plugin: &Plugin,
    game: &GameId,
    tool: &Wanted,
    base: &Path,
) -> CommandResult<()> {
    let game_dir =
        library::install_path(plugin, &state.settings()).ok_or(CommandError::GameNotInstalled)?;
    for [from, to] in &tool.download.copy {
        let rest = from.strip_prefix("{game}/").unwrap_or(from);
        let source = library::confined(&game_dir, rest)?;
        let dest = library::confined(base, to)?;
        if source.is_file() {
            fs::copy(&source, &dest)?;
        }
    }
    let kind = tool
        .download
        .mod_type
        .clone()
        .ok_or_else(|| CommandError::UnknownTool(tool.id.clone()))?;
    let install_to = plugin
        .manifest
        .mod_types
        .iter()
        .find(|t| t.id == kind)
        .map(|t| t.install_to.clone())
        .ok_or_else(|| CommandError::UnknownTool(tool.id.clone()))?;
    let chosen = ModTypeMatch {
        id: kind,
        root: base.to_path_buf(),
        install_to,
        choice: None,
    };

    // Wait for a running deployment of the same game.
    let started = Instant::now();
    while state.deploys.is_busy(game) && started.elapsed() < Duration::from_secs(600) {
        thread::sleep(Duration::from_millis(200));
    }
    // A broken copy is replaced, not doubled.
    let old = service::tool_mods(state, game)?
        .into_iter()
        .find(|(id, _)| *id == tool.id)
        .map(|(_, entry)| entry.folder);
    let entry = place(state, game, base, &tool.name, Some(&chosen), old.as_deref(), None)?;
    let mod_dir = state.dirs.mods_dir(game).join(&entry.folder);
    let mut source = library::read_source(&mod_dir);
    source.tool = Some(tool.id.clone());
    library::write_source(&mod_dir, &source)?;
    // The tool is needed whatever the deployment setting: link it now.
    state.mods().set_enabled_many(&[entry.id], true)?;
    service::request_deploy(state, game);
    state.emit("mods-changed", game.clone());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_refuses_parent_folders() {
        let dir = tempfile::tempdir().expect("tempdir");
        fs::create_dir_all(dir.path().join("a/b")).expect("dirs");
        assert_eq!(
            resolve(dir.path(), "*/b"),
            Some(dir.path().join("a").join("b"))
        );
        assert_eq!(resolve(dir.path(), "a/../a"), None);
        assert_eq!(resolve(dir.path(), "missing"), None);
    }

    #[test]
    fn a_download_without_a_file_name_is_unpacked() {
        // Thunderstore links end in a slash, so the file is called "download".
        assert!(is_packed(Path::new("download"), true));
        assert!(is_packed(Path::new("tool.zip"), false));
        assert!(!is_packed(Path::new("tool.exe"), false));
    }

    /// Unpacks a real SMAPI installer zip given in `MW_SMAPI_ZIP`.
    #[test]
    #[ignore = "needs MW_SMAPI_ZIP"]
    fn unpacks_smapi() {
        let zip = PathBuf::from(std::env::var("MW_SMAPI_ZIP").expect("MW_SMAPI_ZIP"));
        let dir = tempfile::tempdir().expect("tempdir");
        install_archive_keeping(&zip, &dir.path().join("outer"), &[]).expect("outer");
        let inner =
            resolve(&dir.path().join("outer"), "internal/windows/install.dat").expect("inner");
        install_archive_keeping(&inner, &dir.path().join("inner"), &[]).expect("inner unpack");
        assert!(dir.path().join("inner/StardewModdingAPI.exe").is_file());
        assert!(dir.path().join("inner/smapi-internal").is_dir());
    }
}
