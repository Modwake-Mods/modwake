//! Links from websites that open Modwake: `nxm://` (Nexus Mods),
//! `modrinth://` and `curseforge://`. Each kind is registered with the
//! system only while the user keeps it on in Settings › Integrations.

use std::{sync::Arc, thread, time::Duration};

use crate::{
    error::{CommandError, CommandResult},
    state::AppState,
};

pub const SCHEMES: &[&str] = &["nxm", "modrinth", "curseforge"];

/// Whether a command line argument is one of the links Modwake opens.
pub fn is_link(arg: &str) -> bool {
    let lower = arg.trim().trim_matches('"').to_ascii_lowercase();
    SCHEMES
        .iter()
        .any(|scheme| lower.starts_with(&format!("{scheme}://")))
}

/// Whether the link arrived in the last few seconds. A link can come both
/// from the deep-link plugin and from the second Modwake's arguments.
fn seen_recently(url: &str) -> bool {
    use std::{
        sync::Mutex,
        time::{Duration, Instant},
    };
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    let mut last = LAST
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let repeated = last
        .as_ref()
        .is_some_and(|(previous, at)| previous == url && at.elapsed() < Duration::from_secs(5));
    *last = Some((url.to_owned(), Instant::now()));
    repeated
}

pub fn handle(state: &Arc<AppState>, url: &str) {
    let url = url.trim().trim_matches('"');
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("nxm://") {
        // Nexus links keep their own check for repeats.
        crate::nexus::handle(state, url);
        return;
    }
    if seen_recently(url) {
        return;
    }
    if lower.starts_with("modrinth://") {
        state.log(&format!("modrinth link received: {url}"));
        if !state.settings().handle_modrinth {
            state.notice(
                "warning",
                "Modrinth links are turned off in Modwake.",
                Some(("/settings/integrations", "Open Integrations")),
            );
            return;
        }
        crate::catalog::handle_link(state, url);
    } else if lower.starts_with("curseforge://") {
        state.log(&format!(
            "curseforge link received: {}",
            url.split('&').next().unwrap_or(url)
        ));
        crate::curseforge::handle(state, url);
    }
}

/// How often Modwake checks that its links still open with it.
const CHECK_EVERY: Duration = Duration::from_secs(10);

/// Takes back the links another program registered for itself: mod launchers
/// do it every time they start. Only the kinds the user has on.
pub fn keep_registered(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    thread::spawn(move || loop {
        thread::sleep(CHECK_EVERY);
        let wanted = {
            let settings = state.settings();
            [
                ("nxm", settings.handle_nxm),
                ("modrinth", settings.handle_modrinth),
                ("curseforge", settings.handle_curseforge),
            ]
        };
        for (scheme, on) in wanted {
            if on && !is_registered(&state, scheme) && register(&state, scheme, true).is_ok() {
                state.log(&format!("{scheme}:// links open with Modwake again"));
            }
        }
    });
}

/// Whether the system opens these links with this Modwake. When it cannot
/// tell, the link counts as registered so nothing is written over and over.
fn is_registered(state: &AppState, scheme: &str) -> bool {
    use tauri_plugin_deep_link::DeepLinkExt;
    state
        .app
        .get()
        .is_none_or(|app| app.deep_link().is_registered(scheme).unwrap_or(true))
}

/// Makes the system open `scheme://` links with Modwake, or stops it.
pub fn register(state: &AppState, scheme: &str, on: bool) -> CommandResult<()> {
    use tauri_plugin_deep_link::DeepLinkExt;
    let Some(app) = state.app.get() else {
        return Ok(());
    };
    let result = if on {
        app.deep_link().register(scheme)
    } else {
        app.deep_link().unregister(scheme)
    };
    result.map_err(|err| {
        eprintln!("{scheme} registration failed: {err}");
        CommandError::Message(format!(
            "The system did not let Modwake handle {scheme}:// links."
        ))
    })
}
