//! Nexus Mods in the Explore tab. The site's GraphQL API searches and
//! describes mods; the files themselves come from its v1 API, which only
//! gives Premium accounts a direct link. Everyone else downloads from the
//! website, whose "Mod manager download" button comes back as an `nxm://`
//! link. Modwake never opens such a link itself: another manager could be
//! the one that gets it.
//!
//! Answers are kept for a while so that browsing does not use up the
//! requests Nexus Mods allows each user.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use modwake_core::{
    CatalogCategory, CatalogChoice, CatalogDetail, CatalogInfo, CatalogMember, CatalogPage,
    CatalogProject, CatalogVersion, Dependency, DependencyKind, DownloadKind,
};
use modwake_plugin::Plugin;
use regex::Regex;
use serde_json::{json, Value};

use crate::{
    catalog::{agent, DownloadRequest, SearchQuery, USER_AGENT},
    downloads,
    error::{CommandError, CommandResult},
    nexus::{self, NxmLink},
    state::{lock, AppState},
};

pub(crate) use crate::nexus::PROVIDER;

const GRAPHQL: &str = "https://api.nexusmods.com/v2/graphql";
const PAGE_LIMIT: u32 = 50;
/// How long an answer is used without asking again.
const FRESH: Duration = Duration::from_secs(15 * 60);
const MAX_CACHED: usize = 200;
/// Wait after "too many requests" when the site does not say how long.
const DEFAULT_PAUSE: Duration = Duration::from_secs(60);
const MAX_PAUSE: Duration = Duration::from_secs(60 * 60);

const MOD_FIELDS: &str = "modId name summary author uploader{name avatar} version pictureUrl fileSize \
    thumbnailLargeUrl downloads endorsements createdAt updatedAt modCategory{name}";

#[derive(Default)]
struct Cache {
    answers: HashMap<String, (Instant, Arc<Value>)>,
    /// No requests until then: the site asked for a pause.
    paused_until: Option<Instant>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with_cache<T>(work: impl FnOnce(&mut Cache) -> T) -> T {
    work(lock(&CACHE).get_or_insert_with(Cache::default))
}

fn key(state: &AppState) -> CommandResult<String> {
    nexus::api_key(state).ok_or_else(|| {
        CommandError::Message("Add your Nexus Mods API key in Settings › Integrations.".into())
    })
}

fn domain(plugin: &Plugin) -> CommandResult<&str> {
    nexus::domain(plugin).ok_or(CommandError::NoSource)
}

/// Runs a query, or answers from the cache. While the site limits requests,
/// an old answer is better than none.
pub(crate) fn query(state: &AppState, query: &str, variables: Value) -> CommandResult<Arc<Value>> {
    let api_key = key(state)?;
    let body = json!({ "query": query, "variables": variables });
    let id = body.to_string();
    let (cached, paused) = with_cache(|cache| {
        (
            cache.answers.get(&id).cloned(),
            cache
                .paused_until
                .is_some_and(|until| until > Instant::now()),
        )
    });
    if let Some((at, answer)) = &cached {
        if at.elapsed() < FRESH || paused {
            return Ok(Arc::clone(answer));
        }
    }
    if paused {
        return Err(nexus::limited());
    }
    match request(&api_key, &body) {
        Ok(answer) => {
            let answer = Arc::new(answer);
            with_cache(|cache| {
                if cache.answers.len() >= MAX_CACHED {
                    let oldest = cache
                        .answers
                        .iter()
                        .min_by_key(|(_, (at, _))| *at)
                        .map(|(id, _)| id.clone());
                    if let Some(oldest) = oldest {
                        cache.answers.remove(&oldest);
                    }
                }
                cache
                    .answers
                    .insert(id, (Instant::now(), Arc::clone(&answer)));
            });
            Ok(answer)
        }
        Err(err) => cached.map(|(_, answer)| answer).ok_or(err),
    }
}

fn request(api_key: &str, body: &Value) -> CommandResult<Value> {
    let mut response = agent()
        .post(GRAPHQL)
        .header("User-Agent", USER_AGENT)
        .header("apikey", api_key)
        .header("Application-Name", "Modwake")
        .header("Application-Version", env!("CARGO_PKG_VERSION"))
        .config()
        .http_status_as_error(false)
        .build()
        .send_json(body)
        .map_err(|err| CommandError::Network(err.to_string()))?;
    match response.status().as_u16() {
        200 => {}
        401 | 403 => {
            return Err(CommandError::Message(
                "Nexus Mods refused the API key. Check it in Settings › Integrations.".into(),
            ))
        }
        429 => {
            let pause = response
                .headers()
                .get("retry-after")
                .and_then(|value| value.to_str().ok())
                .and_then(|value| value.trim().parse().ok())
                .map_or(DEFAULT_PAUSE, Duration::from_secs)
                .min(MAX_PAUSE);
            with_cache(|cache| cache.paused_until = Some(Instant::now() + pause));
            return Err(nexus::limited());
        }
        500..=599 => {
            return Err(CommandError::Message(
                "Nexus Mods is having problems right now. Try again in a while.".into(),
            ))
        }
        status => return Err(CommandError::Network(format!("status {status}"))),
    }
    let mut answer: Value = response
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    if let Some(error) = answer["errors"][0]["message"].as_str() {
        eprintln!("nexus query failed: {error}");
        return Err(CommandError::Message(
            "Nexus Mods could not answer this. The mod may be hidden or removed.".into(),
        ));
    }
    Ok(answer["data"].take())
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

/// The site's own number for the game, which some queries need.
fn game_number(state: &AppState, plugin: &Plugin) -> CommandResult<i64> {
    let answer = query(
        state,
        "query($domain:String){game(domainName:$domain){id}}",
        json!({ "domain": domain(plugin)? }),
    )?;
    answer["game"]["id"]
        .as_i64()
        .ok_or_else(|| CommandError::Message("Nexus Mods does not know this game.".into()))
}

fn mod_url(domain: &str, id: &str) -> String {
    format!("https://www.nexusmods.com/{domain}/mods/{id}")
}

fn project_of(item: &Value, domain: &str) -> CatalogProject {
    let id = item["modId"].as_i64().unwrap_or_default().to_string();
    let author = item["author"]
        .as_str()
        .filter(|author| !author.trim().is_empty())
        .or_else(|| item["uploader"]["name"].as_str())
        .unwrap_or_default();
    CatalogProject {
        url: mod_url(domain, &id),
        slug: id.clone(),
        id,
        title: text(&item["name"]),
        description: plain(&text(&item["summary"])),
        author: author.to_owned(),
        icon: https(&item["thumbnailLargeUrl"]).or_else(|| https(&item["pictureUrl"])),
        downloads: item["downloads"].as_u64().unwrap_or_default(),
        project_type: "mod".into(),
        categories: item["modCategory"]["name"]
            .as_str()
            .map(str::to_owned)
            .into_iter()
            .collect(),
        follows: item["endorsements"].as_u64().unwrap_or_default(),
        updated: text(&item["updatedAt"]),
        game_versions: Vec::new(),
        image: https(&item["pictureUrl"]).or_else(|| https(&item["thumbnailLargeUrl"])),
        created: text(&item["createdAt"]),
        // In kilobytes.
        size: item["fileSize"].as_u64().map(|size| size * 1024),
        avatar: https(&item["uploader"]["avatar"]),
    }
}

pub fn info(state: &AppState, plugin: &Plugin) -> CommandResult<CatalogInfo> {
    let choice = |id: &str, name: &str| CatalogChoice {
        id: id.into(),
        name: name.into(),
    };
    Ok(CatalogInfo {
        id: PROVIDER.into(),
        provider: "Nexus Mods".into(),
        providers: Vec::new(),
        error: None,
        needs_key: nexus::api_key(state).is_none(),
        website: nexus::game_url(plugin),
        project_types: vec![choice("mod", "Mods")],
        loaders: Vec::new(),
        sorts: vec![
            choice("downloads", "Downloads"),
            choice("relevance", "Relevance"),
            choice("endorsements", "Endorsements"),
            choice("createdAt", "Newest"),
            choice("updatedAt", "Recently updated"),
            choice("name", "Name"),
        ],
        search_sort: Some("relevance".into()),
        game_versions: false,
    })
}

const SORTS: &[&str] = &[
    "downloads",
    "relevance",
    "endorsements",
    "createdAt",
    "updatedAt",
    "name",
];

/// Search variables, apart from the request so they can be tested.
fn search_variables(domain: &str, search: &SearchQuery) -> Value {
    let words = search.text.trim();
    let mut filter = json!({
        "op": "AND",
        "gameDomainName": [{ "value": domain, "op": "EQUALS" }],
        "adultContent": [{ "value": false, "op": "EQUALS" }],
    });
    if !words.is_empty() {
        filter["name"] = json!([{ "value": words, "op": "WILDCARD" }]);
    }
    if !search.categories.is_empty() {
        // Any of the picked categories: a mod has only one.
        let names: Vec<Value> = search
            .categories
            .iter()
            .map(|name| json!({ "categoryName": [{ "value": name, "op": "EQUALS" }] }))
            .collect();
        filter["filter"] = json!([{ "op": "OR", "filter": names }]);
    }
    let sort = search
        .sort
        .as_deref()
        .filter(|sort| SORTS.contains(sort))
        .unwrap_or(if words.is_empty() {
            "downloads"
        } else {
            "relevance"
        });
    let direction = if sort == "name" { "ASC" } else { "DESC" };
    json!({
        "filter": filter,
        "sort": [{ sort: { "direction": direction } }],
        "offset": search.offset,
        "count": search.limit.clamp(1, PAGE_LIMIT),
    })
}

pub fn search(
    state: &AppState,
    plugin: &Plugin,
    search: &SearchQuery,
) -> CommandResult<CatalogPage> {
    let domain = domain(plugin)?;
    let answer = query(
        state,
        &format!(
            "query($filter:ModsFilter,$sort:[ModsSort!],$offset:Int,$count:Int){{\
             mods(filter:$filter,sort:$sort,offset:$offset,count:$count){{\
             totalCount nodes{{{MOD_FIELDS}}}}}}}"
        ),
        search_variables(domain, search),
    )?;
    let mods = &answer["mods"];
    Ok(CatalogPage {
        projects: mods["nodes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|item| project_of(item, domain))
            .collect(),
        total: mods["totalCount"]
            .as_u64()
            .and_then(|total| u32::try_from(total).ok())
            .unwrap_or_default(),
        offset: search.offset,
        limit: search.limit.clamp(1, PAGE_LIMIT),
    })
}

/// The game's mod categories. They come from the v1 API: the other one lists
/// the categories of collections.
pub fn categories(state: &AppState, plugin: &Plugin) -> CommandResult<Vec<CatalogCategory>> {
    // Without a key the page asks for one instead of failing.
    let Some(api_key) = nexus::api_key(state) else {
        return Ok(Vec::new());
    };
    let domain = domain(plugin)?;
    let id = format!("categories:{domain}");
    let cached = with_cache(|cache| cache.answers.get(&id).map(|(_, answer)| Arc::clone(answer)));
    let answer = match cached {
        Some(answer) => answer,
        None => {
            let found: Value =
                nexus::get(&api_key, &format!("{}/games/{domain}.json", nexus::API))?;
            let answer = Arc::new(found);
            with_cache(|cache| {
                cache
                    .answers
                    .insert(id, (Instant::now(), Arc::clone(&answer)))
            });
            answer
        }
    };
    let mut names: Vec<String> = answer["categories"]
        .as_array()
        .into_iter()
        .flatten()
        // The entry without a parent is the game itself.
        .filter(|category| category["parent_category"].is_number())
        .filter_map(|category| category["name"].as_str().map(str::to_owned))
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    Ok(names
        .into_iter()
        .map(|name| CatalogCategory {
            label: name.clone(),
            name,
            header: "categories".into(),
        })
        .collect())
}

fn check_id(id: &str) -> CommandResult<u64> {
    id.parse().map_err(|_| CommandError::NoVersion)
}

pub fn project(state: &AppState, plugin: &Plugin, id: &str) -> CommandResult<CatalogDetail> {
    let number = check_id(id)?;
    let domain = domain(plugin)?;
    let game = game_number(state, plugin)?;
    let answer = query(
        state,
        &format!(
            "query($mod:ID!,$game:ID!){{mod(modId:$mod,gameId:$game){{{MOD_FIELDS} description}}}}"
        ),
        json!({ "mod": number.to_string(), "game": game.to_string() }),
    )?;
    let item = &answer["mod"];
    if !item.is_object() {
        return Err(CommandError::Message(
            "Nexus Mods could not find this mod. It may have been removed.".into(),
        ));
    }
    let project = project_of(item, domain);
    let uploader = text(&item["uploader"]["name"]);
    Ok(CatalogDetail {
        body: bbcode(&text(&item["description"])),
        gallery: Vec::new(),
        links: vec![modwake_core::CatalogLink {
            label: "Nexus Mods page".into(),
            url: project.url.clone(),
        }],
        members: if uploader.is_empty() {
            Vec::new()
        } else {
            vec![CatalogMember {
                name: uploader,
                role: "Uploader".into(),
                avatar: https(&item["uploader"]["avatar"]),
            }]
        },
        license: None,
        loaders: Vec::new(),
        published: text(&item["createdAt"]),
        client_side: String::new(),
        server_side: String::new(),
        project,
    })
}

/// The "Requirements" of a mod page: other mods of the game, and pages
/// elsewhere. Those of other games, such as modding programs, are left out.
pub fn dependencies(state: &AppState, plugin: &Plugin, id: &str) -> CommandResult<Vec<Dependency>> {
    let number = check_id(id)?;
    let domain = domain(plugin)?;
    let game = game_number(state, plugin)?;
    let answer = query(
        state,
        "query($mod:ID!,$game:ID!){mod(modId:$mod,gameId:$game){modRequirements{\
         nexusRequirements(count:50){nodes{modId modName gameId url externalRequirement notes}}}}}",
        json!({ "mod": number.to_string(), "game": game.to_string() }),
    )?;
    Ok(requirements(&answer, domain, id, &game.to_string()))
}

fn requirements(answer: &Value, domain: &str, own: &str, game: &str) -> Vec<Dependency> {
    let plain = |value: &Value| match value {
        Value::Number(number) => number.to_string(),
        other => text(other),
    };
    answer["mod"]["modRequirements"]["nexusRequirements"]["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let name = text(&item["modName"]);
            let note = text(&item["notes"]);
            if item["externalRequirement"].as_bool() == Some(true) {
                let url = https(&item["url"])?;
                return Some(Dependency {
                    provider: "web".into(),
                    project_id: url.clone(),
                    name: if name.is_empty() { url.clone() } else { name },
                    url,
                    note,
                    ..Dependency::default()
                });
            }
            let project_id = plain(&item["modId"]);
            if project_id.is_empty() || project_id == own || plain(&item["gameId"]) != game {
                return None;
            }
            // Authors list optional mods here too, and say so in the notes.
            let optional = {
                let note = note.to_lowercase();
                note.contains("optional") || note.contains("recommended")
            };
            Some(Dependency {
                provider: PROVIDER.into(),
                url: mod_url(domain, &project_id),
                project_id,
                name,
                kind: if optional {
                    DependencyKind::Optional
                } else {
                    DependencyKind::Required
                },
                note,
            })
        })
        .collect()
}

/// Files of a mod with their category, newest first. Removed ones are left out.
fn files(
    state: &AppState,
    plugin: &Plugin,
    id: &str,
) -> CommandResult<Vec<(String, CatalogVersion)>> {
    let number = check_id(id)?;
    let game = game_number(state, plugin)?;
    let answer = query(
        state,
        "query($mod:ID!,$game:ID!){modFiles(modId:$mod,gameId:$game){\
         fileId name version category date sizeInBytes description changelogText uri totalDownloads}}",
        json!({ "mod": number.to_string(), "game": game.to_string() }),
    )?;
    let mut found: Vec<(i64, String, CatalogVersion)> = answer["modFiles"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|file| {
            let category = text(&file["category"]);
            if matches!(category.as_str(), "REMOVED" | "ARCHIVED") {
                return None;
            }
            let date = file["date"].as_i64().unwrap_or_default();
            let changes: Vec<String> = file["changelogText"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|line| line.as_str().map(|line| format!("- {}", bbcode(line))))
                .collect();
            let description = bbcode(&text(&file["description"]));
            let size = &file["sizeInBytes"];
            Some((
                date,
                category.clone(),
                CatalogVersion {
                    id: file["fileId"].as_i64()?.to_string(),
                    name: text(&file["name"]),
                    version_number: text(&file["version"]),
                    changelog: [description, changes.join("\n")]
                        .into_iter()
                        .filter(|part| !part.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join("\n\n"),
                    game_versions: Vec::new(),
                    loaders: Vec::new(),
                    version_type: category.to_ascii_lowercase().replace('_', " "),
                    published: iso_date(date),
                    downloads: file["totalDownloads"].as_u64().unwrap_or_default(),
                    file_name: file["uri"].as_str().map(str::to_owned),
                    size: size
                        .as_u64()
                        .or_else(|| size.as_str().and_then(|size| size.parse().ok())),
                },
            ))
        })
        .collect();
    found.sort_by_key(|(date, ..)| std::cmp::Reverse(*date));
    Ok(found
        .into_iter()
        .map(|(_, category, version)| (category, version))
        .collect())
}

/// `YYYY-MM-DDTHH:MM:SSZ` of a Unix time.
fn iso_date(seconds: i64) -> String {
    let days = seconds.div_euclid(86_400);
    let rest = seconds.rem_euclid(86_400);
    // Days to a civil date, counting years from March.
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest / 60 % 60,
        rest % 60
    )
}

pub fn versions(
    state: &AppState,
    plugin: &Plugin,
    project: &str,
) -> CommandResult<Vec<CatalogVersion>> {
    Ok(files(state, plugin, project)?
        .into_iter()
        .map(|(_, version)| version)
        .collect())
}

/// Downloads a file with a Premium account. With a free one, opens the
/// file's page in the browser and returns `None`. The page's "Mod manager
/// download" button is only asked for when its link comes back to Modwake;
/// otherwise the plain files page opens.
pub fn download(
    state: &Arc<AppState>,
    plugin: &Plugin,
    request: &DownloadRequest,
) -> CommandResult<Option<String>> {
    let api_key = key(state)?;
    let mod_id = check_id(&request.project)?;
    let domain = domain(plugin)?.to_ascii_lowercase();
    let file = match &request.version {
        Some(id) => check_id(id)?,
        None => {
            let files = files(state, plugin, &request.project)?;
            let newest = files
                .iter()
                .find(|(category, _)| category == "MAIN")
                .or_else(|| files.first())
                .ok_or(CommandError::NoVersion)?;
            check_id(&newest.1.id)?
        }
    };

    if !premium(&api_key)? {
        let page = mod_url(&domain, &request.project);
        let here = nexus::handles_links(state);
        let url = if here {
            format!("{page}?tab=files&file_id={file}&nmm=1")
        } else {
            format!("{page}?tab=files")
        };
        open(state, &url)?;
        if here {
            state.notice(
                "info",
                "Nexus Mods only lets Premium accounts download from other apps. Press \"Slow download\" on the page that opened.",
                None,
            );
        } else {
            state.notice(
                "info",
                "Download the file from the page that opened and drop it on the game.",
                Some(("/settings/integrations", "Open Integrations")),
            );
        }
        return Ok(None);
    }

    let game = request.game.clone();
    let job = downloads::begin(state, &game, DownloadKind::Mod, &request.title, None);
    let link = NxmLink {
        domain,
        mod_id,
        file_id: file,
        key: None,
        expires: None,
    };
    downloads::spawn(state, job.clone(), move |state, job, dir| {
        nexus::run(state, &game, &link, job, dir)
    });
    Ok(Some(job))
}

/// Whether the key's account is Premium, asked once per key and session.
pub(crate) fn premium(api_key: &str) -> CommandResult<bool> {
    static KNOWN: Mutex<Option<(String, bool, Instant)>> = Mutex::new(None);
    if let Some((known, premium, at)) = lock(&KNOWN).as_ref() {
        if known == api_key && at.elapsed() < FRESH {
            return Ok(*premium);
        }
    }
    let premium = nexus::is_premium(api_key)?;
    *lock(&KNOWN) = Some((api_key.to_owned(), premium, Instant::now()));
    Ok(premium)
}

pub(crate) fn open(state: &AppState, url: &str) -> CommandResult<()> {
    use tauri_plugin_opener::OpenerExt;
    let app = state
        .app
        .get()
        .ok_or_else(|| CommandError::Internal("no window".into()))?;
    app.opener()
        .open_url(url, None::<&str>)
        .map_err(|err| CommandError::Internal(err.to_string()))
}

fn pattern(
    cell: &'static std::sync::OnceLock<Option<Regex>>,
    source: &str,
) -> Option<&'static Regex> {
    cell.get_or_init(|| Regex::new(source).ok()).as_ref()
}

/// Text without tags, for one-line summaries.
pub(crate) fn plain(source: &str) -> String {
    static TAGS: std::sync::OnceLock<Option<Regex>> = std::sync::OnceLock::new();
    let clean = match pattern(&TAGS, r"(?i)<[^>]{1,200}>|\[/?(?:[a-z]+[1-6]?|\*)(?:=[^\]]{0,300})?\]") {
        Some(tags) => tags.replace_all(source, " ").into_owned(),
        None => source.to_owned(),
    };
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Turns the BBCode of Nexus Mods descriptions into HTML. The window
/// sanitizes it like any other page, so only the looks matter here.
fn bbcode(source: &str) -> String {
    static TAG: std::sync::OnceLock<Option<Regex>> = std::sync::OnceLock::new();
    let Some(tag) = pattern(&TAG, r"(?i)\[(/?)([a-z]+|\*)(?:[= ]([^\]]{0,600}))?\]") else {
        return source.to_owned();
    };
    let source = source.replace("\r\n", "\n").replace('\u{feff}', "");
    let mut out = String::with_capacity(source.len() + source.len() / 4);
    let mut at = 0;
    // Set while the text until the closing tag is an address, not content.
    let mut address: Option<(String, usize)> = None;
    for found in tag.captures_iter(&source) {
        let Some(whole) = found.get(0) else { continue };
        let closing = !found[1].is_empty();
        let name = found[2].to_ascii_lowercase();
        let value = found
            .get(3)
            .map(|value| value.as_str().trim().trim_matches(['"', '\'']))
            .unwrap_or_default();
        if let Some((open, start)) = &address {
            if closing && *open == name {
                let inside = source[*start..whole.start()].trim();
                match name.as_str() {
                    "img" => out.push_str(&image(inside)),
                    "youtube" => out.push_str(&video(inside)),
                    _ => out.push_str(&link(inside, Some(inside))),
                }
                address = None;
                at = whole.end();
            }
            continue;
        }
        out.push_str(&source[at..whole.start()]);
        at = whole.end();
        let html = match (name.as_str(), closing) {
            ("img" | "youtube", false) => {
                address = Some((name, whole.end()));
                continue;
            }
            ("url", false) if value.is_empty() => {
                address = Some((name, whole.end()));
                continue;
            }
            ("url", false) => link(value, None),
            ("url", true) => "</a>".into(),
            ("b" | "i" | "u" | "s", _) => {
                let html = match name.as_str() {
                    "b" => "strong",
                    "i" => "em",
                    "u" => "ins",
                    _ => "del",
                };
                format!("<{}{html}>", if closing { "/" } else { "" })
            }
            ("list", false) if value.is_empty() => "<ul>".into(),
            ("list", false) => "<ul>".into(),
            ("list", true) => "</ul>".into(),
            ("*", false) => "<li>".into(),
            ("*", true) => "</li>".into(),
            ("quote", false) => "<blockquote>".into(),
            ("quote", true) => "</blockquote>".into(),
            ("code", false) => "<pre>".into(),
            ("code", true) => "</pre>".into(),
            ("spoiler", false) => "<details><summary>Spoiler</summary>".into(),
            ("spoiler", true) => "</details>".into(),
            ("center", false) => "<div align=\"center\">".into(),
            ("right", false) => "<div align=\"right\">".into(),
            ("center" | "right", true) => "</div>".into(),
            ("line" | "hr", false) => "<hr>".into(),
            // Looks the app decides by itself.
            ("size" | "color" | "font" | "left" | "heading" | "line" | "hr" | "email", _) => {
                String::new()
            }
            // Not a tag: text in brackets, such as "[Optional]".
            _ => whole.as_str().to_owned(),
        };
        out.push_str(&html);
    }
    out.push_str(&source[at.min(source.len())..]);
    // A blank line would end the HTML block and start Markdown, which reads
    // indented text as code.
    out.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn link(url: &str, label: Option<&str>) -> String {
    let safe = url.starts_with("https://") || url.starts_with("http://");
    let href = if safe { escape(url) } else { String::new() };
    match label {
        Some(label) => format!("<a href=\"{href}\">{}</a>", escape(label)),
        None => format!("<a href=\"{href}\">"),
    }
}

fn image(url: &str) -> String {
    if url.starts_with("https://") {
        format!("<img src=\"{}\">", escape(url))
    } else {
        String::new()
    }
}

fn video(id: &str) -> String {
    let safe = !id.is_empty()
        && id.len() <= 32
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    if safe {
        link(
            &format!("https://www.youtube.com/watch?v={id}"),
            Some("Watch the video on YouTube"),
        )
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptions_become_html() {
        assert_eq!(
            bbcode("[size=5][b]Install[/b][/size]\n<br />\n\n[url=https://a.b/c]guide[/url]"),
            "<strong>Install</strong>\n<br />\n<a href=\"https://a.b/c\">guide</a>"
        );
        assert_eq!(
            bbcode("[img width=20,height=20]https://a.b/x.png[/img]"),
            "<img src=\"https://a.b/x.png\">"
        );
        assert_eq!(
            bbcode("[list][*]one[/*][/list] [Optional]"),
            "<ul><li>one</li></ul> [Optional]"
        );
        assert_eq!(
            bbcode("[url]https://a.b[/url]"),
            "<a href=\"https://a.b\">https://a.b</a>"
        );
        assert_eq!(bbcode("[url=javascript:x]a[/url]"), "<a href=\"\">a</a>");
    }

    #[test]
    fn summaries_lose_their_tags() {
        assert_eq!(plain("A [b]good[/b]<br />mod"), "A good mod");
    }

    #[test]
    fn requirements_keep_what_the_game_needs() {
        let answer = json!({ "mod": { "modRequirements": { "nexusRequirements": { "nodes": [
            { "modId": "2400", "modName": "SMAPI", "gameId": "1303", "url": "", "externalRequirement": false, "notes": "" },
            { "modId": "7", "modName": "Extra", "gameId": "1303", "url": "", "externalRequirement": false, "notes": "Optional, adds maps" },
            { "modId": "1", "modName": "Program", "gameId": "2295", "url": "", "externalRequirement": false, "notes": "" },
            { "modId": "5", "modName": "Itself", "gameId": "1303", "url": "", "externalRequirement": false, "notes": "" },
            { "modId": "", "modName": "Loader", "gameId": "", "url": "https://loader.dev", "externalRequirement": true, "notes": "" },
        ] } } } });
        let found = requirements(&answer, "stardewvalley", "5", "1303");
        let names: Vec<&str> = found.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["SMAPI", "Extra", "Loader"]);
        assert_eq!(found[1].kind, DependencyKind::Optional);
        assert_eq!(found[2].provider, "web");
    }

    #[test]
    fn dates_are_civil() {
        assert_eq!(iso_date(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso_date(1_709_210_096), "2024-02-29T12:34:56Z");
    }

    #[test]
    fn searches_filter_by_game_words_and_category() {
        let variables = search_variables(
            "stardewvalley",
            &SearchQuery {
                text: " farm ".into(),
                project_type: None,
                loader: None,
                game_version: None,
                categories: vec!["Maps".into(), "Crops".into()],
                sort: Some("random".into()),
                offset: 40,
                limit: 500,
            },
        );
        assert_eq!(variables["filter"]["name"][0]["value"], "farm");
        assert_eq!(variables["filter"]["filter"][0]["op"], "OR");
        // An unknown order falls back to the default.
        assert!(variables["sort"][0]["relevance"].is_object());
        assert_eq!(variables["count"], PAGE_LIMIT);
    }
}
