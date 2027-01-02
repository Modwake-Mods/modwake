//! Installs the mod loaders a plugin declares (`[[loaders]]`) into the game
//! or one of its instances, the way a launcher would: version lists come
//! from the loader's publisher, the files are written into the game folder
//! and, when the loader ships its own installer, that installer runs with a
//! program found on the computer (`[[runtimes]]`), never downloaded.
//!
//! Nothing here knows a particular game. Values from the network (version
//! names) only reach paths and arguments after [`clean_version`].

use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap},
    fs,
    path::{Component, Path, PathBuf},
    process::Command,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

use modwake_core::{
    DownloadKind, DownloadState, GameId, InstalledLoader, LoaderInfo, RuntimeInfo, VersionChoice,
};
use modwake_plugin::{
    expand_template, Access, LoaderSection, Plugin, RuntimeSection, Sandbox, VersionListSpec,
};
use serde_json::{Map, Value};

use crate::{
    catalog::{agent, check_url, USER_AGENT},
    downloads,
    error::{CommandError, CommandResult},
    instances,
    library::{self, PathVars},
    state::AppState,
};

const CACHE_FOR: Duration = Duration::from_secs(15 * 60);
const MAX_JSON: u64 = 32 * 1024 * 1024;

/// Version lists by URL, so opening the dialog twice does not fetch twice.
static CACHE: LazyLock<Mutex<HashMap<String, (Instant, Arc<Value>)>>> =
    LazyLock::new(Mutex::default);

fn message(text: impl Into<String>) -> CommandError {
    CommandError::Message(text.into())
}

/// The loaders a plugin offers, with whether the program each installer
/// needs is on this computer.
pub fn list(plugin: &Plugin) -> Vec<LoaderInfo> {
    let vars = system_vars(None);
    plugin
        .manifest
        .loaders
        .iter()
        .map(|loader| LoaderInfo {
            id: loader.id.clone(),
            name: loader.name.clone(),
            description: loader.description.clone(),
            recommended: loader.recommended,
            runtime: runtime_of(plugin, loader).map(|runtime| RuntimeInfo {
                id: runtime.id.clone(),
                name: runtime.name.clone(),
                path: find_runtime(runtime, &vars).map(|path| path.to_string_lossy().into_owned()),
                missing: runtime.missing.clone(),
            }),
        })
        .collect()
}

fn runtime_of<'a>(plugin: &'a Plugin, loader: &LoaderSection) -> Option<&'a RuntimeSection> {
    let id = loader.install.iter().find_map(|step| step.run.as_ref())?;
    plugin
        .manifest
        .runtimes
        .iter()
        .find(|runtime| &runtime.id == id)
}

fn loader<'a>(plugin: &'a Plugin, id: &str) -> CommandResult<&'a LoaderSection> {
    plugin
        .manifest
        .loaders
        .iter()
        .find(|loader| loader.id == id)
        .ok_or_else(|| {
            message(format!(
                "{} has no loader called {id}.",
                plugin.manifest.game.name
            ))
        })
}

/// Versions of the game, newest first. Without `all`, only stable ones.
pub fn game_versions(
    state: &AppState,
    plugin: &Plugin,
    all: bool,
) -> CommandResult<Vec<VersionChoice>> {
    let spec = plugin
        .manifest
        .game_versions
        .as_ref()
        .ok_or_else(|| message("This game does not list its versions."))?;
    // The publisher's order is kept: game versions are not always numbers.
    let mut list = versions(state, plugin, spec, &BTreeMap::new(), false)?;
    if !all {
        list.retain(|version| version.stable);
    }
    Ok(list)
}

/// Versions of a loader for one game version, newest first.
pub fn loader_versions(
    state: &AppState,
    plugin: &Plugin,
    loader_id: &str,
    game_version: &str,
) -> CommandResult<Vec<VersionChoice>> {
    let section = loader(plugin, loader_id)?;
    let spec = &section.versions;
    let game_version = clean_version(game_version)?;
    if section.unsupported.contains(&game_version) {
        return Ok(Vec::new());
    }
    let vars = BTreeMap::from([("game_version", game_version)]);
    versions(state, plugin, spec, &vars, true)
}

fn versions(
    state: &AppState,
    plugin: &Plugin,
    spec: &VersionListSpec,
    vars: &BTreeMap<&str, String>,
    sort: bool,
) -> CommandResult<Vec<VersionChoice>> {
    let document = fetch_json(state, plugin, &fill(&spec.url, vars))?;
    let mut out = read_versions(&document, spec, vars, sort);
    let named = match &spec.recommended {
        Some(recommended) => fetch_json(state, plugin, &fill(&recommended.url, vars))
            .ok()
            .and_then(|document| {
                select(&document, &fill(&recommended.path, vars))
                    .into_iter()
                    .next()
                    .and_then(text_of)
            }),
        None => None,
    };
    let pick = named
        .and_then(|name| out.iter().position(|version| version.version == name))
        .or_else(|| out.iter().position(|version| version.stable))
        .or(if out.is_empty() { None } else { Some(0) });
    if let Some(index) = pick {
        out[index].recommended = true;
    }
    Ok(out)
}

/// The versions a list document holds, as `spec` reads them.
fn read_versions(
    document: &Value,
    spec: &VersionListSpec,
    vars: &BTreeMap<&str, String>,
    sort: bool,
) -> Vec<VersionChoice> {
    let strip = spec.strip.as_ref().map(|text| fill(text, vars));
    let mut out: Vec<VersionChoice> = Vec::new();
    // A path that ends at an array means its elements.
    let items = select(document, &fill(&spec.items, vars))
        .into_iter()
        .flat_map(|item| match item {
            Value::Array(list) => list.iter().collect::<Vec<_>>(),
            other => vec![other],
        });
    for item in items {
        let raw = if spec.version.is_empty() {
            Some(item)
        } else {
            select(item, &spec.version).into_iter().next()
        };
        let Some(mut version) = raw.and_then(text_of) else {
            continue;
        };
        if let Some(prefix) = &strip {
            if let Some(rest) = version.strip_prefix(prefix.as_str()) {
                version = rest.to_owned();
            }
        }
        if clean_version(&version).is_err() || out.iter().any(|known| known.version == version) {
            continue;
        }
        let stable = match &spec.stable {
            Some(path) => match select(item, path).into_iter().next() {
                Some(Value::Bool(flag)) => *flag,
                Some(value) => {
                    text_of(value).as_deref()
                        == Some(spec.stable_value.as_deref().unwrap_or("true"))
                }
                None => false,
            },
            None => !is_prerelease(&version),
        };
        out.push(VersionChoice {
            version,
            stable,
            recommended: false,
        });
    }
    if sort {
        out.sort_by(|a, b| compare_versions(&b.version, &a.version));
    }
    out
}

fn fetch_json(state: &AppState, plugin: &Plugin, url: &str) -> CommandResult<Arc<Value>> {
    if let Some((at, value)) = CACHE.lock().unwrap_or_else(|p| p.into_inner()).get(url) {
        if at.elapsed() < CACHE_FOR {
            return Ok(Arc::clone(value));
        }
    }
    check_url(state, plugin, url)?;
    let mut response = agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    let value: Value = response
        .body_mut()
        .with_config()
        .limit(MAX_JSON)
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    let value = Arc::new(value);
    CACHE
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .insert(url.to_owned(), (Instant::now(), Arc::clone(&value)));
    Ok(value)
}

/// Values at a `/`-separated path. `*` takes every element (or value) and
/// `name[key=value]` the elements of array `name` whose `key` is `value`.
pub(crate) fn select<'a>(root: &'a Value, path: &str) -> Vec<&'a Value> {
    let mut current = vec![root];
    for segment in path.split('/').filter(|segment| !segment.is_empty()) {
        let mut next = Vec::new();
        for value in current {
            if segment == "*" {
                match value {
                    Value::Array(items) => next.extend(items.iter()),
                    Value::Object(map) => next.extend(map.values()),
                    _ => {}
                }
            } else if let Some((name, filter)) =
                segment.strip_suffix(']').and_then(|s| s.split_once('['))
            {
                let Some((key, wanted)) = filter.split_once('=') else {
                    continue;
                };
                let target = if name.is_empty() {
                    Some(value)
                } else {
                    value.get(name)
                };
                if let Some(Value::Array(items)) = target {
                    next.extend(
                        items.iter().filter(|item| {
                            item.get(key).and_then(text_of).as_deref() == Some(wanted)
                        }),
                    );
                }
            } else if let (Value::Array(items), Ok(index)) = (value, segment.parse::<usize>()) {
                next.extend(items.get(index));
            } else if let Some(found) = value.get(segment) {
                next.push(found);
            }
        }
        current = next;
    }
    current
}

fn text_of(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(flag) => Some(flag.to_string()),
        _ => None,
    }
}

/// A version name safe to put in a path or an argument.
fn clean_version(version: &str) -> CommandResult<String> {
    let version = version.trim();
    let safe = !version.is_empty()
        && version.len() <= 64
        && !version.starts_with('.')
        && version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | '+'));
    if safe {
        Ok(version.to_owned())
    } else {
        Err(message(format!(
            "{version:?} is not a version Modwake can use."
        )))
    }
}

/// Alpha, beta, release candidate, pre-release or snapshot.
fn is_prerelease(version: &str) -> bool {
    let lower = version.to_ascii_lowercase();
    ["alpha", "beta", "rc", "pre", "snapshot"]
        .iter()
        .any(|tag| lower.contains(tag))
}

/// Compares versions part by part, numbers as numbers. A version with a
/// pre-release tag comes before the same version without it.
pub(crate) fn compare_versions(a: &str, b: &str) -> Ordering {
    let split = |text: &str| -> (String, String) {
        match text.find(['-', '+']) {
            Some(at) => (text[..at].to_owned(), text[at + 1..].to_owned()),
            None => (text.to_owned(), String::new()),
        }
    };
    let (main_a, tag_a) = split(a);
    let (main_b, tag_b) = split(b);
    match compare_parts(&main_a, &main_b) {
        Ordering::Equal => match (tag_a.is_empty(), tag_b.is_empty()) {
            (true, true) => Ordering::Equal,
            (true, false) => Ordering::Greater,
            (false, true) => Ordering::Less,
            (false, false) => compare_parts(&tag_a, &tag_b),
        },
        other => other,
    }
}

fn compare_parts(a: &str, b: &str) -> Ordering {
    let parts = |text: &str| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut last: Option<bool> = None;
        for c in text.chars() {
            if !c.is_ascii_alphanumeric() {
                last = None;
                continue;
            }
            let digit = c.is_ascii_digit();
            match (last, out.last_mut()) {
                (Some(kind), Some(part)) if kind == digit => part.push(c),
                _ => out.push(c.to_string()),
            }
            last = Some(digit);
        }
        out
    };
    let (a, b) = (parts(a), parts(b));
    for (x, y) in a.iter().zip(&b) {
        let order = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            (Ok(_), Err(_)) => Ordering::Greater,
            (Err(_), Ok(_)) => Ordering::Less,
            _ => x.cmp(y),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len())
}

/// Replaces `{key}` with its value. Unknown keys stay.
fn fill(template: &str, vars: &BTreeMap<&str, String>) -> String {
    let mut out = template.to_owned();
    for (key, value) in vars {
        out = out.replace(&format!("{{{key}}}"), value);
    }
    out
}

/// The system folders (`appdata`, `home`...) and, when given, `game`.
fn system_vars(game: Option<&Path>) -> Vec<(String, PathBuf)> {
    PathVars::system(game)
        .pairs()
        .into_iter()
        .map(|(key, path)| (key.to_owned(), path.to_path_buf()))
        .collect()
}

/// Expands the placeholders of a path, with `*` segments matching any one
/// folder name. Matches come newest-looking first.
fn expand_glob(template: &str, vars: &[(String, PathBuf)]) -> Vec<PathBuf> {
    let pairs: Vec<(&str, &Path)> = vars
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_path()))
        .collect();
    let Some(expanded) = expand_template(template, &pairs) else {
        return Vec::new();
    };
    let mut current = vec![PathBuf::new()];
    for part in expanded.components() {
        let mut next = Vec::new();
        let piece = part.as_os_str().to_string_lossy();
        for base in current {
            if piece.contains('*') {
                let (prefix, suffix) = piece.split_once('*').unwrap_or((&piece, ""));
                let Ok(entries) = fs::read_dir(&base) else {
                    continue;
                };
                let mut found: Vec<PathBuf> = entries
                    .flatten()
                    .filter(|entry| {
                        let name = entry.file_name().to_string_lossy().into_owned();
                        name.starts_with(prefix)
                            && name.ends_with(suffix)
                            && name.len() >= prefix.len() + suffix.len()
                    })
                    .map(|entry| entry.path())
                    .collect();
                found.sort_by(|a, b| compare_versions(&b.to_string_lossy(), &a.to_string_lossy()));
                next.extend(found);
            } else {
                let mut path = base;
                path.push(part.as_os_str());
                next.push(path);
            }
        }
        current = next;
    }
    current.into_iter().filter(|path| path.is_file()).collect()
}

/// Where a runtime is on this computer, looking at the plugin's candidates,
/// then the environment, then `PATH`.
fn find_runtime(runtime: &RuntimeSection, vars: &[(String, PathBuf)]) -> Option<PathBuf> {
    for candidate in &runtime.candidates {
        if let Some(found) = expand_glob(candidate, vars).into_iter().next() {
            return Some(found);
        }
    }
    for (variable, inside) in &runtime.env {
        if let Some(home) = std::env::var_os(variable) {
            let path = PathBuf::from(home).join(inside);
            if path.is_file() {
                return Some(path);
            }
        }
    }
    let command = runtime.command.as_ref()?;
    let names: Vec<String> = if cfg!(windows) {
        vec![format!("{command}.exe"), command.clone()]
    } else {
        vec![command.clone()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|path| path.is_file())
}

/// The game folder the plugin finds, where launchers keep their versions:
/// the same for every instance.
fn root_of(plugin: &Plugin, state: &AppState) -> CommandResult<PathBuf> {
    let settings = state.settings().clone();
    library::base_path(plugin, &settings).ok_or(CommandError::GameNotInstalled)
}

/// Folder and name of an instance; the game folder when the game has none.
fn instance_of(
    plugin: &Plugin,
    state: &AppState,
    id: &str,
    root: &Path,
) -> CommandResult<(PathBuf, String, Option<String>)> {
    if plugin.manifest.instances.is_none() {
        return Ok((root.to_path_buf(), plugin.manifest.game.name.clone(), None));
    }
    let settings = state.settings().clone();
    instances::list(plugin, &settings)
        .into_iter()
        .find(|instance| instance.info.id == id)
        .map(|instance| {
            (
                PathBuf::from(instance.info.path),
                instance.info.name,
                instance.info.loader,
            )
        })
        .ok_or_else(|| message("That instance is gone."))
}

/// Paths a loader step may write: inside the game folder or the instance,
/// or a folder the plugin may write and the user did not revoke.
struct Writer {
    roots: Vec<PathBuf>,
    sandbox: Sandbox,
    paths: Vec<(String, PathBuf)>,
}

impl Writer {
    fn path(&self, template: &str, vars: &BTreeMap<&str, String>) -> CommandResult<PathBuf> {
        let text = fill(template, vars);
        let unsafe_path = || CommandError::UnsafePath(text.clone());
        let pairs: Vec<(&str, &Path)> = self
            .paths
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_path()))
            .collect();
        let path = expand_template(&text, &pairs).ok_or_else(unsafe_path)?;
        if path
            .components()
            .any(|part| matches!(part, Component::ParentDir))
        {
            return Err(unsafe_path());
        }
        if self.roots.iter().any(|root| path.starts_with(root)) {
            return Ok(path);
        }
        self.sandbox
            .check_path(Access::Write, &path)
            .map(|_| path)
            .map_err(|_| CommandError::PermissionRevoked(template.to_owned()))
    }
}

struct Job {
    game: GameId,
    instance: String,
    loader: LoaderSection,
    runtime: Option<(String, PathBuf)>,
    vars: BTreeMap<&'static str, String>,
    writer: Writer,
    profile: Option<modwake_plugin::LoaderProfileSection>,
    installed: Option<PathBuf>,
}

/// Installs a loader version into an instance (`default` for the game
/// folder) in the background, as an entry of the Downloads list. A loader
/// Modwake installed there before is replaced; one the instance already
/// had from elsewhere is kept, and this fails.
pub fn start(
    state: &Arc<AppState>,
    game: &GameId,
    instance_id: &str,
    loader_id: &str,
    game_version: &str,
    loader_version: &str,
) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let section = loader(&plugin, loader_id)?.clone();
    let game_version = clean_version(game_version)?;
    let loader_version = clean_version(loader_version)?;
    let root = root_of(&plugin, state)?;
    let (instance_dir, instance_name, current) = instance_of(&plugin, state, instance_id, &root)?;
    let ours = installed_record(state, game, instance_id).is_some();
    if let (Some(current), false) = (current, ours) {
        return Err(message(format!(
            "{instance_name} already runs {current}. Make a new instance to use another loader."
        )));
    }

    let denied = state.settings().denied(game);
    let paths = {
        let mut paths = system_vars(Some(&instance_dir));
        paths.push(("root".into(), root.clone()));
        paths.push(("instance".into(), instance_dir.clone()));
        paths
    };
    let pairs: Vec<(&str, &Path)> = paths
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_path()))
        .collect();
    let sandbox = plugin.sandbox(&pairs, &denied);
    let runtime =
        match runtime_of(&plugin, &section) {
            Some(runtime) => {
                sandbox.check_tool(&runtime.id).map_err(|err| {
                    CommandError::Plugin(modwake_plugin::PluginError::Denied(err))
                })?;
                let found =
                    find_runtime(runtime, &system_vars(None)).ok_or_else(|| {
                        message(runtime.missing.clone().unwrap_or_else(|| {
                            format!("{} is not on this computer.", runtime.name)
                        }))
                    })?;
                Some((runtime.id.clone(), found))
            }
            None => None,
        };

    let mut vars: BTreeMap<&'static str, String> = BTreeMap::new();
    vars.insert("game_version", game_version.clone());
    vars.insert("loader_version", loader_version.clone());
    vars.insert("instance_id", modwake_install::sanitize_name(instance_id));
    vars.insert("instance_name", instance_name.clone());
    vars.insert("loader_name", section.name.clone());
    let version_id = clean_version(&fill(&section.version_id, &vars))?;
    vars.insert("version_id", version_id);
    // Every URL is checked before anything is downloaded.
    for url in section
        .install
        .iter()
        .filter_map(|step| step.fetch.as_ref())
    {
        check_url(state, &plugin, &fill(url, &vars))?;
    }
    let writer = Writer {
        roots: vec![root.clone(), instance_dir.clone()],
        sandbox,
        paths,
    };
    let installed = section
        .installed
        .as_ref()
        .map(|path| writer.path(path, &vars))
        .transpose()?;

    let title = format!(
        "{} {loader_version} for {} {game_version}",
        section.name, instance_name
    );
    let id = downloads::begin(state, game, DownloadKind::Tool, &title, None);
    let job = Job {
        game: game.clone(),
        instance: instance_id.to_owned(),
        loader: section,
        runtime,
        vars,
        writer,
        profile: plugin.manifest.loader_profile.clone(),
        installed,
    };
    downloads::spawn(state, id, move |state, id, scratch| {
        run(state, id, scratch, job)
    });
    Ok(())
}

fn run(state: &AppState, id: &str, scratch: &Path, mut job: Job) -> CommandResult<()> {
    let already = job.installed.as_ref().is_some_and(|path| path.exists());
    if !already {
        for step in job.loader.install.clone() {
            downloads::checkpoint(id)?;
            if let Some(target) = &step.create {
                let path = job.writer.path(target, &job.vars)?;
                if !path.exists() {
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(
                        &path,
                        fill(step.content.as_deref().unwrap_or_default(), &job.vars),
                    )?;
                }
            } else if let Some(url) = &step.fetch {
                let url = fill(url, &job.vars);
                let path = match &step.to {
                    Some(to) => job.writer.path(to, &job.vars)?,
                    None => scratch.join(downloads::file_name(&url, "download")),
                };
                if let Some(parent) = path.parent() {
                    fs::create_dir_all(parent)?;
                }
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                downloads::update(state, id, |item| {
                    downloads::started(item);
                    item.file_name = name;
                    item.received = 0;
                    item.total = None;
                });
                downloads::download(state, id, &url, &path)?;
                job.vars.insert("file", path.to_string_lossy().into_owned());
            } else if step.run.is_some() {
                let (_, program) = job
                    .runtime
                    .clone()
                    .ok_or_else(|| message("The installer's program is missing."))?;
                downloads::update(state, id, |item| item.state = DownloadState::Installing);
                run_program(&program, &step.args, &job.vars, scratch, &job.loader.name)?;
            }
        }
    }
    downloads::update(state, id, |item| item.state = DownloadState::Installing);

    let profile = match &job.profile {
        Some(profile) => {
            // Entry values may name the folders as text, such as a game folder.
            let mut values = job.vars.clone();
            values.insert("root", job.writer.roots[0].to_string_lossy().into_owned());
            values.insert(
                "instance",
                job.writer.roots[1].to_string_lossy().into_owned(),
            );
            Some(write_profile(&job.writer, profile, &job.vars, &values)?)
        }
        None => None,
    };
    let record = InstalledLoader {
        instance: job.instance.clone(),
        loader: job.loader.id.clone(),
        loader_version: job.vars["loader_version"].clone(),
        game_version: job.vars["game_version"].clone(),
        version_id: job.vars["version_id"].clone(),
        created: !already,
        profile,
    };
    let previous = installed_record(state, &job.game, &job.instance);
    {
        let mut settings = state.settings();
        let entry = settings.game_mut(&job.game);
        entry
            .installed_loaders
            .retain(|known| known.instance != job.instance);
        entry.installed_loaders.push(record.clone());
        let details = entry
            .instance_details
            .entry(job.instance.clone())
            .or_default();
        details.loader = Some(record.loader.clone());
        details.loader_version = Some(record.loader_version.clone());
        details.version = Some(record.game_version.clone());
        state.persist_settings(&settings)?;
    }
    // A loader replaced by another version: its files go when nothing uses them.
    if let Some(previous) = previous.filter(|old| old.version_id != record.version_id) {
        let _ = delete_files(state, &job.game, &previous, &job.writer);
    }
    state.emit("games-changed", job.game.clone());
    Ok(())
}

fn run_program(
    program: &Path,
    args: &[String],
    vars: &BTreeMap<&str, String>,
    scratch: &Path,
    name: &str,
) -> CommandResult<()> {
    let mut command = Command::new(program);
    command
        .args(args.iter().map(|arg| fill(arg, vars)))
        .current_dir(scratch);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command
        .output()
        .map_err(|err| message(format!("Could not start {}: {err}", program.display())))?;
    if output.status.success() {
        return Ok(());
    }
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    let last = text
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("no message")
        .trim();
    Err(message(format!("The {name} installer stopped: {last}")))
}

/// Adds the launcher entry and returns where it went.
fn write_profile(
    writer: &Writer,
    profile: &modwake_plugin::LoaderProfileSection,
    vars: &BTreeMap<&str, String>,
    values: &BTreeMap<&str, String>,
) -> CommandResult<(String, String)> {
    let path = writer.path(&profile.file, vars)?;
    let key = fill(&profile.key, vars);
    let mut document: Value = fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_else(|| Value::Object(Map::new()));
    let mut entry = Map::new();
    for (field, template) in &profile.value {
        let value = fill(template, values);
        if !value.is_empty() {
            entry.insert(field.clone(), Value::String(value));
        }
    }
    let parts: Vec<&str> = key.split('/').filter(|part| !part.is_empty()).collect();
    let (last, parents) = parts
        .split_last()
        .ok_or_else(|| message("The launcher entry has no key."))?;
    let mut node = &mut document;
    for part in parents {
        if !node.is_object() {
            *node = Value::Object(Map::new());
        }
        node = node
            .as_object_mut()
            .map(|map| {
                map.entry((*part).to_owned())
                    .or_insert_with(|| Value::Object(Map::new()))
            })
            .ok_or_else(|| message("The launcher file is not what Modwake expects."))?;
    }
    let map = node
        .as_object_mut()
        .ok_or_else(|| message("The launcher file is not what Modwake expects."))?;
    // Keep what the launcher added (last used, icon...), replace the rest.
    let merged = match map.remove(*last) {
        Some(Value::Object(mut old)) => {
            old.extend(entry);
            old
        }
        _ => entry,
    };
    map.insert((*last).to_owned(), Value::Object(merged));
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(
        &path,
        serde_json::to_string_pretty(&document).map_err(|err| message(err.to_string()))?,
    )?;
    Ok((profile.file.clone(), key))
}

fn installed_record(state: &AppState, game: &GameId, instance: &str) -> Option<InstalledLoader> {
    state
        .settings()
        .game(game)
        .installed_loaders
        .into_iter()
        .find(|known| known.instance == instance)
}

/// The loader Modwake installed into an instance, if any.
pub fn installed(state: &AppState, game: &GameId, instance: &str) -> Option<InstalledLoader> {
    installed_record(state, game, instance)
}

/// Gives a copied instance the loader Modwake installed in the original, so
/// the launcher can start it too. A problem is only logged: the user can
/// still install the loader by hand.
pub fn copy(state: &Arc<AppState>, game: &GameId, from: &str, to: &str) {
    let Some(record) = installed_record(state, game, from) else {
        return;
    };
    // `start` refuses an instance that already names a loader.
    let result = forget_loader(state, game, to).and_then(|()| {
        start(
            state,
            game,
            to,
            &record.loader,
            &record.game_version,
            &record.loader_version,
        )
    });
    if let Err(err) = result {
        state.log(&format!("the loader of {from} was not copied: {err}"));
    }
}

fn forget_loader(state: &AppState, game: &GameId, instance: &str) -> CommandResult<()> {
    let mut settings = state.settings();
    for custom in &mut settings.game_mut(game).custom_instances {
        if custom.id == instance {
            custom.loader = None;
            custom.loader_version = None;
        }
    }
    state.persist_settings(&settings)
}

/// Takes the loader Modwake installed out of an instance: its launcher
/// entry goes, and its files when no other instance uses that version.
pub fn remove(state: &AppState, game: &GameId, instance_id: &str) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let record = installed_record(state, game, instance_id)
        .ok_or_else(|| message("Modwake did not install a loader there."))?;
    let root = root_of(&plugin, state)?;
    let instance_dir = instance_of(&plugin, state, instance_id, &root)
        .map_or_else(|_| root.clone(), |found| found.0);
    let denied = state.settings().denied(game);
    let mut paths = system_vars(Some(&instance_dir));
    paths.push(("root".into(), root.clone()));
    paths.push(("instance".into(), instance_dir.clone()));
    let pairs: Vec<(&str, &Path)> = paths
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_path()))
        .collect();
    let sandbox = plugin.sandbox(&pairs, &denied);
    let writer = Writer {
        roots: vec![root, instance_dir],
        sandbox,
        paths,
    };

    if let Some((file, key)) = &record.profile {
        let path = writer.path(file, &BTreeMap::new())?;
        if let Some(mut document) = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        {
            let parts: Vec<&str> = key.split('/').filter(|part| !part.is_empty()).collect();
            if let Some((last, parents)) = parts.split_last() {
                let mut node = Some(&mut document);
                for part in parents {
                    node = node.and_then(|value| value.get_mut(*part));
                }
                if let Some(Value::Object(map)) = node {
                    map.remove(*last);
                    fs::write(
                        &path,
                        serde_json::to_string_pretty(&document)
                            .map_err(|err| message(err.to_string()))?,
                    )?;
                }
            }
        }
    }
    {
        let mut settings = state.settings();
        let entry = settings.game_mut(game);
        entry
            .installed_loaders
            .retain(|known| known.instance != instance_id);
        if let Some(details) = entry.instance_details.get_mut(instance_id) {
            details.loader = None;
            details.loader_version = None;
        }
        state.persist_settings(&settings)?;
    }
    delete_files(state, game, &record, &writer)?;
    state.emit("games-changed", game.clone());
    Ok(())
}

/// Deletes a loader version's files when Modwake made them and no other
/// instance still uses them.
fn delete_files(
    state: &AppState,
    game: &GameId,
    record: &InstalledLoader,
    writer: &Writer,
) -> CommandResult<()> {
    if !record.created {
        return Ok(());
    }
    let in_use = state
        .settings()
        .game(game)
        .installed_loaders
        .iter()
        .any(|other| other.version_id == record.version_id && other.loader == record.loader);
    if in_use {
        return Ok(());
    }
    let plugin = state.plugin(game)?;
    let Ok(section) = loader(&plugin, &record.loader) else {
        return Ok(());
    };
    let vars = BTreeMap::from([
        ("game_version", record.game_version.clone()),
        ("loader_version", record.loader_version.clone()),
        ("version_id", record.version_id.clone()),
    ]);
    for template in &section.remove {
        let path = writer.path(template, &vars)?;
        if path.is_dir() {
            fs::remove_dir_all(&path)?;
        } else if path.is_file() {
            fs::remove_file(&path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn selects_items_by_path_and_filter() {
        let doc = json!({ "gameVersions": [
            { "id": "1.20.1", "loaders": [{ "id": "47.1" }, { "id": "47.2" }] },
            { "id": "1.21.1", "loaders": [{ "id": "21.1.5" }] }
        ]});
        let found: Vec<String> = select(&doc, "gameVersions[id=1.20.1]/loaders/*/id")
            .into_iter()
            .filter_map(text_of)
            .collect();
        assert_eq!(found, ["47.1", "47.2"]);
        let root = json!([{ "loader": { "version": "0.16.0" } }]);
        assert_eq!(
            text_of(
                select(&root, "*")[0]
                    .get("loader")
                    .unwrap()
                    .get("version")
                    .unwrap()
            ),
            Some("0.16.0".into())
        );
        let keyed = json!({ "promos": { "1.20.1-recommended": "47.4.0" } });
        assert_eq!(
            select(&keyed, "promos/1.20.1-recommended")
                .into_iter()
                .next()
                .and_then(text_of),
            Some("47.4.0".into())
        );
    }

    #[test]
    fn orders_versions_like_people_do() {
        let mut list = vec![
            "0.20.0-beta.9",
            "0.24.0",
            "0.9.1",
            "0.20.2-beta.1",
            "0.20.0",
        ];
        list.sort_by(|a, b| compare_versions(b, a));
        assert_eq!(
            list,
            [
                "0.24.0",
                "0.20.2-beta.1",
                "0.20.0",
                "0.20.0-beta.9",
                "0.9.1"
            ]
        );
        assert_eq!(
            compare_versions("26.4.1.7-beta", "26.4.1.10-beta"),
            Ordering::Less
        );
        assert_eq!(compare_versions("21.1.10", "21.1.9"), Ordering::Greater);
    }

    #[test]
    fn refuses_unsafe_versions() {
        assert!(clean_version("1.21.1").is_ok());
        assert!(clean_version("0.16.0+build.1").is_ok());
        assert!(clean_version("../../evil").is_err());
        assert!(clean_version("1 2").is_err());
        assert!(clean_version("").is_err());
    }

    /// Reads the real version lists of the installed Minecraft plugin.
    /// Run with `MW_PLUGINS=<plugins folder> cargo test -- --ignored`.
    #[test]
    #[ignore = "needs the network and an installed plugin"]
    fn reads_live_version_lists() {
        let root = std::env::var("MW_PLUGINS").expect("MW_PLUGINS");
        let plugin =
            modwake_plugin::Plugin::load(&std::path::Path::new(&root).join("minecraft")).unwrap();
        let get = |url: &str| -> Value {
            crate::catalog::agent()
                .get(url)
                .call()
                .unwrap()
                .body_mut()
                .with_config()
                .limit(MAX_JSON)
                .read_json()
                .unwrap()
        };
        let spec = plugin.manifest.game_versions.as_ref().unwrap();
        let games = read_versions(&get(&spec.url), spec, &BTreeMap::new(), false);
        assert!(
            games.iter().any(|v| v.version == "1.21.1" && v.stable),
            "{:?}",
            &games[..3.min(games.len())]
        );
        for loader in &plugin.manifest.loaders {
            let vars = BTreeMap::from([("game_version", "1.21.1".to_owned())]);
            let list = read_versions(
                &get(&fill(&loader.versions.url, &vars)),
                &loader.versions,
                &vars,
                true,
            );
            println!(
                "{}: {} versions, first {:?}",
                loader.id,
                list.len(),
                list.first()
            );
            assert!(!list.is_empty(), "{}", loader.id);
        }
    }
}
