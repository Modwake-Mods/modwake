//! Catalogs described by a plugin's `catalog.toml` (`[[sources]] provider =
//! "api"`). The file says which addresses to ask and where each field sits in
//! the JSON answers; this module turns the answers into Modwake's catalog
//! types. Modwake itself knows nothing about the site.

use std::path::Path;

use modwake_core::{
    CatalogCategory, CatalogChoice, CatalogDetail, CatalogImage, CatalogInfo, CatalogLink,
    CatalogMember, CatalogPage, CatalogProject, CatalogVersion, Dependency, DownloadState,
};
use modwake_plugin::{CatalogSpec, Plugin, ProjectFields};
use serde_json::Value;

use crate::{
    catalog::{
        agent, check_url, install_download, DownloadRequest, PendingRemote, SearchQuery, USER_AGENT,
    },
    downloads,
    error::{CommandError, CommandResult},
    library::RemoteSource,
    state::AppState,
};

// ---- Reading the JSON ----------------------------------------------------

fn step<'a>(value: &'a Value, key: &str, out: &mut Vec<&'a Value>) {
    match value {
        Value::Array(items) => match key.parse::<usize>() {
            Ok(index) => out.extend(items.get(index)),
            Err(_) => {
                for item in items {
                    step(item, key, out);
                }
            }
        },
        Value::Object(map) => out.extend(map.get(key)),
        _ => {}
    }
}

/// Every value at `path`. Arrays met on the way, or at the end, are opened.
fn walk<'a>(value: &'a Value, path: &str) -> Vec<&'a Value> {
    let mut current = vec![value];
    for key in path.split('.').filter(|key| !key.is_empty()) {
        let mut next = Vec::new();
        for value in current {
            step(value, key, &mut next);
        }
        current = next;
    }
    current
        .into_iter()
        .flat_map(|value| match value {
            Value::Array(items) => items.iter().collect(),
            other => vec![other],
        })
        .collect()
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// Characters a URL path or query value may keep as they are.
fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Fills each `{path}` of `template`. Values placed in an address are
/// encoded so they cannot change it.
fn fill(value: &Value, template: &str, for_url: bool) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let found = walk(value, &after[..end])
            .into_iter()
            .find_map(scalar)
            .unwrap_or_default();
        out.push_str(&if for_url { encode(&found) } else { found });
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

/// The text at a path, or a filled template.
fn text(value: &Value, spec: &str) -> String {
    if spec.contains('{') {
        // Templates build page addresses from parts of the answer, which are
        // already valid in a URL.
        fill(value, spec, false)
    } else {
        walk(value, spec)
            .into_iter()
            .find_map(scalar)
            .unwrap_or_default()
    }
}

fn opt_text(value: &Value, spec: Option<&String>) -> String {
    spec.map(|spec| text(value, spec)).unwrap_or_default()
}

fn texts(value: &Value, spec: &str) -> Vec<String> {
    if spec.contains('{') {
        vec![fill(value, spec, false)]
    } else {
        walk(value, spec)
            .into_iter()
            .filter_map(scalar)
            .filter(|t| !t.is_empty())
            .collect()
    }
}

fn number(value: &Value, spec: Option<&String>) -> u64 {
    let raw = opt_text(value, spec);
    raw.parse::<u64>()
        .ok()
        .or_else(|| {
            raw.parse::<f64>()
                .ok()
                .filter(|n| *n >= 0.0)
                .map(|n| n as u64)
        })
        .unwrap_or(0)
}

fn https(url: String) -> Option<String> {
    url.starts_with("https://").then_some(url)
}

fn web(url: String) -> Option<String> {
    (url.starts_with("https://") || url.starts_with("http://")).then_some(url)
}

/// An address built from a template and one value, such as `{id}`.
fn address(template: &str, key: &str, id: &str) -> String {
    let mut values = serde_json::Map::new();
    values.insert(key.to_owned(), Value::String(id.to_owned()));
    fill(&Value::Object(values), template, true)
}

// ---- Requests ------------------------------------------------------------

fn get(
    state: &AppState,
    plugin: &Plugin,
    url: &str,
    query: &[(String, String)],
) -> CommandResult<Value> {
    check_url(state, plugin, url)?;
    let mut request = agent().get(url).header("User-Agent", USER_AGENT);
    for (key, value) in query {
        request = request.query(key, value);
    }
    request
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))
}

fn spec(plugin: &Plugin) -> CommandResult<&CatalogSpec> {
    plugin.catalog.as_ref().ok_or(CommandError::NoSource)
}

/// The provider id stored with mods from this plugin's catalog.
pub fn provider(plugin: &Plugin) -> Option<&str> {
    plugin.catalog.as_ref().map(|spec| spec.id.as_str())
}

// ---- Catalog operations ----------------------------------------------------

pub fn info(plugin: &Plugin) -> CommandResult<CatalogInfo> {
    let spec = spec(plugin)?;
    let choice = |option: &modwake_plugin::CatalogOption| CatalogChoice {
        id: option.id.clone(),
        name: option.name.clone(),
    };
    Ok(CatalogInfo {
        id: spec.id.clone(),
        provider: spec.name.clone(),
        providers: Vec::new(),
        error: None,
        needs_key: false,
        website: None,
        project_types: spec.types.iter().map(choice).collect(),
        loaders: Vec::new(),
        sorts: spec.sorts.iter().map(choice).collect(),
        search_sort: spec.search_sort.clone(),
        game_versions: false,
    })
}

fn project_of(item: &Value, fields: &ProjectFields) -> CatalogProject {
    CatalogProject {
        id: text(item, &fields.id),
        slug: opt_text(item, fields.slug.as_ref()),
        title: text(item, &fields.title),
        description: opt_text(item, fields.description.as_ref()),
        author: opt_text(item, fields.author.as_ref()),
        icon: https(opt_text(item, fields.icon.as_ref())),
        downloads: number(item, fields.downloads.as_ref()),
        project_type: opt_text(item, fields.kind.as_ref()),
        categories: fields
            .categories
            .iter()
            .flat_map(|path| texts(item, path))
            .collect(),
        url: web(opt_text(item, fields.url.as_ref())).unwrap_or_default(),
        follows: number(item, fields.follows.as_ref()),
        updated: opt_text(item, fields.updated.as_ref()),
        game_versions: Vec::new(),
        image: https(opt_text(item, fields.image.as_ref())),
        created: opt_text(item, fields.created.as_ref()),
        size: Some(number(item, fields.size.as_ref())).filter(|size| *size > 0),
        avatar: https(opt_text(item, fields.avatar.as_ref())),
    }
}

pub fn search(
    state: &AppState,
    plugin: &Plugin,
    query: &SearchQuery,
) -> CommandResult<CatalogPage> {
    let spec = spec(plugin)?;
    let search = &spec.search;
    let limit = query.limit.clamp(1, search.max_limit.max(1));
    let mut params: Vec<(String, String)> = search
        .params
        .iter()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    let text_query = query.text.trim();
    if let (Some(param), false) = (&search.text_param, text_query.is_empty()) {
        params.push((param.clone(), text_query.to_owned()));
    }
    let known_sort = |id: &str| spec.sorts.iter().any(|sort| sort.id == id);
    let sort = query
        .sort
        .clone()
        .filter(|sort| known_sort(sort.as_str()))
        .or_else(|| {
            (!text_query.is_empty())
                .then(|| spec.search_sort.clone())
                .flatten()
        })
        .or_else(|| spec.sorts.first().map(|sort| sort.id.clone()));
    if let (Some(param), Some(sort)) = (&search.sort_param, sort) {
        params.push((param.clone(), sort));
    }
    if let (Some(param), Some(kind)) = (&search.type_param, &query.project_type) {
        params.push((param.clone(), kind.clone()));
    }
    if let Some(param) = &search.category_param {
        params.extend(
            query
                .categories
                .iter()
                .map(|category| (param.clone(), category.clone())),
        );
    }
    if let Some(param) = &search.page_param {
        params.push((param.clone(), (query.offset / limit + 1).to_string()));
    }
    if let Some(param) = &search.offset_param {
        params.push((param.clone(), query.offset.to_string()));
    }
    params.push((search.limit_param.clone(), limit.to_string()));

    let answer = get(state, plugin, &search.url, &params)?;
    let projects: Vec<CatalogProject> = walk(&answer, &search.items)
        .into_iter()
        .map(|item| project_of(item, &search.fields))
        .filter(|project| !project.id.is_empty())
        .collect();
    let offset = (query.offset / limit) * limit;
    let count = u32::try_from(projects.len()).unwrap_or(u32::MAX);
    let total = match &search.total {
        Some(path) => u32::try_from(number(&answer, Some(path))).unwrap_or(u32::MAX),
        // Unknown total: offer one more page while pages come back full.
        None => offset + count + if count >= limit { limit } else { 0 },
    };
    Ok(CatalogPage {
        projects,
        total,
        offset,
        limit,
    })
}

pub fn categories(
    state: &AppState,
    plugin: &Plugin,
    project_type: &str,
) -> CommandResult<Vec<CatalogCategory>> {
    let spec = spec(plugin)?;
    let Some(categories) = &spec.categories else {
        return Ok(Vec::new());
    };
    if !categories.list.is_empty() {
        return Ok(categories
            .list
            .iter()
            .map(|option| CatalogCategory {
                name: option.id.clone(),
                label: option.name.clone(),
                header: "categories".into(),
            })
            .collect());
    }
    let Some(url) = &categories.url else {
        return Ok(Vec::new());
    };
    let answer = get(state, plugin, url, &[])?;
    Ok(walk(&answer, &categories.items)
        .into_iter()
        .filter(|item| {
            categories
                .kind
                .as_ref()
                .is_none_or(|kind| project_type.is_empty() || text(item, kind) == project_type)
        })
        .map(|item| CatalogCategory {
            name: text(item, &categories.id),
            label: text(item, &categories.name),
            header: "categories".into(),
        })
        .filter(|category| !category.name.is_empty())
        .collect())
}

pub fn project(state: &AppState, plugin: &Plugin, id: &str) -> CommandResult<CatalogDetail> {
    let spec = spec(plugin)?;
    let detail = &spec.project;
    let answer = get(state, plugin, &address(&detail.url, "id", id), &[])?;
    let item = walk(&answer, &detail.root)
        .into_iter()
        .next()
        .unwrap_or(&answer);
    let fields = detail.fields.as_ref().unwrap_or(&spec.search.fields);
    let mut project = project_of(item, fields);
    if project.id.is_empty() {
        project.id = id.to_owned();
    }
    let gallery = detail
        .gallery
        .as_ref()
        .map(|path| {
            walk(item, path)
                .into_iter()
                .filter_map(|image| {
                    // A picture is an object with an address, or the address itself.
                    let url = match image {
                        Value::String(url) => url.clone(),
                        _ => text(image, &detail.gallery_url),
                    };
                    https(url).map(|url| CatalogImage {
                        url,
                        title: detail
                            .gallery_title
                            .as_ref()
                            .map(|t| text(image, t))
                            .filter(|t| !t.is_empty()),
                        description: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let links = detail
        .links
        .iter()
        .filter_map(|link| {
            web(text(item, &link.url)).map(|url| CatalogLink {
                label: link.label.clone(),
                url,
            })
        })
        .collect();
    let members = detail
        .member_name
        .as_ref()
        .map(|name| text(item, name))
        .filter(|name| !name.is_empty())
        .map(|name| CatalogMember {
            name,
            role: "Author".into(),
            avatar: https(opt_text(item, detail.member_avatar.as_ref())),
        })
        .into_iter()
        .collect();
    // A description that does not load is not worth losing the page for.
    let body = match &detail.body_url {
        Some(url) => get(state, plugin, &address(url, "id", id), &[])
            .map(|answer| opt_text(&answer, detail.body.as_ref()))
            .unwrap_or_default(),
        None => opt_text(item, detail.body.as_ref()),
    };
    Ok(CatalogDetail {
        body,
        gallery,
        links,
        members,
        license: Some(opt_text(item, detail.license.as_ref())).filter(|l| !l.is_empty()),
        loaders: Vec::new(),
        published: opt_text(item, detail.published.as_ref()),
        client_side: String::new(),
        server_side: String::new(),
        project,
    })
}

/// The projects a project needs, when the catalog file says where they are.
pub fn dependencies(
    state: &AppState,
    plugin: &Plugin,
    id: &str,
) -> CommandResult<Option<Vec<Dependency>>> {
    let spec = spec(plugin)?;
    let Some(section) = &spec.project.dependencies else {
        return Ok(None);
    };
    let answer = get(state, plugin, &address(&spec.project.url, "id", id), &[])?;
    let item = walk(&answer, &spec.project.root)
        .into_iter()
        .next()
        .unwrap_or(&answer);
    Ok(Some(
        walk(item, &section.items)
            .into_iter()
            .map(|other| Dependency {
                provider: spec.id.clone(),
                project_id: text(other, &section.id),
                name: text(other, &section.name),
                url: web(opt_text(other, section.url.as_ref())).unwrap_or_default(),
                ..Dependency::default()
            })
            .filter(|other| !other.project_id.is_empty())
            .collect(),
    ))
}

/// One version as read from the site, with what downloading it needs.
struct ApiVersion {
    info: CatalogVersion,
    url: String,
    sha256: Option<String>,
}

fn fetch_versions(
    state: &AppState,
    plugin: &Plugin,
    project: &str,
) -> CommandResult<Vec<ApiVersion>> {
    let spec = spec(plugin)?;
    let versions = &spec.versions;
    let answer = get(state, plugin, &address(&versions.url, "id", project), &[])?;
    let mut found: Vec<ApiVersion> = walk(&answer, &versions.items)
        .into_iter()
        .map(|item| {
            let number_text = text(item, &versions.number);
            ApiVersion {
                info: CatalogVersion {
                    id: text(item, &versions.id),
                    name: versions
                        .name
                        .as_ref()
                        .map(|name| text(item, name))
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| number_text.clone()),
                    version_number: number_text,
                    changelog: opt_text(item, versions.changelog.as_ref()),
                    game_versions: versions
                        .game_versions
                        .as_ref()
                        .map(|p| texts(item, p))
                        .unwrap_or_default(),
                    loaders: versions
                        .loaders
                        .as_ref()
                        .map(|p| texts(item, p))
                        .unwrap_or_default(),
                    version_type: Some(opt_text(item, versions.channel.as_ref()))
                        .filter(|c| !c.is_empty())
                        .unwrap_or_else(|| "release".into()),
                    published: opt_text(item, versions.published.as_ref()),
                    downloads: number(item, versions.downloads.as_ref()),
                    file_name: Some(opt_text(item, versions.file_name.as_ref()))
                        .filter(|f| !f.is_empty()),
                    size: Some(number(item, versions.size.as_ref())).filter(|size| *size > 0),
                },
                url: text(item, &versions.download),
                sha256: Some(opt_text(item, versions.sha256.as_ref()))
                    .filter(|hash| hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit())),
            }
        })
        .filter(|version| !version.info.id.is_empty())
        .collect();
    if versions.unsorted {
        // ISO 8601 dates sort as text.
        found.sort_by(|a, b| b.info.published.cmp(&a.info.published));
    }
    Ok(found)
}

pub fn versions(
    state: &AppState,
    plugin: &Plugin,
    project: &str,
) -> CommandResult<Vec<CatalogVersion>> {
    Ok(fetch_versions(state, plugin, project)?
        .into_iter()
        .map(|v| v.info)
        .collect())
}

/// The newest version, as `(version id, version number)`.
pub fn latest_version(
    state: &AppState,
    plugin: &Plugin,
    project: &str,
) -> CommandResult<Option<(String, String)>> {
    Ok(fetch_versions(state, plugin, project)?
        .into_iter()
        .find(|version| version.info.version_type == "release")
        .map(|version| (version.info.id, version.info.version_number)))
}

pub fn run_download(
    state: &AppState,
    job: &str,
    dir: &Path,
    request: &DownloadRequest,
) -> CommandResult<()> {
    let plugin = &state.plugin(&request.game)?;
    let spec = spec(plugin)?;
    let versions = fetch_versions(state, plugin, &request.project)?;
    let version = match &request.version {
        Some(id) => versions.into_iter().find(|v| &v.info.id == id),
        None => versions
            .into_iter()
            .find(|v| v.info.version_type == "release"),
    }
    .ok_or(CommandError::NoVersion)?;
    let url = https(version.url.clone()).ok_or(CommandError::NoVersion)?;
    check_url(state, plugin, &url)?;

    let name = modwake_install::sanitize_name(version.info.file_name.as_deref().unwrap_or(
        &format!("{}-{}.zip", request.title, version.info.version_number),
    ));
    downloads::update(state, job, |item| {
        downloads::started(item);
        item.file_name = name.clone();
        item.total = version.info.size;
    });
    let path = dir.join(&name);
    downloads::download(state, job, &url, &path)?;
    if let Some(hash) = &version.sha256 {
        downloads::verify(&path, hash)?;
    }

    let detail = project(state, plugin, &request.project).ok();
    let remote = RemoteSource {
        provider: spec.id.clone(),
        project_id: request.project.clone(),
        slug: detail
            .as_ref()
            .map(|d| d.project.slug.clone())
            .unwrap_or_default(),
        version_id: version.info.id.clone(),
        version: version.info.version_number.clone(),
        title: detail
            .as_ref()
            .map(|d| d.project.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| request.title.clone()),
        author: detail
            .as_ref()
            .map(|d| d.project.author.clone())
            .unwrap_or_default(),
        description: detail
            .as_ref()
            .map(|d| d.project.description.clone())
            .unwrap_or_default(),
        url: detail
            .as_ref()
            .map(|d| d.project.url.clone())
            .unwrap_or_default(),
        loader: None,
        game_versions: Vec::new(),
    };
    let icon = detail.and_then(|d| d.project.icon);
    if let Some(url) = &icon {
        check_url(state, plugin, url)?;
    }
    downloads::update(state, job, |item| item.state = DownloadState::Installing);
    install_download(
        state,
        &request.game,
        &path,
        None,
        request.replace,
        PendingRemote {
            remote,
            icon,
            dependencies: dependencies(state, plugin, &request.project)
                .ok()
                .flatten(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_paths_and_templates() {
        let value = serde_json::json!({
            "id": 363,
            "name": "Modern UI",
            "canonicalPath": "/mods/shokocc/minimap",
            "category": { "name": "UI & HUD" },
            "tags": [{ "name": "Map" }, { "name": "HUD" }],
            "gallery": [{ "url": "https://img/1.webp" }],
        });
        assert_eq!(text(&value, "id"), "363");
        assert_eq!(text(&value, "category.name"), "UI & HUD");
        assert_eq!(texts(&value, "tags.name"), ["Map", "HUD"]);
        assert_eq!(text(&value, "gallery.0.url"), "https://img/1.webp");
        assert_eq!(
            text(&value, "https://sotf-mods.com{canonicalPath}"),
            "https://sotf-mods.com/mods/shokocc/minimap"
        );
        assert_eq!(text(&value, "missing.key"), "");
    }

    #[test]
    fn ids_cannot_change_an_address() {
        assert_eq!(
            address("https://site.com/mods/{id}", "id", "363"),
            "https://site.com/mods/363"
        );
        assert_eq!(
            address("https://site.com/mods/{id}", "id", "../x?y"),
            "https://site.com/mods/..%2Fx%3Fy"
        );
    }
}
