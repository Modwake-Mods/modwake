//! Online catalogs declared by plugins (`[[sources]]`) and the downloads made
//! from them. Modrinth is built in; any other site is described by the
//! plugin's catalog file and read by `apicatalog`. Every request goes to a
//! host the plugin lists under `permissions.net`, and the user can revoke it.

use std::{
    fs,
    io::Read,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use modwake_core::{
    CatalogCategory, CatalogDetail, CatalogImage, CatalogInfo, CatalogLink, CatalogMember,
    CatalogPage, CatalogProject, CatalogSite, CatalogUpdate, CatalogVersion, Dependency, DependencyKind,
    DownloadKind, DownloadState, GameId, InstallOutcome, InstallWaiting, ModEntry,
};
use modwake_plugin::{Plugin, SourceProvider};
use serde::Deserialize;

use crate::{
    apicatalog, collections,
    commands::mods::{finish_fomod, install_from},
    curseforge, curseforgecatalog, downloads,
    error::{CommandError, CommandResult},
    filechoice::{self, Wanted},
    library::{self, RemoteSource},
    nexuscatalog, service,
    state::AppState,
};

const API: &str = "https://api.modrinth.com/v2";
const PROVIDER: &str = "modrinth";
pub(crate) const USER_AGENT: &str = concat!("Modwake/", env!("CARGO_PKG_VERSION"));
const PAGE_LIMIT: u32 = 50;

pub(crate) fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .into()
}

fn net_error(err: ureq::Error) -> CommandError {
    CommandError::Network(err.to_string())
}

fn host_of(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("https://")?;
    Some(rest.split(['/', '?', '#']).next()?.split(':').next()?)
}

/// Fails unless the plugin may contact the host of `url`.
pub(crate) fn check_url(state: &AppState, plugin: &Plugin, url: &str) -> CommandResult<()> {
    let host = host_of(url).ok_or_else(|| CommandError::Network(format!("refused url {url}")))?;
    let denied = state.settings().denied(&plugin.manifest.game.id);
    plugin
        .sandbox(&[], &denied)
        .check_host(host)
        .map_err(|err| CommandError::Plugin(modwake_plugin::PluginError::Denied(err)))
}

fn modrinth(plugin: &Plugin) -> CommandResult<&modwake_plugin::SourceSection> {
    plugin
        .manifest
        .sources
        .iter()
        .find(|source| source.provider == SourceProvider::Modrinth)
        .ok_or(CommandError::NoSource)
}

/// A site the Explore tab can browse for a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Site {
    Modrinth,
    Api,
    Nexus,
    CurseForge,
}

impl Site {
    /// The provider id kept with mods installed from this site.
    pub fn provider(self, plugin: &Plugin) -> Option<String> {
        match self {
            Site::Modrinth => Some("modrinth".into()),
            Site::Api => apicatalog::provider(plugin).map(str::to_owned),
            Site::Nexus => Some("nexus".into()),
            Site::CurseForge => Some("curseforge".into()),
        }
    }
}

/// The sites of a game, in the order the plugin lists them. Nexus Mods and
/// CurseForge are built in: naming the game in `[stores]` is enough.
pub fn sites(plugin: &Plugin, settings: &modwake_storage::Settings) -> Vec<Site> {
    let mut sites: Vec<Site> = plugin
        .manifest
        .sources
        .iter()
        .map(|source| match source.provider {
            SourceProvider::Modrinth => Site::Modrinth,
            SourceProvider::Api => Site::Api,
            SourceProvider::Nexus => Site::Nexus,
        })
        .collect();
    if plugin.manifest.stores.nexus.is_some() && !sites.contains(&Site::Nexus) {
        sites.push(Site::Nexus);
    }
    if plugin.manifest.stores.curseforge.is_some() {
        sites.push(Site::CurseForge);
    }
    // The other sites check each address against the plugin's permissions.
    // These are Modwake's own integrations, but they go too when the user
    // turned the network off for this game.
    if !settings.permits(&plugin.manifest.game.id, "net") {
        sites.retain(|site| !matches!(site, Site::Nexus | Site::CurseForge));
    }
    sites
}

fn site_choice(plugin: &Plugin, site: Site) -> CatalogSite {
    let (id, name) = match site {
        Site::Modrinth => (PROVIDER, "Modrinth"),
        Site::Nexus => (nexuscatalog::PROVIDER, "Nexus Mods"),
        Site::CurseForge => (curseforge::PROVIDER, "CurseForge"),
        Site::Api => plugin
            .catalog
            .as_ref()
            .map_or(("api", "Catalog"), |spec| (&spec.id, &spec.name)),
    };
    let icon = (site == Site::Api).then(|| plugin.catalog_icon()).flatten();
    CatalogSite {
        id: id.to_owned(),
        name: name.to_owned(),
        icon: icon.map(|path| path.to_string_lossy().into_owned()),
    }
}

/// The site named `wanted`, or the first one of the game.
fn pick(state: &AppState, plugin: &Plugin, wanted: Option<&str>) -> CommandResult<Site> {
    let sites = sites(plugin, &state.settings());
    match wanted {
        Some(id) => sites
            .into_iter()
            .find(|site| site_choice(plugin, *site).id == id),
        None => sites.into_iter().next(),
    }
    .ok_or(CommandError::NoSource)
}

pub fn info(
    state: &AppState,
    plugin: &Plugin,
    provider: Option<&str>,
) -> CommandResult<CatalogInfo> {
    // A saved site may be gone from the plugin: the first one takes over.
    let mut site = pick(state, plugin, provider).or_else(|_| pick(state, plugin, None))?;
    // The user's usual site may have nothing for this game.
    if site == Site::CurseForge {
        let other = sites(plugin, &state.settings())
            .into_iter()
            .find(|other| *other != Site::CurseForge);
        if let Some(other) = other {
            if !curseforgecatalog::offered(state, plugin) {
                site = other;
            }
        }
    }
    let found = match site {
        Site::Api => apicatalog::info(plugin),
        Site::Nexus => nexuscatalog::info(state, plugin),
        Site::CurseForge => curseforgecatalog::info(state, plugin),
        Site::Modrinth => modrinth_info(plugin),
    };
    // A site that fails still shows up, with its error, so the user can read
    // it or change to another.
    let mut info = found.unwrap_or_else(|err| {
        state.log(&format!("catalog of {}: {err}", plugin.manifest.game.id));
        let site = site_choice(plugin, site);
        CatalogInfo {
            website: match site.id.as_str() {
                curseforge::PROVIDER => curseforge::game_url(plugin),
                nexuscatalog::PROVIDER => crate::nexus::game_url(plugin),
                _ => None,
            },
            id: site.id,
            provider: site.name,
            providers: Vec::new(),
            error: Some(err.user_message()),
            needs_key: false,
            project_types: Vec::new(),
            loaders: Vec::new(),
            sorts: Vec::new(),
            search_sort: None,
            game_versions: false,
        }
    });
    info.providers = sites(plugin, &state.settings())
        .into_iter()
        .map(|site| site_choice(plugin, site))
        .collect();
    Ok(info)
}

/// Sites of the game with nothing to browse, so the list leaves them out.
/// Asked apart from [`info`]: another site must not wait for this answer.
pub fn empty_sites(state: &AppState, plugin: &Plugin) -> Vec<String> {
    let listed = sites(plugin, &state.settings()).contains(&Site::CurseForge);
    if listed && !curseforgecatalog::offered(state, plugin) {
        vec![curseforge::PROVIDER.to_owned()]
    } else {
        Vec::new()
    }
}

fn modrinth_info(plugin: &Plugin) -> CommandResult<CatalogInfo> {
    let source = modrinth(plugin)?;
    let choice = |id: &str, name: &str| modwake_core::CatalogChoice {
        id: id.into(),
        name: name.into(),
    };
    Ok(CatalogInfo {
        id: PROVIDER.into(),
        provider: "Modrinth".into(),
        providers: Vec::new(),
        error: None,
        needs_key: false,
        website: None,
        project_types: source
            .project_types
            .iter()
            .map(|kind| choice(kind, &format!("{}s", title_case(kind))))
            .collect(),
        loaders: source.loaders.clone(),
        sorts: vec![
            choice("relevance", "Relevance"),
            choice("downloads", "Downloads"),
            choice("follows", "Followers"),
            choice("newest", "Newest"),
            choice("updated", "Recently updated"),
        ],
        search_sort: Some("relevance".into()),
        game_versions: true,
    })
}

/// `resourcepack` becomes `Resourcepack`.
fn title_case(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<Hit>,
    offset: u32,
    limit: u32,
    total_hits: u32,
}

#[derive(Deserialize)]
struct Hit {
    project_id: String,
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    author: String,
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    follows: u64,
    project_type: String,
    #[serde(default)]
    display_categories: Vec<String>,
    #[serde(default)]
    versions: Vec<String>,
    #[serde(default)]
    date_modified: String,
    #[serde(default)]
    date_created: String,
    featured_gallery: Option<String>,
    #[serde(default)]
    gallery: Vec<String>,
}

/// Search order, as Modrinth names it.
const SORTS: &[&str] = &["relevance", "downloads", "follows", "newest", "updated"];

pub struct SearchQuery {
    pub text: String,
    pub project_type: Option<String>,
    pub loader: Option<String>,
    pub game_version: Option<String>,
    pub categories: Vec<String>,
    pub sort: Option<String>,
    pub offset: u32,
    pub limit: u32,
}

fn safe_icon(url: Option<String>) -> Option<String> {
    url.filter(|url| url.starts_with("https://"))
}

fn project_url(kind: &str, slug: &str) -> String {
    format!("https://modrinth.com/{kind}/{slug}")
}

fn get_json<T: for<'de> Deserialize<'de>>(
    state: &AppState,
    plugin: &Plugin,
    url: &str,
) -> CommandResult<T> {
    check_url(state, plugin, url)?;
    agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(net_error)?
        .body_mut()
        .read_json()
        .map_err(net_error)
}

/// Modrinth ids and slugs: letters, digits, `-` and `_`.
fn check_id(id: &str) -> CommandResult<()> {
    if !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        Ok(())
    } else {
        Err(CommandError::NoVersion)
    }
}

pub fn search(
    state: &AppState,
    plugin: &Plugin,
    provider: Option<&str>,
    query: &SearchQuery,
) -> CommandResult<CatalogPage> {
    match pick(state, plugin, provider)? {
        Site::Api => return apicatalog::search(state, plugin, query),
        Site::Nexus => return nexuscatalog::search(state, plugin, query),
        Site::CurseForge => return curseforgecatalog::search(state, plugin, query),
        Site::Modrinth => {}
    }
    let source = modrinth(plugin)?;
    check_url(state, plugin, API)?;
    let mut facets: Vec<Vec<String>> = Vec::new();
    match &query.project_type {
        Some(kind) => facets.push(vec![format!("project_type:{kind}")]),
        None if !source.project_types.is_empty() => facets.push(
            source
                .project_types
                .iter()
                .map(|kind| format!("project_type:{kind}"))
                .collect(),
        ),
        None => {}
    }
    if let Some(loader) = &query.loader {
        facets.push(vec![format!("categories:{loader}")]);
    }
    if let Some(version) = query.game_version.as_ref().filter(|v| !v.is_empty()) {
        facets.push(vec![format!("versions:{version}")]);
    }
    // Every picked category must match.
    for category in &query.categories {
        facets.push(vec![format!("categories:{category}")]);
    }
    let facets =
        serde_json::to_string(&facets).map_err(|err| CommandError::Internal(err.to_string()))?;
    let limit = query.limit.clamp(1, PAGE_LIMIT);
    let sort = query
        .sort
        .as_deref()
        .filter(|sort| SORTS.contains(sort))
        .unwrap_or(if query.text.trim().is_empty() {
            "downloads"
        } else {
            "relevance"
        });
    let response: SearchResponse = agent()
        .get(format!("{API}/search"))
        .header("User-Agent", USER_AGENT)
        .query("query", &query.text)
        .query("facets", &facets)
        .query("index", sort)
        .query("offset", query.offset.to_string())
        .query("limit", limit.to_string())
        .call()
        .map_err(net_error)?
        .body_mut()
        .read_json()
        .map_err(net_error)?;
    Ok(CatalogPage {
        projects: response
            .hits
            .into_iter()
            .map(|hit| CatalogProject {
                url: project_url(&hit.project_type, &hit.slug),
                id: hit.project_id,
                slug: hit.slug,
                title: hit.title,
                description: hit.description,
                author: hit.author,
                icon: safe_icon(hit.icon_url),
                downloads: hit.downloads,
                project_type: hit.project_type,
                categories: hit.display_categories,
                follows: hit.follows,
                updated: hit.date_modified,
                game_versions: hit.versions,
                image: safe_icon(hit.featured_gallery)
                    .or_else(|| safe_icon(hit.gallery.into_iter().next())),
                created: hit.date_created,
                size: None,
                avatar: None,
            })
            .collect(),
        total: response.total_hits,
        offset: response.offset,
        limit: response.limit,
    })
}

#[derive(Deserialize)]
struct GameVersionTag {
    version: String,
    version_type: String,
}

/// Release versions of the game, newest first, for the version filter.
pub fn game_versions(
    state: &AppState,
    plugin: &Plugin,
    provider: Option<&str>,
) -> CommandResult<Vec<String>> {
    match pick(state, plugin, provider)? {
        Site::Modrinth => {}
        Site::CurseForge => return curseforgecatalog::game_versions(state, plugin),
        Site::Api | Site::Nexus => return Ok(Vec::new()),
    }
    modrinth(plugin)?;
    let tags: Vec<GameVersionTag> = get_json(state, plugin, &format!("{API}/tag/game_version"))?;
    Ok(tags
        .into_iter()
        .filter(|tag| tag.version_type == "release")
        .map(|tag| tag.version)
        .collect())
}

#[derive(Deserialize)]
struct CategoryTag {
    name: String,
    project_type: String,
    #[serde(default)]
    header: String,
}

/// Categories of one project type, without loaders (they have their own filter).
pub fn categories(
    state: &AppState,
    plugin: &Plugin,
    provider: Option<&str>,
    project_type: &str,
) -> CommandResult<Vec<CatalogCategory>> {
    match pick(state, plugin, provider)? {
        Site::Api => return apicatalog::categories(state, plugin, project_type),
        Site::Nexus => return nexuscatalog::categories(state, plugin),
        Site::CurseForge => return curseforgecatalog::categories(state, plugin, project_type),
        Site::Modrinth => {}
    }
    let source = modrinth(plugin)?;
    let tags: Vec<CategoryTag> = get_json(state, plugin, &format!("{API}/tag/category"))?;
    Ok(tags
        .into_iter()
        .filter(|tag| tag.project_type == project_type && !source.loaders.contains(&tag.name))
        .map(|tag| CatalogCategory {
            label: title_case(&tag.name.replace('-', " ")),
            name: tag.name,
            header: tag.header,
        })
        .collect())
}

#[derive(Deserialize)]
struct Project {
    id: String,
    slug: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    body: String,
    icon_url: Option<String>,
    #[serde(default)]
    downloads: u64,
    #[serde(default)]
    followers: u64,
    project_type: String,
    #[serde(default)]
    categories: Vec<String>,
    #[serde(default)]
    additional_categories: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    published: String,
    #[serde(default)]
    updated: String,
    license: Option<License>,
    issues_url: Option<String>,
    source_url: Option<String>,
    wiki_url: Option<String>,
    discord_url: Option<String>,
    #[serde(default)]
    donation_urls: Vec<Donation>,
    #[serde(default)]
    gallery: Vec<GalleryImage>,
    #[serde(default)]
    client_side: String,
    #[serde(default)]
    server_side: String,
}

#[derive(Deserialize)]
struct License {
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct Donation {
    platform: String,
    url: String,
}

#[derive(Deserialize)]
struct GalleryImage {
    url: String,
    title: Option<String>,
    description: Option<String>,
    #[serde(default)]
    ordering: i64,
}

#[derive(Deserialize)]
struct Member {
    role: String,
    user: MemberUser,
}

#[derive(Deserialize)]
struct MemberUser {
    username: String,
    avatar_url: Option<String>,
}

fn fetch_project(state: &AppState, plugin: &Plugin, id: &str) -> CommandResult<Project> {
    check_id(id)?;
    get_json(state, plugin, &format!("{API}/project/{id}"))
}

fn fetch_members(state: &AppState, plugin: &Plugin, id: &str) -> Vec<CatalogMember> {
    get_json::<Vec<Member>>(state, plugin, &format!("{API}/project/{id}/members"))
        .unwrap_or_default()
        .into_iter()
        .map(|member| CatalogMember {
            name: member.user.username,
            role: member.role,
            avatar: safe_icon(member.user.avatar_url),
        })
        .collect()
}

fn owner(members: &[CatalogMember]) -> String {
    members
        .iter()
        .find(|m| m.role.eq_ignore_ascii_case("owner"))
        .or_else(|| members.first())
        .map(|m| m.name.clone())
        .unwrap_or_default()
}

/// The full page of a project: description, gallery, links and team.
pub fn project(
    state: &AppState,
    plugin: &Plugin,
    provider: Option<&str>,
    id: &str,
) -> CommandResult<CatalogDetail> {
    match pick(state, plugin, provider)? {
        Site::Api => return apicatalog::project(state, plugin, id),
        Site::Nexus => return nexuscatalog::project(state, plugin, id),
        Site::CurseForge => return curseforgecatalog::project(state, plugin, id),
        Site::Modrinth => {}
    }
    modrinth(plugin)?;
    let project = fetch_project(state, plugin, id)?;
    let members = fetch_members(state, plugin, &project.id);
    let web =
        |url: Option<String>| url.filter(|u| u.starts_with("https://") || u.starts_with("http://"));
    let mut links = Vec::new();
    for (label, url) in [
        ("Issues", project.issues_url),
        ("Source", project.source_url),
        ("Wiki", project.wiki_url),
        ("Discord", project.discord_url),
    ] {
        if let Some(url) = web(url) {
            links.push(CatalogLink {
                label: label.into(),
                url,
            });
        }
    }
    for donation in project.donation_urls {
        if let Some(url) = web(Some(donation.url)) {
            links.push(CatalogLink {
                label: format!("Donate ({})", donation.platform),
                url,
            });
        }
    }
    let mut gallery = project.gallery;
    gallery.sort_by_key(|image| image.ordering);
    let mut categories = project.categories;
    categories.extend(project.additional_categories);
    Ok(CatalogDetail {
        project: CatalogProject {
            url: project_url(&project.project_type, &project.slug),
            author: owner(&members),
            id: project.id,
            slug: project.slug,
            title: project.title,
            description: project.description,
            icon: safe_icon(project.icon_url),
            downloads: project.downloads,
            project_type: project.project_type,
            categories,
            follows: project.followers,
            updated: project.updated,
            game_versions: project.game_versions,
            image: safe_icon(gallery.first().map(|image| image.url.clone())),
            created: project.published.clone(),
            size: None,
            avatar: None,
        },
        body: project.body,
        gallery: gallery
            .into_iter()
            .filter(|image| image.url.starts_with("https://"))
            .map(|image| CatalogImage {
                url: image.url,
                title: image.title,
                description: image.description,
            })
            .collect(),
        links,
        members,
        license: project
            .license
            .map(|l| if l.name.is_empty() { l.id } else { l.name }),
        loaders: project.loaders,
        published: project.published,
        client_side: project.client_side,
        server_side: project.server_side,
    })
}

#[derive(Deserialize)]
struct Version {
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_number: String,
    changelog: Option<String>,
    #[serde(default)]
    game_versions: Vec<String>,
    #[serde(default)]
    loaders: Vec<String>,
    #[serde(default)]
    version_type: String,
    #[serde(default)]
    date_published: String,
    #[serde(default)]
    downloads: u64,
    project_id: String,
    files: Vec<VersionFile>,
    #[serde(default)]
    dependencies: Vec<VersionDependency>,
}

#[derive(Deserialize)]
struct VersionDependency {
    project_id: Option<String>,
    #[serde(default)]
    dependency_type: String,
}

/// What a version needs, with the names of the projects.
fn dependencies_of(
    state: &AppState,
    plugin: &Plugin,
    version: &Version,
) -> CommandResult<Vec<Dependency>> {
    let wanted: Vec<(&str, DependencyKind)> = version
        .dependencies
        .iter()
        .filter_map(|dep| {
            let kind = match dep.dependency_type.as_str() {
                "required" => DependencyKind::Required,
                "optional" => DependencyKind::Optional,
                "incompatible" => DependencyKind::Incompatible,
                // Embedded ones are inside the file.
                _ => return None,
            };
            let id = dep.project_id.as_deref()?;
            check_id(id).ok().map(|()| (id, kind))
        })
        .collect();
    if wanted.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<&str> = wanted.iter().map(|(id, _)| *id).collect();
    let url = format!(
        "{API}/projects?ids=%5B{}%5D",
        ids.iter()
            .map(|id| format!("%22{id}%22"))
            .collect::<Vec<_>>()
            .join(",")
    );
    let projects: Vec<Project> = get_json(state, plugin, &url)?;
    Ok(wanted
        .into_iter()
        .filter_map(|(id, kind)| {
            let project = projects.iter().find(|p| p.id == id)?;
            Some(Dependency {
                provider: PROVIDER.into(),
                project_id: id.to_owned(),
                name: project.title.clone(),
                url: project_url(&project.project_type, &project.slug),
                kind,
                note: String::new(),
            })
        })
        .collect())
}

/// What an installed mod needs, asked to the site it came from. `None` when
/// that site cannot say.
pub fn dependencies(
    state: &AppState,
    plugin: &Plugin,
    remote: &RemoteSource,
) -> CommandResult<Option<Vec<Dependency>>> {
    let provider = Some(remote.provider.as_str());
    let Ok(site) = pick(state, plugin, provider) else {
        return Ok(None);
    };
    match site {
        Site::Nexus => nexuscatalog::dependencies(state, plugin, &remote.project_id).map(Some),
        Site::CurseForge => {
            curseforge::dependencies(state, &remote.project_id, &remote.version_id).map(Some)
        }
        Site::Api => apicatalog::dependencies(state, plugin, &remote.project_id),
        Site::Modrinth => {
            check_id(&remote.version_id)?;
            let version: Version = get_json(
                state,
                plugin,
                &format!("{API}/version/{}", remote.version_id),
            )?;
            dependencies_of(state, plugin, &version).map(Some)
        }
    }
}

#[derive(Deserialize)]
struct VersionFile {
    url: String,
    filename: String,
    #[serde(default)]
    primary: bool,
    size: Option<u64>,
}

impl Version {
    fn primary_file(&self) -> Option<&VersionFile> {
        self.files
            .iter()
            .find(|f| f.primary)
            .or_else(|| self.files.first())
    }
}

/// Versions of a project, newest first, optionally only those for a loader
/// and game version.
fn fetch_versions(
    state: &AppState,
    plugin: &Plugin,
    project: &str,
    loader: Option<&str>,
    game_version: Option<&str>,
) -> CommandResult<Vec<Version>> {
    check_id(project)?;
    check_url(state, plugin, API)?;
    let mut request = agent()
        .get(format!("{API}/project/{project}/version"))
        .header("User-Agent", USER_AGENT);
    if let Some(loader) = loader {
        request = request.query("loaders", serde_json::json!([loader]).to_string());
    }
    if let Some(version) = game_version.filter(|v| !v.is_empty()) {
        request = request.query("game_versions", serde_json::json!([version]).to_string());
    }
    request
        .call()
        .map_err(net_error)?
        .body_mut()
        .read_json()
        .map_err(net_error)
}

/// The newest version of a project for a loader and any of the game
/// versions, as `(version id, version number)`. Plugins without the catalog
/// or its network permission get `None`.
pub fn latest_version(
    state: &AppState,
    plugin: &Plugin,
    project: &str,
    loader: Option<&str>,
    game_versions: &[String],
) -> CommandResult<Option<(String, String)>> {
    if modrinth(plugin).is_err() {
        return Ok(None);
    }
    check_id(project)?;
    check_url(state, plugin, API)?;
    let mut request = agent()
        .get(format!("{API}/project/{project}/version"))
        .header("User-Agent", USER_AGENT);
    if let Some(loader) = loader {
        request = request.query("loaders", serde_json::json!([loader]).to_string());
    }
    if !game_versions.is_empty() {
        request = request.query(
            "game_versions",
            serde_json::json!(game_versions).to_string(),
        );
    }
    let versions: Vec<Version> = request
        .call()
        .map_err(net_error)?
        .body_mut()
        .read_json()
        .map_err(net_error)?;
    Ok(versions
        .into_iter()
        .next()
        .map(|v| (v.id, v.version_number)))
}

pub fn versions(
    state: &AppState,
    plugin: &Plugin,
    provider: Option<&str>,
    project: &str,
    loader: Option<&str>,
    game_version: Option<&str>,
) -> CommandResult<Vec<CatalogVersion>> {
    match pick(state, plugin, provider)? {
        Site::Api => return apicatalog::versions(state, plugin, project),
        Site::Nexus => return nexuscatalog::versions(state, plugin, project),
        Site::CurseForge => {
            return curseforgecatalog::versions(state, project, loader, game_version)
        }
        Site::Modrinth => {}
    }
    modrinth(plugin)?;
    Ok(
        fetch_versions(state, plugin, project, loader, game_version)?
            .into_iter()
            .map(|version| {
                let file = version.primary_file();
                CatalogVersion {
                    file_name: file.map(|f| f.filename.clone()),
                    size: file.and_then(|f| f.size),
                    id: version.id,
                    name: version.name,
                    version_number: version.version_number,
                    changelog: version.changelog.unwrap_or_default(),
                    game_versions: version.game_versions,
                    loaders: version.loaders,
                    version_type: version.version_type,
                    published: version.date_published,
                    downloads: version.downloads,
                }
            })
            .collect(),
    )
}

/// Installed mods from this catalog that have a newer version for the same
/// loader (and the given game version, when set).
pub fn updates(
    state: &AppState,
    plugin: &Plugin,
    game: &GameId,
    provider: Option<&str>,
    game_version: Option<&str>,
) -> CommandResult<Vec<CatalogUpdate>> {
    let site = pick(state, plugin, provider)?;
    // Asking these mod by mod would use up the user's requests: the
    // background check already does it every few hours.
    if matches!(site, Site::Nexus | Site::CurseForge) {
        return Ok(Vec::new());
    }
    let provider = site_choice(plugin, site).id;
    let mods_dir = state.dirs.mods_dir(game);
    let mut out = Vec::new();
    for entry in service::refresh_mods(state, game)? {
        let Some(remote) = library::read_source(&mods_dir.join(&entry.folder)).remote else {
            continue;
        };
        if remote.provider != provider {
            continue;
        }
        let latest = if provider == PROVIDER {
            let versions = game_version
                .filter(|version| !version.is_empty())
                .map_or_else(|| remote.game_versions.clone(), |version| vec![version.to_owned()]);
            latest_version(
                state,
                plugin,
                &remote.project_id,
                remote.loader.as_deref(),
                &versions,
            )
            .ok()
            .flatten()
        } else {
            apicatalog::latest_version(state, plugin, &remote.project_id)
                .ok()
                .flatten()
        };
        if let Some((version_id, version)) = latest.filter(|(id, _)| *id != remote.version_id) {
            out.push(CatalogUpdate {
                mod_id: entry.id,
                project_id: remote.project_id,
                version_id,
                version,
            });
        }
    }
    Ok(out)
}

pub struct DownloadRequest {
    pub game: GameId,
    /// Site the project is on. `None`: the game's first one.
    pub provider: Option<String>,
    pub project: String,
    pub title: String,
    pub loader: Option<String>,
    pub game_version: Option<String>,
    /// A specific version; otherwise the newest that fits the filters.
    pub version: Option<String>,
    /// Mod replaced by the download (reinstall or update).
    pub replace: Option<i64>,
    /// A modpack goes into the instance in use instead of a new one.
    pub here: bool,
}

/// Starts downloading a project in the background. Progress arrives as
/// `downloads` events; the mod is installed and enabled when done. Returns
/// the download's id, or `None` when the site only allows downloads from its
/// own page, which was opened instead.
pub fn start_download(
    state: &Arc<AppState>,
    request: DownloadRequest,
) -> CommandResult<Option<String>> {
    let plugin = &state.plugin(&request.game)?;
    let site = pick(state, plugin, request.provider.as_deref())?;
    if site == Site::Nexus {
        return nexuscatalog::download(state, plugin, &request);
    }
    if site == Site::CurseForge {
        return curseforge::download(state, plugin, &request).map(Some);
    }
    let api = site == Site::Api;
    let id = downloads::begin(
        state,
        &request.game,
        DownloadKind::Mod,
        &request.title,
        None,
    );
    downloads::spawn(state, id.clone(), move |state, job, dir| {
        if api {
            apicatalog::run_download(state, job, dir, &request)
        } else {
            run_download(state, job, dir, &request)
        }
    });
    Ok(Some(id))
}

/// The newest version that fits. `None` when the user has to pick.
fn newest_version(
    state: &AppState,
    plugin: &Plugin,
    request: &DownloadRequest,
    wanted: &Wanted,
) -> CommandResult<Option<Version>> {
    let mut versions = fetch_versions(state, plugin, &request.project, None, None)?;
    // A modpack brings its own loader and game version.
    let modpack = versions.first().is_some_and(|version| {
        version
            .primary_file()
            .is_some_and(|file| file.filename.to_ascii_lowercase().ends_with(".mrpack"))
    });
    let index = if modpack {
        Some(0)
    } else {
        wanted.pick(&versions, |version| {
            version.loaders.iter().chain(&version.game_versions).cloned().collect()
        })
    };
    Ok(index.map(|index| versions.swap_remove(index)))
}

fn run_download(
    state: &AppState,
    job: &str,
    dir: &Path,
    request: &DownloadRequest,
) -> CommandResult<()> {
    let plugin = &state.plugin(&request.game)?;
    let wanted = Wanted::new(
        state,
        plugin,
        request.loader.as_deref(),
        request.game_version.as_deref(),
    );
    let version = match &request.version {
        Some(id) => {
            check_id(id)?;
            get_json::<Version>(state, plugin, &format!("{API}/version/{id}"))?
        }
        None => match newest_version(state, plugin, request, &wanted)? {
            Some(version) => version,
            None => {
                let about = (PROVIDER, request.project.as_str(), request.title.as_str());
                filechoice::ask(state, job, &request.game, about, &wanted, request.replace);
                return Ok(());
            }
        },
    };
    let file = version.primary_file().ok_or(CommandError::NoVersion)?;
    check_url(state, plugin, &file.url)?;
    let name = modwake_install::sanitize_name(&file.filename);
    downloads::update(state, job, |item| {
        downloads::started(item);
        item.file_name = name.clone();
        item.total = file.size;
    });
    let path = dir.join(&name);
    downloads::download(state, job, &file.url, &path)?;
    // A modpack is a list of files to fetch, not a mod: it gets its own instance.
    if name.to_ascii_lowercase().ends_with(".mrpack") {
        return crate::modpack::install_file(state, job, &request.game, &path, dir, request.here);
    }

    // Metadata the file itself may not have: name, author, icon.
    let project = fetch_project(state, plugin, &version.project_id).ok();
    let members = project
        .as_ref()
        .map(|p| fetch_members(state, plugin, &p.id))
        .unwrap_or_default();

    let loader = wanted
        .loader_of(&version.loaders)
        .or_else(|| version.loaders.first().cloned());
    let dependencies = dependencies_of(state, plugin, &version).ok();
    let remote = RemoteSource {
        provider: PROVIDER.into(),
        project_id: version.project_id.clone(),
        slug: project.as_ref().map(|p| p.slug.clone()).unwrap_or_default(),
        version_id: version.id.clone(),
        version: version.version_number.clone(),
        title: project
            .as_ref()
            .map_or_else(|| request.title.clone(), |p| p.title.clone()),
        author: owner(&members),
        description: project
            .as_ref()
            .map(|p| p.description.clone())
            .unwrap_or_default(),
        url: project
            .as_ref()
            .map(|p| project_url(&p.project_type, &p.slug))
            .unwrap_or_default(),
        loader: loader.clone(),
        game_versions: version.game_versions.clone(),
    };
    let icon = project.and_then(|p| safe_icon(p.icon_url));
    if let Some(url) = &icon {
        check_url(state, plugin, url)?;
    }
    downloads::update(state, job, |item| item.state = DownloadState::Installing);
    // The loader the version was made for decides the mod type.
    install_download(
        state,
        &request.game,
        &path,
        loader.as_deref(),
        request.replace,
        PendingRemote {
            remote,
            icon,
            dependencies,
        },
    )
}

/// Opens a `modrinth://mod/<slug>` link: the project is downloaded into the
/// first game whose plugin searches Modrinth for its kind of project. Mods
/// get the version that fits the instance in use; modpacks get a new one.
pub fn handle_link(state: &Arc<AppState>, url: &str) {
    let rest = url.splitn(2, "://").nth(1).unwrap_or_default();
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let parts: Vec<&str> = rest.trim_matches('/').split('/').collect();
    // `modrinth://mod/<slug>`, `modrinth://modpack/<slug>` or `modrinth://<slug>`.
    let Some(slug) = parts
        .get(1)
        .or_else(|| parts.first())
        .map(|s| s.to_string())
    else {
        state.notice("error", "Modwake could not read this Modrinth link.", None);
        return;
    };
    if check_id(&slug).is_err() {
        state.notice("error", "Modwake could not read this Modrinth link.", None);
        return;
    }
    let state = Arc::clone(state);
    thread::spawn(move || {
        if let Err(err) = open_link(&state, &slug) {
            state.notice(
                "error",
                &err.user_message(),
                Some(("/downloads", "See downloads")),
            );
        }
    });
}

fn open_link(state: &Arc<AppState>, slug: &str) -> CommandResult<()> {
    let mut last_error = None;
    for plugin in state.plugins() {
        let Ok(source) = modrinth(&plugin) else {
            continue;
        };
        let project = match fetch_project(state, &plugin, slug) {
            Ok(project) => project,
            Err(err) => {
                last_error = Some(err);
                continue;
            }
        };
        let modpack = project.project_type == "modpack";
        let fits = if modpack {
            plugin.manifest.instances.is_some()
        } else {
            source.project_types.is_empty() || source.project_types.contains(&project.project_type)
        };
        if !fits {
            continue;
        }
        let game = plugin.manifest.game.id.clone();
        let settings = state.settings().clone();
        let instance = crate::instances::active(&plugin, &settings);
        let (loader, game_version) = if modpack {
            (None, None)
        } else {
            let loader = instance
                .as_ref()
                .and_then(|i| i.loader.clone())
                .filter(|loader| project.loaders.contains(loader));
            let version = instance
                .as_ref()
                .and_then(|i| i.version.clone())
                .filter(|version| project.game_versions.contains(version));
            (loader, version)
        };
        let replace = if modpack {
            None
        } else {
            service::refresh_mods(state, &game)?
                .into_iter()
                .find(|entry| {
                    entry
                        .origin
                        .as_ref()
                        .is_some_and(|o| o.provider == PROVIDER && o.project_id == project.id)
                })
                .map(|entry| entry.id)
        };
        let title = project.title.clone();
        let target = settings.game(&game).modpack_target;
        if modpack && target == modwake_storage::ModpackTarget::Ask {
            // The window asks where it goes, then downloads it.
            state.emit(
                "modpack-target",
                serde_json::json!({ "gameId": game, "projectId": project.id, "title": title }),
            );
            return Ok(());
        }
        start_download(
            state,
            DownloadRequest {
                game: game.clone(),
                provider: Some(PROVIDER.into()),
                project: project.id.clone(),
                title: title.clone(),
                loader,
                game_version,
                version: None,
                replace,
                here: modpack && target == modwake_storage::ModpackTarget::Current,
            },
        )?;
        state.notice(
            "info",
            &format!("Downloading {title} into {}.", plugin.manifest.game.name),
            Some(("/downloads", "See downloads")),
        );
        return Ok(());
    }
    Err(last_error.unwrap_or_else(|| {
        CommandError::Message(
            "No game added to Modwake takes this kind of Modrinth project.".into(),
        )
    }))
}

/// Catalog metadata of a download, written to the mod once it is installed.
pub struct PendingRemote {
    pub remote: RemoteSource,
    /// https URL of the mod's picture, kept as its icon.
    pub icon: Option<String>,
    /// `None` when the site did not answer; it is asked again later.
    pub dependencies: Option<Vec<Dependency>>,
}

/// Installs a downloaded file. When it needs the user's answers (a FOMOD
/// installer, or several mod types), the window gets an `install-waiting`
/// event and the metadata waits for the answer.
pub fn install_download(
    state: &AppState,
    game: &GameId,
    path: &Path,
    prefer: Option<&str>,
    replace: Option<i64>,
    pending: PendingRemote,
) -> CommandResult<()> {
    // Installing waits for a running deployment of the same game.
    let started = Instant::now();
    while state.deploys.is_busy(game) && started.elapsed() < Duration::from_secs(600) {
        thread::sleep(Duration::from_millis(200));
    }
    let replace = match replace {
        Some(id) => Some(
            service::refresh_mods(state, game)?
                .into_iter()
                .find(|entry| entry.id == id)
                .ok_or(CommandError::UnknownMod)?
                .folder,
        ),
        None => None,
    };
    let replacing = replace.is_some();
    match install_from(state, game, path, prefer, replace)? {
        InstallOutcome::Installed { entry } => attach(state, game, &entry, &pending, !replacing),
        outcome => {
            let session = match &outcome {
                InstallOutcome::Fomod { wizard } => wizard.session.clone(),
                InstallOutcome::ChooseType { session, .. } => session.clone(),
                InstallOutcome::Installed { .. } => unreachable!(),
            };
            // A collection brings its authors' choices.
            let choices = match &outcome {
                InstallOutcome::Fomod { wizard } if pending.remote.provider == "nexus" => {
                    collections::fomod_choices(state, game, &pending.remote.version_id, wizard)
                }
                _ => None,
            };
            state
                .pending_remote()
                .insert(session.clone(), (pending, !replacing));
            if let Some(choices) = choices {
                return finish_fomod(state, session, choices).map(|_| ());
            }
            state.emit(
                "install-waiting",
                InstallWaiting {
                    game_id: game.clone(),
                    outcome,
                },
            );
            Ok(())
        }
    }
}

/// Writes catalog metadata waiting for a finished wizard into its mod.
pub fn finish_session(state: &AppState, session: &str, entry: &ModEntry) -> CommandResult<()> {
    let Some((pending, enable)) = state.pending_remote().remove(session) else {
        return Ok(());
    };
    let game = state
        .plugins()
        .into_iter()
        .map(|p| p.manifest.game.id.clone())
        .find(|id| state.dirs.mods_dir(id).join(&entry.folder).is_dir())
        .ok_or(CommandError::UnknownMod)?;
    attach(state, &game, entry, &pending, enable)
}

fn attach(
    state: &AppState,
    game: &GameId,
    entry: &ModEntry,
    pending: &PendingRemote,
    enable: bool,
) -> CommandResult<()> {
    let mod_dir = state.dirs.mods_dir(game).join(&entry.folder);
    let mut source = library::read_source(&mod_dir);
    source.remote = Some(pending.remote.clone());
    source.dependencies.clone_from(&pending.dependencies);
    library::write_source(&mod_dir, &source)?;
    if let Some(icon) = &pending.icon {
        if let Err(err) = save_icon(icon, &mod_dir) {
            eprintln!("mod icon not saved: {err}");
        }
    }
    if entry.blocked {
        state.notice(
            "warning",
            &format!("{} is not a mod for this game, so it stays off.", entry.name),
            None,
        );
    } else if enable && !entry.enabled {
        service::set_enabled(state, game, &[entry.id], true)?;
    }
    state.emit("mods-changed", game.clone());
    Ok(())
}

/// Keeps the catalog icon as `.modwake/icon.png`, where mod icons are looked for.
pub(crate) fn save_icon(url: &str, mod_dir: &Path) -> CommandResult<()> {
    if !url.starts_with("https://") {
        return Ok(());
    }
    let mut bytes = Vec::new();
    agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(net_error)?
        .body_mut()
        .as_reader()
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)?;
    let dir = mod_dir.join(library::META_DIR);
    fs::create_dir_all(&dir)?;
    fs::write(dir.join("icon.png"), bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosts_are_parsed_strictly() {
        assert_eq!(
            host_of("https://cdn.modrinth.com/data/x.jar"),
            Some("cdn.modrinth.com")
        );
        assert_eq!(
            host_of("https://api.modrinth.com:443/v2"),
            Some("api.modrinth.com")
        );
        assert_eq!(host_of("http://cdn.modrinth.com/x"), None);
    }
}
