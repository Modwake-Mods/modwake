pub mod catalog;
pub mod developer;
pub mod games;
pub mod instances;
pub mod loaders;
pub mod loadorder;
pub mod locales;
pub mod mods;
pub mod profiles;
pub mod repo;
pub mod settings;
pub mod themes;
pub mod tools;

use std::sync::Arc;

use tauri::async_runtime::spawn_blocking;

use crate::{
    error::{CommandError, CommandResult},
    state::AppState,
};

/// Runs blocking filesystem work off the async runtime.
pub(crate) async fn blocking<T, F>(state: &Arc<AppState>, work: F) -> CommandResult<T>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> CommandResult<T> + Send + 'static,
{
    let state = Arc::clone(state);
    spawn_blocking(move || work(&state))
        .await
        .map_err(|err| CommandError::Internal(err.to_string()))?
}
