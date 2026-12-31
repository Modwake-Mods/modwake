//! Nexus Mods collections: `nxm://<domain>/collections/<slug>/revisions/<n>`.
//!
//! The site lists the files of a collection. Premium accounts download them
//! one after another. For the others, Modwake opens the page of each file and
//! goes on to the next when its link comes back.
//!
//! The collection's own archive holds the authors' FOMOD choices and the order
//! of the mods; without it, the wizards ask and mods keep the site's order.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

use modwake_core::{
    Collection, CollectionLink, CollectionMod, DownloadKind, FomodChoice, FomodWizard, GameId,
};
use modwake_plugin::Plugin;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::{
    downloads,
    error::{CommandError, CommandResult},
    library,
    nexus::{self, NxmLink},
    nexuscatalog, service,
    state::{lock, AppState},
};

/// The parts of a collection link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub domain: String,
    pub slug: String,
    /// `None` for the latest one.
    pub revision: Option<u32>,
}

pub fn parse(url: &str) -> Option<Link> {
    let rest = url.strip_prefix("nxm://")?;
    let path = rest.split('?').next()?.trim_end_matches('/');
    let parts: Vec<&str> = path.split('/').collect();
    let (domain, slug, revision) = match parts.as_slice() {
        [domain, "collections", slug] => (domain, slug, None),
        [domain, "collections", slug, "revisions", "latest"] => (domain, slug, None),
        [domain, "collections", slug, "revisions", number] => {
            (domain, slug, Some(number.parse().ok()?))
        }
        _ => return None,
    };
    let clean = |text: &str| {
        !text.is_empty() && text.len() <= 64 && text.chars().all(|c| c.is_ascii_alphanumeric())
    };
    (clean(domain) && clean(slug)).then(|| Link {
        domain: domain.to_ascii_lowercase(),
        slug: (*slug).to_owned(),
        revision,
    })
}

/// The collection of a game, kept until the user dismisses it.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Saved {
    domain: String,
    collection: Collection,
    /// The authors' FOMOD choices, by file id.
    #[serde(default)]
    choices: HashMap<u64, Value>,
}

/// What is going on with a game's collection in this session.
#[derive(Default)]
struct Run {
    active: bool,
    direct: bool,
    /// Files whose link arrived.
    received: HashSet<u64>,
}

static RUNS: Mutex<Option<HashMap<GameId, Run>>> = Mutex::new(None);

fn with_run<T>(game: &GameId, work: impl FnOnce(&mut Run) -> T) -> T {
    let mut runs = lock(&RUNS);
    work(
        runs.get_or_insert_with(HashMap::new)
            .entry(game.clone())
            .or_default(),
    )
}

fn file(state: &AppState, game: &GameId) -> PathBuf {
    state.dirs.profile_dir(game).join("nexus-collection.json")
}

fn load(state: &AppState, game: &GameId) -> Option<Saved> {
    serde_json::from_str(&fs::read_to_string(file(state, game)).ok()?).ok()
}

fn save(state: &AppState, game: &GameId, saved: &Saved) -> CommandResult<()> {
    let path = file(state, game);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let text =
        serde_json::to_string(saved).map_err(|err| CommandError::Internal(err.to_string()))?;
    fs::write(path, text)?;
    Ok(())
}

/// Installed Nexus files: file id to mod id and whether it is enabled.
fn installed(state: &AppState, game: &GameId) -> CommandResult<HashMap<u64, (i64, bool)>> {
    Ok(service::refresh_mods(state, game)?
        .into_iter()
        .filter_map(|entry| {
            let origin = entry.origin.as_ref()?;
            let file = origin.version_id.parse().ok()?;
            (origin.provider == nexus::PROVIDER).then_some((file, (entry.id, entry.enabled)))
        })
        .collect())
}

/// The collection of a game, with what is installed so far.
pub fn status(state: &AppState, game: &GameId) -> CommandResult<Option<Collection>> {
    let Some(saved) = load(state, game) else {
        return Ok(None);
    };
    let installed = installed(state, game)?;
    // The last mod may have ended in a wizard, after its download.
    let guided = with_run(game, |run| run.active && !run.direct);
    if guided
        && saved
            .collection
            .mods
            .iter()
            .all(|item| !item.selected || installed.contains_key(&item.file_id))
    {
        finish(state, game, &saved);
    }
    let mut collection = saved.collection;
    for item in &mut collection.mods {
        item.installed = installed.contains_key(&item.file_id);
    }
    collection.running = with_run(game, |run| run.active);
    Ok(Some(collection))
}

/// Opens a collection link: reads the list and shows it in the window.
pub fn open(state: &Arc<AppState>, link: Link) {
    let plugin = state
        .plugins()
        .into_iter()
        .find(|plugin| nexus::domain(plugin).is_some_and(|d| d.eq_ignore_ascii_case(&link.domain)));
    let Some(plugin) = plugin else {
        state.notice(
            "error",
            "The game of this collection is not in Modwake.",
            Some(("/add-game", "Add game")),
        );
        return;
    };
    state.notice("info", "Reading the collection.", None);
    let state = Arc::clone(state);
    thread::spawn(move || {
        let game = plugin.manifest.game.id.clone();
        if let Err(err) = read(&state, &plugin, &link) {
            state.log(&format!("collection {} failed: {err}", link.slug));
            state.notice("error", &err.user_message(), None);
            return;
        }
        state.emit("collection-opened", game);
    });
}

const QUERY: &str = "query($slug:String!,$revision:Int,$domain:String){\
    collectionRevision(slug:$slug,revision:$revision,domainName:$domain,viewAdultContent:true){\
    revisionNumber downloadLink \
    collection{name summary user{name} tileImage{thumbnailUrl(size:small)}} \
    externalResources{name resourceType resourceUrl instructions} \
    modFiles{fileId optional file{fileId modId name version sizeInBytes mod{name game{domainName}}}}}}";

fn read(state: &AppState, plugin: &Plugin, link: &Link) -> CommandResult<()> {
    let game = &plugin.manifest.game.id;
    if with_run(game, |run| run.active) {
        return Err(CommandError::Message(
            "Another collection is being installed.".into(),
        ));
    }
    let answer = nexuscatalog::query(
        state,
        QUERY,
        json!({ "slug": link.slug, "revision": link.revision, "domain": link.domain }),
    )?;
    let revision = &answer["collectionRevision"];
    let mut collection = collection_of(revision, link)?;
    let key = nexus::api_key(state).unwrap_or_default();
    collection.direct = nexuscatalog::premium(&key)?;

    let mut choices = HashMap::new();
    match manifest(
        state,
        &key,
        revision["downloadLink"].as_str().unwrap_or_default(),
    ) {
        Ok(manifest) => {
            choices = choices_of(&manifest);
            arrange(&mut collection.mods, &manifest);
        }
        // The list alone is enough to install the mods.
        Err(err) => state.log(&format!("collection archive of {}: {err}", link.slug)),
    }
    with_run(game, |run| *run = Run::default());
    save(
        state,
        game,
        &Saved {
            domain: link.domain.clone(),
            collection,
            choices,
        },
    )
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_owned()
}

fn https(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|url| url.starts_with("https://"))
        .map(str::to_owned)
}

/// Big numbers arrive as text.
fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

fn collection_of(revision: &Value, link: &Link) -> CommandResult<Collection> {
    if revision.is_null() {
        return Err(CommandError::Message(
            "Nexus Mods could not find this collection. It may have been removed.".into(),
        ));
    }
    let mut manual: Vec<CollectionLink> = revision["externalResources"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| CollectionLink {
            name: text(&item["name"]),
            url: https(&item["resourceUrl"]),
            note: text(&item["instructions"]),
        })
        .collect();
    let mut mods = Vec::new();
    for item in revision["modFiles"].as_array().into_iter().flatten() {
        let file = &item["file"];
        let of_game = text(&file["mod"]["game"]["domainName"]).eq_ignore_ascii_case(&link.domain);
        let (Some(file_id), Some(mod_id)) = (number(&file["fileId"]), number(&file["modId"]))
        else {
            continue;
        };
        let name = text(&file["mod"]["name"]);
        let file_name = text(&file["name"]);
        // Files of another game, such as its tools, are not for this one.
        if !of_game {
            manual.push(CollectionLink {
                url: Some(format!(
                    "https://www.nexusmods.com/{}/mods/{mod_id}",
                    text(&file["mod"]["game"]["domainName"])
                )),
                name,
                note: String::new(),
            });
            continue;
        }
        let optional = item["optional"].as_bool() == Some(true);
        mods.push(CollectionMod {
            mod_id,
            file_id,
            name: if name.is_empty() {
                file_name.clone()
            } else {
                name
            },
            file_name,
            version: text(&file["version"]),
            size: number(&file["sizeInBytes"]).unwrap_or_default(),
            optional,
            selected: !optional,
            installed: false,
        });
    }
    let about = &revision["collection"];
    Ok(Collection {
        name: text(&about["name"]),
        author: text(&about["user"]["name"]),
        summary: text(&about["summary"]),
        image: https(&about["tileImage"]["thumbnailUrl"]),
        url: format!(
            "https://www.nexusmods.com/games/{}/collections/{}",
            link.domain, link.slug
        ),
        revision: u32::try_from(number(&revision["revisionNumber"]).unwrap_or_default())
            .unwrap_or_default(),
        mods,
        manual,
        started: false,
        running: false,
        direct: false,
    })
}

#[derive(Deserialize)]
struct Links {
    download_links: Vec<DownloadLink>,
}

#[derive(Deserialize)]
struct DownloadLink {
    #[serde(rename = "URI")]
    uri: String,
}

/// `collection.json` of the collection's archive.
fn manifest(state: &AppState, key: &str, path: &str) -> CommandResult<Value> {
    if !path.starts_with("/v2/") {
        return Err(CommandError::NoSource);
    }
    let links: Links = nexus::get(key, &format!("https://api.nexusmods.com{path}"))?;
    let url = links
        .download_links
        .into_iter()
        .map(|link| link.uri)
        .find(|url| url.starts_with("https://"))
        .ok_or(CommandError::NoSource)?;
    let dir = state.dirs.staging().join(state.unique_id());
    let found = (|| {
        let unpacked = dir.join("files");
        fs::create_dir_all(&unpacked)?;
        let archive = dir.join("collection.7z");
        // Not in the Downloads list: the id belongs to no entry.
        downloads::download(state, "", &url, &archive)?;
        modwake_install::install_archive(&archive, &unpacked)?;
        let text = fs::read_to_string(unpacked.join("collection.json"))?;
        serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|err| CommandError::Internal(err.to_string()))
    })();
    let _ = fs::remove_dir_all(&dir);
    found
}

fn choices_of(manifest: &Value) -> HashMap<u64, Value> {
    manifest["mods"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| item["choices"]["type"].as_str() == Some("fomod"))
        .filter_map(|item| {
            Some((
                number(&item["source"]["fileId"])?,
                item["choices"]["options"].clone(),
            ))
        })
        .collect()
}

/// Sorts the mods by the rules of the collection: a mod installed later wins.
fn arrange(mods: &mut Vec<CollectionMod>, manifest: &Value) {
    let listed: Vec<&Value> = manifest["mods"].as_array().into_iter().flatten().collect();
    // The rules name a file by its hash, tag or name.
    let find = |reference: &Value| {
        listed.iter().find_map(|item| {
            let source = &item["source"];
            let same = |a: &Value, b: &Value| {
                a.as_str()
                    .is_some_and(|a| !a.is_empty() && Some(a) == b.as_str())
            };
            (same(&reference["fileMD5"], &source["md5"])
                || same(&reference["tag"], &source["tag"])
                || same(&reference["logicalFileName"], &source["logicalFilename"]))
            .then(|| number(&source["fileId"]))?
        })
    };
    let mut before: HashMap<u64, Vec<u64>> = HashMap::new();
    for rule in manifest["modRules"].as_array().into_iter().flatten() {
        let (Some(source), Some(other)) = (find(&rule["source"]), find(&rule["reference"])) else {
            continue;
        };
        match rule["type"].as_str() {
            Some("after") => before.entry(source).or_default().push(other),
            Some("before") => before.entry(other).or_default().push(source),
            _ => {}
        }
    }
    let phase: HashMap<u64, u64> = listed
        .iter()
        .filter_map(|item| {
            Some((
                number(&item["source"]["fileId"])?,
                number(&item["phase"]).unwrap_or_default(),
            ))
        })
        .collect();
    let mut left: Vec<CollectionMod> = std::mem::take(mods);
    left.sort_by_key(|item| phase.get(&item.file_id).copied().unwrap_or_default());
    while !left.is_empty() {
        let waiting: HashSet<u64> = left.iter().map(|item| item.file_id).collect();
        // Rules that go in circles are broken at the first mod.
        let next = left
            .iter()
            .position(|item| {
                before.get(&item.file_id).is_none_or(|needs| {
                    needs
                        .iter()
                        .all(|id| *id == item.file_id || !waiting.contains(id))
                })
            })
            .unwrap_or(0);
        mods.push(left.remove(next));
    }
}

/// The authors' FOMOD choices for a file, as positions in its wizard. `None`
/// when there are none or the wizard has changed.
pub fn fomod_choices(
    state: &AppState,
    game: &GameId,
    file_id: &str,
    wizard: &FomodWizard,
) -> Option<Vec<FomodChoice>> {
    if !with_run(game, |run| run.active) {
        return None;
    }
    let saved = load(state, game)?;
    match_choices(saved.choices.get(&file_id.parse().ok()?)?, wizard)
}

fn match_choices(options: &Value, wizard: &FomodWizard) -> Option<Vec<FomodChoice>> {
    let mut out = Vec::new();
    for step in options.as_array()? {
        let name = step["name"].as_str().unwrap_or_default().trim();
        for group in step["groups"].as_array().into_iter().flatten() {
            let picked = group["choices"].as_array()?;
            if picked.is_empty() {
                continue;
            }
            let wanted = group["name"].as_str().unwrap_or_default().trim();
            // Several steps may share a name: the group and options decide.
            let found = wizard
                .steps
                .iter()
                .enumerate()
                .filter(|(_, step)| step.name.trim() == name)
                .flat_map(|(s, step)| {
                    step.groups
                        .iter()
                        .enumerate()
                        .map(move |(g, group)| (s, g, group))
                })
                .filter(|(_, _, group)| group.name.trim() == wanted)
                .find_map(|(s, g, group)| {
                    picked
                        .iter()
                        .map(|choice| {
                            let name = choice["name"].as_str()?.trim();
                            let o = group.options.iter().position(|o| o.name.trim() == name)?;
                            Some(FomodChoice {
                                step: u32::try_from(s).ok()?,
                                group: u32::try_from(g).ok()?,
                                option: u32::try_from(o).ok()?,
                            })
                        })
                        .collect::<Option<Vec<_>>>()
                })?;
            out.extend(found);
        }
    }
    Some(out)
}

/// Whether a file belongs to the collection being installed. Collections may
/// take several files from one mod page, so they do not replace each other.
pub fn includes(state: &AppState, game: &GameId, file_id: u64) -> bool {
    with_run(game, |run| run.active)
        && load(state, game).is_some_and(|saved| {
            saved
                .collection
                .mods
                .iter()
                .any(|item| item.file_id == file_id)
        })
}

fn missing(state: &AppState, game: &GameId, saved: &Saved) -> CommandResult<Vec<CollectionMod>> {
    let installed = installed(state, game)?;
    let received = with_run(game, |run| run.received.clone());
    Ok(saved
        .collection
        .mods
        .iter()
        .filter(|item| {
            item.selected
                && !installed.contains_key(&item.file_id)
                && !received.contains(&item.file_id)
        })
        .cloned()
        .collect())
}

/// Starts or resumes the collection with these files.
pub fn start(
    state: &Arc<AppState>,
    game: &GameId,
    files: &[u64],
    new_profile: bool,
) -> CommandResult<()> {
    let mut saved = load(state, game).ok_or(CommandError::NoSource)?;
    let plugin = state.plugin(game)?;
    library::install_path(&plugin, &state.settings()).ok_or(CommandError::GameNotInstalled)?;
    if !saved.collection.direct && !nexus::handles_links(state) {
        return Err(CommandError::Message(
            "Let Modwake open Nexus Mods links in Settings › Integrations first.".into(),
        ));
    }
    if with_run(game, |run| run.active) {
        return Ok(());
    }
    if new_profile {
        let name = service::free_profile_name(state, game, &saved.collection.name)?;
        service::create_profile(state, game, &name, false)?;
        service::switch_profile(state, game, &name)?;
    }
    for item in &mut saved.collection.mods {
        item.selected = files.contains(&item.file_id);
    }
    saved.collection.started = true;
    save(state, game, &saved)?;

    // Files that are already in the library only have to be turned on.
    let installed = installed(state, game)?;
    let off: Vec<i64> = saved
        .collection
        .mods
        .iter()
        .filter(|item| item.selected)
        .filter_map(|item| installed.get(&item.file_id))
        .filter(|(_, enabled)| !enabled)
        .map(|(id, _)| *id)
        .collect();
    if !off.is_empty() {
        service::set_enabled(state, game, &off, true)?;
    }

    let direct = saved.collection.direct;
    with_run(game, |run| {
        *run = Run {
            active: true,
            direct,
            received: HashSet::new(),
        };
    });
    state.emit("mods-changed", game.clone());
    if direct {
        let state = Arc::clone(state);
        let game = game.clone();
        thread::spawn(move || download_all(&state, &game, &saved));
        Ok(())
    } else {
        next_page(state, game)
    }
}

/// Stops after the file being downloaded.
pub fn stop(state: &AppState, game: &GameId) {
    with_run(game, |run| run.active = false);
    state.emit("mods-changed", game.clone());
}

/// Forgets the collection. Its mods stay.
pub fn dismiss(state: &AppState, game: &GameId) -> CommandResult<()> {
    stop(state, game);
    match fs::remove_file(file(state, game)) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
        _ => Ok(()),
    }
}

fn download_all(state: &Arc<AppState>, game: &GameId, saved: &Saved) {
    let pending = missing(state, game, saved).unwrap_or_default();
    for item in pending {
        if !with_run(game, |run| run.active) {
            break;
        }
        let job = downloads::begin(state, game, DownloadKind::Mod, &item.name, None);
        let dir = state.dirs.downloads().join(&job);
        let link = NxmLink {
            domain: saved.domain.clone(),
            mod_id: item.mod_id,
            file_id: item.file_id,
            key: None,
            expires: None,
        };
        let result = fs::create_dir_all(&dir)
            .map_err(CommandError::from)
            .and_then(|()| nexus::run(state, game, &link, &job, &dir));
        if let Err(err) = &result {
            state.log(&format!("collection mod {} failed: {err}", item.mod_id));
        }
        downloads::finish(state, &job, result);
        let _ = fs::remove_dir_all(&dir);
    }
    finish(state, game, saved);
}

/// Notes that the link of a file arrived and opens the page of the next one.
pub fn received(state: &AppState, game: &GameId, file_id: u64) {
    let guided = with_run(game, |run| {
        run.received.insert(file_id);
        run.active && !run.direct
    });
    if guided && includes(state, game, file_id) {
        if let Err(err) = next_page(state, game) {
            state.notice("error", &err.user_message(), None);
        }
    }
}

/// After a guided download was installed: the last one ends the collection.
pub fn installed_one(state: &AppState, game: &GameId, file_id: u64, ok: bool) {
    if !ok {
        with_run(game, |run| run.received.remove(&file_id));
    }
    if with_run(game, |run| !run.active || run.direct) {
        return;
    }
    let Some(saved) = load(state, game) else {
        return;
    };
    let installed = installed(state, game).unwrap_or_default();
    if saved
        .collection
        .mods
        .iter()
        .all(|item| !item.selected || installed.contains_key(&item.file_id))
    {
        finish(state, game, &saved);
    }
}

fn next_page(state: &AppState, game: &GameId) -> CommandResult<()> {
    let saved = load(state, game).ok_or(CommandError::NoSource)?;
    let Some(item) = missing(state, game, &saved)?.into_iter().next() else {
        return Ok(());
    };
    nexuscatalog::open(
        state,
        &format!(
            "https://www.nexusmods.com/{}/mods/{}?tab=files&file_id={}&nmm=1",
            saved.domain, item.mod_id, item.file_id
        ),
    )
}

/// Puts the collection's mods in its order, after the others.
fn finish(state: &AppState, game: &GameId, saved: &Saved) {
    let stopped = with_run(game, |run| !std::mem::take(&mut run.active));
    if let Err(err) = order(state, game, saved) {
        state.log(&format!("collection order: {err}"));
    }
    state.emit("mods-changed", game.clone());
    let left = missing(state, game, saved).map_or(0, |left| left.len());
    if !stopped && left == 0 {
        state.notice("success", "Collection installed.", None);
    }
}

fn order(state: &AppState, game: &GameId, saved: &Saved) -> CommandResult<()> {
    let current: Vec<i64> = service::refresh_mods(state, game)?
        .into_iter()
        .map(|entry| entry.id)
        .collect();
    let installed = installed(state, game)?;
    let ours: Vec<i64> = saved
        .collection
        .mods
        .iter()
        .filter_map(|item| installed.get(&item.file_id).map(|(id, _)| *id))
        .collect();
    let wanted: Vec<i64> = current
        .iter()
        .copied()
        .filter(|id| !ours.contains(id))
        .chain(ours.iter().copied())
        .collect();
    if wanted != current {
        service::record(state, game, "Before changing the load order")?;
        state.mods().set_order(game, &wanted)?;
        service::auto_deploy(state, game)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use modwake_core::{FomodGroup, FomodGroupKind, FomodOption, FomodOptionKind, FomodStep};

    #[test]
    fn links_are_parsed() {
        let link = parse("nxm://StardewValley/collections/tckf0m/revisions/114").unwrap();
        assert_eq!(link.domain, "stardewvalley");
        assert_eq!((link.slug.as_str(), link.revision), ("tckf0m", Some(114)));
        assert_eq!(
            parse("nxm://x/collections/abc/revisions/latest")
                .unwrap()
                .revision,
            None
        );
        assert!(parse("nxm://x/mods/1/files/2").is_none());
        assert!(parse("nxm://x/collections/../revisions/1").is_none());
    }

    fn sample() -> Collection {
        let file = |id: u64, domain: &str, optional: bool| {
            json!({ "fileId": id, "optional": optional, "file": { "fileId": id, "modId": 7, "name": "F",
                "version": "1", "sizeInBytes": "28359", "mod": { "name": "M", "game": { "domainName": domain } } } })
        };
        let link = parse("nxm://sdv/collections/abc").unwrap();
        collection_of(
            &json!({ "revisionNumber": 3, "collection": { "name": "C", "user": { "name": "U" } },
                "externalResources": [{ "name": "E", "resourceUrl": null }],
                "modFiles": [file(1, "sdv", false), file(2, "sdv", true), file(3, "site", false),
                    { "fileId": 4, "optional": false, "file": null }] }),
            &link,
        )
        .unwrap()
    }

    #[test]
    fn lists_are_read() {
        let found = sample();
        let mods: Vec<(u64, bool, u64)> = found
            .mods
            .iter()
            .map(|m| (m.file_id, m.selected, m.size))
            .collect();
        assert_eq!(mods, [(1, true, 28359), (2, false, 28359)]);
        assert_eq!(found.manual.len(), 2);
        assert_eq!(found.revision, 3);
    }

    #[test]
    fn rules_decide_the_order() {
        let mut mods = sample().mods;
        let manifest = json!({
            "mods": [
                { "source": { "fileId": 1, "md5": "aa" } },
                { "source": { "fileId": 2, "logicalFilename": "Base" } },
            ],
            "modRules": [{ "type": "after", "source": { "fileMD5": "aa" }, "reference": { "logicalFileName": "Base" } }],
        });
        arrange(&mut mods, &manifest);
        assert_eq!(mods.iter().map(|m| m.file_id).collect::<Vec<_>>(), [2, 1]);
        // Rules in circles still end.
        let manifest = json!({
            "mods": manifest["mods"],
            "modRules": [
                { "type": "after", "source": { "fileMD5": "aa" }, "reference": { "logicalFileName": "Base" } },
                { "type": "before", "source": { "fileMD5": "aa" }, "reference": { "logicalFileName": "Base" } },
            ],
        });
        arrange(&mut mods, &manifest);
        assert_eq!(mods.len(), 2);
    }

    #[test]
    fn fomod_choices_are_matched_by_name() {
        let option = |name: &str| FomodOption {
            name: name.into(),
            description: None,
            image: None,
            kind: FomodOptionKind::Optional,
            patterns: Vec::new(),
            flags: Vec::new(),
        };
        let wizard = FomodWizard {
            session: String::new(),
            name: String::new(),
            image: None,
            steps: vec![FomodStep {
                name: "Main".into(),
                visible: None,
                groups: vec![FomodGroup {
                    name: "Size".into(),
                    kind: FomodGroupKind::SelectExactlyOne,
                    options: vec![option("2K"), option("4K")],
                }],
            }],
            preset: Vec::new(),
        };
        let pick = |name: &str| json!([{ "name": "Main", "groups": [{ "name": "Size", "choices": [{ "name": name, "idx": 1 }] }] }]);
        let found = match_choices(&pick("4K"), &wizard).unwrap();
        assert_eq!((found.len(), found[0].option), (1, 1));
        assert!(match_choices(&pick("8K"), &wizard).is_none());
    }
}
