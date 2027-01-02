use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use modwake_core::{
    ChoiceOption, ConflictReport, DeployJob, DeployReport, DeployStatus, ExternalMod, FomodChoice,
    GameId, InstallOutcome, Layout, ModEntry, ModFile, ModProperties, ModUserMeta, PackageResult,
};
use modwake_install::{
    find_fomod, install_archive_keeping, install_dir, install_file, is_archive, promote, sanitize_name,
    unique_dir, FileCheck, FomodInstaller,
};
use modwake_plugin::{detect_mod_types, known_folders, Installer, ModTypeMatch, Plugin};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use crate::{
    error::{CommandError, CommandResult},
    library::{self, ModSource},
    loadorder, service,
    state::{now, AppState, FomodSession, PendingInstall},
};

const MAX_PROPERTY_FILES: usize = 5000;

#[tauri::command]
pub async fn list_mods(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<ModEntry>> {
    blocking(&state, move |state| {
        // Tools installed as mods (SMAPI, for one) belong to the Tools tab.
        let mods_dir = state.dirs.mods_dir(&game_id);
        Ok(service::refresh_mods(state, &game_id)?
            .into_iter()
            .filter(|entry| {
                library::read_source(&mods_dir.join(&entry.folder))
                    .tool
                    .is_none()
            })
            .collect())
    })
    .await
}

/// Looks for newer versions of the game's mods now.
#[tauri::command]
pub async fn check_updates(state: State<'_, Arc<AppState>>, game_id: GameId) -> CommandResult<u32> {
    blocking(&state, move |state| {
        crate::updates::check(state, &game_id).map(|count| u32::try_from(count).unwrap_or(u32::MAX))
    })
    .await
}

/// Downloads a mod again from where it came from: the same version, or the
/// newest one when `newest`. Returns the download id, or `null` when the
/// site's own page was opened instead.
#[tauri::command]
pub async fn redownload_mod(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    mod_id: i64,
    newest: bool,
) -> CommandResult<Option<String>> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        crate::updates::redownload(&state, &game_id, mod_id, newest)
    })
    .await
    .map_err(|err| CommandError::Internal(err.to_string()))?
}

#[tauri::command]
pub async fn set_mod_enabled(
    state: State<'_, Arc<AppState>>,
    mod_id: i64,
    enabled: bool,
) -> CommandResult<DeployReport> {
    blocking(&state, move |state| {
        let entry = state.mods().get(mod_id)?.ok_or(CommandError::UnknownMod)?;
        state.ensure_idle(&entry.game_id)?;
        service::set_enabled(state, &entry.game_id, &[mod_id], enabled)
    })
    .await
}

/// Enables or disables many mods with a single restore point and deploy.
#[tauri::command]
pub async fn set_mods_enabled(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    ids: Vec<i64>,
    enabled: bool,
) -> CommandResult<DeployReport> {
    blocking(&state, move |state| {
        state.ensure_idle(&game_id)?;
        service::set_enabled(state, &game_id, &ids, enabled)
    })
    .await
}

#[tauri::command]
pub async fn reorder_mods(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    ids: Vec<i64>,
) -> CommandResult<DeployReport> {
    blocking(&state, move |state| {
        state.ensure_idle(&game_id)?;
        service::record(state, &game_id, "Before changing the load order")?;
        state.mods().set_order(&game_id, &ids)?;
        service::auto_deploy(state, &game_id)
    })
    .await
}

#[tauri::command]
pub async fn list_conflicts(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<ConflictReport> {
    blocking(&state, move |state| service::conflicts(state, &game_id)).await
}

enum Source {
    Archive,
    Dir,
    File,
}

fn source_kind(plugin: &Plugin, source: &Path, path: &str) -> CommandResult<Source> {
    let extension = source
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if source.is_dir() {
        Ok(Source::Dir)
    } else if library::accepted_extensions(plugin).contains(&extension) {
        // Checked first: a game may install a zip based format, like `.jar`, as is.
        Ok(Source::File)
    } else if is_archive(source) {
        Ok(Source::Archive)
    } else {
        Err(CommandError::UnsupportedFile(path.to_owned()))
    }
}

fn display_name(source: &Path) -> String {
    let stem = if source.is_dir() {
        source.file_name()
    } else {
        source.file_stem()
    };
    sanitize_name(
        &stem
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default(),
    )
}

/// What `fileDependency` checks in a FOMOD installer look at.
fn file_check(state: &AppState, game: &GameId, plugin: &Plugin) -> FileCheck {
    let settings = state.settings().clone();
    let data_dir = library::install_path(plugin, &settings).and_then(|dir| {
        let data = plugin
            .manifest
            .plugins
            .as_ref()
            .and_then(|p| p.data_dir.clone())
            .unwrap_or_else(|| plugin.manifest.mods.directory.clone());
        library::confined(&dir, &data).ok()
    });
    FileCheck {
        data_dir,
        active_plugins: loadorder::active_names(state, game),
    }
}

/// Extracts or copies `source` into a fresh staging folder.
fn stage(state: &AppState, plugin: &Plugin, kind: &Source, source: &Path) -> CommandResult<PathBuf> {
    let staged = state.dirs.staging().join(state.unique_id());
    let result = match kind {
        Source::Archive => {
            install_archive_keeping(source, &staged, &known_folders(&plugin.manifest.mod_types))
        }
        Source::Dir => install_dir(source, &staged),
        Source::File => install_file(source, &staged),
    };
    if let Err(err) = result {
        let _ = fs::remove_dir_all(&staged);
        let _ = fs::remove_dir_all(staged.with_extension("unpack"));
        return Err(err.into());
    }
    Ok(staged)
}

/// Keeps a copy of an installed archive so the mod can be installed again
/// with other options. A hard link is tried first so no space is used.
fn keep_archive(state: &AppState, game: &GameId, source: &Path) -> Option<PathBuf> {
    let dir = state.dirs.archives_dir(game);
    if source.starts_with(&dir) {
        return Some(source.to_path_buf());
    }
    fs::create_dir_all(&dir).ok()?;
    let name = source.file_name()?.to_string_lossy().into_owned();
    let dest = dir.join(format!("{}-{}", state.unique_id(), sanitize_name(&name)));
    if fs::hard_link(source, &dest).is_err() {
        fs::copy(source, &dest).ok()?;
    }
    Some(dest)
}

fn plugin_extensions(plugin: &Plugin) -> Vec<String> {
    plugin
        .manifest
        .plugins
        .as_ref()
        .map(|p| p.extensions.clone())
        .unwrap_or_default()
}

/// The mod types that accept a staged mod.
fn candidates(plugin: &Plugin, staged: &Path) -> Vec<ModTypeMatch> {
    detect_mod_types(
        &plugin.manifest.mod_types,
        staged,
        &plugin_extensions(plugin),
        &plugin.manifest.mods.inspect,
    )
}

/// Records the type of a mod folder without moving anything, for single
/// files and imported mods.
pub fn classify(plugin: &Plugin, dest: &Path) -> CommandResult<()> {
    if let Some(found) = candidates(plugin, dest).into_iter().next() {
        library::write_mod_type(dest, &found.id)?;
    }
    Ok(())
}

enum Decision {
    Use(Option<ModTypeMatch>),
    Ask {
        choice: String,
        matches: Vec<ModTypeMatch>,
    },
}

/// Picks a mod type. When several types of one choice match, the user's
/// answer in Manage game decides, then `prefer`, then the plugin's default;
/// without any of them the user is asked.
fn decide(state: &AppState, plugin: &Plugin, staged: &Path, prefer: Option<&str>) -> Decision {
    let mut matches = candidates(plugin, staged);
    let Some(choice) = matches.first().and_then(|m| m.choice.clone()) else {
        return Decision::Use(matches.into_iter().next());
    };
    if matches.len() == 1 {
        return Decision::Use(matches.pop());
    }
    let saved = state
        .settings()
        .game(&plugin.manifest.game.id)
        .choices
        .get(&choice)
        .cloned();
    // The user's explicit "ask" overrides the plugin's default.
    let fallback = plugin
        .manifest
        .choices
        .iter()
        .find(|c| c.id == choice)
        .and_then(|c| c.default.clone())
        .filter(|id| id != "ask" && saved.is_none());
    for wanted in [saved.as_deref(), prefer, fallback.as_deref()]
        .into_iter()
        .flatten()
    {
        if let Some(index) = matches.iter().position(|m| m.id == wanted) {
            return Decision::Use(Some(matches.swap_remove(index)));
        }
    }
    Decision::Ask { choice, matches }
}

/// Turns a staged mod into a library folder: drops wrapper folders and
/// records the type for deployment.
fn finish_staged(staged: &Path, dest: &Path, chosen: Option<&ModTypeMatch>) -> CommandResult<()> {
    let root = chosen.map_or_else(|| staged.to_path_buf(), |found| found.root.clone());
    if let Err(err) = promote(staged, &root, dest) {
        let _ = fs::remove_dir_all(staged);
        return Err(err.into());
    }
    if let Some(found) = chosen {
        library::write_mod_type(dest, &found.id)?;
    }
    Ok(())
}

fn find_entry(state: &AppState, game: &GameId, folder: &str) -> CommandResult<ModEntry> {
    service::refresh_mods(state, game)?
        .into_iter()
        .find(|entry| entry.folder == folder)
        .ok_or(CommandError::UnknownMod)
}

fn folder_of(dest: &Path) -> String {
    dest.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Starts a FOMOD session when the plugin supports FOMOD and the archive has one.
fn start_fomod(
    state: &AppState,
    plugin: &Plugin,
    game: &GameId,
    staged: &Path,
    name: &str,
    replace: Option<String>,
    archive: Option<PathBuf>,
    preset: Vec<FomodChoice>,
) -> CommandResult<Option<InstallOutcome>> {
    if !plugin.manifest.has_installer(Installer::Fomod) {
        return Ok(None);
    }
    let Some(location) = find_fomod(staged) else {
        return Ok(None);
    };
    let session = state.unique_id();
    let check = file_check(state, game, plugin);
    let mut installer = match FomodInstaller::load(&location, session.clone(), name, &check) {
        Ok(installer) => installer,
        Err(err) => {
            let _ = fs::remove_dir_all(staged);
            return Err(err.into());
        }
    };
    installer.wizard.preset = preset;
    let wizard = installer.wizard.clone();
    state.fomod().insert(
        session,
        FomodSession {
            game: game.clone(),
            staged: staged.to_path_buf(),
            installer,
            name: name.to_owned(),
            replace,
            archive,
        },
    );
    Ok(Some(InstallOutcome::Fomod { wizard }))
}

/// Puts a staged mod in the library under a new folder, or in place of
/// `replace`. The replaced files go to the trash with the restore point.
pub(crate) fn place(
    state: &AppState,
    game: &GameId,
    staged: &Path,
    name: &str,
    chosen: Option<&ModTypeMatch>,
    replace: Option<&str>,
    archive: Option<PathBuf>,
) -> CommandResult<ModEntry> {
    let label = match replace {
        Some(folder) => format!("Before reinstalling {folder}"),
        None => format!("Before installing {name}"),
    };
    let (point, mut snapshot) = service::record(state, game, &label)?;
    let mods_dir = state.dirs.mods_dir(game);
    fs::create_dir_all(&mods_dir)?;
    let kept = replace.and_then(|folder| library::Kept::read(&mods_dir, folder));
    let dest = match replace {
        Some(folder) => {
            if let Some(trashed) = service::move_to_trash(state, game, folder)? {
                snapshot.trash.push(trashed);
                state.mods().update_restore_point(point, &snapshot)?;
            }
            library::confined(&mods_dir, folder)?
        }
        None => unique_dir(&mods_dir, name),
    };
    finish_staged(staged, &dest, chosen)?;
    let unknown = chosen.is_none() && !library::recognises(&*state.plugin(game)?, &dest);
    library::write_source(
        &dest,
        &ModSource {
            unknown,
            archive: archive.map(|path| path.to_string_lossy().into_owned()),
            fomod: false,
            choices: Vec::new(),
            installed_at: Some(now()),
            remote: None,
            tool: None,
            ..ModSource::default()
        },
    )?;
    if let Some(kept) = kept {
        kept.restore(&dest)?;
    }
    if unknown && replace.is_none() {
        crate::separators::add_unknown(state, game, &folder_of(&dest))?;
    }
    let entry = find_entry(state, game, &folder_of(&dest))?;
    if replace.is_some() {
        service::auto_deploy(state, game)?;
    }
    Ok(entry)
}

/// Stages and installs a file or folder. Shared by Install mod, reinstalls
/// and downloads. `prefer` names a mod type to pick when several match;
/// `replace` is the library folder of a mod the new one takes the place of.
pub fn install_from(
    state: &AppState,
    game: &GameId,
    path: &Path,
    prefer: Option<&str>,
    replace: Option<String>,
) -> CommandResult<InstallOutcome> {
    state.ensure_idle(game)?;
    let plugin = &state.plugin(game)?;
    if plugin.manifest.instances.is_some() && crate::modpack::is_pack(path) {
        return Err(CommandError::Message(
            "This is a modpack, not a mod. Install it with Install mod.".into(),
        ));
    }
    let text = path.to_string_lossy().into_owned();
    let kind = source_kind(plugin, path, &text)?;
    let name = display_name(path);
    let archive = matches!(kind, Source::Archive)
        .then(|| keep_archive(state, game, path))
        .flatten();
    let staged = stage(state, plugin, &kind, path)?;

    if let Some(outcome) = start_fomod(
        state,
        plugin,
        game,
        &staged,
        &name,
        replace.clone(),
        archive.clone(),
        Vec::new(),
    )? {
        return Ok(outcome);
    }
    match decide(state, plugin, &staged, prefer) {
        Decision::Use(chosen) => {
            let entry = place(
                state,
                game,
                &staged,
                &name,
                chosen.as_ref(),
                replace.as_deref(),
                archive,
            )?;
            Ok(InstallOutcome::Installed { entry })
        }
        Decision::Ask { choice, matches } => Ok(ask(
            state, plugin, game, staged, name, choice, matches, archive, replace,
        )),
    }
}

#[allow(clippy::too_many_arguments)]
fn ask(
    state: &AppState,
    plugin: &Plugin,
    game: &GameId,
    staged: PathBuf,
    name: String,
    choice: String,
    matches: Vec<ModTypeMatch>,
    archive: Option<PathBuf>,
    replace: Option<String>,
) -> InstallOutcome {
    let question = plugin
        .manifest
        .choices
        .iter()
        .find(|c| c.id == choice)
        .map_or_else(
            || "Where should this mod go?".to_owned(),
            |c| c.name.clone(),
        );
    let options = matches
        .iter()
        .map(|m| ChoiceOption {
            id: m.id.clone(),
            name: type_name(plugin, &m.id),
        })
        .collect();
    let session = state.unique_id();
    state.pending().insert(
        session.clone(),
        PendingInstall {
            game: game.clone(),
            staged,
            name: name.clone(),
            matches,
            archive,
            replace,
        },
    );
    InstallOutcome::ChooseType {
        session,
        name,
        question,
        options,
    }
}

pub fn type_name(plugin: &Plugin, id: &str) -> String {
    plugin
        .manifest
        .mod_types
        .iter()
        .find(|t| t.id == id)
        .and_then(|t| t.name.clone())
        .unwrap_or_else(|| id.to_owned())
}

/// Installs a zip, 7z or rar archive, a folder or a loose file. Returns the
/// new mod, a FOMOD wizard to complete with `complete_fomod`, or a question
/// to answer with `complete_choice`.
#[tauri::command]
pub async fn install_mod(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    path: String,
    mod_type: Option<String>,
) -> CommandResult<InstallOutcome> {
    blocking(&state, move |state| {
        install_from(state, &game_id, Path::new(&path), mod_type.as_deref(), None)
    })
    .await
}

/// Installs every mod of a `.modwk` package.
#[tauri::command]
pub async fn install_package(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    path: String,
) -> CommandResult<PackageResult> {
    blocking(&state, move |state| {
        crate::package::install(state, &game_id, Path::new(&path))
    })
    .await
}

/// Writes mods into a `.modwk` package at `path`. Returns how many.
#[tauri::command]
pub async fn export_package(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    ids: Vec<i64>,
    path: String,
) -> CommandResult<u32> {
    blocking(&state, move |state| {
        crate::package::export(state, &game_id, &ids, Path::new(&path))
    })
    .await
}

/// The files the system opened with Modwake since the last call.
#[tauri::command]
pub async fn take_opened_files(
    state: State<'_, Arc<AppState>>,
) -> CommandResult<Vec<crate::assoc::OpenedFile>> {
    Ok(std::mem::take(&mut *crate::state::lock(&state.opened)))
}

/// What happened with one mod of a package.
pub(crate) enum Packaged {
    /// Installed in this library folder.
    Placed(String),
    /// It has an installer, or several mod types accept it.
    Waiting(InstallOutcome),
}

/// Installs one mod of a package, already in its own staging folder. A mod
/// Modwake exported goes in as it was; any other is treated like an archive.
/// The package's restore point covers it, so no other one is made.
pub(crate) fn install_packaged(
    state: &AppState,
    game: &GameId,
    staged: &Path,
    name: &str,
) -> CommandResult<Packaged> {
    let plugin = &state.plugin(game)?;
    let kind = library::mod_type(staged);
    let known = kind
        .as_ref()
        .is_some_and(|id| plugin.manifest.mod_types.iter().any(|t| &t.id == id));
    let exported = staged
        .join(library::META_DIR)
        .join(library::SOURCE_FILE)
        .is_file();
    // What the package says about the mod, without paths of this computer.
    let source = crate::package::shareable(library::read_source(staged));

    let chosen = if known || (exported && plugin.manifest.mod_types.is_empty()) {
        None
    } else {
        if let Some(outcome) =
            start_fomod(state, plugin, game, staged, name, None, None, Vec::new())?
        {
            return Ok(Packaged::Waiting(outcome));
        }
        match decide(state, plugin, staged, None) {
            Decision::Use(chosen) => chosen,
            Decision::Ask { choice, matches } => {
                return Ok(Packaged::Waiting(ask(
                    state,
                    plugin,
                    game,
                    staged.to_path_buf(),
                    name.to_owned(),
                    choice,
                    matches,
                    None,
                    None,
                )))
            }
        }
    };
    let mods_dir = state.dirs.mods_dir(game);
    fs::create_dir_all(&mods_dir)?;
    let dest = unique_dir(&mods_dir, name);
    finish_staged(staged, &dest, chosen.as_ref())?;
    let unknown = !known && chosen.is_none() && !library::recognises(plugin, &dest);
    library::write_source(
        &dest,
        &ModSource {
            unknown,
            installed_at: Some(now()),
            ..source
        },
    )?;
    if unknown {
        crate::separators::add_unknown(state, game, &folder_of(&dest))?;
    }
    Ok(Packaged::Placed(folder_of(&dest)))
}

/// Finishes an install that asked which mod type gets the mod. With
/// `remember`, the answer is saved for the next installs.
#[tauri::command]
pub async fn complete_choice(
    state: State<'_, Arc<AppState>>,
    session: String,
    type_id: String,
    remember: bool,
) -> CommandResult<ModEntry> {
    blocking(&state, move |state| {
        let entry = complete_pending(state, &session, &type_id, remember)?;
        crate::catalog::finish_session(state, &session, &entry)?;
        Ok(entry)
    })
    .await
}

pub fn complete_pending(
    state: &AppState,
    session: &str,
    type_id: &str,
    remember: bool,
) -> CommandResult<ModEntry> {
    let pending = state
        .pending()
        .remove(session)
        .ok_or(CommandError::UnknownSession)?;
    let Some(chosen) = pending.matches.iter().find(|m| m.id == type_id).cloned() else {
        let _ = fs::remove_dir_all(&pending.staged);
        return Err(CommandError::UnknownSession);
    };
    if remember {
        if let Some(choice) = &chosen.choice {
            let mut settings = state.settings();
            settings
                .game_mut(&pending.game)
                .choices
                .insert(choice.clone(), chosen.id.clone());
            state.persist_settings(&settings)?;
        }
    }
    place(
        state,
        &pending.game,
        &pending.staged,
        &pending.name,
        Some(&chosen),
        pending.replace.as_deref(),
        pending.archive,
    )
}

#[tauri::command]
pub async fn cancel_choice(state: State<'_, Arc<AppState>>, session: String) -> CommandResult<()> {
    if let Some(pending) = state.pending().remove(&session) {
        let _ = fs::remove_dir_all(&pending.staged);
    }
    state.pending_remote().remove(&session);
    Ok(())
}

/// Installs a mod again from its kept archive. FOMOD installers open with
/// the options picked last time. Enabled state and priority are kept.
#[tauri::command]
pub async fn reinstall_mod(
    state: State<'_, Arc<AppState>>,
    mod_id: i64,
) -> CommandResult<InstallOutcome> {
    blocking(&state, move |state| {
        let entry = state.mods().get(mod_id)?.ok_or(CommandError::UnknownMod)?;
        let game = entry.game_id.clone();
        state.ensure_idle(&game)?;
        let plugin = &state.plugin(&game)?;
        let mod_dir = library::confined(&state.dirs.mods_dir(&game), &entry.folder)?;
        let source = library::read_source(&mod_dir);
        let archive = library::source_archive(&mod_dir).ok_or(CommandError::NoArchive)?;
        let staged = stage(state, plugin, &Source::Archive, &archive)?;

        if let Some(outcome) = start_fomod(
            state,
            plugin,
            &game,
            &staged,
            &entry.folder,
            Some(entry.folder.clone()),
            Some(archive.clone()),
            source.choices,
        )? {
            return Ok(outcome);
        }
        // Without a wizard there is nothing to pick: keep the type it had.
        let current = library::mod_type(&mod_dir);
        let chosen = candidates(plugin, &staged)
            .into_iter()
            .find(|m| Some(&m.id) == current.as_ref())
            .or_else(|| candidates(plugin, &staged).into_iter().next());
        let entry = place(
            state,
            &game,
            &staged,
            &entry.folder,
            chosen.as_ref(),
            Some(&entry.folder),
            Some(archive),
        )?;
        Ok(InstallOutcome::Installed { entry })
    })
    .await
}

/// Runs a FOMOD installer with the user's choices.
#[tauri::command]
pub async fn complete_fomod(
    state: State<'_, Arc<AppState>>,
    session: String,
    choices: Vec<FomodChoice>,
) -> CommandResult<ModEntry> {
    blocking(&state, move |state| finish_fomod(state, session, choices)).await
}

pub(crate) fn finish_fomod(
    state: &AppState,
    session: String,
    choices: Vec<FomodChoice>,
) -> CommandResult<ModEntry> {
    let id = session;
    let session = state
        .fomod()
        .remove(&id)
        .ok_or(CommandError::UnknownSession)?;
    let game = session.game.clone();
    let label = match &session.replace {
        Some(folder) => format!("Before reinstalling {folder}"),
        None => format!("Before installing {}", session.installer.wizard.name),
    };
    let (point, mut snapshot) = service::record(state, &game, &label)?;

    let mods_dir = state.dirs.mods_dir(&game);
    fs::create_dir_all(&mods_dir)?;
    let kept = session
        .replace
        .as_deref()
        .and_then(|folder| library::Kept::read(&mods_dir, folder));
    let dest = match &session.replace {
        Some(folder) => {
            if let Some(trashed) = service::move_to_trash(state, &game, folder)? {
                snapshot.trash.push(trashed);
                state.mods().update_restore_point(point, &snapshot)?;
            }
            library::confined(&mods_dir, folder)?
        }
        None => unique_dir(&mods_dir, &sanitize_name(&session.installer.wizard.name)),
    };

    let result = session.installer.install(&choices, &dest);
    let _ = fs::remove_dir_all(&session.staged);
    if let Err(err) = result {
        let _ = fs::remove_dir_all(&dest);
        return Err(err.into());
    }
    library::write_source(
        &dest,
        &ModSource {
            archive: session
                .archive
                .map(|path| path.to_string_lossy().into_owned()),
            fomod: true,
            choices,
            installed_at: Some(now()),
            remote: None,
            tool: None,
            ..ModSource::default()
        },
    )?;
    if let Some(kept) = kept {
        kept.restore(&dest)?;
    }
    let folder = dest
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| session.name.clone());
    let entry = find_entry(state, &game, &folder)?;
    if session.replace.is_some() {
        service::auto_deploy(state, &game)?;
    }
    crate::catalog::finish_session(state, &id, &entry)?;
    Ok(entry)
}

#[tauri::command]
pub async fn cancel_fomod(state: State<'_, Arc<AppState>>, session: String) -> CommandResult<()> {
    if let Some(found) = state.fomod().remove(&session) {
        let _ = fs::remove_dir_all(&found.staged);
    }
    state.pending_remote().remove(&session);
    Ok(())
}

/// Undeploys mods and moves their files to the trash. The restore point made
/// first can bring them back.
#[tauri::command]
pub async fn remove_mods(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    ids: Vec<i64>,
) -> CommandResult<DeployReport> {
    blocking(&state, move |state| remove(state, &game_id, &ids)).await
}

/// Answers what to do with files that were already in the game folder where
/// enabled mods go, and deploys again.
#[tauri::command]
pub async fn resolve_existing(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    ignore: Vec<String>,
    overwrite: Vec<String>,
    adopt: Vec<String>,
) -> CommandResult<()> {
    use modwake_core::ExistingChoice;
    blocking(&state, move |state| {
        let deploy = !overwrite.is_empty() || !adopt.is_empty();
        for (paths, choice) in [
            (ignore, ExistingChoice::Ignore),
            (overwrite, ExistingChoice::Overwrite),
            (adopt, ExistingChoice::Adopt),
        ] {
            if !paths.is_empty() {
                crate::existing::answer(state, &game_id, &paths, choice)?;
            }
        }
        if deploy {
            service::request_deploy(state, &game_id);
        }
        Ok(())
    })
    .await
}

/// Kept for callers that remove one mod.
#[tauri::command]
pub async fn remove_mod(
    state: State<'_, Arc<AppState>>,
    mod_id: i64,
) -> CommandResult<DeployReport> {
    blocking(&state, move |state| {
        let entry = state.mods().get(mod_id)?.ok_or(CommandError::UnknownMod)?;
        remove(state, &entry.game_id, &[mod_id])
    })
    .await
}

pub(crate) fn remove_entries(
    state: &AppState,
    game: &GameId,
    ids: &[i64],
) -> CommandResult<DeployReport> {
    remove(state, game, ids)
}

fn remove(state: &AppState, game: &GameId, ids: &[i64]) -> CommandResult<DeployReport> {
    state.ensure_idle(game)?;
    let entries: Vec<ModEntry> = state
        .mods()
        .list(game)?
        .into_iter()
        .filter(|entry| ids.contains(&entry.id))
        .collect();
    if entries.is_empty() {
        return Err(CommandError::UnknownMod);
    }
    let label = match entries.as_slice() {
        [one] => format!("Before removing {}", one.name),
        many => format!("Before removing {} mods", many.len()),
    };
    let (point, mut snapshot) = service::record(state, game, &label)?;

    let ids: Vec<i64> = entries.iter().map(|entry| entry.id).collect();
    let was_deployed = entries.iter().any(|entry| entry.enabled);
    state.mods().set_enabled_many(&ids, false)?;
    // Removed files must leave the game folder even with automatic deployment
    // off, so this deploys right away instead of queueing.
    let report = if was_deployed {
        service::deploy_game(state, game)?
    } else {
        DeployReport::default()
    };

    for entry in &entries {
        if let Some(trashed) = service::move_to_trash(state, game, &entry.folder)? {
            snapshot.trash.push(trashed);
        }
        state.mods().delete(entry.id)?;
    }
    state.mods().update_restore_point(point, &snapshot)?;
    Ok(report)
}

/// Opens the library folder of one mod.
#[tauri::command]
pub async fn open_mod_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    mod_id: i64,
) -> CommandResult<()> {
    let entry = state.mods().get(mod_id)?.ok_or(CommandError::UnknownMod)?;
    let path = library::confined(&state.dirs.mods_dir(&entry.game_id), &entry.folder)?;
    if !path.is_dir() {
        return Err(CommandError::UnknownMod);
    }
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|err| CommandError::Internal(err.to_string()))
}

fn list_mod_files(root: &Path) -> (Vec<ModFile>, bool) {
    let mut files = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(relative) = stack.pop() {
        let Ok(entries) = fs::read_dir(root.join(&relative)) else {
            continue;
        };
        let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name().to_ascii_lowercase());
        for entry in entries {
            let name = entry.file_name();
            if relative.as_os_str().is_empty() && name == library::META_DIR {
                continue;
            }
            let rel = relative.join(&name);
            let Ok(meta) = entry.metadata() else { continue };
            files.push(ModFile {
                path: rel.to_string_lossy().replace('\\', "/"),
                dir: meta.is_dir(),
                size: if meta.is_dir() { 0 } else { meta.len() },
            });
            if files.len() >= MAX_PROPERTY_FILES {
                return (files, true);
            }
            if meta.is_dir() {
                stack.push(rel);
            }
        }
    }
    files.sort_by(|a, b| {
        a.path
            .to_ascii_lowercase()
            .cmp(&b.path.to_ascii_lowercase())
    });
    (files, false)
}

/// Everything the Properties dialog shows for one mod.
#[tauri::command]
pub async fn mod_properties(
    state: State<'_, Arc<AppState>>,
    mod_id: i64,
) -> CommandResult<ModProperties> {
    blocking(&state, move |state| {
        let stored = state.mods().get(mod_id)?.ok_or(CommandError::UnknownMod)?;
        let game = stored.game_id.clone();
        let entry = find_entry(state, &game, &stored.folder)?;
        let plugin = &state.plugin(&game)?;
        let settings = state.settings().clone();
        let mod_dir = library::confined(&state.dirs.mods_dir(&game), &entry.folder)?;
        let game_dir = library::install_path(plugin, &settings);
        let profile_dir = state.dirs.profile_dir(&game);
        let denied = settings.denied(&game);
        let metadata = plugin
            .read_mod_metadata(
                game_dir.as_deref().unwrap_or(Path::new("")),
                &profile_dir,
                &mod_dir,
                &denied,
            )
            .unwrap_or_default();
        let (files, truncated) = list_mod_files(&mod_dir);
        let source = library::read_source(&mod_dir);

        let deploys_to = match &game_dir {
            Some(game_dir) => {
                let targets = service::targets(state, &game, game_dir)?;
                let base = match library::mod_base(plugin, &targets, &mod_dir)? {
                    Some(base) => base,
                    None => {
                        let root = library::mods_root(plugin, &targets)?;
                        match plugin.manifest.mods.layout {
                            Layout::Folder => root.join(&entry.folder),
                            Layout::Merge => root,
                        }
                    }
                };
                base.strip_prefix(game_dir).map_or_else(
                    |_| base.to_string_lossy().into_owned(),
                    |rel| {
                        let rel = rel.to_string_lossy().replace('\\', "/");
                        if rel.is_empty() {
                            "Game folder".to_owned()
                        } else {
                            rel
                        }
                    },
                )
            }
            None => plugin.manifest.mods.directory.clone(),
        };

        Ok(ModProperties {
            user: library::read_user_meta(&mod_dir),
            archive: library::source_archive(&mod_dir).map(|p| p.to_string_lossy().into_owned()),
            installed_at: source.installed_at,
            entry,
            metadata,
            files,
            truncated,
            deploys_to,
        })
    })
    .await
}

/// Saves the user's notes and overrides in `.modwake/meta.json`. The folder
/// is never deployed, so the game does not see it.
#[tauri::command]
pub async fn set_mod_meta(
    state: State<'_, Arc<AppState>>,
    mod_id: i64,
    meta: ModUserMeta,
) -> CommandResult<ModEntry> {
    blocking(&state, move |state| {
        let entry = state.mods().get(mod_id)?.ok_or(CommandError::UnknownMod)?;
        let mod_dir = library::confined(&state.dirs.mods_dir(&entry.game_id), &entry.folder)?;
        let trim = |value: Option<String>| {
            value
                .map(|text| text.trim().to_owned())
                .filter(|text| !text.is_empty())
        };
        let clean = ModUserMeta {
            name: trim(meta.name),
            version: trim(meta.version),
            author: trim(meta.author),
            url: trim(meta.url),
            notes: meta.notes,
        };
        library::write_user_meta(&mod_dir, &clean)?;
        find_entry(state, &entry.game_id, &entry.folder)
    })
    .await
}

/// Mods in the game's mods folder that Modwake does not manage. `first`
/// marks the automatic check made the first time a game is opened.
#[tauri::command]
pub async fn scan_mods(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    first: bool,
) -> CommandResult<Vec<ExternalMod>> {
    blocking(&state, move |state| {
        state.plugin(&game_id)?;
        if first {
            let mut settings = state.settings();
            if settings.game(&game_id).scanned {
                return Ok(Vec::new());
            }
            settings.game_mut(&game_id).scanned = true;
            state.persist_settings(&settings)?;
        }
        service::refresh_mods(state, &game_id)?;
        match service::scan_external(state, &game_id) {
            Err(CommandError::GameNotInstalled) if first => Ok(Vec::new()),
            Ok(mut found) => {
                crate::workshop::describe(state, &game_id, &mut found);
                Ok(found)
            }
            other => other,
        }
    })
    .await
}

#[tauri::command]
pub async fn import_mods(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    names: Vec<String>,
) -> CommandResult<u32> {
    blocking(&state, move |state| {
        service::import_external(state, &game_id, &names)
    })
    .await
}

/// Queues a deployment now, for games that do not deploy automatically.
#[tauri::command]
pub async fn deploy_now(state: State<'_, Arc<AppState>>, game_id: GameId) -> CommandResult<()> {
    state.plugin(&game_id)?;
    service::request_deploy(&state, &game_id);
    Ok(())
}

#[tauri::command]
pub async fn deploy_status(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<DeployStatus> {
    blocking(&state, move |state| service::deploy_status(state, &game_id)).await
}

#[tauri::command]
pub async fn deploy_queue(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<DeployJob>> {
    Ok(state.deploys.jobs(|id| state.game_name(id)))
}

#[tauri::command]
pub async fn dependency_report(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<modwake_core::DependencyReport> {
    super::blocking(&state, move |state| crate::deps::report(state, &game_id)).await
}

#[tauri::command]
pub async fn ignore_dependency(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    mod_ids: Vec<i64>,
    dependency: modwake_core::Dependency,
) -> CommandResult<()> {
    super::blocking(&state, move |state| {
        crate::deps::ignore(state, &game_id, &mod_ids, &dependency)
    })
    .await
}

/// The Nexus Mods collection being installed into a game, if any.
#[tauri::command]
pub async fn collection_status(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Option<modwake_core::Collection>> {
    blocking(&state, move |state| {
        crate::collections::status(state, &game_id)
    })
    .await
}

#[tauri::command]
pub async fn start_collection(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    files: Vec<u64>,
    new_profile: bool,
) -> CommandResult<()> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        crate::collections::start(&state, &game_id, &files, new_profile)
    })
    .await
    .map_err(|err| CommandError::Internal(err.to_string()))?
}

#[tauri::command]
pub async fn stop_collection(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<()> {
    crate::collections::stop(&state, &game_id);
    Ok(())
}

#[tauri::command]
pub async fn dismiss_collection(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        crate::collections::dismiss(state, &game_id)
    })
    .await
}
