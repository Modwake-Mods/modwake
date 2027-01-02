use std::{fs, sync::Arc};

use modwake_core::{
    ChoiceInfo, ChoiceOption, ConflictPolicy, GameDetails, GameId, GameSummary, IniTweakInfo,
    IniValue, LaunchIssue, LauncherKind, StoreInfo,
};
use serde::Deserialize;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use crate::{
    error::{CommandError, CommandResult},
    library, service,
    state::AppState,
};

#[tauri::command]
pub async fn list_games(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<GameSummary>> {
    blocking(&state, |state| {
        let settings = state.settings().clone();
        Ok(state
            .plugins()
            .iter()
            .map(|plugin| {
                library::summarize(
                    plugin,
                    &settings,
                    state.is_preparing(&plugin.manifest.game.id),
                )
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn set_game_path(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    path: String,
) -> CommandResult<GameSummary> {
    let plugin = &state.plugin(&game_id)?;
    let mut settings = state.settings();
    settings.game_paths.insert(game_id.clone(), path);
    state.persist_settings(&settings)?;
    let summary = library::summarize(plugin, &settings, false);
    drop(settings);
    crate::tooldl::ensure_auto(&state, &game_id);
    Ok(summary)
}

/// Forgets the folder picked by the user and goes back to automatic
/// detection. When detection finds nothing, the current folder is kept.
#[tauri::command]
pub async fn reset_game_path(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<GameSummary> {
    let plugin = &state.plugin(&game_id)?;
    if library::detected_path(plugin, &state.settings().clone()).is_none() {
        return Err(CommandError::GameNotDetected);
    }
    let mut settings = state.settings();
    settings.game_paths.remove(&game_id);
    state.persist_settings(&settings)?;
    let summary = library::summarize(plugin, &settings, false);
    drop(settings);
    crate::tooldl::ensure_auto(&state, &game_id);
    Ok(summary)
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Folder {
    Game,
    Mods,
    Plugin,
}

/// Opens a folder the app itself resolved, so the frontend never passes paths.
#[tauri::command]
pub async fn open_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    folder: Folder,
) -> CommandResult<()> {
    let plugin = &state.plugin(&game_id)?;
    let path = match folder {
        Folder::Game => {
            let settings = state.settings();
            library::install_path(plugin, &settings).ok_or(CommandError::GameNotInstalled)?
        }
        Folder::Mods => {
            let dir = state.dirs.mods_dir(&game_id);
            fs::create_dir_all(&dir)?;
            dir
        }
        Folder::Plugin => plugin.root.clone(),
    };
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|err| CommandError::Internal(err.to_string()))
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppFolder {
    Plugins,
    Themes,
    Tools,
}

#[tauri::command]
pub async fn open_app_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    folder: AppFolder,
) -> CommandResult<()> {
    let path = match folder {
        AppFolder::Plugins => state.dirs.plugins(),
        AppFolder::Themes => state.dirs.themes(),
        AppFolder::Tools => state.dirs.tools(),
    };
    fs::create_dir_all(&path)?;
    app.opener()
        .open_path(path.to_string_lossy(), None::<&str>)
        .map_err(|err| CommandError::Internal(err.to_string()))
}

/// Opens a web page in the default browser. Only http and https links, so a
/// link a mod's metadata or the user typed cannot start a program.
#[tauri::command]
pub fn open_url(app: AppHandle, url: String) -> CommandResult<()> {
    let url = url.trim();
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err(CommandError::Internal(format!(
            "refused to open non-web link: {url}"
        )));
    }
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| CommandError::Internal(err.to_string()))
}

/// Runs the plugin's pre-launch checks. The frontend asks the user before
/// launching when anything is reported.
#[tauri::command]
pub async fn check_launch(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<LaunchIssue>> {
    blocking(&state, move |state| service::launch_issues(state, &game_id)).await
}

/// Deploys the enabled mods and starts the game with `launcher`, or with the
/// default launcher when `None`.
#[tauri::command]
pub async fn launch_game(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    launcher: Option<String>,
) -> CommandResult<()> {
    let state = Arc::clone(&state);
    let (game_dir, chosen) = blocking(&state, {
        let game_id = game_id.clone();
        move |state| {
            let plugin = &state.plugin(&game_id)?;
            let settings = state.settings().clone();
            let game_dir =
                library::install_path(plugin, &settings).ok_or(CommandError::GameNotInstalled)?;
            let store = library::install_store(plugin, &settings, &game_dir);
            let launchers = library::launchers(
                plugin,
                Some(&game_dir),
                store,
                settings.game(&game_id).custom_launcher.as_ref(),
            );
            let id = launcher.unwrap_or_else(|| {
                library::default_launcher(plugin, &launchers, &settings.game(&game_id))
            });
            let chosen = launchers
                .into_iter()
                .find(|l| l.id == id)
                .ok_or(CommandError::UnknownLauncher(id))?;
            // Launching always deploys, even with automatic deployment off,
            // after the queued deployments are done.
            state.wait_deployed(&game_id, std::time::Duration::from_secs(300));
            state.ensure_idle(&game_id)?;
            let report = service::deploy_game(state, &game_id)?;
            crate::larian::sync(state, &game_id);
            if let Err(err) = service::refresh_ini_tweaks(state, &game_id) {
                state.log(&format!("INI tweaks were not written again: {err}"));
            }
            if !report.existing.is_empty() {
                crate::deployer::finished(state, &game_id, Ok(report));
            }
            Ok((game_dir, chosen))
        }
    })
    .await?;

    let plugin = &state.plugin(&game_id)?;
    match chosen.kind {
        LauncherKind::Steam | LauncherKind::Epic | LauncherKind::Ubisoft => {
            let url = library::store_launch_url(plugin, chosen.kind)
                .ok_or_else(|| CommandError::UnknownLauncher(chosen.id.clone()))?;
            state.processes.launched(&game_id);
            app.opener()
                .open_url(url, None::<&str>)
                .map_err(|err| CommandError::Internal(err.to_string()))
        }
        LauncherKind::Executable => {
            let launch = &plugin.manifest.launch;
            let game_settings = state.settings().game(&game_id);
            let custom = game_settings
                .custom_launcher
                .clone()
                .filter(|_| chosen.id == library::CUSTOM_LAUNCHER);
            let (executable, mut args) = match (
                &custom,
                launch.alternatives.iter().find(|a| a.id == chosen.id),
            ) {
                // The custom launcher takes only the user's launch arguments.
                (Some(custom), _) => (custom.executable.clone(), Vec::new()),
                (None, Some(alt)) => (alt.executable.clone(), alt.args.clone()),
                (None, None) => (launch.executable.clone(), launch.args.clone()),
            };
            args.extend(library::split_args(&game_settings.extra_args));
            // `{instance}` names the instance folder for launchers that can
            // start one directly (Prism Launcher's --launch, say).
            let folder = game_settings
                .instance
                .as_ref()
                .and_then(|instance| instance.folder.clone())
                .unwrap_or_default();
            let args: Vec<String> = args
                .into_iter()
                .map(|arg| arg.replace("{instance}", &folder))
                .collect();
            let executable = if custom.is_some() {
                std::path::PathBuf::from(&executable)
            } else {
                library::executable(plugin, Some(&game_dir), &executable)?
            };
            let tracked = executable.starts_with(&game_dir);
            let cwd = if tracked {
                game_dir.clone()
            } else {
                executable
                    .parent()
                    .map_or_else(|| game_dir.clone(), std::path::Path::to_path_buf)
            };
            if custom.is_some() && !crate::shellopen::is_program(&executable) {
                // A .jar, .bat or shortcut opens with its associated program.
                crate::shellopen::open(&executable, &args, &cwd).map_err(CommandError::Message)?;
            } else {
                std::process::Command::new(executable)
                    .args(&args)
                    .current_dir(cwd)
                    .spawn()?;
            }
            // A launcher installed elsewhere starts the game out of sight, or
            // waits for the user: Play stays as it is.
            if tracked {
                state.processes.launched(&game_id);
            }
            Ok(())
        }
    }
}

/// Instance options of a game: where modpacks go and whether mods for
/// another loader are hidden.
#[tauri::command]
pub async fn set_instance_options(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    modpack_target: modwake_storage::ModpackTarget,
    hide_incompatible: bool,
    skip_incompatible: bool,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        let redeploy = {
            let mut settings = state.settings();
            let entry = settings.game_mut(&game_id);
            let redeploy = entry.skip_incompatible != skip_incompatible;
            entry.modpack_target = modpack_target;
            entry.hide_incompatible = hide_incompatible;
            entry.skip_incompatible = skip_incompatible;
            state.persist_settings(&settings)?;
            redeploy
        };
        state.emit("games-changed", game_id.clone());
        if redeploy {
            service::auto_deploy(state, &game_id)?;
        }
        Ok(())
    })
    .await
}

/// Sets the executable of the "Custom" launcher, or removes it. It becomes
/// the launcher Play uses.
#[tauri::command]
pub async fn set_custom_launcher(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    executable: Option<String>,
    args: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        state.plugin(&game_id)?;
        let executable = executable
            .map(|e| e.trim().to_owned())
            .filter(|e| !e.is_empty());
        if let Some(path) = &executable {
            let path = std::path::Path::new(path);
            if !path.is_absolute() || !path.is_file() {
                return Err(CommandError::Message(
                    "Pick the launcher's program file.".into(),
                ));
            }
        }
        let mut settings = state.settings();
        let entry = settings.game_mut(&game_id);
        match executable {
            Some(executable) => {
                entry.custom_launcher = Some(modwake_storage::CustomLauncher { executable, args });
                entry.launcher = Some(library::CUSTOM_LAUNCHER.to_owned());
            }
            None => {
                entry.custom_launcher = None;
                if entry.launcher.as_deref() == Some(library::CUSTOM_LAUNCHER) {
                    entry.launcher = None;
                }
            }
        }
        state.persist_settings(&settings)?;
        drop(settings);
        state.emit("games-changed", game_id.clone());
        Ok(())
    })
    .await
}

/// The programs of a game, to tell whether it runs.
fn programs(
    state: &AppState,
    game_id: &GameId,
) -> CommandResult<Option<crate::processes::Programs>> {
    let plugin = &state.plugin(game_id)?;
    let settings = state.settings().clone();
    let Some(game_dir) = library::install_path(plugin, &settings) else {
        return Ok(None);
    };
    let launch = &plugin.manifest.launch;
    // Launchers installed elsewhere are left out: one that is open does not
    // mean the game is, and Stop would close the launcher instead.
    let names = std::iter::once(&launch.executable)
        .chain(launch.alternatives.iter().map(|alt| &alt.executable))
        .filter(|exe| !exe.is_empty())
        .filter_map(|exe| library::executable(plugin, Some(&game_dir), exe).ok())
        .filter(|path| path.starts_with(&game_dir))
        .filter_map(|path| Some(path.file_name()?.to_string_lossy().into_owned()))
        .collect();
    Ok(Some(crate::processes::Programs { game_dir, names }))
}

/// Whether the game is `stopped`, `starting` or `running`.
#[tauri::command]
pub async fn game_run_state(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<String> {
    blocking(&state, move |state| {
        let Some(programs) = programs(state, &game_id)? else {
            return Ok("stopped".to_owned());
        };
        Ok(match state.processes.state(&game_id, &programs) {
            crate::processes::RunState::Stopped => "stopped",
            crate::processes::RunState::Starting => "starting",
            crate::processes::RunState::Running => "running",
        }
        .to_owned())
    })
    .await
}

/// Closes every program of the game.
#[tauri::command]
pub async fn stop_game(state: State<'_, Arc<AppState>>, game_id: GameId) -> CommandResult<u32> {
    blocking(&state, move |state| {
        let Some(programs) = programs(state, &game_id)? else {
            return Ok(0);
        };
        Ok(u32::try_from(state.processes.stop(&game_id, &programs)).unwrap_or(u32::MAX))
    })
    .await
}

/// Everything the Manage game screen shows.
#[tauri::command]
pub async fn game_details(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<GameDetails> {
    blocking(&state, move |state| {
        let plugin = &state.plugin(&game_id)?;
        let settings = state.settings().clone();
        let game = settings.game(&game_id);
        let manifest = &plugin.manifest;
        let install = library::install_path(plugin, &settings);
        let detected = library::detected_path(plugin, &settings);
        let store = install
            .as_deref()
            .and_then(|dir| library::install_store(plugin, &settings, dir));
        let launchers = library::launchers(
            plugin,
            install.as_deref(),
            store,
            game.custom_launcher.as_ref(),
        );
        let default_launcher = library::default_launcher(plugin, &launchers, &game);
        let applied = service::applied_ini_tweaks(state, &game_id);

        let mut stores = Vec::new();
        if let Some(id) = manifest.steam_app_id() {
            stores.push(StoreInfo {
                store: "Steam".into(),
                app_id: id.to_owned(),
                found: modwake_detect::find_steam_game(id).is_some(),
            });
        }
        if let Some(id) = manifest.stores.epic.as_deref() {
            stores.push(StoreInfo {
                store: "Epic Games".into(),
                app_id: id.to_owned(),
                found: modwake_detect::find_epic_game(id).is_some(),
            });
        }
        if let Some(id) = manifest.gog_id() {
            stores.push(StoreInfo {
                store: "GOG".into(),
                app_id: id.to_owned(),
                found: modwake_detect::find_gog_game(id).is_some(),
            });
        }
        if let Some(id) = manifest.stores.ubisoft.as_deref() {
            stores.push(StoreInfo {
                store: "Ubisoft Connect".into(),
                app_id: id.to_owned(),
                found: modwake_detect::find_ubisoft_game(id).is_some(),
            });
        }

        let ini_tweaks = manifest
            .ini
            .iter()
            .enumerate()
            .map(|(index, ini)| IniTweakInfo {
                index: u32::try_from(index).unwrap_or(u32::MAX),
                file: ini.file.clone(),
                section: ini.section.clone(),
                description: ini.description.clone(),
                values: ini
                    .set
                    .iter()
                    .map(|(key, value)| IniValue {
                        key: key.clone(),
                        value: value.clone(),
                    })
                    .collect(),
                applied: applied.contains(&index),
                permitted: library::permitted(&settings, &game_id, &library::feature_ini(index)),
            })
            .collect();

        Ok(GameDetails {
            id: game_id.clone(),
            name: manifest.game.name.clone(),
            plugin_version: manifest.game.version.clone(),
            plugin_author: manifest.game.author.clone(),
            plugin_dir: plugin.root.to_string_lossy().into_owned(),
            schema: manifest.schema,
            status: library::status(plugin, install.as_deref()),
            install_path: install.map(|p| p.to_string_lossy().into_owned()),
            detected_path: detected.map(|p| p.to_string_lossy().into_owned()),
            custom_path: settings.game_paths.get(&game_id).cloned(),
            stores,
            launchers,
            launcher: game.launcher.clone(),
            default_launcher,
            default_args: manifest.launch.args.clone(),
            extra_args: game.extra_args.clone(),
            custom_executable: game.custom_launcher.as_ref().map(|c| c.executable.clone()),
            custom_args: game
                .custom_launcher
                .as_ref()
                .map(|c| c.args.clone())
                .unwrap_or_default(),
            conflict_policy: library::conflict_policy(plugin, &settings),
            default_conflict_policy: manifest.mods.conflicts,
            mods_directory: manifest.mods.directory.clone(),
            installers: manifest
                .mods
                .installers
                .iter()
                .map(|installer| format!("{installer:?}").to_ascii_lowercase())
                .collect(),
            mod_types: manifest.mod_types.iter().map(|t| t.id.clone()).collect(),
            has_plugins: manifest.plugins.is_some(),
            ini_tweaks,
            permissions: library::permissions(plugin, &settings),
            file_associations: crate::assoc::list(plugin, &settings),
            choices: manifest
                .choices
                .iter()
                .map(|choice| ChoiceInfo {
                    id: choice.id.clone(),
                    name: choice.name.clone(),
                    description: choice.description.clone(),
                    options: manifest
                        .mod_types
                        .iter()
                        .filter(|t| t.choice.as_ref() == Some(&choice.id))
                        .map(|t| ChoiceOption {
                            id: t.id.clone(),
                            name: t.name.clone().unwrap_or_else(|| t.id.clone()),
                        })
                        .collect(),
                    value: game
                        .choices
                        .get(&choice.id)
                        .cloned()
                        .or_else(|| choice.default.clone())
                        .filter(|id| id != "ask"),
                })
                .collect(),
            auto_enable_plugins: game.auto_enable_plugins,
            auto_sort_plugins: game.auto_sort_plugins,
            sorter: manifest
                .plugins
                .as_ref()
                .and_then(|p| p.sort.as_ref())
                .map(|sort| {
                    if sort.provider.eq_ignore_ascii_case("loot") {
                        "LOOT"
                    } else {
                        "Modwake"
                    }
                    .to_owned()
                }),
        })
    })
    .await
}

#[tauri::command]
pub async fn set_game_launcher(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    launcher: Option<String>,
) -> CommandResult<()> {
    let plugin = &state.plugin(&game_id)?;
    if let Some(id) = &launcher {
        let custom = state.settings().game(&game_id).custom_launcher;
        let known = library::launchers(plugin, None, None, custom.as_ref())
            .iter()
            .any(|l| &l.id == id);
        if !known {
            return Err(CommandError::UnknownLauncher(id.clone()));
        }
    }
    let mut settings = state.settings();
    settings.game_mut(&game_id).launcher = launcher;
    state.persist_settings(&settings)
}

#[tauri::command]
pub async fn set_game_args(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    args: String,
) -> CommandResult<()> {
    state.plugin(&game_id)?;
    let mut settings = state.settings();
    settings.game_mut(&game_id).extra_args = args.trim().to_owned();
    state.persist_settings(&settings)
}

/// Changes how conflicts are resolved and redeploys. `None` goes back to the plugin's default.
#[tauri::command]
pub async fn set_conflict_policy(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    policy: Option<ConflictPolicy>,
) -> CommandResult<modwake_core::DeployReport> {
    blocking(&state, move |state| {
        state.plugin(&game_id)?;
        {
            let mut settings = state.settings();
            settings.game_mut(&game_id).conflict_policy = policy;
            state.persist_settings(&settings)?;
        }
        service::auto_deploy(state, &game_id)
    })
    .await
}

/// Grants or revokes one kind of permission of the plugin (`read`, `net`...)
/// or one feature. Kinds blocked in Settings › Permissions cannot change.
#[tauri::command]
pub async fn set_permission(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    permission: String,
    granted: bool,
) -> CommandResult<()> {
    let plugin = &state.plugin(&game_id)?;
    let settings_now = state.settings().clone();
    let known = library::permissions(plugin, &settings_now)
        .iter()
        .any(|p| p.id == permission);
    if !known {
        return Err(CommandError::PermissionRevoked(permission));
    }
    if settings_now.is_blocked(&permission) {
        return Err(CommandError::PermissionBlocked(permission));
    }
    let mut settings = state.settings();
    let feature = permission.starts_with("feature:");
    let denied = &mut settings.game_mut(&game_id).denied_permissions;
    // Older per target entries of the same kind go too.
    denied.retain(|id| id != &permission && (feature || id.split(':').next() != Some(&permission)));
    if !granted {
        denied.push(permission);
    }
    state.persist_settings(&settings)
}

/// Answers one of the plugin's `[[choices]]`. `None` asks every time.
#[tauri::command]
pub async fn set_game_choice(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    choice: String,
    value: Option<String>,
) -> CommandResult<()> {
    let plugin = &state.plugin(&game_id)?;
    if !plugin.manifest.choices.iter().any(|c| c.id == choice) {
        return Err(CommandError::Internal(format!("unknown choice {choice}")));
    }
    let mut settings = state.settings();
    let choices = &mut settings.game_mut(&game_id).choices;
    match value {
        Some(value) => choices.insert(choice, value),
        None => choices.insert(choice, "ask".to_owned()),
    };
    state.persist_settings(&settings)
}

/// Plugin list options of the Plugins tab.
/// Makes the system open a file type with Modwake for this game, or stops it.
#[tauri::command]
pub async fn set_file_association(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    extension: String,
    enabled: bool,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        crate::assoc::set(state, &game_id, &extension, enabled)
    })
    .await
}

#[tauri::command]
pub async fn set_plugin_options(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    auto_enable: bool,
    auto_sort: bool,
) -> CommandResult<()> {
    state.plugin(&game_id)?;
    let mut settings = state.settings();
    let game = settings.game_mut(&game_id);
    game.auto_enable_plugins = auto_enable;
    game.auto_sort_plugins = auto_sort;
    state.persist_settings(&settings)
}

#[tauri::command]
pub async fn set_ini_tweak(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    index: u32,
    applied: bool,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        let index = usize::try_from(index).map_err(|_| CommandError::UnknownTweak)?;
        service::set_ini_tweak(state, &game_id, index, applied)
    })
    .await
}

/// The game's modding guide, in Markdown, in the interface's language or in
/// English.
#[tauri::command]
pub async fn game_help(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    language: String,
) -> CommandResult<Option<String>> {
    super::blocking(&state, move |state| Ok(state.plugin(&game_id)?.help(&language))).await
}
