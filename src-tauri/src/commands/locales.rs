use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use tauri::{Manager, State};

use crate::{
    error::CommandResult,
    locale::{self, Locale},
    state::AppState,
};

fn folder(state: &AppState) -> Option<PathBuf> {
    Some(state.app.get()?.path().resource_dir().ok()?.join("locales"))
}

#[tauri::command]
pub async fn list_locales(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<Locale>> {
    Ok(folder(&state).map(|dir| locale::list(&dir)).unwrap_or_default())
}

#[tauri::command]
pub async fn load_locale(
    state: State<'_, Arc<AppState>>,
    id: String,
) -> CommandResult<BTreeMap<String, String>> {
    locale::load(&folder(&state).unwrap_or_default(), &id)
}
