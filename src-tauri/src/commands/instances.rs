use std::sync::Arc;

use modwake_core::{GameId, InstanceInfo, SeparatorLayout};
use tauri::State;

use super::blocking;
use crate::{
    error::{CommandError, CommandResult},
    instances, loaders, separators,
    state::AppState,
};

/// Every instance of a game, the one in use marked active.
#[tauri::command]
pub async fn list_instances(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<InstanceInfo>> {
    blocking(&state, move |state| {
        let plugin = state.plugin(&game_id)?;
        let settings = state.settings().clone();
        Ok(instances::list(&plugin, &settings)
            .into_iter()
            .map(|instance| instance.info)
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn switch_instance(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    id: String,
) -> CommandResult<()> {
    blocking(&state, move |state| instances::switch(state, &game_id, &id)).await
}

#[tauri::command]
pub async fn add_instance(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    path: String,
    name: Option<String>,
) -> CommandResult<InstanceInfo> {
    blocking(&state, move |state| {
        instances::add(state, &game_id, &path, name.as_deref())
    })
    .await
}

/// Creates an empty instance folder managed by Modwake and starts using it.
#[tauri::command]
pub async fn create_instance(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    name: String,
    version: Option<String>,
    loader: Option<String>,
) -> CommandResult<String> {
    blocking(&state, move |state| {
        instances::ensure_no_downloads(state, &game_id)?;
        let created = instances::create(state, &game_id, &name, version, loader, None)?;
        instances::switch(state, &game_id, &created.id)?;
        Ok(created.id)
    })
    .await
}

/// Makes a new instance with a copy of the mods of another one.
#[tauri::command]
pub async fn duplicate_instance(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    id: String,
    name: String,
) -> CommandResult<()> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let created = instances::duplicate(&state, &game_id, &id, &name)?;
        loaders::copy(&state, &game_id, &id, &created.id);
        Ok(())
    })
    .await
    .map_err(|err| CommandError::Internal(err.to_string()))?
}

/// Removes an instance the user added, with its mods.
#[tauri::command]
pub async fn remove_instance(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    id: String,
) -> CommandResult<()> {
    blocking(&state, move |state| instances::remove(state, &game_id, &id)).await
}

#[tauri::command]
pub async fn rename_instance(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    id: String,
    name: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        instances::rename(state, &game_id, &id, &name)
    })
    .await
}

#[tauri::command]
pub async fn get_separators(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<SeparatorLayout> {
    blocking(&state, move |state| Ok(separators::load(state, &game_id))).await
}

#[tauri::command]
pub async fn save_separators(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    layout: SeparatorLayout,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        separators::save(state, &game_id, layout)
    })
    .await
}

/// Corrects what Modwake knows about an instance: name, game version and
/// loader (`none` for vanilla).
#[tauri::command]
pub async fn edit_instance(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    id: String,
    details: modwake_storage::InstanceDetails,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        instances::edit(state, &game_id, &id, details)
    })
    .await
}

/// Opens an instance's folder in the file manager. Takes the id, not a
/// path, so only folders Modwake knows as instances can be opened.
#[tauri::command]
pub async fn open_instance_folder(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    id: String,
) -> CommandResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let path = blocking(&state, move |state| {
        let plugin = state.plugin(&game_id)?;
        let settings = state.settings().clone();
        instances::list(&plugin, &settings)
            .into_iter()
            .find(|instance| instance.info.id == id)
            .map(|instance| instance.info.path)
            .ok_or_else(|| crate::error::CommandError::Message("That instance is gone.".into()))
    })
    .await?;
    app.opener()
        .open_path(path, None::<&str>)
        .map_err(|err| crate::error::CommandError::Internal(err.to_string()))
}
