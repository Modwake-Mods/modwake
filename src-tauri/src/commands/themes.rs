use std::sync::Arc;

use tauri::{Manager, State};

use crate::{error::CommandResult, state::AppState, theme};

/// The themes that come with Modwake, next to the program.
fn bundled(state: &AppState) -> Option<std::path::PathBuf> {
    let resources = state.app.get()?.path().resource_dir().ok()?;
    Some(resources.join("themes")).filter(|dir| dir.is_dir())
}

#[tauri::command]
pub async fn list_themes(state: State<'_, Arc<AppState>>) -> CommandResult<Vec<theme::Theme>> {
    Ok(theme::list(bundled(&state).as_deref(), &state.dirs))
}

#[tauri::command]
pub async fn load_theme(state: State<'_, Arc<AppState>>, name: String) -> CommandResult<String> {
    theme::load(bundled(&state).as_deref(), &state.dirs, &name)
}
