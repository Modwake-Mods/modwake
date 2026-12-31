use std::sync::Arc;

use modwake_storage::Settings;
use tauri::State;

use crate::{error::CommandResult, service, state::AppState};

#[tauri::command]
pub async fn get_settings(state: State<'_, Arc<AppState>>) -> CommandResult<Settings> {
    Ok(state.settings().clone())
}

/// Saves the app wide settings. Game paths and per game settings are owned
/// by their own commands, so a stale copy from the frontend cannot undo them.
#[tauri::command]
pub async fn save_settings(
    state: State<'_, Arc<AppState>>,
    settings: Settings,
) -> CommandResult<()> {
    let (turned_on, links) = {
        let mut current = state.settings();
        let mut next = settings;
        next.game_paths = current.game_paths.clone();
        next.games = current.games.clone();
        state.persist_settings(&next)?;
        let turned_on = next.auto_deploy && !current.auto_deploy;
        let links = [
            (
                "nxm",
                next.handle_nxm != current.handle_nxm,
                next.handle_nxm,
            ),
            (
                "modrinth",
                next.handle_modrinth != current.handle_modrinth,
                next.handle_modrinth,
            ),
            (
                "curseforge",
                next.handle_curseforge != current.handle_curseforge,
                next.handle_curseforge,
            ),
        ];
        *current = next;
        (turned_on, links)
    };
    for (scheme, changed, on) in links {
        if !changed {
            continue;
        }
        if scheme == "nxm" {
            crate::nexus::register(&state, on)?;
        } else {
            crate::links::register(&state, scheme, on)?;
        }
    }
    // Turning automatic deployment on deploys what was left pending.
    if turned_on {
        let state = Arc::clone(&state);
        tauri::async_runtime::spawn_blocking(move || {
            for plugin in state.plugins() {
                let game = &plugin.manifest.game.id;
                if service::deploy_status(&state, game).is_ok_and(|status| status.pending > 0) {
                    service::request_deploy(&state, game);
                }
            }
        });
    }
    Ok(())
}

/// The Nexus Mods account of the saved API key: `null` without a key.
#[tauri::command]
pub async fn nexus_account(
    state: State<'_, Arc<AppState>>,
) -> CommandResult<Option<serde_json::Value>> {
    super::blocking(&state, |state| {
        Ok(crate::nexus::account(state)?
            .map(|(name, premium)| serde_json::json!({ "name": name, "premium": premium })))
    })
    .await
}

/// Whether the saved CurseForge API key works: `null` without a key.
#[tauri::command]
pub async fn curseforge_check(state: State<'_, Arc<AppState>>) -> CommandResult<Option<bool>> {
    super::blocking(&state, crate::curseforge::check_key).await
}

/// Whether the saved Steam Web API key works: `null` without a key.
#[tauri::command]
pub async fn steam_check(state: State<'_, Arc<AppState>>) -> CommandResult<Option<bool>> {
    super::blocking(&state, crate::workshop::check_key).await
}

/// The version of this build.
#[tauri::command]
pub fn app_version() -> String {
    crate::appupdate::current_version().to_owned()
}

/// The newer Modwake found so far, if any.
#[tauri::command]
pub fn app_update_status() -> Option<crate::appupdate::AppUpdate> {
    crate::appupdate::status()
}

/// Looks for a newer Modwake now and downloads it.
#[tauri::command]
pub async fn check_app_update(
    state: State<'_, Arc<AppState>>,
) -> CommandResult<Option<crate::appupdate::AppUpdate>> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || crate::appupdate::check(&state))
        .await
        .map_err(|err| crate::error::CommandError::Internal(err.to_string()))?
}

/// Installs the downloaded update and restarts Modwake.
#[tauri::command]
pub async fn install_app_update(state: State<'_, Arc<AppState>>) -> CommandResult<()> {
    crate::appupdate::install(&state)
}
