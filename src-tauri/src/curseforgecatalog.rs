//! CurseForge in the Explore tab, with the user's own API key.

use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

use modwake_core::{
    CatalogCategory, CatalogChoice, CatalogDetail, CatalogImage, CatalogInfo, CatalogLink,
    CatalogMember, CatalogPage, CatalogProject, CatalogVersion,
};
use modwake_plugin::Plugin;
use serde_json::Value;

use crate::{
    catalog::SearchQuery,
    curseforge::{self, get, loader_type, number, require_key, API, MODPACK_CLASS, PROVIDER},
    error::{CommandError, CommandResult},
    state::{lock, AppState},
};

const PAGE_LIMIT: u32 = 50;
/// CurseForge answers no search past this many results.
const MAX_RESULTS: u32 = 10_000;
const FRESH: Duration = Duration::from_secs(15 * 60);
const MAX_CACHED: usize = 200;

type Cache = HashMap<String, (Instant, Value)>;

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

/// An answer of the API, kept for a while.
fn ask(state: &AppState, path: &str) -> CommandResult<Value> {
    let key = require_key(state)?;
    if let Some((at, answer)) = lock(&CACHE).get_or_insert_with(Cache::new).get(path) {
        if at.elapsed() < FRESH {
            return Ok(answer.clone());
        }
    }
    let answer: Value = get(&key, &format!("{API}{path}"))?;
    let mut cache = lock(&CACHE);
    let cache = cache.get_or_insert_with(Cache::new);
    if cache.len() >= MAX_CACHED {
        cache.retain(|_, (at, _)| at.elapsed() < FRESH);
        if cache.len() >= MAX_CACHED {
            cache.clear();
        }
    }
    cache.insert(path.to_owned(), (Instant::now(), answer.clone()));
    Ok(answer)
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

fn https(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|url| url.starts_with("https://"))
        .map(str::to_owned)
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-_.~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

/// The number CurseForge gives the game. Plugins may write it, or the name
/// in the site's addresses, looked up once.
fn game_number(state: &AppState, plugin: &Plugin) -> CommandResult<u64> {
    let named = plugin
        .manifest
        .stores
        .curseforge
        .as_deref()
        .ok_or(CommandError::NoSource)?;
    if let Ok(id) = named.parse() {
        return Ok(id);
    }
    for page in 0..40u32 {
        let answer = ask(state, &format!("/games?pageSize=50&index={}", page * 50))?;
        let games = answer["data"].as_array().cloned().unwrap_or_default();
        if let Some(id) = games
            .iter()
            .find(|game| {
                text(&game["slug"]).eq_ignore_ascii_case(named)
                    || text(&game["name"]).eq_ignore_ascii_case(&plugin.manifest.game.name)
            })
            .and_then(|game| game["id"].as_u64())
        {
            return Ok(id);
        }
        if games.len() < 50 {
            break;
        }
    }
    Err(CommandError::NotOffered)
}

/// Whether there is anything to browse for the game. Some games are on the
/// website but closed to other apps, or have no mods. Without a key, or when
/// the site does not answer, nobody knows, so it counts as yes.
pub fn offered(state: &AppState, plugin: &Plugin) -> bool {
    if curseforge::api_key(state).is_none() {
        return true;
    }
    match game_number(state, plugin) {
        Ok(game) => ask(state, &format!("/mods/search?gameId={game}&index=0&pageSize=1"))
            .map_or(true, |answer| has_mods(&answer)),
        Err(err) => !matches!(err, CommandError::NotOffered),
    }
}

fn has_mods(answer: &Value) -> bool {
    answer["pagination"]["totalCount"].as_u64() != Some(0)
}

/// Modpacks have the same type name in every catalog; the other kinds keep
/// CurseForge's numbers.
const MODPACK: &str = "modpack";

fn type_name(class: u64) -> String {
    if class == MODPACK_CLASS {
        MODPACK.into()
    } else {
        class.to_string()
    }
}

fn class_number(kind: &str) -> Option<u64> {
    if kind == MODPACK {
        Some(MODPACK_CLASS)
    } else {
        kind.parse().ok()
    }
}

/// The kinds of projects of the game: mods, texture packs... Modpacks only
/// when the game has instances to put them in.
fn classes(
    state: &AppState,
    plugin: &Plugin,
    game: u64,
) -> CommandResult<Vec<(String, String)>> {
    let answer = ask(state, &format!("/categories?gameId={game}&classesOnly=true"))?;
    Ok(answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|class| {
            !text(&class["slug"]).contains(MODPACK)
                || class["id"].as_u64() == Some(MODPACK_CLASS)
                    && plugin.manifest.instances.is_some()
        })
        .filter_map(|class| Some((type_name(class["id"].as_u64()?), text(&class["name"]))))
        .collect())
}

pub fn info(state: &AppState, plugin: &Plugin) -> CommandResult<CatalogInfo> {
    let choice = |id: &str, name: &str| CatalogChoice {
        id: id.into(),
        name: name.into(),
    };
    let needs_key = curseforge::api_key(state).is_none();
    let project_types = if needs_key {
        Vec::new()
    } else {
        let mut classes = classes(state, plugin, game_number(state, plugin)?)?;
        // Mods first, whatever the site lists first.
        classes.sort_by_key(|(id, name)| match id.as_str() {
            MODPACK => 1,
            _ if name.to_lowercase().contains("mod") => 0,
            _ => 2,
        });
        classes
            .into_iter()
            .map(|(id, name)| CatalogChoice { id, name })
            .collect()
    };
    let loaders = crate::instances::loaders(plugin)
        .into_iter()
        .filter(|loader| loader_type(loader).is_some())
        .collect();
    Ok(CatalogInfo {
        id: PROVIDER.into(),
        provider: "CurseForge".into(),
        providers: Vec::new(),
        error: None,
        needs_key,
        website: curseforge::game_url(plugin),
        project_types,
        loaders,
        sorts: vec![
            choice("2", "Popularity"),
            choice("6", "Downloads"),
            choice("3", "Recently updated"),
            choice("11", "Newest"),
            choice("4", "Name"),
        ],
        search_sort: Some("2".into()),
        game_versions: plugin.manifest.instances.is_some(),
    })
}

fn project_of(item: &Value) -> CatalogProject {
    let mut game_versions: Vec<String> = item["latestFilesIndexes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|file| text(&file["gameVersion"]))
        .filter(|version| !version.is_empty())
        .collect();
    game_versions.sort();
    game_versions.dedup();
    CatalogProject {
        id: item["id"].as_u64().map(|id| id.to_string()).unwrap_or_default(),
        slug: text(&item["slug"]),
        title: text(&item["name"]),
        description: text(&item["summary"]),
        author: text(&item["authors"][0]["name"]),
        icon: https(&item["logo"]["thumbnailUrl"]).or_else(|| https(&item["logo"]["url"])),
        downloads: item["downloadCount"].as_f64().unwrap_or_default() as u64,
        project_type: item["classId"].as_u64().map(type_name).unwrap_or_default(),
        categories: item["categories"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|category| text(&category["name"]))
            .collect(),
        url: https(&item["links"]["websiteUrl"]).unwrap_or_default(),
        follows: item["thumbsUpCount"].as_u64().unwrap_or_default(),
        updated: text(&item["dateModified"]),
        game_versions,
        image: https(&item["logo"]["url"]),
        created: text(&item["dateCreated"]),
        size: item["latestFiles"][0]["fileLength"].as_u64(),
        avatar: https(&item["authors"][0]["avatarUrl"]),
    }
}

fn search_path(game: u64, query: &SearchQuery, limit: u32) -> String {
    let mut path = format!(
        "/mods/search?gameId={game}&index={}&pageSize={limit}",
        query.offset
    );
    if let Some(class) = query.project_type.as_deref().and_then(class_number) {
        path.push_str(&format!("&classId={class}"));
    }
    if !query.text.trim().is_empty() {
        path.push_str(&format!("&searchFilter={}", encode(query.text.trim())));
    }
    if let Some(version) = query.game_version.as_ref().filter(|v| !v.is_empty()) {
        path.push_str(&format!("&gameVersion={}", encode(version)));
    }
    if let Some(loader) = query.loader.as_deref().and_then(loader_type) {
        path.push_str(&format!("&modLoaderType={loader}"));
    }
    let categories: Vec<String> = query
        .categories
        .iter()
        .filter_map(|id| id.parse::<u64>().ok())
        .take(10)
        .map(|id| id.to_string())
        .collect();
    if !categories.is_empty() {
        path.push_str(&format!(
            "&categoryIds={}",
            encode(&format!("[{}]", categories.join(",")))
        ));
    }
    let sort = query
        .sort
        .as_deref()
        .and_then(|sort| sort.parse::<u8>().ok())
        .unwrap_or(2);
    let order = if sort == 4 { "asc" } else { "desc" };
    path.push_str(&format!("&sortField={sort}&sortOrder={order}"));
    path
}

pub fn search(
    state: &AppState,
    plugin: &Plugin,
    query: &SearchQuery,
) -> CommandResult<CatalogPage> {
    let game = game_number(state, plugin)?;
    let limit = query.limit.clamp(1, PAGE_LIMIT);
    if query.offset + limit > MAX_RESULTS {
        return Ok(CatalogPage {
            projects: Vec::new(),
            total: MAX_RESULTS,
            offset: query.offset,
            limit,
        });
    }
    let answer = ask(state, &search_path(game, query, limit))?;
    let total = answer["pagination"]["totalCount"].as_u64().unwrap_or_default();
    Ok(CatalogPage {
        projects: answer["data"]
            .as_array()
            .into_iter()
            .flatten()
            .map(project_of)
            .filter(|project| !project.id.is_empty())
            // Among every kind of project, those that cannot be installed.
            .filter(|project| {
                project.project_type != MODPACK || plugin.manifest.instances.is_some()
            })
            .collect(),
        total: u32::try_from(total).unwrap_or(u32::MAX).min(MAX_RESULTS),
        offset: query.offset,
        limit,
    })
}

pub fn categories(
    state: &AppState,
    plugin: &Plugin,
    class: &str,
) -> CommandResult<Vec<CatalogCategory>> {
    let Some(class) = class_number(class) else {
        return Ok(Vec::new());
    };
    let game = game_number(state, plugin)?;
    let answer = ask(state, &format!("/categories?gameId={game}&classId={class}"))?;
    let mut found: Vec<CatalogCategory> = answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|category| {
            Some(CatalogCategory {
                name: category["id"].as_u64()?.to_string(),
                label: text(&category["name"]),
                header: "categories".into(),
            })
        })
        .collect();
    found.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(found)
}

/// Versions of the game, newest first. Only Minecraft has its own list.
pub fn game_versions(state: &AppState, plugin: &Plugin) -> CommandResult<Vec<String>> {
    if game_number(state, plugin)? != 432 {
        return Ok(Vec::new());
    }
    let answer = ask(state, "/minecraft/version")?;
    Ok(answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|version| text(&version["versionString"]))
        .filter(|version| !version.is_empty())
        .collect())
}

pub fn project(state: &AppState, plugin: &Plugin, id: &str) -> CommandResult<CatalogDetail> {
    let id = number(id)?;
    let game = game_number(state, plugin)?;
    let answer = ask(state, &format!("/mods/{id}"))?;
    let item = &answer["data"];
    if item["gameId"].as_u64() != Some(game) {
        return Err(CommandError::NoSource);
    }
    let body = ask(state, &format!("/mods/{id}/description"))
        .map(|answer| text(&answer["data"]))
        .unwrap_or_default();
    let links = [
        ("CurseForge page", "websiteUrl"),
        ("Source", "sourceUrl"),
        ("Issues", "issuesUrl"),
        ("Wiki", "wikiUrl"),
    ]
    .into_iter()
    .filter_map(|(label, key)| {
        Some(CatalogLink {
            label: label.into(),
            url: https(&item["links"][key])?,
        })
    })
    .collect();
    Ok(CatalogDetail {
        body,
        gallery: item["screenshots"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|image| {
                Some(CatalogImage {
                    url: https(&image["url"])?,
                    title: Some(text(&image["title"])).filter(|title| !title.is_empty()),
                    description: None,
                })
            })
            .collect(),
        links,
        members: item["authors"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|author| CatalogMember {
                name: text(&author["name"]),
                role: "Author".into(),
                avatar: https(&author["avatarUrl"]),
            })
            .collect(),
        license: None,
        loaders: Vec::new(),
        published: text(&item["dateReleased"]),
        client_side: String::new(),
        server_side: String::new(),
        project: project_of(item),
    })
}

pub fn versions(
    state: &AppState,
    project: &str,
    loader: Option<&str>,
    game_version: Option<&str>,
) -> CommandResult<Vec<CatalogVersion>> {
    let mut path = format!("/mods/{}/files?pageSize=50", number(project)?);
    if let Some(version) = game_version.filter(|v| !v.is_empty()) {
        path.push_str(&format!("&gameVersion={}", encode(version)));
    }
    if let Some(loader) = loader.and_then(loader_type) {
        path.push_str(&format!("&modLoaderType={loader}"));
    }
    let answer = ask(state, &path)?;
    Ok(answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            // The site mixes loaders with game versions ("Forge", "1.20.1").
            let (loaders, versions): (Vec<String>, Vec<String>) = file["gameVersions"]
                .as_array()
                .into_iter()
                .flatten()
                .map(text)
                .partition(|name| loader_type(&name.to_lowercase()).is_some());
            Some(CatalogVersion {
                id: file["id"].as_u64()?.to_string(),
                name: text(&file["displayName"]),
                version_number: text(&file["displayName"]),
                changelog: String::new(),
                game_versions: versions,
                loaders: loaders.into_iter().map(|name| name.to_lowercase()).collect(),
                version_type: match file["releaseType"].as_u64() {
                    Some(2) => "beta",
                    Some(3) => "alpha",
                    _ => "release",
                }
                .into(),
                published: text(&file["fileDate"]),
                downloads: file["downloadCount"].as_f64().unwrap_or_default() as u64,
                file_name: Some(text(&file["fileName"])).filter(|name| !name.is_empty()),
                size: file["fileLength"].as_u64(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_only_send_clean_values() {
        let query = SearchQuery {
            text: "a&b".into(),
            project_type: Some("6".into()),
            loader: Some("fabric".into()),
            game_version: Some("1.20.1".into()),
            categories: vec!["420".into(), "x&y".into()],
            sort: Some("4".into()),
            offset: 40,
            limit: 20,
        };
        assert_eq!(
            search_path(432, &query, 20),
            "/mods/search?gameId=432&index=40&pageSize=20&classId=6&searchFilter=a%26b&gameVersion=1.20.1&modLoaderType=4&categoryIds=%5B420%5D&sortField=4&sortOrder=asc"
        );
    }

    #[test]
    fn a_game_without_mods_is_not_offered() {
        assert!(!has_mods(&serde_json::json!({ "pagination": { "totalCount": 0 } })));
        assert!(has_mods(&serde_json::json!({ "pagination": { "totalCount": 3 } })));
        assert!(has_mods(&serde_json::json!({})));
    }

    #[test]
    fn projects_are_read() {
        let project = project_of(&serde_json::json!({
            "id": 238222, "name": "JEI", "slug": "jei", "summary": "Items", "downloadCount": 5.0,
            "classId": 6, "authors": [{ "name": "mezz" }], "logo": { "thumbnailUrl": "https://x/y.png" },
            "links": { "websiteUrl": "https://www.curseforge.com/minecraft/mc-mods/jei" },
            "latestFilesIndexes": [{ "gameVersion": "1.20.1" }, { "gameVersion": "1.20.1" }],
        }));
        assert_eq!((project.id.as_str(), project.downloads), ("238222", 5));
        assert_eq!(project.game_versions, ["1.20.1"]);
        assert_eq!(project.author, "mezz");
    }
}
