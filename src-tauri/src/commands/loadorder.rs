use std::sync::Arc;

use modwake_core::{GameId, LoadOrder, SortSuggestion};
use serde::Deserialize;
use tauri::State;

use super::blocking;
use crate::{error::CommandResult, loadorder, service, state::AppState};

#[tauri::command]
pub async fn load_order(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<LoadOrder> {
    blocking(&state, move |state| loadorder::read(state, &game_id)).await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PluginEntry {
    pub name: String,
    pub active: bool,
}

/// Saves the plugin order and active flags, after a restore point.
#[tauri::command]
pub async fn save_load_order(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    plugins: Vec<PluginEntry>,
) -> CommandResult<LoadOrder> {
    blocking(&state, move |state| {
        state.ensure_idle(&game_id)?;
        service::record(state, &game_id, "Before changing the plugin order")?;
        let entries: Vec<(String, bool)> =
            plugins.into_iter().map(|p| (p.name, p.active)).collect();
        loadorder::write(state, &game_id, &entries)?;
        loadorder::read(state, &game_id)
    })
    .await
}

/// The order proposed by the plugin's sorter (LOOT or the built-in one). Nothing is saved.
#[tauri::command]
pub async fn suggest_load_order(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<SortSuggestion> {
    blocking(&state, move |state| loadorder::suggest(state, &game_id)).await
}
