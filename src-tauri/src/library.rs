//! Resolves where a game lives, how it starts and what its mod folders contain.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use modwake_core::{
    ConflictPolicy, FileType, FomodChoice, GameId, GameStatus, GameSummary, LauncherInfo,
    LauncherKind, ModLabel, ModMetadata, ModUserMeta, PermissionInfo, PermissionKind,
};
use modwake_plugin::{expand_template, Access, Plugin, Sandbox};
use modwake_storage::{permission_kind, GameSettings, ScannedMod, Settings};
use serde::{Deserialize, Serialize};

use crate::error::{CommandError, CommandResult};

const ICON_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "ico", "bmp", "svg"];
pub const META_DIR: &str = ".modwake";
const TYPE_FILE: &str = "type";
const USER_META_FILE: &str = "meta.json";
pub const SOURCE_FILE: &str = "source.json";
pub const DEFAULT_PROFILE: &str = "Default";
pub const DEFAULT_LAUNCHER: &str = "default";
/// The executable the user picked in Manage game.
pub const CUSTOM_LAUNCHER: &str = "custom";
pub const STEAM_LAUNCHER: &str = "steam";
pub const EPIC_LAUNCHER: &str = "epic";
pub const UBISOFT_LAUNCHER: &str = "ubisoft";
/// Permission id of the plugin load order feature.
pub const FEATURE_PLUGINS: &str = "feature:plugins";

pub fn feature_ini(index: usize) -> String {
    format!("feature:ini:{index}")
}

/// Store a game was found in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Store {
    Steam,
    Epic,
    Gog,
    Ubisoft,
    /// A folder named by the plugin or one of the user's game folders.
    Folder,
}

/// The store's name in `[stores]`.
fn store_id(store: Store) -> &'static str {
    match store {
        Store::Steam => "steam",
        Store::Epic => "epic",
        Store::Gog => "gog",
        Store::Ubisoft => "ubisoft",
        Store::Folder => "paths",
    }
}

/// How to find one game: its id in each store, the folders its plugin names
/// and the files that tell its folder apart.
#[derive(Debug, Clone, Copy, Default)]
pub struct GameLookup<'a> {
    pub steam: Option<&'a str>,
    pub epic: Option<&'a str>,
    pub gog: Option<&'a str>,
    pub ubisoft: Option<&'a str>,
    pub registry: &'a [String],
    pub paths: &'a [String],
    pub required: &'a [String],
}

impl<'a> GameLookup<'a> {
    pub fn of(plugin: &'a Plugin) -> Self {
        let manifest = &plugin.manifest;
        Self {
            steam: manifest.steam_app_id(),
            epic: manifest.stores.epic.as_deref(),
            gog: manifest.gog_id(),
            ubisoft: manifest.stores.ubisoft.as_deref(),
            registry: &manifest.stores.registry,
            paths: &manifest.stores.paths,
            required: &manifest.launch.required_files,
        }
    }
}

/// Where a game is installed, looking only in the stores the user has
/// (Settings › Stores; an empty list means all of them): Steam, Epic, GOG,
/// Ubisoft Connect, then the folders the plugin names, then the subfolders
/// of the user's game folders that hold every file of `required`.
pub fn find_game(lookup: &GameLookup, settings: &Settings) -> Option<(PathBuf, Store)> {
    let uses =
        |store: &str| settings.stores.is_empty() || settings.stores.iter().any(|s| s == store);
    let complete = |path: &Path| lookup.required.iter().all(|file| path.join(file).exists());
    let store = |id: Option<&str>, name: &str, find: fn(&str) -> Option<PathBuf>, kind: Store| {
        id.filter(|_| uses(name))
            .and_then(find)
            .map(|path| (path, kind))
    };
    store(
        lookup.steam,
        "steam",
        modwake_detect::find_steam_game,
        Store::Steam,
    )
    .or_else(|| {
        store(
            lookup.epic,
            "epic",
            modwake_detect::find_epic_game,
            Store::Epic,
        )
    })
    .or_else(|| store(lookup.gog, "gog", modwake_detect::find_gog_game, Store::Gog))
    .or_else(|| {
        store(
            lookup.ubisoft,
            "ubisoft",
            modwake_detect::find_ubisoft_game,
            Store::Ubisoft,
        )
    })
    .or_else(|| {
        if !uses("paths") {
            return None;
        }
        let vars = PathVars::system(None);
        let named = lookup
            .registry
            .iter()
            .filter_map(|spec| modwake_detect::find_registry_folder(spec))
            .chain(
                lookup
                    .paths
                    .iter()
                    .filter_map(|template| vars.expand(template)),
            )
            .find(|path| path.is_dir() && complete(path));
        // A game folder only counts with files to recognise the game by.
        let in_folders = || {
            if lookup.required.is_empty() {
                return None;
            }
            settings.game_folders.iter().find_map(|folder| {
                let folder = Path::new(folder);
                if complete(folder) {
                    return Some(folder.to_path_buf());
                }
                fs::read_dir(folder)
                    .ok()?
                    .flatten()
                    .map(|entry| entry.path())
                    .find(|path| path.is_dir() && complete(path))
            })
        };
        named.or_else(in_folders).map(|path| (path, Store::Folder))
    })
}

/// Where automatic detection finds the game, ignoring the user's choice.
pub fn detected(plugin: &Plugin, settings: &Settings) -> Option<(PathBuf, Store)> {
    find_game(&GameLookup::of(plugin), settings)
}

pub fn detected_path(plugin: &Plugin, settings: &Settings) -> Option<PathBuf> {
    detected(plugin, settings).map(|(path, _)| path)
}

/// The store whose copy of the game is in use: the detected one, unless the
/// user picked another folder.
pub fn install_store(plugin: &Plugin, settings: &Settings, game_dir: &Path) -> Option<Store> {
    let (path, store) = detected(plugin, settings)?;
    let same = |a: &Path, b: &Path| match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    };
    same(&path, game_dir).then_some(store)
}

/// The game folder the plugin finds or the user picked, ignoring the
/// instance in use. Launchers keep their shared files there.
pub fn base_path(plugin: &Plugin, settings: &Settings) -> Option<PathBuf> {
    if let Some(chosen) = settings.game_paths.get(&plugin.manifest.game.id) {
        let chosen = PathBuf::from(chosen);
        if chosen.is_dir() {
            return Some(chosen);
        }
    }
    detected_path(plugin, settings)
}

pub fn install_path(plugin: &Plugin, settings: &Settings) -> Option<PathBuf> {
    let id = &plugin.manifest.game.id;
    if plugin.manifest.instances.is_some() {
        if let Some(active) = settings.game(id).instance {
            // A missing instance folder is not replaced by another one: the
            // instance's mods would end up in the wrong copy of the game.
            let path = PathBuf::from(active.path);
            return path.is_dir().then_some(path);
        }
    }
    if let Some(chosen) = settings.game_paths.get(id) {
        let chosen = PathBuf::from(chosen);
        if chosen.is_dir() {
            return Some(chosen);
        }
    }
    detected_path(plugin, settings)
}

pub fn status(plugin: &Plugin, path: Option<&Path>) -> GameStatus {
    match path {
        None => GameStatus::NotFound,
        // An instance is any folder a launcher runs the game from: it does
        // not need the files of the default install.
        Some(root) if plugin.manifest.instances.is_some() && root.is_dir() => GameStatus::Ready,
        Some(root) => {
            let files: Vec<String> = plugin
                .manifest
                .launch
                .required_files
                .iter()
                .filter(|file| !root.join(file).exists())
                .cloned()
                .collect();
            if files.is_empty() {
                GameStatus::Ready
            } else {
                GameStatus::MissingFiles { files }
            }
        }
    }
}

pub fn active_profile(settings: &Settings, plugin: &Plugin) -> String {
    settings
        .game(&plugin.manifest.game.id)
        .active_profile
        .unwrap_or_else(|| DEFAULT_PROFILE.to_owned())
}

pub fn conflict_policy(plugin: &Plugin, settings: &Settings) -> ConflictPolicy {
    settings
        .game(&plugin.manifest.game.id)
        .conflict_policy
        .unwrap_or(plugin.manifest.mods.conflicts)
}

fn clean_ext(ext: &str) -> String {
    ext.trim_start_matches('.').to_ascii_lowercase()
}

/// Every loose file extension the plugin accepts.
pub fn accepted_extensions(plugin: &Plugin) -> Vec<String> {
    let mods = &plugin.manifest.mods;
    let mut out: Vec<String> = mods.extensions.iter().map(|ext| clean_ext(ext)).collect();
    for file_type in &mods.file_types {
        for ext in &file_type.extensions {
            let ext = clean_ext(ext);
            if !out.contains(&ext) {
                out.push(ext);
            }
        }
    }
    out
}

pub fn summarize(plugin: &Plugin, settings: &Settings, preparing: bool) -> GameSummary {
    let game = &plugin.manifest.game;
    let path = install_path(plugin, settings);
    let store = path
        .as_deref()
        .and_then(|dir| install_store(plugin, settings, dir));
    let launchers = launchers(
        plugin,
        path.as_deref(),
        store,
        settings
            .game(&plugin.manifest.game.id)
            .custom_launcher
            .as_ref(),
    );
    let default_launcher = default_launcher(plugin, &launchers, &settings.game(&game.id));
    GameSummary {
        id: game.id.clone(),
        name: game.name.clone(),
        short_name: game.short_name.clone(),
        publisher: game.publisher.clone(),
        category: game.category.clone(),
        status: status(plugin, path.as_deref()),
        install_path: path.map(|p| p.to_string_lossy().into_owned()),
        extensions: accepted_extensions(plugin),
        file_types: plugin
            .manifest
            .mods
            .file_types
            .iter()
            .map(|file_type| FileType {
                name: file_type.name.clone(),
                extensions: file_type
                    .extensions
                    .iter()
                    .map(|ext| clean_ext(ext))
                    .collect(),
            })
            .collect(),
        launchers,
        default_launcher,
        has_plugins: plugin.manifest.plugins.is_some(),
        has_tools: plugin.has_tools(),
        has_sources: !crate::catalog::sites(plugin, settings).is_empty(),
        catalogs: crate::catalog::sites(plugin, settings)
            .into_iter()
            .filter_map(|site| site.provider(plugin))
            .collect(),
        active_profile: active_profile(settings, plugin),
        media: plugin.media(),
        preparing,
        unofficial: plugin.is_unofficial(),
        uses_instances: crate::instances::uses_instances(plugin),
        instance: crate::instances::active(plugin, settings),
        loaders: crate::instances::loaders(plugin),
        modpack_target: match settings.game(&plugin.manifest.game.id).modpack_target {
            modwake_storage::ModpackTarget::Ask => "ask",
            modwake_storage::ModpackTarget::New => "new",
            modwake_storage::ModpackTarget::Current => "current",
        }
        .to_owned(),
        hide_incompatible: settings.game(&plugin.manifest.game.id).hide_incompatible,
        skip_incompatible: settings.game(&plugin.manifest.game.id).skip_incompatible,
        has_loaders: !plugin.manifest.loaders.is_empty(),
        nexus_url: crate::nexus::game_url(plugin),
        curseforge_url: crate::curseforge::game_url(plugin),
        workshop_url: crate::workshop::game_url(plugin),
        has_help: plugin.help("en").is_some(),
    }
}

/// Every way the plugin knows to start the game. `store` is the store whose
/// copy of the game is used: its launcher is offered when it can start games.
pub fn launchers(
    plugin: &Plugin,
    game_dir: Option<&Path>,
    store: Option<Store>,
    custom: Option<&modwake_storage::CustomLauncher>,
) -> Vec<LauncherInfo> {
    let launch = &plugin.manifest.launch;
    let exists = |exe: &str| executable(plugin, game_dir, exe).is_ok_and(|path| path.is_file());
    let file_name = |exe: &str| {
        Path::new(exe).file_name().map_or_else(
            || exe.to_owned(),
            |name| name.to_string_lossy().into_owned(),
        )
    };

    let mut out = vec![LauncherInfo {
        id: DEFAULT_LAUNCHER.to_owned(),
        name: file_name(&launch.executable),
        kind: LauncherKind::Executable,
        executable: Some(launch.executable.clone()),
        available: exists(&launch.executable),
    }];
    for alt in &launch.alternatives {
        out.push(LauncherInfo {
            id: alt.id.clone(),
            name: alt
                .name
                .clone()
                .unwrap_or_else(|| file_name(&alt.executable)),
            kind: LauncherKind::Executable,
            executable: Some(alt.executable.clone()),
            available: exists(&alt.executable),
        });
    }
    let stores = &plugin.manifest.stores;
    let mut store_launcher =
        |id: &str, name: &str, kind: LauncherKind, known: bool, found: bool| {
            if known {
                out.push(LauncherInfo {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    kind,
                    executable: None,
                    available: game_dir.is_some() && found,
                });
            }
        };
    store_launcher(
        STEAM_LAUNCHER,
        "Steam",
        LauncherKind::Steam,
        plugin.manifest.steam_app_id().is_some(),
        store == Some(Store::Steam) || launch.via_steam,
    );
    store_launcher(
        EPIC_LAUNCHER,
        "Epic Games Launcher",
        LauncherKind::Epic,
        stores.epic.is_some(),
        store == Some(Store::Epic),
    );
    store_launcher(
        UBISOFT_LAUNCHER,
        "Ubisoft Connect",
        LauncherKind::Ubisoft,
        stores.ubisoft.is_some(),
        store == Some(Store::Ubisoft),
    );
    if let Some(custom) = custom.filter(|c| !c.executable.trim().is_empty()) {
        out.push(LauncherInfo {
            id: CUSTOM_LAUNCHER.to_owned(),
            name: format!("Custom: {}", file_name(&custom.executable)),
            kind: LauncherKind::Executable,
            executable: Some(custom.executable.clone()),
            available: Path::new(&custom.executable).is_file(),
        });
    }
    out
}

/// The store link that starts a game, for store launchers.
pub fn store_launch_url(plugin: &Plugin, kind: LauncherKind) -> Option<String> {
    let stores = &plugin.manifest.stores;
    let safe = |id: &str| {
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.')
    };
    match kind {
        LauncherKind::Steam => plugin
            .manifest
            .steam_app_id()
            .filter(|id| safe(id))
            .map(|id| format!("steam://rungameid/{id}")),
        LauncherKind::Epic => stores
            .epic
            .as_deref()
            .filter(|id| safe(id))
            .map(|id| format!("com.epicgames.launcher://apps/{id}?action=launch&silent=true")),
        LauncherKind::Ubisoft => stores
            .ubisoft
            .as_deref()
            .filter(|id| safe(id))
            .map(|id| format!("uplay://launch/{id}/0")),
        LauncherKind::Executable => None,
    }
}

/// The file of a launcher. Plain paths are relative to the game folder;
/// paths that start with a placeholder (such as `{program_files_x86}`)
/// point to a launcher installed elsewhere, like the Minecraft Launcher.
pub fn executable(plugin: &Plugin, game_dir: Option<&Path>, exe: &str) -> CommandResult<PathBuf> {
    if exe.starts_with('{') {
        return PathVars::system(game_dir)
            .with_plugin(plugin)
            .expand(exe)
            .ok_or_else(|| CommandError::UnsafePath(exe.to_owned()));
    }
    confined(game_dir.ok_or(CommandError::GameNotInstalled)?, exe)
}

/// The user's choice when it is still offered, else a preferred alternative
/// that exists (such as a mod loader), else the store the game came from,
/// else the executable.
pub fn default_launcher(
    plugin: &Plugin,
    launchers: &[LauncherInfo],
    game: &GameSettings,
) -> String {
    // The user's pick comes first; then an instance made by another launcher
    // starts with that launcher.
    if let Some(choice) = &game.launcher {
        if launchers.iter().any(|l| &l.id == choice && l.available) {
            return choice.clone();
        }
    }
    if let Some(launch) = game
        .instance
        .as_ref()
        .and_then(|instance| instance.launch.as_ref())
    {
        if launchers.iter().any(|l| &l.id == launch && l.available) {
            return launch.clone();
        }
    }
    let available = |id: &str| launchers.iter().any(|l| l.id == id && l.available);
    if let Some(alt) = plugin
        .manifest
        .launch
        .alternatives
        .iter()
        .find(|alt| alt.prefer_if_exists && available(&alt.id))
    {
        return alt.id.clone();
    }
    if let Some(store) = launchers
        .iter()
        .find(|l| l.kind != LauncherKind::Executable && l.available)
    {
        return store.id.clone();
    }
    DEFAULT_LAUNCHER.to_owned()
}

/// Splits user arguments like a shell would, honouring double quotes.
pub fn split_args(raw: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut has_token = false;
    for c in raw.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                has_token = true;
            }
            c if c.is_whitespace() && !quoted => {
                if has_token {
                    out.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        out.push(current);
    }
    out
}

/// Placeholder values for paths in the manifest.
pub struct PathVars {
    values: Vec<(String, PathBuf)>,
}

impl PathVars {
    pub fn new(game_dir: Option<&Path>, profile_dir: &Path) -> Self {
        let mut vars = Self::system(game_dir);
        vars.values
            .push(("profile".into(), profile_dir.to_path_buf()));
        vars
    }

    /// Built-in placeholders plus the plugin's own `[[paths]]`.
    pub fn for_plugin(plugin: &Plugin, game_dir: Option<&Path>, profile_dir: &Path) -> Self {
        Self::new(game_dir, profile_dir).with_plugin(plugin)
    }

    /// The game and the system folders, without a profile.
    pub fn system(game_dir: Option<&Path>) -> Self {
        let mut values: Vec<(String, PathBuf)> = Vec::new();
        if let Some(game) = game_dir {
            values.push(("game".into(), game.to_path_buf()));
        }
        for (key, var) in [
            ("program_files", "ProgramFiles"),
            ("program_files_x86", "ProgramFiles(x86)"),
        ] {
            if let Some(dir) = std::env::var_os(var) {
                values.push((key.into(), PathBuf::from(dir)));
            }
        }
        if let Some(dir) = dirs::home_dir() {
            values.push(("home".into(), dir));
        }
        if let Some(dir) = dirs::data_local_dir() {
            values.push(("local_appdata".into(), dir));
        }
        if let Some(dir) = dirs::data_dir() {
            values.push(("appdata".into(), dir));
        }
        if let Some(dir) = dirs::document_dir() {
            values.push(("documents".into(), dir));
        }
        Self { values }
    }

    /// Adds the plugin's `[[paths]]` that exist on this computer.
    pub fn with_plugin(mut self, plugin: &Plugin) -> Self {
        let found = plugin.resolve_paths(&self.pairs());
        self.values.extend(found);
        self
    }

    /// Like [`PathVars::for_plugin`], naming folders the game has not made yet.
    pub fn expected(
        plugin: &Plugin,
        settings: &Settings,
        game_dir: &Path,
        profile_dir: &Path,
    ) -> Self {
        let mut vars = Self::new(Some(game_dir), profile_dir);
        let store = install_store(plugin, settings, game_dir).map(store_id);
        let found = plugin.expected_paths(&vars.pairs(), store);
        vars.values.extend(found);
        vars
    }

    pub fn pairs(&self) -> Vec<(&str, &Path)> {
        self.values
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_path()))
            .collect()
    }

    pub fn expand(&self, template: &str) -> Option<PathBuf> {
        expand_template(template, &self.pairs())
    }
}

pub fn permitted(settings: &Settings, game: &GameId, id: &str) -> bool {
    settings.permits(game, id)
}

/// What the plugin asks for, one entry per kind, with the user's grants applied.
pub fn permissions(plugin: &Plugin, settings: &Settings) -> Vec<PermissionInfo> {
    let section = &plugin.manifest.permissions;
    let game = &plugin.manifest.game.id;
    let mut out = Vec::new();
    let mut push = |kind: PermissionKind, id: &str, targets: &[String], description: &str| {
        if targets.is_empty() {
            return;
        }
        out.push(PermissionInfo {
            id: id.to_owned(),
            kind,
            targets: targets.to_vec(),
            description: description.to_owned(),
            granted: !settings.game(game).denied_permissions.iter().any(|denied| {
                denied == id || (kind != PermissionKind::Feature && permission_kind(denied) == id)
            }),
            blocked: settings.is_blocked(id),
        });
    };
    push(PermissionKind::Read, "read", &section.read, "Read files");
    push(
        PermissionKind::Write,
        "write",
        &section.write,
        "Create and change files",
    );
    push(
        PermissionKind::Net,
        "net",
        &section.net,
        "Connect to the internet",
    );
    push(PermissionKind::Exec, "exec", &section.exec, "Run tools");
    if let Some(plugins) = &plugin.manifest.plugins {
        push(
            PermissionKind::Feature,
            FEATURE_PLUGINS,
            std::slice::from_ref(&plugins.list_file),
            "Plugin load order",
        );
    }
    for (index, ini) in plugin.manifest.ini.iter().enumerate() {
        push(
            PermissionKind::Feature,
            &feature_ini(index),
            std::slice::from_ref(&ini.file),
            &format!(
                "INI settings: {}",
                ini.section
            ),
        );
    }
    out
}

/// `base/relative`, refusing anything that could leave `base`.
pub fn confined(base: &Path, relative: &str) -> CommandResult<PathBuf> {
    let unsafe_path = || CommandError::UnsafePath(relative.to_owned());
    let normalized = relative.replace('\\', "/");
    let mut path = base.to_path_buf();
    for part in Path::new(&normalized).components() {
        match part {
            Component::Normal(piece) => path.push(piece),
            Component::CurDir => {}
            _ => return Err(unsafe_path()),
        }
    }
    Ok(path)
}

/// Resolves deploy targets. A target inside the game folder is always
/// allowed; anywhere else it must lie inside a folder the plugin may write,
/// and the user can revoke that grant.
pub struct Targets {
    game_dir: PathBuf,
    vars: PathVars,
    sandbox: Sandbox,
}

impl Targets {
    pub fn new(plugin: &Plugin, game_dir: &Path, profile_dir: &Path, denied: &[String]) -> Self {
        let vars = PathVars::for_plugin(plugin, Some(game_dir), profile_dir);
        let sandbox = plugin.sandbox(&vars.pairs(), denied);
        Self {
            game_dir: game_dir.to_path_buf(),
            vars,
            sandbox,
        }
    }

    pub fn game_dir(&self) -> &Path {
        &self.game_dir
    }

    /// Expands `template`, replacing `{mod}` with `folder`.
    pub fn resolve(&self, template: &str, folder: Option<&str>) -> CommandResult<PathBuf> {
        let unsafe_path = || CommandError::UnsafePath(template.to_owned());
        let text = match folder {
            Some(folder) if template.contains("{mod}") => {
                if folder.is_empty() || folder.contains(['/', '\\']) || folder == ".." {
                    return Err(unsafe_path());
                }
                template.replace("{mod}", folder)
            }
            _ if template.contains("{mod}") => return Err(unsafe_path()),
            _ => template.to_owned(),
        };
        let path = self.vars.expand(&text).ok_or_else(unsafe_path)?;
        if path.starts_with(&self.game_dir) {
            return Ok(path);
        }
        self.sandbox
            .check_path(Access::Write, &path)
            .map(|_| path)
            .map_err(|_| CommandError::PermissionRevoked(template.to_owned()))
    }
}

/// Folder that untyped mods deploy into: `mods.directory`, relative to the
/// game, or a placeholder path the plugin may write.
pub fn mods_root(plugin: &Plugin, targets: &Targets) -> CommandResult<PathBuf> {
    let directory = &plugin.manifest.mods.directory;
    if directory.starts_with('{') {
        targets.resolve(directory, None)
    } else {
        confined(targets.game_dir(), directory)
    }
}

/// The mod type recorded when the mod was installed.
pub fn mod_type(mod_dir: &Path) -> Option<String> {
    fs::read_to_string(mod_dir.join(META_DIR).join(TYPE_FILE))
        .ok()
        .map(|text| text.trim().to_owned())
        .filter(|id| !id.is_empty())
}

pub fn write_mod_type(mod_dir: &Path, id: &str) -> CommandResult<()> {
    let meta = mod_dir.join(META_DIR);
    fs::create_dir_all(&meta)?;
    fs::write(meta.join(TYPE_FILE), id)?;
    Ok(())
}

/// The deploy folder of a typed mod, `None` for mods that follow the layout.
pub fn mod_base(
    plugin: &Plugin,
    targets: &Targets,
    mod_dir: &Path,
) -> CommandResult<Option<PathBuf>> {
    let Some(id) = mod_type(mod_dir) else {
        return Ok(None);
    };
    let folder = mod_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    match plugin
        .manifest
        .mod_types
        .iter()
        .find(|section| section.id == id)
    {
        Some(section) => targets
            .resolve(&section.install_to, folder.as_deref())
            .map(Some),
        None => Ok(None),
    }
}

/// The label of the mod's type, when the type declares a name.
pub fn mod_label(plugin: &Plugin, mod_dir: &Path) -> Option<ModLabel> {
    let id = mod_type(mod_dir)?;
    let section = plugin
        .manifest
        .mod_types
        .iter()
        .find(|section| section.id == id)?;
    Some(ModLabel {
        id: section.id.clone(),
        name: section.name.clone()?,
        color: section.color.clone(),
    })
}

/// How a mod was installed, so it can be installed again.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ModSource {
    /// Copy of the original archive, inside the app data folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archive: Option<String>,
    /// The archive has a FOMOD installer. Only written when true.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fomod: bool,
    /// Options picked in the FOMOD wizard.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<FomodChoice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installed_at: Option<i64>,
    /// The catalog entry the mod was downloaded from, with its metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub remote: Option<RemoteSource>,
    /// Id of the plugin tool this mod installs, such as SMAPI.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Other mods it needs, from the site it was downloaded from. `None`
    /// until the site was asked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dependencies: Option<Vec<modwake_core::Dependency>>,
    /// Dependencies the user does not want to hear about, as `site:id`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ignored_dependencies: Vec<String>,
    /// The game's plugin did not recognise it when it was installed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unknown: bool,
}

/// Whether the plugin does not recognise an installed mod. Decided when it is
/// installed, so mods from before are never marked.
pub fn is_unknown(plugin: &Plugin, mod_dir: &Path, source: &ModSource) -> bool {
    source.unknown && !plugin.manifest.mods.accept_any && mod_type(mod_dir).is_none()
}

/// Whether anything inside `dir` belongs to the game, for mods that no mod
/// type took: a file type the plugin accepts, or the file that describes a
/// mod. A plugin that says nothing about its mods takes them all.
pub fn recognises(plugin: &Plugin, dir: &Path) -> bool {
    let manifest = &plugin.manifest;
    let mut extensions = accepted_extensions(plugin);
    if let Some(plugins) = &manifest.plugins {
        extensions.extend(plugins.extensions.iter().map(|ext| clean_ext(ext)));
    }
    let details: Vec<regex::Regex> = manifest
        .mods
        .metadata
        .iter()
        .filter_map(|spec| {
            let glob = format!("**/{}", spec.file.trim_start_matches("**/"));
            regex::Regex::new(&modwake_plugin::glob_to_regex(&glob)).ok()
        })
        .collect();
    let typed = manifest.mod_types.iter().any(|kind| !kind.detect.is_empty());
    if manifest.mods.accept_any || !typed && extensions.is_empty() && details.is_empty() {
        return true;
    }
    contains_file(dir, dir, &|relative| {
        Path::new(relative)
            .extension()
            .is_some_and(|ext| extensions.contains(&ext.to_string_lossy().to_ascii_lowercase()))
            || details.iter().any(|re| re.is_match(relative))
    })
}

fn contains_file(root: &Path, dir: &Path, wanted: &dyn Fn(&str) -> bool) -> bool {
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    entries.flatten().any(|entry| {
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .map(|path| path.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                relative != META_DIR && contains_file(root, &path, wanted)
            }
            Ok(kind) => kind.is_file() && wanted(&relative),
            Err(_) => false,
        }
    })
}

/// Catalog metadata kept with a downloaded mod: the files themselves often
/// carry no name, author or icon (a Minecraft jar, for example).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RemoteSource {
    pub provider: String,
    pub project_id: String,
    pub slug: String,
    pub version_id: String,
    pub version: String,
    pub title: String,
    pub author: String,
    pub description: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub loader: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub game_versions: Vec<String>,
}

impl RemoteSource {
    pub fn origin(self) -> modwake_core::ModOrigin {
        modwake_core::ModOrigin {
            redownloadable: crate::updates::can_redownload(&self.provider, &self.version_id),
            provider: self.provider,
            project_id: self.project_id,
            version_id: self.version_id,
            version: self.version,
            url: self.url,
        }
    }
}

fn read_json<T: for<'de> Deserialize<'de> + Default>(path: &Path) -> T {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn write_json<T: Serialize>(mod_dir: &Path, file: &str, value: &T) -> CommandResult<()> {
    let meta = mod_dir.join(META_DIR);
    fs::create_dir_all(&meta)?;
    let json = serde_json::to_string_pretty(value)
        .map_err(|err| CommandError::Internal(err.to_string()))?;
    fs::write(meta.join(file), json)?;
    Ok(())
}

pub fn read_source(mod_dir: &Path) -> ModSource {
    read_json(&mod_dir.join(META_DIR).join(SOURCE_FILE))
}

pub fn write_source(mod_dir: &Path, source: &ModSource) -> CommandResult<()> {
    write_json(mod_dir, SOURCE_FILE, source)
}

/// The kept archive of a mod, when it still exists.
pub fn source_archive(mod_dir: &Path) -> Option<PathBuf> {
    read_source(mod_dir)
        .archive
        .map(PathBuf::from)
        .filter(|path| path.is_file())
}

pub fn read_user_meta(mod_dir: &Path) -> ModUserMeta {
    read_json(&mod_dir.join(META_DIR).join(USER_META_FILE))
}

pub fn write_user_meta(mod_dir: &Path, meta: &ModUserMeta) -> CommandResult<()> {
    write_json(mod_dir, USER_META_FILE, meta)
}

/// What a reinstall must not lose: where the mod came from, the user's own
/// name and notes, and its icon. The type and the kept archive are decided
/// again by the new install.
pub struct Kept {
    remote: Option<RemoteSource>,
    tool: Option<String>,
    dependencies: Option<Vec<modwake_core::Dependency>>,
    ignored: Vec<String>,
    files: Vec<(std::ffi::OsString, Vec<u8>)>,
}

impl Kept {
    /// Reads the bookkeeping of the mod in `folder`, before it is replaced.
    pub fn read(mods_dir: &Path, folder: &str) -> Option<Self> {
        let mod_dir = confined(mods_dir, folder).ok()?;
        let source = read_source(&mod_dir);
        let files = fs::read_dir(mod_dir.join(META_DIR))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter(|entry| {
                let name = entry.file_name();
                entry.path().is_file() && name != SOURCE_FILE && name != TYPE_FILE
            })
            .filter_map(|entry| Some((entry.file_name(), fs::read(entry.path()).ok()?)))
            .collect();
        Some(Self {
            remote: source.remote,
            tool: source.tool,
            dependencies: source.dependencies,
            ignored: source.ignored_dependencies,
            files,
        })
    }

    /// Puts it back in the new folder of the mod.
    pub fn restore(self, mod_dir: &Path) -> CommandResult<()> {
        let mut source = read_source(mod_dir);
        source.remote = source.remote.or(self.remote);
        source.tool = source.tool.or(self.tool);
        source.dependencies = source.dependencies.or(self.dependencies);
        source.ignored_dependencies = self.ignored;
        write_source(mod_dir, &source)?;
        for (name, bytes) in self.files {
            fs::write(mod_dir.join(META_DIR).join(name), bytes)?;
        }
        Ok(())
    }
}

/// The deepest folder that contains every path, `None` when they share none.
pub fn common_ancestor<'a>(paths: impl IntoIterator<Item = &'a Path>) -> Option<PathBuf> {
    let mut iter = paths.into_iter();
    let mut common = iter.next()?.to_path_buf();
    for path in iter {
        while !path.starts_with(&common) {
            if !common.pop() {
                return None;
            }
        }
    }
    // Never prune up to a drive root.
    common.parent().is_some().then_some(common)
}

pub fn scan_mods(
    plugin: &Plugin,
    game_dir: &Path,
    profile_dir: &Path,
    mods_dir: &Path,
    denied: &[String],
) -> Vec<ScannedMod> {
    let Ok(entries) = fs::read_dir(mods_dir) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();

    folders
        .into_iter()
        .filter_map(|dir| {
            let folder = dir.file_name()?.to_string_lossy().into_owned();
            let mut metadata = match plugin.read_mod_metadata(game_dir, profile_dir, &dir, denied) {
                Ok(metadata) => metadata,
                Err(err) => {
                    eprintln!("metadata for {folder} failed: {err}");
                    ModMetadata::default()
                }
            };
            metadata.icon = find_icon(&dir, metadata.icon.as_deref());
            let user = read_user_meta(&dir);
            let clean = |value: Option<String>| value.filter(|text| !text.trim().is_empty());
            // The user's edits win, then the mod's own metadata, then the catalog's.
            let remote = read_source(&dir).remote.unwrap_or_default();
            metadata.name = clean(user.name)
                .or(metadata.name)
                .or(clean(Some(remote.title)));
            metadata.version = clean(user.version)
                .or(metadata.version)
                .or(clean(Some(remote.version)));
            metadata.author = clean(user.author)
                .or(metadata.author)
                .or(clean(Some(remote.author)));
            metadata.description = metadata.description.or(clean(Some(remote.description)));
            Some(ScannedMod {
                size_bytes: dir_size(&dir),
                folder,
                metadata,
            })
        })
        .collect()
}

/// Icon declared by the mod, else `.modwake/icon.png`, as an absolute path.
/// Paths are canonicalized so a manifest cannot point outside the mod folder.
fn find_icon(mod_dir: &Path, declared: Option<&str>) -> Option<String> {
    let root = mod_dir.canonicalize().ok()?;
    // An icon inside an archive of the mod, such as a jar, is copied out once.
    let declared = declared.map(|rel| match unpack_icon(mod_dir, rel) {
        Some(unpacked) => unpacked,
        None => rel.to_owned(),
    });
    let declared = declared.as_deref();
    declared
        .map(|rel| mod_dir.join(rel))
        .into_iter()
        .chain([mod_dir.join(META_DIR).join("icon.png")])
        .filter_map(|path| path.canonicalize().ok())
        .filter(|path| path.is_file() && path.starts_with(&root))
        .find(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ICON_EXTENSIONS.contains(&ext.to_ascii_lowercase().as_str()))
        })
        .map(|path| path.to_string_lossy().into_owned())
}

/// Copies an icon that sits inside an archive (`mod.jar/assets/icon.png`)
/// to `.modwake/`, which is never deployed. Returns its path in the mod.
fn unpack_icon(mod_dir: &Path, rel: &str) -> Option<String> {
    if mod_dir.join(rel).is_file() {
        return None;
    }
    let ext = Path::new(rel).extension()?.to_str()?.to_ascii_lowercase();
    if !ICON_EXTENSIONS.contains(&ext.as_str()) {
        return None;
    }
    let target = format!("{META_DIR}/icon.{ext}");
    let path = mod_dir.join(&target);
    if !path.is_file() {
        let bytes = modwake_plugin::read_mod_file(mod_dir, rel)?;
        fs::create_dir_all(mod_dir.join(META_DIR)).ok()?;
        fs::write(&path, bytes).ok()?;
    }
    Some(target)
}

pub fn dir_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .filter_map(Result::ok)
        .map(|entry| match entry.metadata() {
            Ok(meta) if meta.is_dir() => dir_size(&entry.path()),
            Ok(meta) => meta.len(),
            Err(_) => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confined_rejects_escapes() {
        let base = Path::new("C:/game");
        assert!(confined(base, "mods").is_ok());
        assert!(confined(base, "bin/x.exe").is_ok());
        assert!(confined(base, "bin\\x.exe").is_ok());
        for bad in ["../x", "/abs", "a/../../b", "C:/abs", "..\\x"] {
            assert!(confined(base, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn common_ancestor_stops_above_the_drive() {
        let a = Path::new("C:/Users/me/Documents/Sims/Mods");
        let b = Path::new("C:/Users/me/Documents/Sims/Tray");
        assert_eq!(
            common_ancestor([a, b]),
            Some(PathBuf::from("C:/Users/me/Documents/Sims"))
        );
        assert_eq!(
            common_ancestor([Path::new("C:/a"), Path::new("D:/b")]),
            None
        );
    }

    #[test]
    fn targets_outside_the_game_need_a_write_grant() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let game = root.join("game");
        fs::create_dir_all(&game).unwrap();
        fs::create_dir_all(root.join("Die Sims 4")).unwrap();
        let manifest = |write: &str| {
            format!(
                "schema = 1\n[game]\nid = \"demo\"\nname = \"Demo\"\n[launch]\nexecutable = \"d.exe\"\n[mods]\ndirectory = \"mods\"\n[[paths]]\nid = \"user\"\ncandidates = [\"{{profile}}/The Sims 4\", \"{{profile}}/*Sims 4\"]\n[permissions]\nwrite = [{write}]\n"
            )
        };
        let plugin_dir = root.join("plugin");
        fs::create_dir_all(&plugin_dir).unwrap();

        fs::write(plugin_dir.join("plugin.toml"), manifest("")).unwrap();
        let plugin = Plugin::load(&plugin_dir).unwrap();
        let targets = Targets::new(&plugin, &game, root, &[]);
        assert_eq!(
            targets.resolve("{game}/Data", None).unwrap(),
            game.join("Data")
        );
        assert_eq!(
            targets.resolve("{game}/m/{mod}", Some("A")).unwrap(),
            game.join("m/A")
        );
        assert!(targets.resolve("{game}/../x", None).is_err());
        assert!(targets.resolve("{game}/m/{mod}", Some("../x")).is_err());
        assert!(targets.resolve("{user}/Mods", None).is_err());

        fs::write(plugin_dir.join("plugin.toml"), manifest("\"{user}\"")).unwrap();
        let plugin = Plugin::load(&plugin_dir).unwrap();
        let targets = Targets::new(&plugin, &game, root, &[]);
        assert_eq!(
            targets.resolve("{user}/Mods/{mod}", Some("A")).unwrap(),
            root.join("Die Sims 4/Mods/A")
        );
        let revoked = Targets::new(&plugin, &game, root, &["write:{user}".to_owned()]);
        assert!(revoked.resolve("{user}/Mods", None).is_err());
    }

    #[test]
    fn args_are_split_with_quotes() {
        assert_eq!(split_args(r#"-a "b c"  d"#), ["-a", "b c", "d"]);
        assert_eq!(split_args(r#"-x """#), ["-x", ""]);
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn dir_size_sums_nested_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("a"), [0u8; 10]).unwrap();
        fs::write(dir.path().join("sub/b"), [0u8; 5]).unwrap();
        assert_eq!(dir_size(dir.path()), 15);
    }

    #[test]
    fn a_reinstall_keeps_the_bookkeeping() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("a");
        fs::create_dir_all(old.join(META_DIR)).unwrap();
        fs::write(old.join(META_DIR).join("icon.png"), "png").unwrap();
        write_source(
            &old,
            &ModSource {
                remote: Some(RemoteSource {
                    project_id: "42".into(),
                    ..RemoteSource::default()
                }),
                ..ModSource::default()
            },
        )
        .unwrap();
        let kept = Kept::read(dir.path(), "a").unwrap();
        fs::remove_dir_all(&old).unwrap();
        write_source(
            &old,
            &ModSource {
                archive: Some("new.zip".into()),
                ..ModSource::default()
            },
        )
        .unwrap();
        kept.restore(&old).unwrap();
        let source = read_source(&old);
        assert_eq!(source.archive.as_deref(), Some("new.zip"));
        assert_eq!(source.remote.unwrap().project_id, "42");
        assert!(old.join(META_DIR).join("icon.png").is_file());
    }

    #[test]
    fn mod_types_are_recorded_in_the_mod() {
        let dir = tempfile::tempdir().unwrap();
        assert!(mod_type(dir.path()).is_none());
        write_mod_type(dir.path(), "data").unwrap();
        assert_eq!(mod_type(dir.path()).as_deref(), Some("data"));
    }

    #[test]
    fn icon_must_stay_inside_the_mod_and_be_an_image() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("icon.png"), "x").unwrap();
        fs::write(dir.path().join("notes.txt"), "x").unwrap();
        assert!(find_icon(dir.path(), Some("icon.png")).is_some());
        assert!(find_icon(dir.path(), Some("notes.txt")).is_none());
        assert!(find_icon(dir.path(), None).is_none());

        let nested = dir.path().join("mod");
        fs::create_dir(&nested).unwrap();
        assert!(find_icon(&nested, Some("../icon.png")).is_none());
    }
}
