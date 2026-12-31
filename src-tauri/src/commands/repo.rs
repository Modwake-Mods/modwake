use std::sync::Arc;

use modwake_core::{GameId, RepoGame};
use tauri::State;

use crate::{commands::blocking, error::CommandResult, repo, state::AppState};

/// Games offered by the games repository. `scan` also looks for each game
/// on this computer.
#[tauri::command]
pub async fn repo_games(
    state: State<'_, Arc<AppState>>,
    refresh: bool,
    scan: bool,
) -> CommandResult<Vec<RepoGame>> {
    blocking(&state, move |state| repo::games(state, refresh, scan)).await
}

/// Downloads the plugin of a game in the background (see Downloads).
#[tauri::command]
pub async fn repo_install(state: State<'_, Arc<AppState>>, game_id: GameId) -> CommandResult<()> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || repo::install(&state, &game_id))
        .await
        .map_err(|err| crate::error::CommandError::Internal(err.to_string()))?
}

/// Looks for the repository's games on this computer and adds those found.
#[tauri::command]
pub async fn repo_scan(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<GameId>> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || repo::scan_and_install(&state))
        .await
        .map_err(|err| crate::error::CommandError::Internal(err.to_string()))?
}

/// Removes a game's plugin; its mods stay in the library.
#[tauri::command]
pub async fn remove_game(state: State<'_, Arc<AppState>>, game_id: GameId) -> CommandResult<()> {
    blocking(&state, move |state| repo::remove(state, &game_id)).await
}
