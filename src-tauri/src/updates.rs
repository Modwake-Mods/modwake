//! Where each mod comes from and whether a newer version exists.
//!
//! Modwake knows mod sites (providers), never games: a mod's origin is the
//! catalog entry it was downloaded from (`.modwake/source.json`), or the page
//! its own metadata file names, as declared by the plugin's `update_keys`.
//! Origins are checked in the background and the newer versions found are
//! kept in memory, shown in the mods list.

use std::{collections::HashMap, path::Path, sync::Arc, thread, time::Duration};

use modwake_core::{GameId, ModOrigin, ModUpdate};
use modwake_plugin::Plugin;
use serde::Deserialize;

use crate::{
    catalog,
    error::{CommandError, CommandResult},
    library::{self, RemoteSource},
    service,
    state::{lock, AppState},
};

pub const MODRINTH: &str = "modrinth";
pub const NEXUS: &str = "nexus";

/// How long to wait after start before the first check, and between checks.
const FIRST_CHECK: Duration = Duration::from_secs(20);
const EVERY: Duration = Duration::from_secs(6 * 60 * 60);

/// Whether Modwake can download this exact version again by itself: every
/// catalog it downloads from can, Nexus Mods only through its website.
pub fn can_redownload(provider: &str, version_id: &str) -> bool {
    provider != NEXUS && provider != crate::workshop::PROVIDER && !version_id.is_empty()
}

/// The provider is a catalog Modwake searches for this game.
pub(crate) fn is_catalog(plugin: &Plugin, provider: &str) -> bool {
    provider == MODRINTH
        || provider == NEXUS && plugin.manifest.stores.nexus.is_some()
        || provider == crate::curseforge::PROVIDER && plugin.manifest.stores.curseforge.is_some()
        || crate::apicatalog::provider(plugin) == Some(provider)
}

/// The page of a mod on a provider's site.
fn page_url(plugin: &Plugin, provider: &str, id: &str) -> Option<String> {
    let safe = !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.');
    if !safe {
        return None;
    }
    match provider {
        MODRINTH => Some(format!("https://modrinth.com/project/{id}")),
        NEXUS => {
            let domain = plugin.manifest.stores.nexus.as_deref()?;
            Some(format!("https://www.nexusmods.com/{domain}/mods/{id}"))
        }
        _ => None,
    }
}

/// Where a mod comes from: its download, else the page its metadata names.
pub fn origin(
    plugin: &Plugin,
    mod_dir: &Path,
    remote: Option<RemoteSource>,
    version: Option<&str>,
) -> Option<ModOrigin> {
    if let Some(remote) = remote {
        return Some(remote.origin());
    }
    let (provider, id) = modwake_plugin::update_key_any(&plugin.manifest.mods.metadata, mod_dir)?;
    Some(ModOrigin {
        url: page_url(plugin, &provider, &id)?,
        provider,
        project_id: id,
        version_id: String::new(),
        version: version.unwrap_or_default().to_owned(),
        redownloadable: false,
    })
}

/// Whether `update` is still newer than what is installed.
pub fn is_pending(origin: &ModOrigin, update: &ModUpdate) -> bool {
    if !update.version_id.is_empty() {
        return update.version_id != origin.version_id;
    }
    is_newer(&update.version, &origin.version)
}

/// Compares dotted versions number by number (`1.10.0` > `1.9`). Versions
/// that are not numbers count as newer when they differ.
pub fn is_newer(candidate: &str, installed: &str) -> bool {
    let clean = |v: &str| v.trim().trim_start_matches(['v', 'V']).to_owned();
    let (candidate, installed) = (clean(candidate), clean(installed));
    if candidate.is_empty() || candidate == installed {
        return false;
    }
    if installed.is_empty() {
        return true;
    }
    let numbers = |v: &str| -> Option<Vec<u64>> {
        v.split(['.', '-', '+'])
            .take_while(|part| part.chars().all(|c| c.is_ascii_digit()) && !part.is_empty())
            .map(|part| part.parse().ok())
            .collect()
    };
    match (numbers(&candidate), numbers(&installed)) {
        (Some(a), Some(b)) if !a.is_empty() && !b.is_empty() => {
            let len = a.len().max(b.len());
            let pad = |v: &[u64], i: usize| v.get(i).copied().unwrap_or(0);
            for i in 0..len {
                if pad(&a, i) != pad(&b, i) {
                    return pad(&a, i) > pad(&b, i);
                }
            }
            false
        }
        _ => true,
    }
}

#[derive(Deserialize)]
struct NexusMod {
    #[serde(default)]
    version: String,
}

/// The newest version of one origin, when the provider can be asked.
fn latest(
    state: &AppState,
    plugin: &Plugin,
    origin: &ModOrigin,
    remote: Option<&RemoteSource>,
) -> Option<ModUpdate> {
    match origin.provider.as_str() {
        provider
            if provider != MODRINTH && crate::apicatalog::provider(plugin) == Some(provider) =>
        {
            let (version_id, version) =
                crate::apicatalog::latest_version(state, plugin, &origin.project_id).ok()??;
            Some(ModUpdate {
                version_id,
                version,
                direct: true,
            })
        }
        MODRINTH => {
            let loader = remote.and_then(|r| r.loader.as_deref());
            let versions = remote
                .map(|r| r.game_versions.as_slice())
                .unwrap_or_default();
            let (version_id, version) =
                catalog::latest_version(state, plugin, &origin.project_id, loader, versions)
                    .ok()??;
            Some(ModUpdate {
                version_id,
                version,
                direct: true,
            })
        }
        crate::curseforge::PROVIDER => {
            crate::curseforge::api_key(state)?;
            let loader = remote.and_then(|r| r.loader.as_deref());
            let wanted = crate::filechoice::Wanted::new(state, plugin, loader, None);
            let (version_id, version) =
                crate::curseforge::latest(state, &origin.project_id, &wanted).ok()??;
            Some(ModUpdate {
                version_id,
                version,
                direct: true,
            })
        }
        NEXUS => {
            let key = state
                .settings()
                .nexus_api_key
                .clone()
                .filter(|key| !key.trim().is_empty())?;
            let domain = plugin.manifest.stores.nexus.as_deref()?;
            let info: NexusMod = crate::nexus::get(
                key.trim(),
                &format!(
                    "https://api.nexusmods.com/v1/games/{domain}/mods/{}.json",
                    origin.project_id
                ),
            )
            .ok()?;
            Some(ModUpdate {
                version_id: String::new(),
                version: info.version,
                direct: false,
            })
        }
        _ => None,
    }
}

/// Looks for newer versions of every mod of a game that has an origin.
pub fn check(state: &AppState, game: &GameId) -> CommandResult<usize> {
    let plugin = &state.plugin(game)?;
    let mods_dir = state.dirs.mods_dir(game);
    let mut found = HashMap::new();
    crate::workshop::learn(state, game);
    for entry in service::refresh_mods(state, game)? {
        let Some(origin) = &entry.origin else {
            continue;
        };
        let mod_dir = mods_dir.join(&entry.folder);
        crate::deps::learn(state, plugin, &mod_dir);
        let remote = library::read_source(&mod_dir).remote;
        if let Some(update) =
            latest(state, plugin, origin, remote.as_ref()).filter(|u| is_pending(origin, u))
        {
            found.insert(entry.folder.clone(), update);
        }
    }
    let count = found.len();
    lock(&state.updates).insert(game.clone(), found);
    state.emit("mods-changed", game.clone());
    Ok(count)
}

/// Checks every game now and then, in the background.
pub fn start(state: &Arc<AppState>) {
    let state = Arc::clone(state);
    thread::spawn(move || {
        thread::sleep(FIRST_CHECK);
        loop {
            if !state.settings().check_updates {
                thread::sleep(Duration::from_secs(60));
                continue;
            }
            for plugin in state.plugins() {
                let game = plugin.manifest.game.id.clone();
                if let Err(err) = check(&state, &game) {
                    eprintln!("update check of {game} failed: {err}");
                }
            }
            thread::sleep(EVERY);
        }
    });
}

/// Downloads a mod again from where it came from, replacing it: the same
/// version (reinstall), or the newest one found (update).
pub fn redownload(
    state: &Arc<AppState>,
    game: &GameId,
    mod_id: i64,
    newest: bool,
) -> CommandResult<Option<String>> {
    state.ensure_idle(game)?;
    let entry = service::refresh_mods(state, game)?
        .into_iter()
        .find(|entry| entry.id == mod_id)
        .ok_or(CommandError::UnknownMod)?;
    let origin = entry.origin.clone().ok_or(CommandError::Message(
        "Modwake does not know where this mod comes from.".into(),
    ))?;
    let remote = library::read_source(&state.dirs.mods_dir(game).join(&entry.folder)).remote;
    let plugin = state.plugin(game)?;
    if !is_catalog(&plugin, &origin.provider) {
        return Err(CommandError::Message("This mod can only be downloaded from its page.".into()));
    }
    let version = if newest {
        entry
            .update
            .map(|update| update.version_id)
            .filter(|id| !id.is_empty())
    } else {
        Some(origin.version_id.clone()).filter(|id| !id.is_empty())
    };
    catalog::start_download(
        state,
        catalog::DownloadRequest {
            game: game.clone(),
            provider: Some(origin.provider),
            project: origin.project_id,
            title: entry.name,
            loader: remote.as_ref().and_then(|r| r.loader.clone()),
            game_version: None,
            version,
            replace: Some(mod_id),
            here: false,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("1.10.0", "1.9"));
        assert!(is_newer("v2.0", "1.99.9"));
        assert!(!is_newer("1.16.0", "1.16"));
        assert!(!is_newer("1.2", "1.10"));
        assert!(is_newer("beta-2", "beta-1"));
        assert!(!is_newer("", "1.0"));
    }
}
