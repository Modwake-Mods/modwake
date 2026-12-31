use std::sync::Arc;

use modwake_core::{GameId, InstalledLoader, LoaderInfo, VersionChoice};
use tauri::State;

use super::blocking;
use crate::{error::CommandResult, loaders, state::AppState};

/// Loaders the game's plugin can install.
#[tauri::command]
pub async fn list_loaders(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<LoaderInfo>> {
    blocking(&state, move |state| {
        let plugin = state.plugin(&game_id)?;
        Ok(loaders::list(&plugin))
    })
    .await
}

/// Versions of the game, newest first. `all` adds snapshots and the like.
#[tauri::command]
pub async fn list_game_versions(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    all: bool,
) -> CommandResult<Vec<VersionChoice>> {
    blocking(&state, move |state| {
        let plugin = state.plugin(&game_id)?;
        loaders::game_versions(state, &plugin, all)
    })
    .await
}

/// Versions of a loader for one game version, newest first.
#[tauri::command]
pub async fn list_loader_versions(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    loader: String,
    game_version: String,
) -> CommandResult<Vec<VersionChoice>> {
    blocking(&state, move |state| {
        let plugin = state.plugin(&game_id)?;
        loaders::loader_versions(state, &plugin, &loader, &game_version)
    })
    .await
}

/// Installs a loader into an instance (`default` for the game folder). It
/// runs in the background, in the Downloads list.
#[tauri::command]
pub async fn install_loader(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    instance: String,
    loader: String,
    game_version: String,
    loader_version: String,
) -> CommandResult<()> {
    let state = Arc::clone(&*state);
    tauri::async_runtime::spawn_blocking(move || {
        loaders::start(
            &state,
            &game_id,
            &instance,
            &loader,
            &game_version,
            &loader_version,
        )
    })
    .await
    .map_err(|err| crate::error::CommandError::Internal(err.to_string()))?
}

/// The loader Modwake installed into an instance, if any.
#[tauri::command]
pub async fn installed_loader(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    instance: String,
) -> CommandResult<Option<InstalledLoader>> {
    blocking(&state, move |state| {
        Ok(loaders::installed(state, &game_id, &instance))
    })
    .await
}

/// Takes the loader Modwake installed out of an instance.
#[tauri::command]
pub async fn remove_loader(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    instance: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        loaders::remove(state, &game_id, &instance)
    })
    .await
}
