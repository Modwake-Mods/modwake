//! CurseForge install links (`curseforge://install?addonId=..&fileId=..`),
//! the "Install" button of the CurseForge website. Downloads need the user's
//! own CurseForge API key (Settings › Integrations). Authors can forbid
//! other apps from downloading their files; for those the website opens so
//! the user downloads the file and drops it on the game.

use std::sync::Arc;

use modwake_core::{Dependency, DependencyKind, DownloadKind, DownloadState, GameId};
use modwake_plugin::Plugin;
use serde::Deserialize;

use crate::{
    catalog::{agent, install_download, PendingRemote, USER_AGENT},
    downloads,
    filechoice::{self, Wanted},
    error::{CommandError, CommandResult},
    library::RemoteSource,
    state::AppState,
};

pub(crate) const API: &str = "https://api.curseforge.com/v1";
pub(crate) const PROVIDER: &str = "curseforge";
/// CurseForge class id of Minecraft modpacks.
pub(crate) const MODPACK_CLASS: u64 = 4471;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstallLink {
    pub addon_id: u64,
    /// Missing when the site's button means "the newest file".
    pub file_id: Option<u64>,
}

pub fn parse(url: &str) -> Option<InstallLink> {
    let lower = url.to_ascii_lowercase();
    let rest = lower.strip_prefix("curseforge://")?;
    let (path, query) = rest.split_once('?')?;
    if path.trim_end_matches('/') != "install" {
        return None;
    }
    let mut addon_id = None;
    let mut file_id = None;
    for pair in query.split('&') {
        match pair.split_once('=') {
            Some(("addonid", value)) => addon_id = value.parse().ok(),
            Some(("fileid", value)) => file_id = value.parse().ok(),
            _ => {}
        }
    }
    Some(InstallLink {
        addon_id: addon_id?,
        file_id,
    })
}

#[derive(Deserialize)]
pub(crate) struct Wrapped<T> {
    pub data: T,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ModInfo {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    name: String,
    #[serde(default)]
    slug: String,
    #[serde(default)]
    summary: String,
    game_id: u64,
    #[serde(default)]
    class_id: Option<u64>,
    #[serde(default)]
    logo: Option<Logo>,
    #[serde(default)]
    authors: Vec<Author>,
    #[serde(default)]
    links: Option<Links>,
}

#[derive(Deserialize)]
struct Logo {
    #[serde(default)]
    url: String,
}

#[derive(Deserialize)]
struct Author {
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Links {
    #[serde(default)]
    website_url: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileInfo {
    #[serde(default)]
    id: u64,
    #[serde(default)]
    mod_id: u64,
    #[serde(default)]
    is_server_pack: Option<bool>,
    #[serde(default)]
    hashes: Vec<FileHash>,
    #[serde(default)]
    display_name: String,
    #[serde(default)]
    file_name: String,
    download_url: Option<String>,
    #[serde(default)]
    file_length: Option<u64>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    dependencies: Vec<FileDependency>,
}

#[derive(Deserialize)]
struct FileHash {
    value: String,
    /// 1 is SHA-1, 2 is MD5.
    algo: u8,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileDependency {
    mod_id: u64,
    relation_type: u8,
}

/// Turns the relations of a file into dependencies with names.
fn relations(key: &str, file: &FileInfo) -> CommandResult<Vec<Dependency>> {
    let wanted: Vec<(u64, DependencyKind)> = file
        .dependencies
        .iter()
        .filter_map(|dep| {
            // 1 and 6 are inside the file; 4 is a tool for authors.
            let kind = match dep.relation_type {
                2 => DependencyKind::Optional,
                3 => DependencyKind::Required,
                5 => DependencyKind::Incompatible,
                _ => return None,
            };
            Some((dep.mod_id, kind))
        })
        .collect();
    let mut out = Vec::new();
    for (id, kind) in wanted {
        let info: Wrapped<ModInfo> = get(key, &format!("{API}/mods/{id}"))?;
        out.push(Dependency {
            provider: PROVIDER.into(),
            project_id: id.to_string(),
            url: info
                .data
                .links
                .and_then(|links| links.website_url)
                .filter(|url| url.starts_with("https://"))
                .unwrap_or_default(),
            name: info.data.name,
            kind,
            note: String::new(),
        });
    }
    Ok(out)
}

/// What an installed file needs.
pub fn dependencies(state: &AppState, project: &str, file: &str) -> CommandResult<Vec<Dependency>> {
    let key = require_key(state)?;
    let (project, file) = (number(project)?, number(file)?);
    let file: Wrapped<FileInfo> = get(&key, &format!("{API}/mods/{project}/files/{file}"))?;
    relations(&key, &file.data)
}

pub(crate) fn number(id: &str) -> CommandResult<u64> {
    id.parse().map_err(|_| CommandError::NoVersion)
}

pub(crate) fn require_key(state: &AppState) -> CommandResult<String> {
    api_key(state).ok_or_else(|| {
        CommandError::Message(
            "Add your CurseForge API key in Settings › Integrations.".into(),
        )
    })
}

/// What the user filtered by in Explore, and the mod to replace.
#[derive(Default)]
struct Filters {
    loader: Option<String>,
    version: Option<String>,
    replace: Option<i64>,
    /// Where a modpack goes: the instance in use, or a new one. `None`
    /// follows the game's settings, for links from the website.
    here: Option<bool>,
}

/// Downloads a project picked in Explore.
pub fn download(
    state: &Arc<AppState>,
    plugin: &Plugin,
    request: &crate::catalog::DownloadRequest,
) -> CommandResult<String> {
    let key = require_key(state)?;
    let link = InstallLink {
        addon_id: number(&request.project)?,
        file_id: request.version.as_deref().map(number).transpose()?,
    };
    let game = plugin.manifest.game.id.clone();
    let job = downloads::begin(state, &game, DownloadKind::Mod, &request.title, None);
    let filters = Filters {
        loader: request.loader.clone(),
        version: request.game_version.clone(),
        replace: request.replace,
        here: Some(request.here),
    };
    downloads::spawn(state, job.clone(), move |state, job, dir| {
        run(state, &key, link, &filters, job, dir)
    });
    Ok(job)
}

/// The newest file of a project that fits, as `(file id, name)`. `None` when
/// there is none, or Modwake cannot tell.
pub fn latest(
    state: &AppState,
    project: &str,
    wanted: &Wanted,
) -> CommandResult<Option<(String, String)>> {
    Ok(newest_file(&require_key(state)?, number(project)?, wanted)?
        .map(|file| (file.id.to_string(), file.display_name)))
}

pub(crate) fn get<T: for<'de> Deserialize<'de>>(key: &str, url: &str) -> CommandResult<T> {
    let response = agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .header("x-api-key", key)
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    read(response)
}

/// Asks for many things at once.
fn post<T: for<'de> Deserialize<'de>>(
    key: &str,
    url: &str,
    body: &serde_json::Value,
) -> CommandResult<T> {
    let response = agent()
        .post(url)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/json")
        .header("x-api-key", key)
        .config()
        .http_status_as_error(false)
        .build()
        .send_json(body)
        .map_err(|err| CommandError::Network(err.to_string()))?;
    read(response)
}

fn read<T: for<'de> Deserialize<'de>>(
    response: ureq::http::Response<ureq::Body>,
) -> CommandResult<T> {
    match response.status().as_u16() {
        200 => {}
        401 | 403 => {
            return Err(CommandError::Message(
                "CurseForge refused the API key. Check it in Settings › Integrations.".into(),
            ))
        }
        404 => {
            return Err(CommandError::Message(
                "CurseForge could not find this file. It may have been removed.".into(),
            ))
        }
        429 => {
            return Err(CommandError::Message(
                "CurseForge is limiting requests. Try again in a few minutes.".into(),
            ))
        }
        _ => {
            return Err(CommandError::Network(format!(
                "status {}",
                response.status()
            )))
        }
    }
    let mut response = response;
    response
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))
}

/// The game's name in CurseForge addresses. Plugins may write it as is;
/// Minecraft is the one id known by heart.
pub(crate) fn slug(plugin: &Plugin) -> Option<&str> {
    match plugin.manifest.stores.curseforge.as_deref()? {
        "432" => Some("minecraft"),
        id if id.bytes().all(|b| b.is_ascii_digit()) => None,
        slug if slug.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') => Some(slug),
        _ => None,
    }
}

/// The game's page on CurseForge.
pub fn game_url(plugin: &Plugin) -> Option<String> {
    Some(format!("https://www.curseforge.com/{}", slug(plugin)?))
}

/// Whether a project belongs to the plugin's game: by the game's id, or by
/// the game's name in the project's address.
fn takes(plugin: &Plugin, game_id: &str, website: Option<&str>) -> bool {
    if plugin.manifest.stores.curseforge.as_deref() == Some(game_id) {
        return true;
    }
    let game = website
        .and_then(|url| url.split_once("curseforge.com/"))
        .and_then(|(_, path)| path.split('/').next());
    game.is_some() && game == slug(plugin)
}

pub(crate) fn api_key(state: &AppState) -> Option<String> {
    state
        .settings()
        .curseforge_api_key
        .clone()
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty())
}

/// Whether the saved API key works: `None` without a key.
pub fn check_key(state: &AppState) -> CommandResult<Option<bool>> {
    let Some(key) = api_key(state) else {
        return Ok(None);
    };
    match get::<serde_json::Value>(&key, &format!("{API}/games?pageSize=1")) {
        Ok(_) => Ok(Some(true)),
        Err(CommandError::Message(_)) => Ok(Some(false)),
        Err(err) => Err(err),
    }
}

/// Makes Windows open `curseforge://` links with Modwake, or stops it.
pub fn register(state: &AppState, on: bool) -> CommandResult<()> {
    crate::links::register(state, "curseforge", on)
}

/// Starts downloading a `curseforge://install` link. Problems show up in
/// Downloads.
pub fn handle(state: &Arc<AppState>, url: &str) {
    if !state.settings().handle_curseforge {
        state.notice(
            "warning",
            "CurseForge links are turned off in Modwake.",
            Some(("/settings/integrations", "Open Integrations")),
        );
        return;
    }
    let Some(link) = parse(url) else {
        state.log(&format!("curseforge link not understood: {url}"));
        state.notice(
            "error",
            "Modwake could not read this CurseForge link.",
            None,
        );
        return;
    };
    let Some(key) = api_key(state) else {
        state.notice(
            "error",
            "Add your CurseForge API key to download from here.",
            Some(("/settings/integrations", "Add API key")),
        );
        return;
    };
    let job = downloads::begin(
        state,
        &GameId::new("curseforge").expect("valid id"),
        DownloadKind::Mod,
        &format!("CurseForge project {}", link.addon_id),
        None,
    );
    downloads::spawn(state, job, move |state, job, dir| {
        let result = run(state, &key, link, &Filters::default(), job, dir);
        if let Err(err) = &result {
            state.log(&format!(
                "curseforge download of {} failed: {err}",
                link.addon_id
            ));
        }
        result
    });
}

fn open_website(state: &AppState, url: &str) {
    use tauri_plugin_opener::OpenerExt;
    if !url.starts_with("https://") {
        return;
    }
    if let Some(app) = state.app.get() {
        let _ = app.opener().open_url(url, None::<&str>);
    }
}

/// CurseForge's number for a mod loader, used to filter files.
pub(crate) fn loader_type(loader: &str) -> Option<u8> {
    match loader {
        "forge" => Some(1),
        "fabric" => Some(4),
        "quilt" => Some(5),
        "neoforge" => Some(6),
        _ => None,
    }
}

/// The newest file of a project that fits. `None` when the user has to pick.
fn newest_file(key: &str, addon: u64, wanted: &Wanted) -> CommandResult<Option<FileInfo>> {
    let mut base = format!("{API}/mods/{addon}/files?pageSize=50");
    if let Some(version) = &wanted.version {
        let clean = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
        if version.chars().all(clean) {
            base.push_str(&format!("&gameVersion={version}"));
        }
    }
    let kinds: Vec<u8> = wanted.loaders.iter().filter_map(|l| loader_type(l)).collect();
    let mut urls: Vec<String> = kinds
        .iter()
        .map(|kind| format!("{base}&modLoaderType={kind}"))
        .collect();
    // Files without a loader, such as resource packs, only show up here.
    urls.push(base);
    for url in urls {
        let mut files: Vec<FileInfo> = get::<Wrapped<Vec<FileInfo>>>(key, &url)?.data;
        if let Some(index) = wanted.pick(&files, |file| file.game_versions.clone()) {
            return Ok(Some(files.swap_remove(index)));
        }
    }
    Ok(None)
}

/// One file of a modpack, with what is known of its project.
pub(crate) struct PackFile {
    pub file_name: String,
    /// `None` when the author only allows downloads from the website.
    pub url: Option<String>,
    pub sha1: Option<String>,
    pub size: u64,
    /// Folder of the game it goes to. `None` for kinds that have no place in
    /// an instance, such as worlds.
    pub folder: Option<&'static str>,
    pub remote: RemoteSource,
}

/// How many projects or files are asked for at once.
const BATCH: usize = 200;

/// Folder of the game each kind of Minecraft project goes to.
fn folder_of(class: Option<u64>, file_name: &str) -> Option<&'static str> {
    if file_name.to_ascii_lowercase().ends_with(".jar") {
        return Some("mods");
    }
    match class {
        Some(6) => Some("mods"),
        Some(12) => Some("resourcepacks"),
        Some(6552) => Some("shaderpacks"),
        _ => None,
    }
}

/// Whether a file's address is one of CurseForge's file servers.
fn is_file_server(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|rest| rest.split(['/', ':']).next())
        .is_some_and(|host| host.ends_with(".forgecdn.net"))
}

/// Looks up the `(project, file)` pairs a modpack lists. Returns them with
/// how many the site no longer has.
pub(crate) fn pack_files(
    state: &AppState,
    wanted: &[(u64, u64)],
) -> CommandResult<(Vec<PackFile>, usize)> {
    let key = require_key(state)?;
    let mut files: Vec<FileInfo> = Vec::new();
    for chunk in wanted.chunks(BATCH) {
        let ids: Vec<u64> = chunk.iter().map(|(_, file)| *file).collect();
        let body = serde_json::json!({ "fileIds": ids });
        files.extend(post::<Wrapped<Vec<FileInfo>>>(&key, &format!("{API}/mods/files"), &body)?.data);
    }
    let mut projects: std::collections::HashMap<u64, ModInfo> = Default::default();
    for chunk in wanted.chunks(BATCH) {
        let ids: Vec<u64> = chunk.iter().map(|(project, _)| *project).collect();
        let body = serde_json::json!({ "modIds": ids });
        let found = post::<Wrapped<Vec<ModInfo>>>(&key, &format!("{API}/mods"), &body)?.data;
        projects.extend(found.into_iter().map(|info| (info.id, info)));
    }
    let mut out = Vec::new();
    for (project, id) in wanted {
        let Some(file) = files.iter().find(|f| f.id == *id && f.mod_id == *project) else {
            continue;
        };
        let info = projects.get(project);
        out.push(PackFile {
            file_name: file.file_name.clone(),
            url: file.download_url.clone().filter(|url| is_file_server(url)),
            sha1: file
                .hashes
                .iter()
                .find(|hash| hash.algo == 1)
                .map(|hash| hash.value.to_ascii_lowercase()),
            size: file.file_length.unwrap_or_default(),
            folder: folder_of(info.and_then(|info| info.class_id), &file.file_name),
            remote: RemoteSource {
                provider: PROVIDER.into(),
                project_id: project.to_string(),
                slug: info.map(|info| info.slug.clone()).unwrap_or_default(),
                version_id: id.to_string(),
                version: file.display_name.clone(),
                title: info.map_or_else(|| file.display_name.clone(), |info| info.name.clone()),
                author: info
                    .and_then(|info| info.authors.first())
                    .map(|author| author.name.clone())
                    .unwrap_or_default(),
                description: info.map(|info| info.summary.clone()).unwrap_or_default(),
                url: info
                    .and_then(|info| info.links.as_ref())
                    .and_then(|links| links.website_url.clone())
                    .filter(|url| url.starts_with("https://"))
                    .unwrap_or_else(|| format!("https://www.curseforge.com/projects/{project}")),
                loader: None,
                game_versions: file.game_versions.clone(),
            },
        });
    }
    let missing = wanted.len() - out.len();
    Ok((out, missing))
}

/// The newest file of a modpack. A pack brings its own game version and
/// loader, so the instance in use does not matter.
fn newest_pack(key: &str, addon: u64) -> CommandResult<FileInfo> {
    get::<Wrapped<Vec<FileInfo>>>(key, &format!("{API}/mods/{addon}/files?pageSize=50"))?
        .data
        .into_iter()
        .filter(|file| file.is_server_pack != Some(true))
        .max_by_key(|file| file.id)
        .ok_or(CommandError::NoVersion)
}

fn run(
    state: &AppState,
    key: &str,
    link: InstallLink,
    filters: &Filters,
    job: &str,
    dir: &std::path::Path,
) -> CommandResult<()> {
    let info: Wrapped<ModInfo> = get(key, &format!("{API}/mods/{}", link.addon_id))?;
    let info = info.data;
    let game_id = info.game_id.to_string();
    let website = info
        .links
        .as_ref()
        .and_then(|links| links.website_url.clone());
    let plugin = state
        .plugins()
        .into_iter()
        .find(|plugin| takes(plugin, &game_id, website.as_deref()))
        .ok_or_else(|| {
            CommandError::Message(format!(
                "No game added to Modwake takes mods for CurseForge game {game_id}."
            ))
        })?;
    let game = plugin.manifest.game.id.clone();
    downloads::update(state, job, |item| {
        item.name = info.name.clone();
        item.game_id = game.clone();
    });
    let website =
        website.unwrap_or_else(|| format!("https://www.curseforge.com/projects/{}", link.addon_id));
    let settings = state.settings().clone();
    let modpack = info.class_id == Some(MODPACK_CLASS);
    let target = settings.game(&game).modpack_target;
    if modpack && filters.here.is_none() && target == modwake_storage::ModpackTarget::Ask {
        // The window asks where it goes, then downloads it.
        state.emit(
            "modpack-target",
            serde_json::json!({
                "gameId": game,
                "provider": PROVIDER,
                "projectId": link.addon_id.to_string(),
                "versionId": link.file_id.map(|id| id.to_string()),
                "title": info.name,
            }),
        );
        downloads::dismiss(state, job);
        return Ok(());
    }
    let here = filters
        .here
        .unwrap_or(target == modwake_storage::ModpackTarget::Current);
    let wanted = Wanted::new(
        state,
        &plugin,
        filters.loader.as_deref(),
        filters.version.as_deref(),
    );
    let replace = filters.replace.filter(|_| !modpack).or_else(|| {
        if modpack {
            return None;
        }
        let entries = crate::service::refresh_mods(state, &game).ok()?;
        let project = link.addon_id.to_string();
        entries
            .into_iter()
            .find(|entry| {
                entry
                    .origin
                    .as_ref()
                    .is_some_and(|o| o.provider == PROVIDER && o.project_id == project)
            })
            .map(|entry| entry.id)
    });
    let file = match link.file_id {
        Some(id) => {
            get::<Wrapped<FileInfo>>(key, &format!("{API}/mods/{}/files/{id}", link.addon_id))?.data
        }
        None if modpack => newest_pack(key, link.addon_id)?,
        None => match newest_file(key, link.addon_id, &wanted)? {
            Some(file) => file,
            None => {
                let project = link.addon_id.to_string();
                let about = (PROVIDER, project.as_str(), info.name.as_str());
                filechoice::ask(state, job, &game, about, &wanted, replace);
                return Ok(());
            }
        },
    };
    let file_id = file.id;
    let Some(download) = file
        .download_url
        .clone()
        .filter(|url| url.starts_with("https://"))
    else {
        open_website(state, &format!("{website}/files/{file_id}"));
        return Err(CommandError::Message(format!(
            "{} can only be downloaded from its website. Download it there and drop it on the game.",
            info.name
        )));
    };

    // CurseForge is Modwake's own integration: only its file servers, and
    // not when the user turned the network off for this game.
    if !is_file_server(&download) || !settings.permits(&game, "net") {
        return Err(CommandError::Network(format!("refused url {download}")));
    }
    let name = modwake_install::sanitize_name(if file.file_name.is_empty() {
        &info.name
    } else {
        &file.file_name
    });
    downloads::update(state, job, |item| {
        downloads::started(item);
        item.file_name = name.clone();
        item.total = file.file_length;
    });
    let path = dir.join(&name);
    downloads::download(state, job, &download, &path)?;
    // A modpack is a list of files to fetch, not a mod.
    if modpack {
        return crate::modpack::install_file(state, job, &game, &path, dir, here);
    }
    downloads::update(state, job, |item| item.state = DownloadState::Installing);

    // CurseForge lists loaders among the game versions ("Forge", "1.20.1").
    let loader = wanted.loader_of(&file.game_versions);
    let remote = RemoteSource {
        provider: PROVIDER.into(),
        project_id: link.addon_id.to_string(),
        slug: info.slug.clone(),
        version_id: file_id.to_string(),
        version: file.display_name.clone(),
        title: info.name.clone(),
        author: info
            .authors
            .first()
            .map(|a| a.name.clone())
            .unwrap_or_default(),
        description: info.summary.clone(),
        url: website,
        loader: loader.clone(),
        game_versions: file.game_versions.clone(),
    };
    let icon = info
        .logo
        .map(|logo| logo.url)
        .filter(|url| url.starts_with("https://"));
    install_download(
        state,
        &game,
        &path,
        loader.as_deref(),
        replace,
        PendingRemote {
            remote,
            icon,
            dependencies: relations(key, &file).ok(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_files_go_to_their_folder() {
        assert_eq!(folder_of(Some(6), "a.jar"), Some("mods"));
        assert_eq!(folder_of(None, "a.JAR"), Some("mods"));
        assert_eq!(folder_of(Some(12), "a.zip"), Some("resourcepacks"));
        assert_eq!(folder_of(Some(6552), "a.zip"), Some("shaderpacks"));
        assert_eq!(folder_of(Some(17), "world.zip"), None);
        assert!(is_file_server("https://edge.forgecdn.net/files/1/2/a.jar"));
        assert!(!is_file_server("https://edge.forgecdn.net.evil.com/a.jar"));
        assert!(!is_file_server("http://edge.forgecdn.net/a.jar"));
    }

    #[test]
    fn parses_install_links() {
        let link = parse("curseforge://install/?addonId=868745&fileId=10639908&source=cf_website")
            .expect("link");
        assert_eq!(
            link,
            InstallLink {
                addon_id: 868_745,
                file_id: Some(10_639_908)
            }
        );
        let newest =
            parse("curseforge://install/?addonId=508293&source=cf_website").expect("newest");
        assert_eq!(
            newest,
            InstallLink {
                addon_id: 508_293,
                file_id: None
            }
        );
        assert!(parse("curseforge://install?fileId=1").is_none());
        assert!(parse("curseforge://other?addonId=1&fileId=2").is_none());
        assert!(parse("https://install?addonId=1&fileId=2").is_none());
    }
}
