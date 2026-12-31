//! Instances: copies of a game that mods can go to, such as the profiles of
//! the launchers that run Minecraft. Only plugins that declare `[instances]`
//! have them. Each instance keeps its own profile and its own deployment, so
//! switching instances never touches the mods of the others.

use std::{
    fs,
    path::{Path, PathBuf},
};

use modwake_core::{GameId, InstanceInfo};
use modwake_plugin::{InstanceFormat, InstanceSource, Plugin};
use modwake_storage::{ActiveInstance, CustomInstance, InstanceDetails, Settings};
use serde_json::Value;

use crate::{
    error::{CommandError, CommandResult},
    library::{self, PathVars},
    loadorder, service,
    state::{lock, AppState},
};

/// Id of the folder the plugin finds by itself.
pub const DEFAULT_ID: &str = "default";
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

/// Key under which the deployment of an instance not in use is kept.
pub fn parked_key(game: &GameId, id: &str) -> String {
    format!("{game}@{id}")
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

/// Starts using another instance. The current one keeps its deployed mods
/// and its profile; the new one gets back its own, or a new profile with
/// every mod off the first time.
pub fn switch(state: &AppState, game: &GameId, id: &str) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    let settings = state.settings().clone();
    let target = list(&plugin, &settings)
        .into_iter()
        .find(|instance| instance.info.id == id)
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

    service::record(
        state,
        game,
        &format!("Before switching to {}", target.info.name),
    )?;
    {
        // The links of the current instance stay where they are, recorded
        // aside; the new instance picks up its own records.
        let _guard = lock(&state.deploy_lock);
        let mut mods = state.mods();
        let records = mods.deployed(game)?;
        mods.set_deployed_key(&parked_key(game, &current_id), &records)?;
        let next = mods.deployed_key(&parked_key(game, id))?;
        mods.set_deployed(game, &next)?;
        mods.set_deployed_key(&parked_key(game, id), &[])?;
    }

    let active_profile = library::active_profile(&settings, &plugin);
    let current = service::current_snapshot(state, game)?;
    state.mods().save_profile(game, &active_profile, &current)?;

    let saved = settings.game(game).instance_profiles.get(id).cloned();
    let saved = match saved {
        Some(name) if state.mods().profile(game, &name)?.is_some() => Some(name),
        _ => None,
    };
    let profile = match saved {
        Some(name) => name,
        None => {
            let name = service::free_profile_name(state, game, &target.info.name)?;
            let mut fresh = current.clone();
            for item in &mut fresh.mods {
                item.enabled = false;
            }
            fresh.plugins = None;
            fresh.trash.clear();
            state.mods().save_profile(game, &name, &fresh)?;
            name
        }
    };
    let snapshot = state
        .mods()
        .profile(game, &profile)?
        .ok_or_else(|| CommandError::UnknownProfile(profile.clone()))?;
    state.mods().apply_state(game, &snapshot.mods)?;
    if let Some(text) = &snapshot.plugins {
        let _ = loadorder::write_text(state, game, text);
    }

    {
        let mut settings = state.settings();
        let entry = settings.game_mut(game);
        entry.instance_profiles.insert(current_id, active_profile);
        entry
            .instance_profiles
            .insert(id.to_owned(), profile.clone());
        entry.active_profile = Some(profile);
        entry.instance = (id != DEFAULT_ID).then(|| ActiveInstance {
            id: id.to_owned(),
            path: target.info.path.clone(),
            launch: target.launch.clone(),
            folder: target.folder.clone(),
        });
        state.persist_settings(&settings)?;
    }
    service::request_deploy(state, game);
    state.emit("games-changed", game.clone());
    state.emit("mods-changed", game.clone());
    Ok(())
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

/// Removes every link Modwake made in an instance kept aside.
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
    Ok(())
}

/// Forgets a folder the user added. Its links are removed first; the files
/// the user put there stay.
pub fn remove(state: &AppState, game: &GameId, id: &str) -> CommandResult<()> {
    let settings = state.settings().clone();
    let custom = settings
        .game(game)
        .custom_instances
        .into_iter()
        .find(|custom| custom.id == id)
        .ok_or_else(|| CommandError::Message("Only folders you added can be removed.".into()))?;
    if active_id(&settings, game) == id {
        switch(state, game, DEFAULT_ID)?;
        state.wait_deployed(game, std::time::Duration::from_secs(120));
    }
    undeploy_parked(state, game, id, Path::new(&custom.path))?;
    let mut settings = state.settings();
    let entry = settings.game_mut(game);
    entry.custom_instances.retain(|existing| existing.id != id);
    entry.instance_profiles.remove(id);
    state.persist_settings(&settings)?;
    drop(settings);
    state.emit("games-changed", game.clone());
    Ok(())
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
