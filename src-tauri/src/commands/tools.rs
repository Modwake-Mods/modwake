use std::sync::Arc;

use modwake_core::{GameId, ToolInfo};
use tauri::{webview::DownloadEvent, AppHandle, Manager, State, WebviewUrl, WebviewWindowBuilder};

use crate::{
    downloads,
    error::{CommandError, CommandResult},
    library, service,
    state::AppState,
    tooldl,
};

#[tauri::command]
pub async fn list_tools(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<ToolInfo>> {
    let state = Arc::clone(&state);
    tauri::async_runtime::spawn_blocking(move || {
        let plugin = &state.plugin(&game_id)?;
        let game_dir = library::install_path(plugin, &state.settings());
        let mut tools = plugin.tools(game_dir.as_deref());
        let installed = service::tool_mods(&state, &game_id).unwrap_or_default();
        let broken = tooldl::broken_tools(&state, plugin);
        for tool in &mut tools {
            tool.broken = broken.contains(&tool.id);
            tool.downloading = downloads::is_running(
                &state,
                &game_id,
                modwake_core::DownloadKind::Tool,
                &tool.name,
            );
            if let Some((_, entry)) = installed.iter().find(|(id, _)| *id == tool.id) {
                tool.mod_id = Some(entry.id);
                tool.enabled = Some(entry.enabled);
            }
        }
        Ok(tools)
    })
    .await
    .map_err(|err| CommandError::Internal(err.to_string()))?
}

/// Tools to offer the first time the game is opened: the missing ones its
/// mods need. Asked once; Tools has them afterwards.
#[tauri::command]
pub async fn offer_tools(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
) -> CommandResult<Vec<ToolInfo>> {
    super::blocking(&state, move |state| {
        let plugin = &state.plugin(&game_id)?;
        let mut settings = state.settings();
        let Some(game_dir) = library::install_path(plugin, &settings) else {
            return Ok(Vec::new());
        };
        if settings.game(&game_id).tools_offered {
            return Ok(Vec::new());
        }
        settings.game_mut(&game_id).tools_offered = true;
        state.persist_settings(&settings)?;
        let automatic = settings.auto_download_tools;
        drop(settings);
        let installed = service::tool_mods(state, &game_id)?;
        let set = plugin.tool_set(Some(&game_dir));
        Ok(plugin
            .tools(Some(&game_dir))
            .into_iter()
            .filter(|tool| (tool.required || tool.recommended) && !tool.available)
            .filter(|tool| tool.download.is_some())
            .filter(|tool| !installed.iter().any(|(id, _)| *id == tool.id))
            // Modwake is already getting these by itself.
            .filter(|tool| !(automatic && set.downloads_itself(&tool.id)))
            .collect())
    })
    .await
}

/// The mod a tool was installed as.
fn tool_mod(
    state: &AppState,
    game_id: &GameId,
    tool_id: &str,
) -> CommandResult<modwake_core::ModEntry> {
    service::tool_mods(state, game_id)?
        .into_iter()
        .find(|(id, _)| id == tool_id)
        .map(|(_, entry)| entry)
        .ok_or_else(|| CommandError::UnknownTool(tool_id.to_owned()))
}

/// Turns a tool installed in the game folder on or off.
#[tauri::command]
pub async fn set_tool_enabled(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    tool_id: String,
    enabled: bool,
) -> CommandResult<()> {
    super::blocking(&state, move |state| {
        state.ensure_idle(&game_id)?;
        let entry = tool_mod(state, &game_id, &tool_id)?;
        service::set_enabled(state, &game_id, &[entry.id], enabled)?;
        state.emit("tools-changed", game_id.clone());
        Ok(())
    })
    .await
}

/// Removes a tool installed in the game folder. Required tools stay.
#[tauri::command]
pub async fn remove_tool(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    tool_id: String,
) -> CommandResult<()> {
    super::blocking(&state, move |state| {
        let required = state.plugin(&game_id)?.tools(None).iter().any(|t| t.id == tool_id && t.required);
        if required {
            return Err(CommandError::Message("This tool is required. You can turn it off instead.".into()));
        }
        let entry = tool_mod(state, &game_id, &tool_id)?;
        super::mods::remove_entries(state, &game_id, &[entry.id])?;
        state.emit("tools-changed", game_id.clone());
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn launch_tool(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    tool_id: String,
) -> CommandResult<()> {
    let plugin = &state.plugin(&game_id)?;
    let game_dir = library::install_path(plugin, &state.settings());
    plugin.launch_tool(&tool_id, game_dir.as_deref())?;
    Ok(())
}

/// Downloads a missing tool that has a direct link.
#[tauri::command]
pub async fn download_tool(
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    tool_id: String,
) -> CommandResult<()> {
    tooldl::start(&state, &game_id, &tool_id)
}

/// Opens the download page of a tool inside Modwake. The file the user
/// downloads there is installed as the tool, and the window closes.
#[tauri::command]
pub async fn open_tool_page(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    game_id: GameId,
    tool_id: String,
) -> CommandResult<()> {
    state.ensure_idle(&game_id)?;
    let page = tooldl::page(&state, &game_id, &tool_id)?
        .ok_or_else(|| CommandError::UnknownTool(tool_id.clone()))?;
    let url = page
        .parse()
        .map_err(|_| CommandError::UnknownTool(tool_id.clone()))?;
    let label = format!(
        "tool-{}-{}",
        game_id.as_str(),
        tool_id.replace(|c: char| !c.is_ascii_alphanumeric(), "-")
    );
    if let Some(window) = app.get_webview_window(&label) {
        let _ = window.set_focus();
        return Ok(());
    }
    let dir = state
        .dirs
        .downloads()
        .join(format!("page-{}", state.unique_id()));
    std::fs::create_dir_all(&dir)?;
    let name = state
        .plugin(&game_id)?
        .tools(None)
        .into_iter()
        .find(|t| t.id == tool_id)
        .map(|t| t.name)
        .unwrap_or_default();
    let shared = Arc::clone(&state);
    let window_label = label.clone();
    WebviewWindowBuilder::new(&app, &label, WebviewUrl::External(url))
        .title(format!("Download {name}"))
        .inner_size(1100.0, 760.0)
        .on_download(move |webview, event| {
            match event {
                DownloadEvent::Requested { url, destination } => {
                    let file = downloads::file_name(url.as_str(), "download");
                    *destination = dir.join(file);
                }
                DownloadEvent::Finished { path, success, .. } => {
                    if let (true, Some(path)) = (success, path) {
                        if let Err(err) = tooldl::install_file(&shared, &game_id, &tool_id, path) {
                            eprintln!("tool install failed: {err}");
                        }
                        if let Some(window) = webview.app_handle().get_webview_window(&window_label)
                        {
                            let _ = window.close();
                        }
                    }
                }
                _ => {}
            }
            true
        })
        .build()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    Ok(())
}
