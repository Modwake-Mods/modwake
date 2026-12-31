//! Mods of the Steam Workshop found in a game's folder. Their folders are
//! named after the Workshop item (`workshop-378160973`), so Steam can say
//! what they are. With the user's Steam Web API key it also gives the
//! author's name and what the mod needs; without one, only the public details.

use std::{collections::HashMap, path::Path, sync::OnceLock};

use modwake_core::{Dependency, DependencyKind, ExternalMod, GameId};
use regex::Regex;
use serde_json::Value;

use crate::{
    catalog::{agent, save_icon, USER_AGENT},
    error::{CommandError, CommandResult},
    library::{self, RemoteSource},
    nexuscatalog::plain,
    state::AppState,
};

pub(crate) const PROVIDER: &str = "steam";
const API: &str = "https://api.steampowered.com";
/// Items asked at once: more would not fit in an address.
const BATCH: usize = 50;
const MAX_DESCRIPTION: usize = 400;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub image: Option<String>,
    /// Unix time of the last change, which names the version.
    pub updated: String,
    creator: String,
    /// Items it needs. `None` when Steam does not say, for lack of a key.
    children: Option<Vec<String>>,
}

/// The Workshop item a folder holds, such as `workshop-378160973`.
pub fn id_of(folder: &str) -> Option<String> {
    static NAME: OnceLock<Option<Regex>> = OnceLock::new();
    NAME.get_or_init(|| Regex::new(r"(?i)^workshop[-_ ]?(\d{6,20})(?: \(\d+\))?$").ok())
        .as_ref()?
        .captures(folder.trim())
        .map(|found| found[1].to_owned())
}

pub fn page(id: &str) -> String {
    format!("https://steamcommunity.com/sharedfiles/filedetails/?id={id}")
}

/// The Workshop of a game, when its plugin says it has one.
pub fn game_url(plugin: &modwake_plugin::Plugin) -> Option<String> {
    let app = plugin.manifest.steam_app_id().filter(|_| plugin.manifest.stores.workshop)?;
    Some(format!("https://steamcommunity.com/app/{app}/workshop/"))
}

fn api_key(state: &AppState) -> Option<String> {
    state
        .settings()
        .steam_api_key
        .clone()
        .map(|key| key.trim().to_owned())
        .filter(|key| !key.is_empty())
}

/// Asks the Web API. The key goes in a header, never in the address.
fn get(key: &str, path: &str) -> CommandResult<Value> {
    let mut response = agent()
        .get(format!("{API}{path}"))
        .header("User-Agent", USER_AGENT)
        .header("x-webapi-key", key)
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => {
            return Err(CommandError::Message(
                "Steam refused the API key. Check it in Settings › Integrations.".into(),
            ))
        }
        429 => {
            return Err(CommandError::Message(
                "Steam is limiting requests. Try again in a few minutes.".into(),
            ))
        }
        status => return Err(CommandError::Network(format!("status {status}"))),
    }
    response
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))
}

/// Whether the saved API key works: `None` without a key.
pub fn check_key(state: &AppState) -> CommandResult<Option<bool>> {
    let Some(key) = api_key(state) else {
        return Ok(None);
    };
    // Any account does; this is Valve's own example.
    match get(&key, "/ISteamUser/GetPlayerSummaries/v2/?steamids=76561197960435530") {
        Ok(_) => Ok(Some(true)),
        Err(CommandError::Message(_)) => Ok(Some(false)),
        Err(err) => Err(err),
    }
}

/// `prefix[0]=a&prefix[1]=b`, with the brackets encoded.
fn id_list(ids: &[String]) -> String {
    ids.iter()
        .enumerate()
        .map(|(index, id)| format!("&publishedfileids%5B{index}%5D={id}"))
        .collect()
}

fn with_key(key: &str, ids: &[String]) -> CommandResult<Vec<Item>> {
    let answer = get(
        key,
        &format!(
            "/IPublishedFileService/GetDetails/v1/?includechildren=true{}",
            id_list(ids)
        ),
    )?;
    let mut items = read(&answer, true);
    let mut creators: Vec<&str> = items.iter().map(|item| item.creator.as_str()).collect();
    creators.sort_unstable();
    creators.dedup();
    let people = get(
        key,
        &format!("/ISteamUser/GetPlayerSummaries/v2/?steamids={}", creators.join(",")),
    )?;
    let names: HashMap<&str, &str> = people["response"]["players"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|player| Some((player["steamid"].as_str()?, player["personaname"].as_str()?)))
        .collect();
    for item in &mut items {
        item.author = names.get(item.creator.as_str()).copied().unwrap_or_default().to_owned();
    }
    Ok(items)
}

fn without_key(ids: &[String]) -> CommandResult<Vec<Item>> {
    let count = ids.len().to_string();
    let mut form = vec![("itemcount".to_owned(), count)];
    form.extend(
        ids.iter()
            .enumerate()
            .map(|(index, id)| (format!("publishedfileids[{index}]"), id.clone())),
    );
    let answer: Value = agent()
        .post(format!("{API}/ISteamRemoteStorage/GetPublishedFileDetails/v1/"))
        .header("User-Agent", USER_AGENT)
        .send_form(form)
        .map_err(|err| CommandError::Network(err.to_string()))?
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    Ok(read(&answer, false))
}

/// Both services answer alike. Hidden and deleted items are left out.
fn read(answer: &Value, children: bool) -> Vec<Item> {
    let text = |value: &Value| value.as_str().unwrap_or_default().trim().to_owned();
    answer["response"]["publishedfiledetails"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["result"].as_u64() == Some(1))
        .map(|item| {
            let long = item["description"].as_str().or_else(|| item["file_description"].as_str());
            Item {
                id: text(&item["publishedfileid"]),
                title: text(&item["title"]),
                description: plain(long.unwrap_or_default())
                    .chars()
                    .take(MAX_DESCRIPTION)
                    .collect(),
                author: String::new(),
                image: item["preview_url"]
                    .as_str()
                    .filter(|url| url.starts_with("https://"))
                    .map(str::to_owned),
                updated: item["time_updated"].as_u64().unwrap_or_default().to_string(),
                creator: text(&item["creator"]),
                children: children.then(|| {
                    item["children"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|child| text(&child["publishedfileid"]))
                        .filter(|id| !id.is_empty())
                        .collect()
                }),
            }
        })
        .filter(|item| !item.id.is_empty() && !item.title.is_empty())
        .collect()
}

/// What Steam says about these items, by id.
fn details(state: &AppState, ids: &[String]) -> CommandResult<HashMap<String, Item>> {
    let key = api_key(state);
    let mut found = HashMap::new();
    for batch in ids.chunks(BATCH) {
        let items = match &key {
            // A key that stopped working still leaves the public details.
            Some(key) => with_key(key, batch).or_else(|err| {
                state.log(&format!("steam with key: {err}"));
                without_key(batch)
            })?,
            None => without_key(batch)?,
        };
        found.extend(items.into_iter().map(|item| (item.id.clone(), item)));
    }
    Ok(found)
}

fn allowed(state: &AppState, game: &GameId) -> bool {
    state.settings().permits(game, "net")
}

/// Fills in the Workshop mods of a scan. Without a connection they keep the
/// name of their folder.
pub fn describe(state: &AppState, game: &GameId, mods: &mut [ExternalMod]) {
    let ids: Vec<String> = mods.iter().filter_map(|item| id_of(&item.name)).collect();
    if ids.is_empty() || !allowed(state, game) {
        return;
    }
    let found = match details(state, &ids) {
        Ok(found) => found,
        Err(err) => {
            state.log(&format!("workshop details: {err}"));
            return;
        }
    };
    for entry in mods {
        let Some(item) = id_of(&entry.name).and_then(|id| found.get(&id)) else {
            continue;
        };
        entry.title = entry.title.take().or_else(|| Some(item.title.clone()));
        entry.author = Some(item.author.clone()).filter(|author| !author.is_empty());
        entry.icon.clone_from(&item.image);
        entry.workshop = true;
    }
}

/// Notes where the Workshop mods of the library come from.
pub fn learn(state: &AppState, game: &GameId) {
    if !allowed(state, game) {
        return;
    }
    let mods_dir = state.dirs.mods_dir(game);
    let folders: Vec<(String, String)> = std::fs::read_dir(&mods_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let folder = entry.file_name().to_string_lossy().into_owned();
            let id = id_of(&folder)?;
            library::read_source(&entry.path()).remote.is_none().then_some((folder, id))
        })
        .collect();
    if folders.is_empty() {
        return;
    }
    let ids: Vec<String> = folders.iter().map(|(_, id)| id.clone()).collect();
    let result = details(state, &ids).and_then(|found| {
        let names = names_of_children(state, &found);
        for (folder, id) in &folders {
            if let Some(item) = found.get(id) {
                keep(&mods_dir.join(folder), item, &names)?;
            }
        }
        Ok(())
    });
    if let Err(err) = result {
        state.log(&format!("workshop details: {err}"));
    }
}

fn names_of_children(state: &AppState, items: &HashMap<String, Item>) -> HashMap<String, String> {
    let mut names: HashMap<String, String> =
        items.values().map(|item| (item.id.clone(), item.title.clone())).collect();
    let mut wanted: Vec<String> = items
        .values()
        .flat_map(|item| item.children.iter().flatten())
        .filter(|id| !names.contains_key(*id))
        .cloned()
        .collect();
    wanted.sort_unstable();
    wanted.dedup();
    if !wanted.is_empty() {
        let found = details(state, &wanted).unwrap_or_default();
        names.extend(found.into_iter().map(|(id, item)| (id, item.title)));
    }
    names
}

fn keep(mod_dir: &Path, item: &Item, names: &HashMap<String, String>) -> CommandResult<()> {
    let mut source = library::read_source(mod_dir);
    source.dependencies = item.children.as_ref().map(|children| {
        children
            .iter()
            .filter_map(|id| {
                Some(Dependency {
                    provider: PROVIDER.into(),
                    project_id: id.clone(),
                    name: names.get(id)?.clone(),
                    url: page(id),
                    kind: DependencyKind::Required,
                    note: String::new(),
                })
            })
            .collect()
    });
    source.remote = Some(RemoteSource {
        provider: PROVIDER.into(),
        project_id: item.id.clone(),
        version_id: item.updated.clone(),
        title: item.title.clone(),
        author: item.author.clone(),
        description: item.description.clone(),
        url: page(&item.id),
        ..RemoteSource::default()
    });
    library::write_source(mod_dir, &source)?;
    if let Some(image) = &item.image {
        if let Err(err) = save_icon(image, mod_dir) {
            eprintln!("workshop icon not saved: {err}");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_workshop_folders() {
        assert_eq!(id_of("workshop-378160973").as_deref(), Some("378160973"));
        assert_eq!(id_of("Workshop_378160973 (2)").as_deref(), Some("378160973"));
        assert_eq!(id_of("workshop-tools"), None);
        assert_eq!(id_of("my workshop-378160973"), None);
    }

    #[test]
    fn reads_public_and_full_details() {
        let answer = serde_json::json!({ "response": { "publishedfiledetails": [
            { "publishedfileid": "1", "result": 1, "creator": "7", "title": "Global Positions",
              "description": "[h1]Map[/h1]\r\nShared [b]map[/b]", "time_updated": 5,
              "preview_url": "https://x/y", "children": [{ "publishedfileid": "2" }] },
            { "publishedfileid": "3", "result": 9 },
        ]}});
        let public = read(&answer, false);
        assert_eq!(public.len(), 1);
        assert_eq!(public[0].description, "Map Shared map");
        assert_eq!((public[0].updated.as_str(), &public[0].children), ("5", &None));
        assert_eq!(read(&answer, true)[0].children, Some(vec!["2".to_owned()]));
    }

    /// Asks Steam for a real item: `cargo test workshop_answers -- --ignored`.
    #[test]
    #[ignore = "needs the network"]
    fn workshop_answers() {
        let items = without_key(&["378160973".to_owned()]).expect("answer");
        assert_eq!(items[0].title, "Global Positions");
        assert!(items[0].image.is_some());
    }
}
