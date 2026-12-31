use std::sync::Arc;

use modwake_core::{DeployReport, GameId, ProfileInfo, RestorePoint};
use tauri::State;

use super::blocking;
use crate::{error::CommandResult, service, state::AppState};

const HISTORY_LIMIT: u32 = 50;

#[tauri::command]
pub async fn list_profiles(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<ProfileInfo>> {
    blocking(&state, move |state| service::profiles(state, &game_id)).await
}

#[tauri::command]
pub async fn create_profile(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    name: String,
    clone: bool,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        service::create_profile(state, &game_id, &name, clone)
    })
    .await
}

#[tauri::command]
pub async fn switch_profile(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    name: String,
) -> CommandResult<DeployReport> {
    blocking(&state, move |state| {
        service::switch_profile(state, &game_id, &name)
    })
    .await
}

#[tauri::command]
pub async fn rename_profile(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    from: String,
    to: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        service::rename_profile(state, &game_id, &from, &to)
    })
    .await
}

#[tauri::command]
pub async fn delete_profile(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    name: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        service::delete_profile(state, &game_id, &name)
    })
    .await
}

#[tauri::command]
pub async fn duplicate_profile(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    from: String,
    to: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        service::duplicate_profile(state, &game_id, &from, &to)
    })
    .await
}

#[tauri::command]
pub async fn set_profile_order(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    order: Vec<String>,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        service::set_profile_order(state, &game_id, order)
    })
    .await
}

/// Restore points of a game, newest first.
#[tauri::command]
pub async fn list_restore_points(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<RestorePoint>> {
    blocking(&state, move |state| {
        Ok(state.mods().restore_points(&game_id, HISTORY_LIMIT)?)
    })
    .await
}

#[tauri::command]
pub async fn restore_point(
    state: State<'_, Arc<AppState>>,
    id: i64,
) -> CommandResult<DeployReport> {
    blocking(&state, move |state| Ok(service::restore(state, id)?.1)).await
}
