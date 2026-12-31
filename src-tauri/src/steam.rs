//! Game details and artwork from the Steam store, for Developer mode. SteamDB
//! has no public API, so this uses the store's own endpoints, the same ones
//! the store pages use. Only the user's action calls them.

use std::{collections::BTreeMap, io::Read, time::Duration};

use serde::{Deserialize, Serialize};

use crate::{
    catalog::{agent, USER_AGENT},
    developer::{self, DevImage},
    error::{CommandError, CommandResult},
    state::AppState,
};

const STORE: &str = "https://store.steampowered.com";
const CDN: &[&str] = &[
    "https://cdn.cloudflare.steamstatic.com/steam/apps",
    "https://shared.akamai.steamstatic.com/store_item_assets/steam/apps",
];
const MAX_IMAGE: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamApp {
    pub app_id: u32,
    pub name: String,
    pub image: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SteamImport {
    pub app_id: u32,
    pub name: String,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    pub genres: Vec<String>,
    pub website: Option<String>,
    pub description: Option<String>,
    /// Artwork saved into the plugin, by slot.
    pub images: BTreeMap<String, DevImage>,
}

fn get(url: &str) -> CommandResult<ureq::http::Response<ureq::Body>> {
    agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .config()
        .timeout_global(Some(Duration::from_secs(30)))
        .build()
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))
}

fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b' ' => "+".to_owned(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

#[derive(Deserialize)]
struct SearchResponse {
    #[serde(default)]
    items: Vec<SearchItem>,
}

#[derive(Deserialize)]
struct SearchItem {
    id: u32,
    name: String,
    #[serde(default)]
    tiny_image: Option<String>,
}

/// Steam games whose name matches `query`, or the app with that id.
pub fn search(query: &str) -> CommandResult<Vec<SteamApp>> {
    let query = query.trim();
    if query.is_empty() {
        return Ok(Vec::new());
    }
    // A store address or a plain number is an app id.
    let id = query
        .split("/app/")
        .nth(1)
        .unwrap_or(query)
        .split('/')
        .next()
        .and_then(|id| id.parse::<u32>().ok());
    if let Some(id) = id {
        let details = details(id)?;
        return Ok(vec![SteamApp {
            app_id: id,
            name: details.name,
            image: details.header_image,
        }]);
    }
    let mut response = get(&format!(
        "{STORE}/api/storesearch/?term={}&l=english&cc=US",
        encode(query)
    ))?;
    let found: SearchResponse = response
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    Ok(found
        .items
        .into_iter()
        .take(12)
        .map(|item| SteamApp {
            app_id: item.id,
            name: item.name,
            image: item.tiny_image.filter(|url| url.starts_with("https://")),
        })
        .collect())
}

#[derive(Deserialize)]
struct AppEntry {
    success: bool,
    #[serde(default)]
    data: Option<AppData>,
}

#[derive(Deserialize)]
struct AppData {
    name: String,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
    #[serde(default)]
    genres: Vec<Genre>,
    #[serde(default)]
    website: Option<String>,
    #[serde(default)]
    short_description: Option<String>,
    #[serde(default)]
    header_image: Option<String>,
}

#[derive(Deserialize)]
struct Genre {
    description: String,
}

fn details(id: u32) -> CommandResult<AppData> {
    let mut response = get(&format!("{STORE}/api/appdetails?appids={id}&l=english"))?;
    let mut map: BTreeMap<String, AppEntry> = response
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    map.remove(&id.to_string())
        .filter(|entry| entry.success)
        .and_then(|entry| entry.data)
        .ok_or_else(|| CommandError::Message(format!("Steam has no store page for app {id}.")))
}

/// Downloads `file` of app `id` from the first CDN that has it.
fn fetch_image(id: u32, files: &[&str], dest: &std::path::Path) -> Option<std::path::PathBuf> {
    for base in CDN {
        for file in files {
            let Ok(mut response) = get(&format!("{base}/{id}/{file}")) else {
                continue;
            };
            let mut bytes = Vec::new();
            if response
                .body_mut()
                .as_reader()
                .take(MAX_IMAGE)
                .read_to_end(&mut bytes)
                .is_err()
                || bytes.len() < 512
            {
                continue;
            }
            let ext = file.rsplit('.').next().unwrap_or("jpg");
            let path = dest.join(format!("steam-{}.{ext}", file.replace(['/', '.'], "-")));
            if std::fs::write(&path, &bytes).is_ok() {
                return Some(path);
            }
        }
    }
    None
}

/// Reads app `id` from Steam and saves its artwork into plugin project
/// `project`. The frontend applies the text fields to the form.
pub fn import(
    state: &AppState,
    project: &str,
    id: u32,
    slots: &[String],
) -> CommandResult<SteamImport> {
    let data = details(id)?;
    let scratch = state.dirs.root().join("cache").join(format!("steam-{id}"));
    std::fs::create_dir_all(&scratch)?;
    let wanted: &[(&str, &[&str])] = &[
        (
            "library",
            &["library_600x900_2x.jpg", "library_600x900.jpg"],
        ),
        ("banner", &["library_hero.jpg"]),
        ("logo", &["logo.png"]),
        ("header", &["header.jpg"]),
    ];
    let mut images = BTreeMap::new();
    for (slot, files) in wanted {
        if !slots.is_empty() && !slots.iter().any(|s| s == slot) {
            continue;
        }
        if let Some(path) = fetch_image(id, files, &scratch) {
            images.insert(
                (*slot).to_owned(),
                developer::set_image(state, project, slot, &path)?,
            );
        }
    }
    let _ = std::fs::remove_dir_all(&scratch);
    Ok(SteamImport {
        app_id: id,
        name: data.name,
        developers: data.developers,
        publishers: data.publishers,
        genres: data
            .genres
            .into_iter()
            .map(|genre| genre.description)
            .collect(),
        website: data
            .website
            .filter(|url| url.starts_with("https://") || url.starts_with("http://")),
        description: data.short_description.filter(|text| !text.is_empty()),
        images,
    })
}

#[cfg(test)]
mod tests {
    use super::encode;

    #[test]
    fn encodes_search_terms() {
        assert_eq!(encode("Sons of the Forest"), "Sons+of+the+Forest");
        assert_eq!(encode("a&b"), "a%26b");
    }
}
