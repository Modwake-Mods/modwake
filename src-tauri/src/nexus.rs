//! Nexus Mods "Mod manager download" links (`nxm://`). When the user turns
//! it on in Settings › Integrations, Modwake registers itself for the links;
//! each one is downloaded with the user's API key and installed into the
//! game whose plugin declares that Nexus domain (`[stores] nexus`).

use std::sync::Arc;

use modwake_core::{DownloadKind, DownloadState, GameId};
use serde::Deserialize;

use crate::{
    catalog::{agent, install_download, PendingRemote, USER_AGENT},
    downloads,
    error::{CommandError, CommandResult},
    library::RemoteSource,
    state::AppState,
};

pub(crate) const API: &str = "https://api.nexusmods.com/v1";
pub(crate) const PROVIDER: &str = "nexus";

/// The parts of `nxm://<domain>/mods/<mod>/files/<file>?key=..&expires=..`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NxmLink {
    pub domain: String,
    pub mod_id: u64,
    pub file_id: u64,
    /// Present for users without Premium, who clicked the website button.
    pub key: Option<String>,
    pub expires: Option<String>,
}

fn safe_token(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

pub fn parse(url: &str) -> Option<NxmLink> {
    let rest = url.strip_prefix("nxm://")?;
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let parts: Vec<&str> = path.trim_end_matches('/').split('/').collect();
    let [domain, "mods", mod_id, "files", file_id] = parts.as_slice() else {
        return None;
    };
    let domain = domain.to_ascii_lowercase();
    if !safe_token(&domain) {
        return None;
    }
    let mut key = None;
    let mut expires = None;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("key", value)) if safe_token(value) => key = Some(value.to_owned()),
            Some(("expires", value)) if safe_token(value) => expires = Some(value.to_owned()),
            _ => {}
        }
    }
    Some(NxmLink {
        domain,
        mod_id: mod_id.parse().ok()?,
        file_id: file_id.parse().ok()?,
        key,
        expires,
    })
}

#[derive(Deserialize)]
struct ModInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    author: String,
    picture_url: Option<String>,
}

#[derive(Deserialize)]
struct FileInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    file_name: String,
}

#[derive(Deserialize)]
struct Link {
    #[serde(rename = "URI")]
    uri: String,
}

pub(crate) fn get<T: for<'de> Deserialize<'de>>(key: &str, url: &str) -> CommandResult<T> {
    let response = agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("apikey", key)
        .header("Application-Name", "Modwake")
        .header("Application-Version", env!("CARGO_PKG_VERSION"))
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    match response.status().as_u16() {
        200 => {}
        401 => return Err(CommandError::Message("Nexus Mods refused the API key. Check it in Settings › Integrations.".into())),
        403 => {
            return Err(CommandError::Message(
                "Nexus Mods did not allow this download. Use the website's \"Mod manager download\" button again.".into(),
            ))
        }
        404 => return Err(CommandError::Message("Nexus Mods could not find this file. It may have been removed.".into())),
        429 => return Err(limited()),
        _ => return Err(CommandError::Network(format!("status {}", response.status()))),
    }
    let mut response = response;
    response
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))
}

pub(crate) fn limited() -> CommandError {
    CommandError::Message("Nexus Mods is limiting requests. Try again later.".into())
}

/// The user's API key, when there is one.
pub(crate) fn api_key(state: &AppState) -> Option<String> {
    state
        .settings()
        .nexus_api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
        .map(str::to_owned)
}

/// The game's domain on Nexus Mods, when it is one.
pub(crate) fn domain(plugin: &modwake_plugin::Plugin) -> Option<&str> {
    plugin
        .manifest
        .stores
        .nexus
        .as_deref()
        .filter(|domain| safe_token(domain))
}

/// The game's page on Nexus Mods.
pub fn game_url(plugin: &modwake_plugin::Plugin) -> Option<String> {
    Some(format!("https://www.nexusmods.com/{}", domain(plugin)?))
}

/// Whether the system opens `nxm://` links with this Modwake.
pub fn handles_links(state: &AppState) -> bool {
    use tauri_plugin_deep_link::DeepLinkExt;
    state.settings().handle_nxm
        && state
            .app
            .get()
            .is_some_and(|app| app.deep_link().is_registered("nxm").unwrap_or(false))
}

#[derive(Deserialize)]
struct Validate {
    #[serde(default)]
    name: String,
    #[serde(default)]
    is_premium: bool,
}

/// The Nexus Mods account of the saved API key, as `(name, premium)`.
pub fn account(state: &AppState) -> CommandResult<Option<(String, bool)>> {
    let Some(key) = state
        .settings()
        .nexus_api_key
        .clone()
        .filter(|key| !key.trim().is_empty())
    else {
        return Ok(None);
    };
    let user: Validate = get(key.trim(), &format!("{API}/users/validate.json"))?;
    Ok(Some((user.name, user.is_premium)))
}

/// Whether the account of an API key is Premium.
pub(crate) fn is_premium(key: &str) -> CommandResult<bool> {
    let user: Validate = get(key, &format!("{API}/users/validate.json"))?;
    Ok(user.is_premium)
}

/// Makes Windows open `nxm://` links with Modwake, or stops it.
pub fn register(state: &AppState, on: bool) -> CommandResult<()> {
    use tauri_plugin_deep_link::DeepLinkExt;
    let Some(app) = state.app.get() else {
        return Ok(());
    };
    let result = if on {
        app.deep_link().register("nxm")
    } else {
        app.deep_link().unregister("nxm")
    };
    result.map_err(|err| {
        eprintln!("nxm registration failed: {err}");
        CommandError::Message("Windows did not let Modwake handle Nexus Mods links.".into())
    })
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

/// Starts downloading an `nxm://` link. Problems show up in Downloads.
pub fn handle(state: &Arc<AppState>, url: &str) {
    let url = url.trim().trim_matches('"');
    if seen_recently(url) {
        return;
    }
    state.log(&format!(
        "nexus link received: {}",
        url.split('?').next().unwrap_or(url)
    ));
    if !state.settings().handle_nxm {
        state.notice(
            "warning",
            "Nexus Mods links are turned off in Modwake.",
            Some(("/settings/integrations", "Open Integrations")),
        );
        return;
    }
    if let Some(link) = crate::collections::parse(url) {
        if api_key(state).is_none() {
            state.notice(
                "error",
                "Add your Nexus Mods API key to download from here.",
                Some(("/settings/integrations", "Add API key")),
            );
        } else {
            crate::collections::open(state, link);
        }
        return;
    }
    let Some(link) = parse(url) else {
        state.log(&format!("nexus link not understood: {url}"));
        state.notice(
            "error",
            "Modwake could not read this Nexus Mods link.",
            None,
        );
        return;
    };
    let has_key = state
        .settings()
        .nexus_api_key
        .as_deref()
        .is_some_and(|key| !key.trim().is_empty());
    if !has_key {
        state.notice(
            "error",
            "Add your Nexus Mods API key to download from here.",
            Some(("/settings/integrations", "Add API key")),
        );
    }
    let plugin = state.plugins().into_iter().find(|plugin| {
        plugin
            .manifest
            .stores
            .nexus
            .as_deref()
            .is_some_and(|domain| domain.eq_ignore_ascii_case(&link.domain))
    });
    let game = plugin
        .as_ref()
        .map(|p| p.manifest.game.id.clone())
        .or_else(|| GameId::new(link.domain.clone()).ok())
        .unwrap_or_else(|| GameId::new("nexus").expect("valid id"));
    let job = downloads::begin(
        state,
        &game,
        DownloadKind::Mod,
        &format!("Nexus mod {}", link.mod_id),
        None,
    );
    let has_plugin = plugin.is_some();
    let collected = crate::collections::includes(state, &game, link.file_id);
    crate::collections::received(state, &game, link.file_id);
    if has_key && !collected {
        let text = if has_plugin {
            format!("Downloading mod {} from Nexus Mods.", link.mod_id)
        } else {
            format!(
                "No game in Modwake takes mods for \"{}\" from Nexus Mods.",
                link.domain
            )
        };
        state.notice(
            if has_plugin { "info" } else { "error" },
            &text,
            Some(("/downloads", "See downloads")),
        );
    }
    downloads::spawn(state, job, move |state, job, dir| {
        if !has_plugin {
            return Err(CommandError::Message(format!(
                "No game added to Modwake takes mods for \"{}\" from Nexus Mods.",
                link.domain
            )));
        }
        let result = run(state, &game, &link, job, dir);
        if let Err(err) = &result {
            // Downloads shows the failure to the user; the log keeps the details.
            state.log(&format!(
                "nexus download of mod {} failed: {err}",
                link.mod_id
            ));
        }
        crate::collections::installed_one(state, &game, link.file_id, result.is_ok());
        result
    });
}

pub(crate) fn run(
    state: &AppState,
    game: &GameId,
    link: &NxmLink,
    job: &str,
    dir: &std::path::Path,
) -> CommandResult<()> {
    let key = state
        .settings()
        .nexus_api_key
        .clone()
        .filter(|key| !key.trim().is_empty())
        .ok_or_else(|| {
            CommandError::Message("Add your Nexus Mods API key in Settings › Integrations.".into())
        })?;
    let key = key.trim().to_owned();
    let base = format!("{API}/games/{}/mods/{}", link.domain, link.mod_id);
    let info: ModInfo = get(&key, &format!("{base}.json"))?;
    let file: FileInfo = get(&key, &format!("{base}/files/{}.json", link.file_id))?;
    let title = if info.name.is_empty() {
        file.name.clone()
    } else {
        info.name.clone()
    };
    downloads::update(state, job, |item| item.name = title.clone());

    let mut url = format!("{base}/files/{}/download_link.json", link.file_id);
    if let (Some(k), Some(expires)) = (&link.key, &link.expires) {
        url.push_str(&format!("?key={k}&expires={expires}"));
    }
    let links: Vec<Link> = get(&key, &url)?;
    let download = links
        .into_iter()
        .map(|l| l.uri)
        .find(|uri| uri.starts_with("https://"))
        .ok_or_else(|| {
            CommandError::Message("Nexus Mods gave no download link for this file.".into())
        })?;

    let name = modwake_install::sanitize_name(if file.file_name.is_empty() {
        &title
    } else {
        &file.file_name
    });
    downloads::update(state, job, |item| {
        downloads::started(item);
        item.file_name = name.clone();
    });
    let path = dir.join(&name);
    downloads::download(state, job, &download, &path)?;
    downloads::update(state, job, |item| item.state = DownloadState::Installing);

    let remote = RemoteSource {
        provider: PROVIDER.into(),
        project_id: link.mod_id.to_string(),
        slug: String::new(),
        version_id: link.file_id.to_string(),
        version: file.version,
        title,
        author: info.author,
        description: info.summary,
        url: format!(
            "https://www.nexusmods.com/{}/mods/{}",
            link.domain, link.mod_id
        ),
        loader: None,
        game_versions: Vec::new(),
    };
    // A mod already installed from the same page is replaced: this is an update.
    // A collection may take several files from one page, which go together.
    let collected = crate::collections::includes(state, game, link.file_id);
    let replace = installed_from(
        state,
        game,
        &remote.project_id,
        collected.then_some(remote.version_id.as_str()),
    );
    install_download(
        state,
        game,
        &path,
        None,
        replace,
        PendingRemote {
            remote,
            icon: info.picture_url,
            dependencies: state.plugin(game).ok().and_then(|plugin| {
                crate::nexuscatalog::dependencies(state, &plugin, &link.mod_id.to_string()).ok()
            }),
        },
    )
}

/// The mod installed from a Nexus Mods page, if any; with `file`, only from
/// that file.
fn installed_from(
    state: &AppState,
    game: &GameId,
    mod_id: &str,
    file: Option<&str>,
) -> Option<i64> {
    crate::service::refresh_mods(state, game)
        .ok()?
        .into_iter()
        .find(|entry| {
            entry.origin.as_ref().is_some_and(|o| {
                o.provider == PROVIDER
                    && o.project_id == mod_id
                    && file.is_none_or(|file| o.version_id == file)
            })
        })
        .map(|entry| entry.id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_links() {
        let link =
            parse("nxm://Fallout4/mods/123/files/456?key=abc_D-1&expires=1700000000&user_id=9")
                .expect("link");
        assert_eq!(link.domain, "fallout4");
        assert_eq!((link.mod_id, link.file_id), (123, 456));
        assert_eq!(link.key.as_deref(), Some("abc_D-1"));
        assert_eq!(link.expires.as_deref(), Some("1700000000"));
        assert!(parse("nxm://fallout4/mods/x/files/1").is_none());
        assert!(parse("nxm://../mods/1/files/1").is_none());
        assert!(parse("https://fallout4/mods/1/files/1").is_none());
        let premium = parse("nxm://skyrimspecialedition/mods/1/files/2").expect("premium");
        assert_eq!(premium.key, None);
    }
}
