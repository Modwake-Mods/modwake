use std::{path::PathBuf, sync::Arc};

use modwake_core::GameId;
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;

use super::blocking;
use crate::{
    developer::{self, DevCheck, DevDocument, DevImage, DevProject},
    error::{CommandError, CommandResult},
    state::AppState,
};

#[tauri::command]
pub async fn dev_list(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<DevProject>> {
    blocking(&state, |state| Ok(developer::list(state))).await
}

#[tauri::command]
pub async fn dev_create(
    state: State<'_, Arc<AppState>>,
    id: String,
    name: String,
    template: Option<GameId>,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        developer::create(state, &id, &name, template.as_ref())
    })
    .await
}

#[tauri::command]
pub async fn dev_read(state: State<'_, Arc<AppState>>, id: String) -> CommandResult<DevDocument> {
    blocking(&state, move |state| developer::read(state, &id)).await
}

#[tauri::command]
pub fn dev_check(manifest: String) -> CommandResult<DevCheck> {
    developer::check(&manifest)
}

#[tauri::command]
pub async fn dev_save(
    state: State<'_, Arc<AppState>>,
    id: String,
    manifest: String,
) -> CommandResult<DevCheck> {
    blocking(&state, move |state| developer::save(state, &id, &manifest)).await
}

#[tauri::command]
pub async fn dev_set_image(
    state: State<'_, Arc<AppState>>,
    id: String,
    slot: String,
    source: String,
) -> CommandResult<DevImage> {
    blocking(&state, move |state| {
        developer::set_image(state, &id, &slot, &PathBuf::from(source))
    })
    .await
}

#[tauri::command]
pub async fn dev_remove_file(
    state: State<'_, Arc<AppState>>,
    id: String,
    path: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        developer::remove_file(state, &id, &path)
    })
    .await
}

#[tauri::command]
pub async fn dev_read_text(
    state: State<'_, Arc<AppState>>,
    id: String,
    path: String,
) -> CommandResult<String> {
    blocking(&state, move |state| developer::read_text(state, &id, &path)).await
}

#[tauri::command]
pub async fn dev_write_text(
    state: State<'_, Arc<AppState>>,
    id: String,
    path: String,
    content: String,
) -> CommandResult<()> {
    blocking(&state, move |state| {
        developer::write_text(state, &id, &path, &content)
    })
    .await
}

#[tauri::command]
pub async fn dev_export(
    state: State<'_, Arc<AppState>>,
    id: String,
    dest: String,
) -> CommandResult<usize> {
    blocking(&state, move |state| {
        developer::export(state, &id, &PathBuf::from(dest))
    })
    .await
}

#[tauri::command]
pub async fn dev_delete(state: State<'_, Arc<AppState>>, id: String) -> CommandResult<()> {
    blocking(&state, move |state| developer::delete(state, &id)).await
}

#[tauri::command]
pub async fn dev_open_folder(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
) -> CommandResult<()> {
    let dir = developer::folder(&state, &id)?;
    app.opener()
        .open_path(dir.to_string_lossy(), None::<&str>)
        .map_err(|err| CommandError::Internal(err.to_string()))
}

/// Steam games matching a name, a store address or an app id.
#[tauri::command]
pub async fn steam_search(
    state: State<'_, Arc<AppState>>,
    query: String,
) -> CommandResult<Vec<crate::steam::SteamApp>> {
    blocking(&state, move |_| crate::steam::search(&query)).await
}

/// Saves a Steam game's artwork into the plugin project and returns its
/// details, for the editor to fill in.
#[tauri::command]
pub async fn steam_import(
    state: State<'_, Arc<AppState>>,
    id: String,
    app_id: u32,
    slots: Vec<String>,
) -> CommandResult<crate::steam::SteamImport> {
    blocking(&state, move |state| {
        crate::steam::import(state, &id, app_id, &slots)
    })
    .await
}
