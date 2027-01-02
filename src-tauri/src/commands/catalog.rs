use std::sync::Arc;

use modwake_core::{
    CatalogCategory, CatalogDetail, CatalogInfo, CatalogPage, CatalogUpdate, CatalogVersion,
    DownloadInfo, GameId,
};
use tauri::State;

use super::blocking;
use crate::{
    catalog::{self, DownloadRequest, SearchQuery},
    error::CommandResult,
    state::{lock, AppState},
};

#[tauri::command]
pub async fn catalog_info(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
) -> CommandResult<CatalogInfo> {
    catalog::info(&state, &*state.plugin(&game_id)?, provider.as_deref())
}

#[tauri::command]
pub async fn catalog_empty_sites(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<String>> {
    Ok(catalog::empty_sites(&state, &*state.plugin(&game_id)?))
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn catalog_search(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
    query: String,
    project_type: Option<String>,
    loader: Option<String>,
    game_version: Option<String>,
    categories: Vec<String>,
    sort: Option<String>,
    offset: u32,
    limit: u32,
) -> CommandResult<CatalogPage> {
    blocking(&state, move |state| {
        let plugin = &state.plugin(&game_id)?;
        catalog::search(
            state,
            plugin,
            provider.as_deref(),
            &SearchQuery {
                text: query,
                project_type,
                loader,
                game_version,
                categories,
                sort,
                offset,
                limit,
            },
        )
    })
    .await
}

#[tauri::command]
pub async fn catalog_game_versions(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
) -> CommandResult<Vec<String>> {
    blocking(&state, move |state| {
        catalog::game_versions(state, &*state.plugin(&game_id)?, provider.as_deref())
    })
    .await
}

#[tauri::command]
pub async fn catalog_categories(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
    project_type: String,
) -> CommandResult<Vec<CatalogCategory>> {
    blocking(&state, move |state| {
        catalog::categories(
            state,
            &*state.plugin(&game_id)?,
            provider.as_deref(),
            &project_type,
        )
    })
    .await
}

#[tauri::command]
pub async fn catalog_project(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
    project_id: String,
) -> CommandResult<CatalogDetail> {
    blocking(&state, move |state| {
        catalog::project(
            state,
            &*state.plugin(&game_id)?,
            provider.as_deref(),
            &project_id,
        )
    })
    .await
}

#[tauri::command]
pub async fn catalog_versions(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
    project_id: String,
    loader: Option<String>,
    game_version: Option<String>,
) -> CommandResult<Vec<CatalogVersion>> {
    blocking(&state, move |state| {
        catalog::versions(
            state,
            &*state.plugin(&game_id)?,
            provider.as_deref(),
            &project_id,
            loader.as_deref(),
            game_version.as_deref(),
        )
    })
    .await
}

/// Installed catalog mods with a newer version.
#[tauri::command]
pub async fn catalog_updates(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
    game_version: Option<String>,
) -> CommandResult<Vec<CatalogUpdate>> {
    blocking(&state, move |state| {
        catalog::updates(
            state,
            &*state.plugin(&game_id)?,
            &game_id,
            provider.as_deref(),
            game_version.as_deref(),
        )
    })
    .await
}

/// Whether a file or folder is a modpack, by what is inside.
#[tauri::command]
pub async fn is_modpack(path: String) -> CommandResult<bool> {
    tauri::async_runtime::spawn_blocking(move || crate::modpack::is_pack(path.as_ref()))
        .await
        .map_err(|err| crate::error::CommandError::Internal(err.to_string()))
}

/// Installs a Modrinth (`.mrpack`) or CurseForge modpack from disk.
/// Returns the download id that shows its progress.
#[tauri::command]
pub async fn install_modpack(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    path: String,
    here: bool,
) -> CommandResult<String> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        crate::modpack::start_local(&state, &game_id, path.into(), here)
    })
    .await
    .map_err(|err| crate::error::CommandError::Internal(err.to_string()))?
}

/// Downloads a project, then installs it, enabled, or in place of `replace`.
/// Returns the download id, or `null` when the site's own page was opened.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn catalog_download(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    provider: Option<String>,
    project_id: String,
    title: String,
    loader: Option<String>,
    game_version: Option<String>,
    version_id: Option<String>,
    replace: Option<i64>,
    here: Option<bool>,
) -> CommandResult<Option<String>> {
    let request = DownloadRequest {
        game: game_id,
            provider,
            project: project_id,
            title,
            loader,
            game_version,
            version: version_id,
            replace,
            here: here.unwrap_or(false),
    };
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || catalog::start_download(&state, request))
        .await
        .map_err(|err| crate::error::CommandError::Internal(err.to_string()))?
}

#[tauri::command]
pub async fn list_downloads(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<DownloadInfo>> {
    Ok(lock(&state.downloads).clone())
}

#[tauri::command]
pub async fn clear_downloads(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<DownloadInfo>> {
    Ok(crate::downloads::clear_finished(&state))
}

#[tauri::command]
pub fn pause_download(state: State<'_, Arc<AppState>>, id: String) {
    crate::downloads::pause(&state, &id);
}

#[tauri::command]
pub fn resume_download(state: State<'_, Arc<AppState>>, id: String) {
    crate::downloads::resume(&state, &id);
}

#[tauri::command]
pub fn cancel_download(state: State<'_, Arc<AppState>>, id: String) {
    crate::downloads::cancel(&state, &id);
}
