//! Instances: copies of a game that mods can go to, such as the profiles of
//! the launchers that run Minecraft. Only plugins that declare `[instances]`
//! have them. Each instance has its own library: its mods, profiles,
//! separators, deployment and restore points. Switching instances never
//! touches the mods of the others.

use std::{
    fs,
    path::{Path, PathBuf},
};

use modwake_core::{GameId, InstanceInfo};
use modwake_plugin::{InstanceFormat, InstanceSource, Plugin};
use modwake_storage::{
    parked_key, ActiveInstance, CustomInstance, InstanceDetails, Settings, Snapshot,
    DEFAULT_LIBRARY,
};
use serde_json::Value;

use crate::{
    error::{CommandError, CommandResult},
    library::{self, PathVars},
    loadorder, separators, service,
    state::{lock, AppState},
};

/// Id of the folder the plugin finds by itself.
pub const DEFAULT_ID: &str = DEFAULT_LIBRARY;
const MAX_FILE: u64 = 4 * 1024 * 1024;
const MAX_FIELD: usize = 200;

/// An instance with what Modwake needs to start it.
#[derive(Debug, Clone)]
pub struct Instance {
    pub info: InstanceInfo,
    /// `[[launch.alternatives]]` id that starts it.
    pub launch: Option<String>,
    /// Name of the instance folder, for `{instance}` in launch arguments.
    pub folder: Option<String>,
}

pub fn uses_instances(plugin: &Plugin) -> bool {
    plugin.manifest.instances.is_some()
}

fn normalized(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_end_matches('/')
        .to_lowercase()
}

/// A stable id for a folder.
pub fn id_for(path: &Path) -> String {
    // FNV-1a: short, stable across runs and platforms.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in normalized(path).bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("i{hash:016x}")
}

/// Whether an id can name the folder of a library.
fn is_safe_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

pub fn active_id(settings: &Settings, game: &GameId) -> String {
    settings
        .game(game)
        .instance
        .map_or_else(|| DEFAULT_ID.to_owned(), |active| active.id)
}

/// Every mod loader the plugin's catalogs know, such as `fabric` or `forge`.
pub fn loaders(plugin: &Plugin) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for source in &plugin.manifest.sources {
        for loader in &source.loaders {
            let loader = loader.to_ascii_lowercase();
            if !out.contains(&loader) {
                out.push(loader);
            }
        }
    }
    out
}

/// Loaders whose mods an instance with `loader` runs.
pub(crate) fn accepts(plugin: &Plugin, loader: Option<&str>) -> Vec<String> {
    let Some(loader) = loader else {
        return Vec::new();
    };
    let mut out = vec![loader.to_owned()];
    if let Some(extra) = plugin
        .manifest
        .instances
        .as_ref()
        .and_then(|section| section.compatible.get(loader))
    {
        for other in extra {
            let other = other.to_ascii_lowercase();
            if !out.contains(&other) {
                out.push(other);
            }
        }
    }
    out
}

fn read_values(path: &Path, format: InstanceFormat) -> Option<Value> {
    if fs::metadata(path).ok()?.len() > MAX_FILE {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    match format {
        InstanceFormat::Json => serde_json::from_str(text).ok(),
        InstanceFormat::Toml => toml::from_str::<Value>(text).ok(),
        InstanceFormat::Ini => {
            let mut map = serde_json::Map::new();
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with(['#', ';', '[']) {
                    continue;
                }
                if let Some((key, value)) = line.split_once('=') {
                    map.insert(
                        key.trim().to_owned(),
                        Value::String(value.trim().to_owned()),
                    );
                }
            }
            Some(Value::Object(map))
        }
    }
}

fn value_at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    let mut current = value;
    for key in path.split('.').filter(|key| !key.is_empty()) {
        current = match current {
            Value::Object(map) => map.get(key)?,
            Value::Array(items) => items.get(key.parse::<usize>().ok()?)?,
            _ => return None,
        };
    }
    Some(current)
}

fn text_of(value: &Value) -> Option<String> {
    let text = match value {
        Value::String(text) => text.trim().to_owned(),
        Value::Number(number) => number.to_string(),
        Value::Bool(flag) => flag.to_string(),
        _ => return None,
    };
    (!text.is_empty()).then(|| text.chars().take(MAX_FIELD).collect())
}

fn field(source: &InstanceSource, values: &Value, name: &str) -> Option<String> {
    let path = source.fields.get(name)?;
    text_of(value_at(values, path)?)
}

/// Splits `forge-47.4.32` into the loader and its version, and finds a known
/// loader in a version id such as `fabric-loader-0.16.0-1.20.1`.
fn loader_of(
    raw: Option<String>,
    version: Option<&str>,
    known: &[String],
) -> (Option<String>, Option<String>) {
    let find = |text: &str| {
        let lower = text.to_ascii_lowercase();
        // Longer names first: `neoforge` contains `forge`.
        let mut sorted: Vec<&String> = known.iter().collect();
        sorted.sort_by_key(|name| std::cmp::Reverse(name.len()));
        sorted
            .into_iter()
            .find(|name| lower.contains(name.as_str()))
            .cloned()
    };
    match raw {
        Some(raw) => {
            let lower = raw.to_ascii_lowercase();
            match lower.split_once('-') {
                Some((loader, rest)) if !rest.is_empty() => {
                    (Some(loader.to_owned()), Some(rest.to_owned()))
                }
                _ => (Some(lower), None),
            }
        }
        None => (version.and_then(find), None),
    }
}

fn folder_name(path: &Path) -> Option<String> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
}

/// The game folder inside an instance folder. A `game_dir` with a leading
/// dot also matches the same name without it, as older launchers used.
fn game_folder(source: &InstanceSource, dir: &Path) -> PathBuf {
    let Some(inner) = source.game_dir.as_deref() else {
        return dir.to_path_buf();
    };
    let joined = dir.join(inner);
    if joined.is_dir() {
        return joined;
    }
    if let Some(plain) = inner.strip_prefix('.') {
        let other = dir.join(plain);
        if other.is_dir() {
            return other;
        }
    }
    joined
}

#[allow(clippy::too_many_arguments)]
fn make(
    plugin: &Plugin,
    known: &[String],
    id: String,
    name: String,
    path: &Path,
    launcher: Option<String>,
    version: Option<String>,
    raw_loader: Option<String>,
    loader_version: Option<String>,
    origin: &str,
    managed: bool,
) -> InstanceInfo {
    let (loader, found_version) = loader_of(raw_loader, version.as_deref(), known);
    InstanceInfo {
        id,
        name,
        path: path.to_string_lossy().into_owned(),
        launcher,
        version,
        accepts: accepts(plugin, loader.as_deref()),
        loader,
        loader_version: loader_version.or(found_version),
        origin: origin.to_owned(),
        managed,
        active: false,
        exists: path.is_dir(),
        loader_by_modwake: false,
    }
}

fn scan_source(
    plugin: &Plugin,
    known: &[String],
    source: &InstanceSource,
    vars: &PathVars,
) -> Vec<Instance> {
    let mut out = Vec::new();
    let mut consider = |dir: &Path, values: &Value, list_name: Option<String>| {
        let name = field(source, values, "name")
            .or(list_name)
            .or_else(|| folder_name(dir))
            .unwrap_or_else(|| source.launcher.clone());
        let game = game_folder(source, dir);
        let info = make(
            plugin,
            known,
            id_for(&game),
            name,
            &game,
            Some(source.launcher.clone()),
            field(source, values, "version"),
            field(source, values, "loader"),
            field(source, values, "loader_version"),
            "detected",
            source.managed,
        );
        out.push(Instance {
            info,
            launch: source.launch.clone(),
            folder: folder_name(dir),
        });
    };

    for template in &source.folders {
        let template = template.replace('\\', "/");
        let dirs: Vec<PathBuf> = match template.strip_suffix("/*") {
            Some(parent) => {
                let Some(parent) = vars.expand(parent) else {
                    continue;
                };
                let Ok(entries) = fs::read_dir(&parent) else {
                    continue;
                };
                let mut dirs: Vec<PathBuf> = entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| path.is_dir())
                    .collect();
                dirs.sort();
                dirs
            }
            None => vars
                .expand(&template)
                .filter(|path| path.is_dir())
                .into_iter()
                .collect(),
        };
        for dir in dirs {
            let values = match &source.file {
                Some(file) => match read_values(&dir.join(file), source.format) {
                    Some(values) => values,
                    None => continue,
                },
                None => Value::Null,
            };
            consider(&dir, &values, None);
        }
    }

    if let (Some(list), Some(entries)) = (&source.list, &source.entries) {
        let Some(values) = vars
            .expand(list)
            .and_then(|path| read_values(&path, source.format))
        else {
            return out;
        };
        let items: Vec<(Option<String>, &Value)> = match value_at(&values, entries) {
            Some(Value::Object(map)) => map
                .iter()
                .map(|(key, value)| (Some(key.clone()), value))
                .collect(),
            Some(Value::Array(items)) => items.iter().map(|value| (None, value)).collect(),
            _ => Vec::new(),
        };
        for (key, entry) in items {
            // Entries without their own folder use the default one, which is
            // already listed.
            let Some(path) = field(source, entry, "path").map(PathBuf::from) else {
                continue;
            };
            if !path.is_absolute() || !path.is_dir() {
                continue;
            }
            let fallback = key.filter(|key| key.len() <= MAX_FIELD);
            consider(&path, entry, fallback);
        }
    }
    out
}

/// The folder the plugin finds by itself, or the one the user located.
fn default_path(plugin: &Plugin, settings: &Settings) -> Option<PathBuf> {
    settings
        .game_paths
        .get(&plugin.manifest.game.id)
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .or_else(|| library::detected_path(plugin, settings))
}

/// Every instance of a game: the default folder, the launchers' instances
/// and the folders the user added, without repeats.
pub fn list(plugin: &Plugin, settings: &Settings) -> Vec<Instance> {
    let Some(section) = &plugin.manifest.instances else {
        return Vec::new();
    };
    let game = &plugin.manifest.game.id;
    let known = loaders(plugin);
    let mut all: Vec<Instance> = Vec::new();

    if let Some(path) = default_path(plugin, settings) {
        let name = section
            .default_name
            .clone()
            .unwrap_or_else(|| plugin.manifest.game.name.clone());
        let info = make(
            plugin,
            &known,
            DEFAULT_ID.into(),
            name,
            &path,
            None,
            None,
            None,
            None,
            "default",
            false,
        );
        all.push(Instance {
            info,
            launch: None,
            folder: None,
        });
    }

    let vars = PathVars::system(None).with_plugin(plugin);
    for source in &section.sources {
        all.extend(scan_source(plugin, &known, source, &vars));
    }

    for custom in settings.game(game).custom_instances {
        let path = PathBuf::from(&custom.path);
        let info = make(
            plugin,
            &known,
            custom.id.clone(),
            custom.name.clone(),
            &path,
            custom.managed_by_modwake.then(|| "Modwake".to_owned()),
            custom.version.clone(),
            custom.loader.clone(),
            custom.loader_version.clone(),
            "custom",
            false,
        );
        all.push(Instance {
            info,
            launch: None,
            folder: folder_name(&path),
        });
    }

    let mut seen: Vec<String> = Vec::new();
    all.retain(|instance| {
        let key = normalized(Path::new(&instance.info.path));
        if seen.contains(&key) {
            false
        } else {
            seen.push(key);
            true
        }
    });

    let active = active_id(settings, game);
    let details = settings.game(game).instance_details;
    for instance in &mut all {
        instance.info.active = instance.info.id == active;
        if let Some(found) = details.get(&instance.info.id) {
            correct(plugin, &known, &mut instance.info, found);
        }
        mark_loader(settings, game, &mut instance.info);
    }
    all
}

/// Notes whether Modwake installed the instance's loader.
fn mark_loader(settings: &Settings, game: &GameId, info: &mut InstanceInfo) {
    info.loader_by_modwake = settings
        .game(game)
        .installed_loaders
        .iter()
        .any(|known| known.instance == info.id);
}

/// Applies what the user corrected about an instance.
fn correct(plugin: &Plugin, known: &[String], info: &mut InstanceInfo, details: &InstanceDetails) {
    if let Some(name) = details.name.clone().filter(|n| !n.is_empty()) {
        info.name = name;
    }
    if let Some(version) = details.version.clone().filter(|v| !v.is_empty()) {
        info.version = Some(version);
    }
    if let Some(loader) = details.loader.clone() {
        let loader = loader.to_ascii_lowercase();
        // "none" means vanilla: no loader, so nothing is flagged.
        if loader == "none" {
            info.loader = None;
            info.loader_version = None;
            info.accepts = Vec::new();
        } else if known.contains(&loader) {
            info.accepts = accepts(plugin, Some(&loader));
            info.loader = Some(loader);
        }
    }
    if let Some(version) = details.loader_version.clone().filter(|v| !v.is_empty()) {
        info.loader_version = Some(version);
    }
}

/// Saves what the user says about an instance: name, game version, loader
/// (`none` for vanilla) and loader version. Empty fields go back to what
/// Modwake finds.
pub fn edit(
    state: &AppState,
    game: &GameId,
    id: &str,
    details: InstanceDetails,
) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    if plugin.manifest.instances.is_none() {
        return Err(CommandError::Message("This game has no instances.".into()));
    }
    let clean = |value: Option<String>| {
        value
            .map(|v| {
                v.trim()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_FIELD)
                    .collect::<String>()
            })
            .filter(|v| !v.is_empty())
    };
    let details = InstanceDetails {
        name: clean(details.name),
        version: clean(details.version),
        loader: clean(details.loader).map(|l| l.to_ascii_lowercase()),
        loader_version: clean(details.loader_version),
    };
    {
        let mut settings = state.settings();
        let entry = settings.game_mut(game);
        if details == InstanceDetails::default() {
            entry.instance_details.remove(id);
        } else {
            entry.instance_details.insert(id.to_owned(), details);
        }
        state.persist_settings(&settings)?;
    }
    state.emit("games-changed", game.clone());
    Ok(())
}

/// The instance in use. Cheap when it is the default or a custom folder.
pub fn active(plugin: &Plugin, settings: &Settings) -> Option<InstanceInfo> {
    plugin.manifest.instances.as_ref()?;
    let game = &plugin.manifest.game.id;
    let id = active_id(settings, game);
    let known = loaders(plugin);
    if id == DEFAULT_ID {
        let path = default_path(plugin, settings)?;
        let name = plugin
            .manifest
            .instances
            .as_ref()
            .and_then(|section| section.default_name.clone())
            .unwrap_or_else(|| plugin.manifest.game.name.clone());
        let mut info = make(
            plugin, &known, id, name, &path, None, None, None, None, "default", false,
        );
        info.active = true;
        if let Some(found) = settings.game(game).instance_details.get(DEFAULT_ID) {
            correct(plugin, &known, &mut info, found);
        }
        mark_loader(settings, game, &mut info);
        return Some(info);
    }
    if let Some(custom) = settings
        .game(game)
        .custom_instances
        .into_iter()
        .find(|c| c.id == id)
    {
        let path = PathBuf::from(&custom.path);
        let mut info = make(
            plugin,
            &known,
            custom.id,
            custom.name,
            &path,
            custom.managed_by_modwake.then(|| "Modwake".to_owned()),
            custom.version,
            custom.loader,
            custom.loader_version,
            "custom",
            false,
        );
        info.active = true;
        if let Some(found) = settings.game(game).instance_details.get(&info.id) {
            correct(plugin, &known, &mut info, found);
        }
        mark_loader(settings, game, &mut info);
        return Some(info);
    }
    list(plugin, settings)
        .into_iter()
        .find(|i| i.info.active)
        .map(|i| i.info)
}

fn unknown() -> CommandError {
    CommandError::Message(
        "That instance is no longer available.".into(),
    )
}

/// Fails while something is being downloaded for the game: it would end up
/// in another instance than the one it was meant for.
pub fn ensure_no_downloads(state: &AppState, game: &GameId) -> CommandResult<()> {
    let running = lock(&state.downloads)
        .iter()
        .any(|item| &item.game_id == game && !item.state.finished());
    if running {
        return Err(CommandError::Message(
            "Wait for this game's downloads to finish, or cancel them, before changing instance."
                .into(),
        ));
    }
    Ok(())
}

/// Starts using another instance, at the user's request.
pub fn switch(state: &AppState, game: &GameId, id: &str) -> CommandResult<()> {
    if active_id(&state.settings(), game) == id {
        return Ok(());
    }
    ensure_no_downloads(state, game)?;
    switch_now(state, game, id)
}

/// Starts using another instance. The current one keeps its deployed mods
/// and everything in its library; the new one gets back its own.
pub fn switch_now(state: &AppState, game: &GameId, id: &str) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let settings = state.settings().clone();
    let target = list(&plugin, &settings)
        .into_iter()
        .find(|instance| instance.info.id == id)
        .filter(|_| is_safe_id(id))
        .ok_or_else(unknown)?;
    if !target.info.exists {
        return Err(CommandError::Message(format!(
            "The folder of {} is missing: {}",
            target.info.name, target.info.path
        )));
    }
    let current_id = active_id(&settings, game);
    if current_id == id {
        return Ok(());
    }
    state.wait_deployed(game, std::time::Duration::from_secs(30));
    if state.deploys.is_busy(game) {
        return Err(CommandError::Deploying);
    }

    let active_profile = library::active_profile(&settings, &plugin);
    let current = service::current_snapshot(state, game)?;
    state.mods().save_profile(game, &active_profile, &current)?;

    let profile = {
        // No deployment may see the mods of one instance with the folder of
        // the other.
        let _guard = lock(&state.deploy_lock);
        use_library(state, game, id)?;
        let mut settings = state.settings();
        let before = settings.game(game);
        let entry = settings.game_mut(game);
        entry
            .instance_profiles
            .insert(current_id.clone(), active_profile);
        entry.active_profile = entry.instance_profiles.get(id).cloned();
        entry.instance = (id != DEFAULT_ID).then(|| ActiveInstance {
            id: id.to_owned(),
            path: target.info.path.clone(),
            launch: target.launch.clone(),
            folder: target.folder.clone(),
        });
        if let Err(err) = state.persist_settings(&settings) {
            *settings.game_mut(game) = before;
            drop(settings);
            use_library(state, game, &current_id)?;
            return Err(err);
        }
        library::active_profile(&settings, &plugin)
    };
    lock(&state.updates).remove(game);
    // The plugin list may be a file outside the instance, shared by all.
    let saved = state.mods().profile(game, &profile)?;
    if let Some(text) = saved.and_then(|snapshot| snapshot.plugins) {
        let _ = loadorder::write_text(state, game, &text);
    }
    service::request_deploy(state, game);
    announce(state, game);
    Ok(())
}

/// Points the stored rows and the folders of a game to one library, both at
/// once for anyone who holds the store.
fn use_library(state: &AppState, game: &GameId, id: &str) -> CommandResult<()> {
    let mut mods = state.mods();
    mods.switch_library(game, id)?;
    state.dirs.set_library(game, id);
    Ok(())
}

/// Tells the window that the game now shows other mods.
fn announce(state: &AppState, game: &GameId) {
    state.emit("games-changed", game.clone());
    state.emit("mods-changed", game.clone());
    state.emit("separators-changed", game.clone());
}

/// Reads what a launcher file inside `dir` says about it, trying each
/// source that describes its instances with a file.
fn describe(
    plugin: &Plugin,
    dir: &Path,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let Some(section) = &plugin.manifest.instances else {
        return (None, None, None, None);
    };
    for source in &section.sources {
        let Some(file) = &source.file else { continue };
        // The file sits next to the game folder for launchers with a game_dir.
        let candidates = [
            dir.join(file),
            dir.parent()
                .map(|parent| parent.join(file))
                .unwrap_or_default(),
        ];
        for path in candidates {
            if let Some(values) = read_values(&path, source.format) {
                return (
                    field(source, &values, "name"),
                    field(source, &values, "version"),
                    field(source, &values, "loader"),
                    field(source, &values, "loader_version"),
                );
            }
        }
    }
    (None, None, None, None)
}

/// Adds a folder the user picked as an instance.
pub fn add(
    state: &AppState,
    game: &GameId,
    path: &str,
    name: Option<&str>,
) -> CommandResult<InstanceInfo> {
    let plugin = state.plugin(game)?;
    if !plugin
        .manifest
        .instances
        .as_ref()
        .is_some_and(|section| section.custom)
    {
        return Err(CommandError::Message(
            "This game does not take other folders as instances.".into(),
        ));
    }
    let dir = PathBuf::from(path);
    if !dir.is_dir() {
        return Err(CommandError::Message(format!("{path} is not a folder.")));
    }
    let settings = state.settings().clone();
    let key = normalized(&dir);
    if let Some(existing) = list(&plugin, &settings)
        .into_iter()
        .find(|instance| normalized(Path::new(&instance.info.path)) == key)
    {
        return Ok(existing.info);
    }
    let (found_name, version, loader, loader_version) = describe(&plugin, &dir);
    let name = name
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .or(found_name)
        .or_else(|| folder_name(&dir))
        .unwrap_or_else(|| "Instance".into());
    let custom = CustomInstance {
        id: id_for(&dir),
        name: name.chars().take(MAX_FIELD).collect(),
        path: dir.to_string_lossy().into_owned(),
        version,
        loader,
        loader_version,
        managed_by_modwake: false,
    };
    push_custom(state, game, custom.clone())?;
    let settings = state.settings().clone();
    list(&plugin, &settings)
        .into_iter()
        .find(|instance| instance.info.id == custom.id)
        .map(|instance| instance.info)
        .ok_or_else(unknown)
}

fn push_custom(state: &AppState, game: &GameId, custom: CustomInstance) -> CommandResult<()> {
    let mut settings = state.settings();
    let entry = settings.game_mut(game);
    entry
        .custom_instances
        .retain(|existing| existing.id != custom.id);
    entry.custom_instances.push(custom);
    state.persist_settings(&settings)?;
    Ok(())
}

/// Creates an empty instance folder in Modwake's data folder, for a
/// modpack. The user points their launcher at it.
pub fn create(
    state: &AppState,
    game: &GameId,
    name: &str,
    version: Option<String>,
    loader: Option<String>,
    loader_version: Option<String>,
) -> CommandResult<CustomInstance> {
    let plugin = state.plugin(game)?;
    if plugin.manifest.instances.is_none() {
        return Err(CommandError::Message("This game has no instances.".into()));
    }
    let base = state.dirs.root().join("instances").join(game.as_str());
    fs::create_dir_all(&base)?;
    let clean = modwake_install::sanitize_name(name);
    let clean = if clean.is_empty() {
        "Instance".to_owned()
    } else {
        clean
    };
    let dir = modwake_install::unique_dir(&base, &clean);
    fs::create_dir_all(&dir)?;
    let custom = CustomInstance {
        id: id_for(&dir),
        name: name.trim().chars().take(MAX_FIELD).collect(),
        path: dir.to_string_lossy().into_owned(),
        version,
        loader,
        loader_version,
        managed_by_modwake: true,
    };
    push_custom(state, game, custom.clone())?;
    Ok(custom)
}

/// Removes every link Modwake made in an instance not in use. Fails when a
/// file is in use, since nothing would remember that it is Modwake's.
fn undeploy_parked(state: &AppState, game: &GameId, id: &str, dir: &Path) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let key = parked_key(game, id);
    let previous = state.mods().deployed_key(&key)?;
    if previous.is_empty() {
        return Ok(());
    }
    let link_mode = state.settings().link_mode;
    let _guard = lock(&state.deploy_lock);
    let empty = modwake_install::plan(dir, plugin.manifest.mods.layout, &[])?;
    let (records, _) = modwake_install::apply(link_mode, &previous, &empty, dir);
    state.mods().set_deployed_key(&key, &records)?;
    if !records.is_empty() {
        return Err(CommandError::Message(
            "Some files of this instance are in use. Close the game and try again.".into(),
        ));
    }
    Ok(())
}

/// Removes an instance the user added, with every mod in it. The files that
/// are not mods, such as worlds, stay in its folder.
pub fn remove(state: &AppState, game: &GameId, id: &str) -> CommandResult<()> {
    let settings = state.settings().clone();
    let custom = settings
        .game(game)
        .custom_instances
        .into_iter()
        .find(|custom| custom.id == id)
        .filter(|_| id != DEFAULT_ID && is_safe_id(id))
        .ok_or_else(|| CommandError::Message("Only folders you added can be removed.".into()))?;
    if active_id(&settings, game) == id {
        switch(state, game, DEFAULT_ID)?;
        state.wait_deployed(game, std::time::Duration::from_secs(120));
    }
    let dir = PathBuf::from(&custom.path);
    undeploy_parked(state, game, id, &dir)?;
    {
        let mut settings = state.settings();
        let entry = settings.game_mut(game);
        entry.custom_instances.retain(|existing| existing.id != id);
        entry.instance_profiles.remove(id);
        state.persist_settings(&settings)?;
    }
    state.mods().delete_library(&parked_key(game, id))?;
    delete_library_dir(state, game, id)?;
    // The folder Modwake made for it, once nothing is left inside.
    let own = state.dirs.root().join("instances").join(game.as_str());
    if custom.managed_by_modwake && dir.starts_with(&own) && dir != own {
        remove_empty_dirs(&dir);
    }
    state.emit("games-changed", game.clone());
    Ok(())
}

fn delete_library_dir(state: &AppState, game: &GameId, id: &str) -> CommandResult<()> {
    let library = state.dirs.library_dir(game, id);
    if library.is_dir() {
        fs::remove_dir_all(&library)?;
    }
    if let Some(parent) = library.parent() {
        // Only goes when no other game has a library under the same id.
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

/// Deletes the folders inside `dir`, and `dir` itself, that hold no files.
fn remove_empty_dirs(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            remove_empty_dirs(&entry.path());
        }
    }
    let _ = fs::remove_dir(dir);
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let dest = to.join(entry.file_name());
        if kind.is_dir() {
            copy_tree(&entry.path(), &dest)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), dest)?;
        }
    }
    Ok(())
}

/// Copies one mod to another library, with the archive kept to reinstall it.
/// The files are real copies: a change in one instance never reaches another.
fn copy_mod(from: &Path, to: &Path, folder: &str) -> CommandResult<()> {
    let source = library::confined(&from.join("mods"), folder)?;
    let dest = library::confined(&to.join("mods"), folder)?;
    copy_tree(&source, &dest)?;
    let mut details = library::read_source(&dest);
    let Some(archive) = details.archive.take().map(PathBuf::from) else {
        return Ok(());
    };
    if let (true, Some(name)) = (archive.is_file(), archive.file_name()) {
        let kept = to.join("archives").join(name);
        fs::create_dir_all(to.join("archives"))?;
        // An archive never changes, so a link to it is enough.
        if !kept.exists() && fs::hard_link(&archive, &kept).is_err() {
            fs::copy(&archive, &kept)?;
        }
        details.archive = Some(kept.to_string_lossy().into_owned());
    }
    library::write_source(&dest, &details)
}

/// Makes a new instance with a copy of the mods of another: the same ones
/// on, in the same order, with their separators and profiles. Worlds and
/// other files of the instance's folder are not copied.
pub fn duplicate(
    state: &AppState,
    game: &GameId,
    id: &str,
    name: &str,
) -> CommandResult<CustomInstance> {
    let plugin = state.plugin(game)?;
    let settings = state.settings().clone();
    let source = list(&plugin, &settings)
        .into_iter()
        .find(|instance| instance.info.id == id)
        .filter(|_| is_safe_id(id))
        .ok_or_else(unknown)?
        .info;
    if name.trim().is_empty() {
        return Err(CommandError::Message("Give the instance a name.".into()));
    }
    let in_use = active_id(&settings, game) == id;
    let (key, profile) = if in_use {
        ensure_no_downloads(state, game)?;
        state.wait_deployed(game, std::time::Duration::from_secs(30));
        let profile = library::active_profile(&settings, &plugin);
        let snapshot = service::current_snapshot(state, game)?;
        state.mods().save_profile(game, &profile, &snapshot)?;
        (game.to_string(), Some(profile))
    } else {
        let profile = settings.game(game).instance_profiles.get(id).cloned();
        (parked_key(game, id), profile)
    };

    let created = create(
        state,
        game,
        name,
        source.version.clone(),
        source.loader.clone(),
        source.loader_version.clone(),
    )?;
    let from = state.dirs.library_dir(game, id);
    let to = state.dirs.library_dir(game, &created.id);
    let copied = copy_library(&from, &to).and_then(|()| {
        let target = parked_key(game, &created.id);
        let mut mods = state.mods();
        mods.copy_mods(&key, &target, None)?;
        mods.copy_profiles(&key, &target)?;
        drop(mods);
        let mut settings = state.settings();
        if let Some(profile) = profile {
            settings
                .game_mut(game)
                .instance_profiles
                .insert(created.id.clone(), profile);
        }
        state.persist_settings(&settings)
    });
    if let Err(err) = copied {
        // Nothing half made is left behind.
        if let Err(cleanup) = remove(state, game, &created.id) {
            state.log(&format!("instance {} was not cleaned up: {cleanup}", created.id));
        }
        return Err(err);
    }
    state.emit("games-changed", game.clone());
    Ok(created)
}

fn copy_library(from: &Path, to: &Path) -> CommandResult<()> {
    let Ok(entries) = fs::read_dir(from.join("mods")) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            copy_mod(from, to, &entry.file_name().to_string_lossy())?;
        }
    }
    let layout = from.join(separators::FILE);
    if layout.is_file() {
        fs::create_dir_all(to)?;
        fs::copy(layout, to.join(separators::FILE))?;
    }
    Ok(())
}

/// Points every game to the library of the instance in use. Run once at
/// startup, before anything reads the mods. Instances of older versions
/// shared one library: each gets a copy of the mods it had enabled.
pub fn prepare(state: &AppState) {
    let games = state.settings().games.clone();
    for (game, entry) in games {
        let wanted = active_id(&state.settings(), &game);
        let known = match state.mods().library(&game) {
            Ok(known) => known,
            Err(err) => {
                state.log(&format!("library of {game}: {err}"));
                continue;
            }
        };
        let result = match known {
            Some(_) => use_library(state, &game, &wanted),
            None if entry.instance.is_none() && entry.instance_profiles.is_empty() => Ok(()),
            None => split_library(state, &game, &wanted),
        };
        if let Err(err) = result {
            state.log(&format!("the instances of {game} could not be separated: {err}"));
        }
    }
}

/// Gives each instance that shared the library its own copy of the mods it
/// had enabled. The default instance keeps all of them.
fn split_library(state: &AppState, game: &GameId, active: &str) -> CommandResult<()> {
    let settings = state.settings().game(game);
    let shared = state.dirs.library_dir(game, DEFAULT_ID);
    let active_profile = settings
        .active_profile
        .clone()
        .unwrap_or_else(|| library::DEFAULT_PROFILE.to_owned());
    let current = match service::current_snapshot(state, game) {
        Ok(snapshot) => snapshot,
        Err(_) => state.mods().snapshot(game)?,
    };
    let saved = |id: &str| -> CommandResult<(String, Snapshot)> {
        if id == active {
            return Ok((active_profile.clone(), current.clone()));
        }
        let name = settings
            .instance_profiles
            .get(id)
            .cloned()
            .unwrap_or_else(|| library::DEFAULT_PROFILE.to_owned());
        let snapshot = state.mods().profile(game, &name)?.unwrap_or_default();
        Ok((name, snapshot))
    };

    let mut ids: Vec<String> = settings.instance_profiles.keys().cloned().collect();
    if !ids.iter().any(|id| id == active) {
        ids.push(active.to_owned());
    }
    ids.retain(|id| id != DEFAULT_ID && is_safe_id(id));

    // The slow part first: nothing changes until every copy is made.
    let mut plans: Vec<(String, String, Snapshot)> = Vec::new();
    for id in &ids {
        let (name, mut snapshot) = saved(id)?;
        let library = state.dirs.library_dir(game, id);
        if library.is_dir() {
            // Left by a separation that did not finish.
            fs::remove_dir_all(&library)?;
        }
        snapshot
            .mods
            .retain(|item| item.enabled && shared.join("mods").join(&item.folder).is_dir());
        snapshot.trash.clear();
        for item in &snapshot.mods {
            copy_mod(&shared, &library, &item.folder)?;
        }
        separators::copy_for(&shared, &library, &snapshot.mods)?;
        let answers = shared.join("existing-files.json");
        if answers.is_file() {
            fs::create_dir_all(&library)?;
            fs::copy(&answers, library.join("existing-files.json"))?;
        }
        plans.push((id.clone(), name, snapshot));
    }

    let (default_profile, default_state) = saved(DEFAULT_ID)?;
    let mut profiles = std::collections::BTreeMap::new();
    let mut mods = state.mods();
    for (id, name, snapshot) in &plans {
        let key = parked_key(game, id);
        mods.copy_mods(game.as_str(), &key, Some(&snapshot.mods))?;
        let own = own_profile_name(state, game, &settings.custom_instances, name);
        mods.save_profile_key(&key, &own, snapshot)?;
        if *name != default_profile {
            mods.delete_profile(game, name)?;
        }
        profiles.insert(id.clone(), own);
    }
    if active != DEFAULT_ID {
        // The rows in use were those of the active instance.
        let records = mods.deployed(game)?;
        let parked = mods.deployed_key(&parked_key(game, DEFAULT_ID))?;
        mods.set_deployed(game, &parked)?;
        mods.set_deployed_key(&parked_key(game, DEFAULT_ID), &[])?;
        mods.set_deployed_key(&parked_key(game, active), &records)?;
        mods.apply_state(game, &default_state.mods)?;
    }
    let mut own = own_profile_name(state, game, &settings.custom_instances, &default_profile);
    if own != default_profile {
        if mods.profile(game, &own)?.is_some() {
            own.clone_from(&default_profile);
        } else {
            mods.rename_profile(game, &default_profile, &own)?;
        }
    }
    profiles.insert(DEFAULT_ID.to_owned(), own);
    drop(mods);
    use_library(state, game, active)?;

    let mut settings = state.settings();
    let entry = settings.game_mut(game);
    entry.active_profile = profiles.get(active).cloned();
    entry.instance_profiles = profiles;
    state.persist_settings(&settings)?;
    drop(settings);
    service::request_deploy(state, game);
    Ok(())
}

/// Older versions named a profile after each instance. Now that instances
/// have profiles of their own, that one is simply the default.
fn own_profile_name(
    state: &AppState,
    game: &GameId,
    custom: &[CustomInstance],
    name: &str,
) -> String {
    let base = name
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .filter(|(_, count)| count.bytes().all(|b| b.is_ascii_digit()))
        .map_or(name, |(base, _)| base);
    let section = state
        .plugin(game)
        .ok()
        .and_then(|plugin| plugin.manifest.instances.clone())
        .and_then(|section| section.default_name);
    if section.as_deref() == Some(base) || custom.iter().any(|instance| instance.name == base) {
        library::DEFAULT_PROFILE.to_owned()
    } else {
        name.to_owned()
    }
}

/// Renames an instance the user added.
pub fn rename(state: &AppState, game: &GameId, id: &str, name: &str) -> CommandResult<()> {
    let name = name.trim();
    if name.is_empty() {
        return Err(CommandError::Message("Give the instance a name.".into()));
    }
    let mut settings = state.settings();
    let entry = settings.game_mut(game);
    let custom = entry
        .custom_instances
        .iter_mut()
        .find(|custom| custom.id == id)
        .ok_or_else(|| CommandError::Message("Only folders you added can be renamed.".into()))?;
    custom.name = name.chars().take(MAX_FIELD).collect();
    state.persist_settings(&settings)?;
    drop(settings);
    state.emit("games-changed", game.clone());
    Ok(())
}

/// Removes the links of every instance kept aside, before the game's plugin
/// is removed.
pub fn undeploy_all_parked(state: &AppState, game: &GameId) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let prefix = format!("{game}@");
    let keys = state.mods().deployed_keys(&prefix)?;
    let link_mode = state.settings().link_mode;
    for key in keys {
        let previous = state.mods().deployed_key(&key)?;
        let Some(root) =
            library::common_ancestor(previous.iter().filter_map(|record| record.target.parent()))
        else {
            continue;
        };
        let _guard = lock(&state.deploy_lock);
        let empty = modwake_install::plan(&root, plugin.manifest.mods.layout, &[])?;
        let (records, _) = modwake_install::apply(link_mode, &previous, &empty, &root);
        state.mods().set_deployed_key(&key, &records)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_ignore_case_and_slashes() {
        assert_eq!(
            id_for(Path::new("C:/Games/MC/")),
            id_for(Path::new("c:\\games\\mc"))
        );
        assert_ne!(id_for(Path::new("C:/a")), id_for(Path::new("C:/b")));
    }

    #[test]
    fn a_shared_library_is_split_by_what_each_instance_had_on() {
        let root = tempfile::tempdir().unwrap();
        let dirs = modwake_storage::AppDirs::new(root.path());
        let game = GameId::new("demo").unwrap();
        let mods_dir = dirs.mods_dir(&game);
        for name in ["a", "b", "c"] {
            fs::create_dir_all(mods_dir.join(name)).unwrap();
            fs::write(mods_dir.join(name).join("file.txt"), name).unwrap();
        }
        let state = AppState::load(dirs).unwrap();
        let scanned: Vec<_> = ["a", "b", "c"]
            .iter()
            .map(|name| modwake_storage::ScannedMod {
                folder: (*name).into(),
                size_bytes: 1,
                metadata: Default::default(),
            })
            .collect();
        let rows = state.mods().sync(&game, &scanned).unwrap();
        // The default instance had "a" on; "i1", in use, has "b".
        state.mods().set_enabled(rows[0].id, true).unwrap();
        let left = state.mods().snapshot(&game).unwrap();
        state.mods().save_profile(&game, "Main", &left).unwrap();
        state.mods().set_enabled(rows[0].id, false).unwrap();
        state.mods().set_enabled(rows[1].id, true).unwrap();
        {
            let mut settings = state.settings();
            let entry = settings.game_mut(&game);
            entry.instance = Some(ActiveInstance { id: "i1".into(), ..Default::default() });
            entry.active_profile = Some("Other".into());
            entry.instance_profiles.insert(DEFAULT_ID.into(), "Main".into());
        }

        prepare(&state);
        let shown = |state: &AppState| -> Vec<(String, bool)> {
            state
                .mods()
                .list(&game)
                .unwrap()
                .into_iter()
                .map(|entry| (entry.folder, entry.enabled))
                .collect()
        };
        assert_eq!(shown(&state), [("b".to_owned(), true)]);
        let own = state.dirs.mods_dir(&game);
        assert_ne!(own, mods_dir);
        assert_eq!(fs::read_to_string(own.join("b/file.txt")).unwrap(), "b");
        assert!(!own.join("a").exists());

        use_library(&state, &game, DEFAULT_ID).unwrap();
        assert_eq!(state.dirs.mods_dir(&game), mods_dir);
        assert_eq!(
            shown(&state),
            [("a".to_owned(), true), ("b".to_owned(), false), ("c".to_owned(), false)]
        );
        // Changing one copy leaves the other alone.
        fs::write(mods_dir.join("b/file.txt"), "changed").unwrap();
        assert_eq!(fs::read_to_string(own.join("b/file.txt")).unwrap(), "b");
    }

    #[test]
    fn loaders_are_split_and_found() {
        let known = vec![
            "forge".to_owned(),
            "neoforge".to_owned(),
            "fabric".to_owned(),
        ];
        assert_eq!(
            loader_of(Some("forge-47.4.32".into()), None, &known),
            (Some("forge".into()), Some("47.4.32".into()))
        );
        assert_eq!(
            loader_of(None, Some("1.21.1-NeoForge-21.1.5"), &known).0,
            Some("neoforge".into())
        );
        assert_eq!(loader_of(None, Some("1.20.1"), &known).0, None);
    }

    #[test]
    fn ini_and_dotted_values_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = dir.path().join("instance.cfg");
        fs::write(&cfg, "[General]\nname=My pack\nInstanceType=OneSix\n").unwrap();
        let values = read_values(&cfg, InstanceFormat::Ini).unwrap();
        assert_eq!(
            text_of(value_at(&values, "name").unwrap()).as_deref(),
            Some("My pack")
        );
        let json: Value =
            serde_json::json!({ "baseModLoader": { "name": "forge-47.4.32" }, "list": ["a", "b"] });
        assert_eq!(
            text_of(value_at(&json, "baseModLoader.name").unwrap()).as_deref(),
            Some("forge-47.4.32")
        );
        assert_eq!(
            text_of(value_at(&json, "list.1").unwrap()).as_deref(),
            Some("b")
        );
    }
}
