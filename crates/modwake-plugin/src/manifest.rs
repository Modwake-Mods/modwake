use std::collections::BTreeMap;

use modwake_core::{ConflictPolicy, GameId, Layout, LogoPin, LogoPosition};
use serde::Deserialize;

/// Operating systems a manifest can name in `platforms` lists and
/// `platform.<os>` tables.
pub const PLATFORMS: &[&str] = &["windows", "linux", "macos"];

/// The operating system Modwake runs on, as manifests name it.
pub fn current_platform() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else {
        "linux"
    }
}

/// An empty list means every platform.
fn runs_on(platforms: &[String], os: &str) -> bool {
    platforms.is_empty() || platforms.iter().any(|p| p == os)
}

/// The manifest schema.
pub const SCHEMA_VERSION: u32 = 1;

/// Contents of a `plugin.toml` file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub schema: u32,
    pub game: GameSection,
    #[serde(default)]
    pub stores: StoresSection,
    pub launch: LaunchSection,
    pub mods: ModsSection,
    /// Evaluated top to bottom when a mod is installed; the first match wins.
    #[serde(default)]
    pub mod_types: Vec<ModTypeSection>,
    /// Questions the user answers in Manage game, such as which loader gets
    /// a mod that several mod types accept.
    #[serde(default)]
    pub choices: Vec<ChoiceSection>,
    /// Folders found at run time, usable as `{id}` placeholders.
    #[serde(default)]
    pub paths: Vec<PathSection>,
    /// Files outside the game that Modwake can open from the system, such as
    /// a double click on a modpack. The user turns each one on in Manage game.
    #[serde(default)]
    pub file_associations: Vec<FileAssociationSection>,
    /// Online catalogs the Explore tab can search.
    #[serde(default)]
    pub sources: Vec<SourceSection>,
    pub plugins: Option<PluginsSection>,
    #[serde(default)]
    pub ini: Vec<IniSection>,
    /// Files the game needs to find mods, created when they are missing.
    #[serde(default)]
    pub ensure_files: Vec<EnsureFileSection>,
    #[serde(default)]
    pub media: MediaSection,
    #[serde(default)]
    pub permissions: PermissionsSection,
    pub script: Option<ScriptSection>,
    #[serde(default)]
    pub events: EventsSection,
    #[serde(default)]
    pub tools: Vec<ToolSection>,
    /// Copies of the game that mods can go to, such as launcher profiles.
    /// Without this table the game has a single folder.
    pub instances: Option<InstancesSection>,
    /// Mod loaders Modwake can install, such as a launcher version that
    /// runs mods.
    #[serde(default)]
    pub loaders: Vec<crate::loaders::LoaderSection>,
    /// Versions of the game, offered when a loader is installed.
    pub game_versions: Option<crate::loaders::VersionListSpec>,
    /// Programs loader installers need, looked for and never downloaded.
    #[serde(default)]
    pub runtimes: Vec<crate::loaders::RuntimeSection>,
    /// Entry added to a launcher's list after a loader is installed.
    pub loader_profile: Option<crate::loaders::LoaderProfileSection>,
}

/// Where launchers keep their own copies of the game. Modwake lists them,
/// plus the folder it finds by itself and the folders the user adds, and
/// deploys mods to the one the user picks.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstancesSection {
    /// Name of the folder the plugin finds by itself (`[stores] paths`).
    pub default_name: Option<String>,
    /// The user may add any folder as an instance.
    #[serde(default = "yes")]
    pub custom: bool,
    #[serde(default)]
    pub sources: Vec<InstanceSource>,
    /// Loaders that also run the mods of other loaders, such as
    /// `quilt = ["fabric"]`. Used to warn about mods an instance cannot load.
    #[serde(default)]
    pub compatible: BTreeMap<String, Vec<String>>,
}

fn yes() -> bool {
    true
}

/// One launcher's instances.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InstanceSource {
    /// Launcher name shown next to its instances, such as `CurseForge`.
    pub launcher: String,
    /// Folders with placeholders. A last segment of `*` makes every
    /// subfolder an instance.
    #[serde(default)]
    pub folders: Vec<String>,
    /// File inside each instance folder that describes it. Folders without
    /// it are skipped.
    pub file: Option<String>,
    /// A single file listing several instances, such as
    /// `{appdata}/.minecraft/launcher_profiles.json`.
    pub list: Option<String>,
    /// Dotted key of the instance table in `list`, such as `profiles`.
    pub entries: Option<String>,
    #[serde(default = "instance_format")]
    pub format: InstanceFormat,
    /// Dotted keys for `name`, `version`, `loader`, `loader_version` and,
    /// in lists, `path`.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// Folder inside the instance that holds the game, such as
    /// `.minecraft` for Prism Launcher.
    pub game_dir: Option<String>,
    /// Id of a `[[launch.alternatives]]` entry that starts these instances.
    pub launch: Option<String>,
    /// The launcher manages the instance's mods itself: Modwake warns
    /// before deploying there.
    #[serde(default)]
    pub managed: bool,
}

fn instance_format() -> InstanceFormat {
    InstanceFormat::Json
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InstanceFormat {
    Json,
    Toml,
    /// `key=value` lines, as in a Prism Launcher `instance.cfg`.
    Ini,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameSection {
    pub id: GameId,
    pub name: String,
    pub short_name: Option<String>,
    pub publisher: Option<String>,
    pub category: Option<String>,
    pub author: Option<String>,
    pub version: Option<String>,
    /// Another spelling of `[stores] steam`.
    pub steam_app_id: Option<String>,
    /// Operating systems the plugin supports. Empty: all of them.
    #[serde(default)]
    pub platforms: Vec<String>,
}

/// Store ids used to find the game automatically.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoresSection {
    pub steam: Option<String>,
    pub gog: Option<String>,
    /// Epic Games Store `AppName`, as in the launcher's install manifests.
    pub epic: Option<String>,
    /// Ubisoft Connect game id, as in `Ubisoft\Launcher\Installs\<id>`.
    pub ubisoft: Option<String>,
    /// Nexus Mods game domain, such as `fallout4`: `nxm://` links for it
    /// install here when Modwake handles them (Settings › Integrations).
    pub nexus: Option<String>,
    /// The game on CurseForge: its id, such as `432` for Minecraft, or its
    /// name in the website's addresses, such as `sims4`. `curseforge://`
    /// install links for it install here.
    pub curseforge: Option<String>,
    /// The game has a Steam Workshop (it needs `steam` too).
    #[serde(default)]
    pub workshop: bool,
    /// Registry values that hold the game's folder, for launchers without a
    /// list of their games, such as
    /// `HKEY_LOCAL_MACHINE/SOFTWARE/Maxis/The Sims 4:Install Dir`.
    #[serde(default)]
    pub registry: Vec<String>,
    /// Folders checked in order when no store finds the game, with placeholders
    /// such as `{appdata}/.minecraft`.
    #[serde(default)]
    pub paths: Vec<String>,
}

/// A folder whose name is only known at run time, such as a documents folder
/// that is translated with the game language. The first candidate that exists
/// wins. The last segment of a candidate may contain `*`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathSection {
    pub id: String,
    pub candidates: Vec<String>,
    /// The folder each store's copy of the game uses (`gog = "..."`), tried
    /// before the candidates.
    #[serde(default)]
    pub stores: BTreeMap<String, String>,
}

/// One answer of a [`ChoiceSection`] is a mod type id. `ask` makes Modwake ask
/// at install time.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChoiceSection {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// Mod type id used when the user has not picked one. Defaults to asking.
    pub default: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceProvider {
    /// <https://modrinth.com>, used by Minecraft.
    Modrinth,
    /// Any site with a JSON API, described by a catalog file of the plugin.
    Api,
    /// <https://www.nexusmods.com>. Needs `[stores] nexus`.
    Nexus,
}

/// How a file opened from the system is handled.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpensAs {
    /// Like Install mod.
    #[default]
    Mod,
    /// Like a Modrinth modpack picked with Install mod.
    Modpack,
}

/// A file extension Modwake can be the program for.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileAssociationSection {
    /// Without the dot, such as `mrpack`.
    pub extension: String,
    /// What the system calls these files, such as "Modrinth modpack".
    pub name: String,
    #[serde(default)]
    pub opens: OpensAs,
    /// `[[mod_types]]` id used when several types accept the file.
    pub mod_type: Option<String>,
}

/// An online catalog of mods.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceSection {
    pub provider: SourceProvider,
    /// For `api`: the catalog file in the plugin folder, such as `catalog.toml`.
    pub file: Option<String>,
    /// Kinds of projects offered, as named by the provider (`mod`, `resourcepack`...).
    #[serde(default)]
    pub project_types: Vec<String>,
    /// Loaders offered as a filter (`fabric`, `forge`...).
    #[serde(default)]
    pub loaders: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchSection {
    pub executable: String,
    #[serde(default)]
    pub required_files: Vec<String>,
    /// Start the game through Steam even when another store found it.
    #[serde(default)]
    pub via_steam: bool,
    #[serde(default)]
    pub args: Vec<String>,
    /// Other executables that start the game, such as script extenders.
    #[serde(default)]
    pub alternatives: Vec<LaunchAlternative>,
    /// Values that differ on one operating system: `[launch.platform.linux]`.
    #[serde(default)]
    pub platform: BTreeMap<String, LaunchOverride>,
}

/// What `[launch]` changes on one operating system.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchOverride {
    pub executable: Option<String>,
    pub required_files: Option<Vec<String>>,
    pub args: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LaunchAlternative {
    pub id: String,
    pub name: Option<String>,
    pub executable: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Becomes the default launcher when the executable exists.
    #[serde(default)]
    pub prefer_if_exists: bool,
    /// Operating systems it exists on. Empty: all of them.
    #[serde(default)]
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Installer {
    /// The XML installer wizard used by many Bethesda mods.
    Fomod,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModsSection {
    /// Directory inside the game install where mods are deployed.
    pub directory: String,
    #[serde(default)]
    pub layout: Layout,
    /// Loose file types accepted besides archives.
    #[serde(default)]
    pub extensions: Vec<String>,
    /// Named filters for the install dialog. Archives are always offered.
    #[serde(default)]
    pub file_types: Vec<FileTypeSection>,
    /// Zip based file types (such as `jar`) whose contents mod type patterns
    /// can see, as if the file were a folder.
    #[serde(default)]
    pub inspect: Vec<String>,
    /// The game takes any file, so no mod is ever marked as unknown.
    #[serde(default)]
    pub accept_any: bool,
    /// Names in the game's mods folder that Scan mods never offers to import.
    #[serde(default)]
    pub ignore: Vec<String>,
    /// Files of a mod that never go to the game, such as the `icon.png` a
    /// mod site adds to every package. Globs, relative to the mod.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Caches the game builds again by itself, deleted when mods change.
    /// The plugin must be allowed to write them.
    #[serde(default)]
    pub clear_cache: Vec<String>,
    /// Where a mod's name, version... are read. Either one table or a list of
    /// them, tried in order: `[[mods.metadata]]` for mods of several formats.
    #[serde(default, deserialize_with = "one_or_many")]
    pub metadata: Vec<MetadataSpec>,
    /// Default policy when two mods provide the same file. The user can change it.
    #[serde(default)]
    pub conflicts: ConflictPolicy,
    #[serde(default)]
    pub installers: Vec<Installer>,
}

/// A filter of the install dialog, such as "Sims 4 packages".
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileTypeSection {
    pub name: String,
    pub extensions: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RootStrategy {
    /// Keep the archive as it is.
    #[default]
    AsIs,
    /// The folder that contains the first matching file.
    ParentOfMatch,
    /// The shallowest folder that looks like the game's data folder.
    FindDataRoot,
}

/// A kind of mod, recognised by the files it contains.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModTypeSection {
    pub id: String,
    /// Label shown under the mod name. Without it no label is shown.
    pub name: Option<String>,
    /// Label color: a CSS color or one of `accent`, `success`, `warning`, `danger`.
    pub color: Option<String>,
    /// Groups types that accept the same mods. When several types of one
    /// choice match, the user's answer to that `[[choices]]` entry decides.
    pub choice: Option<String>,
    /// Glob patterns. `**` crosses folders, `{a,b}` lists alternatives.
    pub detect: Vec<String>,
    #[serde(default)]
    pub root: RootStrategy,
    /// Where the mod is deployed. Must start with `{game}` or with a folder the
    /// plugin may write. `{mod}` is the mod's folder name.
    pub install_to: String,
    /// Files of the mod that go somewhere else.
    #[serde(default)]
    pub place: Vec<PlaceSection>,
    /// Operating systems where this kind of mod works. Empty: all of them.
    #[serde(default)]
    pub platforms: Vec<String>,
}

/// Files of a mod that the game reads from another folder, such as the Sims 4
/// gallery items a mod brings. They land there without their own folders.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceSection {
    pub files: Vec<String>,
    /// Like the `install_to` of the mod type.
    pub install_to: String,
}

/// A file created with `content` before mods are deployed, only when the game
/// has none. An existing one is never changed.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EnsureFileSection {
    /// The plugin must be allowed to write it.
    pub file: String,
    pub content: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PluginProvider {
    /// `plugins.txt` with an active prefix and TES4 headers.
    Bethesda,
    /// The `modsettings.lsx` of Baldur's Gate 3 and its `.pak` mods.
    Larian,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SortMode {
    /// Show the proposed order before applying it.
    #[default]
    Suggest,
    Auto,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginSortSection {
    /// `builtin`, or `loot` to sort with libloot and LOOT's community rules.
    pub provider: String,
    #[serde(default)]
    pub mode: SortMode,
    /// LOOT's name of the game, such as `Fallout4` or `SkyrimSE`. Required with `loot`.
    pub game: Option<String>,
    /// https URL of the LOOT masterlist. Required with `loot`; its host must be
    /// in `permissions.net`.
    pub masterlist: Option<String>,
    /// https URL of the LOOT prelude the masterlist uses, if any.
    pub prelude: Option<String>,
}

/// Games libloot can sort, by the names manifests use.
pub const LOOT_GAMES: &[&str] = &[
    "Oblivion",
    "OblivionRemastered",
    "Skyrim",
    "SkyrimSE",
    "SkyrimVR",
    "Fallout3",
    "FalloutNV",
    "Fallout4",
    "Fallout4VR",
    "Morrowind",
    "OpenMW",
    "Starfield",
];

fn default_active_prefix() -> String {
    "*".to_owned()
}

/// The game's plugin load order, separate from the mod priority.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginsSection {
    pub provider: PluginProvider,
    pub extensions: Vec<String>,
    /// File that lists the active plugins, with placeholders.
    pub list_file: String,
    #[serde(default = "default_active_prefix")]
    pub active_prefix: String,
    pub max_full: Option<u32>,
    pub max_light: Option<u32>,
    #[serde(default)]
    pub check_masters: bool,
    /// Plugins the game always loads first, in order. They are not written to the list.
    #[serde(default)]
    pub implicit: Vec<String>,
    /// A file of the game that lists more of them, one per line, such as
    /// `{game}/Skyrim.ccc`.
    pub implicit_file: Option<String>,
    /// Folder with the plugin files, relative to the game or with a
    /// placeholder. Defaults to `mods.directory`.
    pub data_dir: Option<String>,
    pub sort: Option<PluginSortSection>,
}

/// An optional INI change, applied only when the user turns it on.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IniSection {
    pub file: String,
    pub section: String,
    pub set: BTreeMap<String, String>,
    pub description: Option<String>,
    #[serde(default)]
    pub platforms: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MetadataFormat {
    /// Top level `key = "value"` assignments, as in `modinfo.lua`.
    Lua,
    Json,
    /// A TOML file, such as the `META-INF/mods.toml` of a Forge mod.
    Toml,
}

/// Accepts a single table or a list of tables.
fn one_or_many<'de, D, T>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany<T> {
        One(T),
        Many(Vec<T>),
    }
    Ok(match OneOrMany::deserialize(deserializer)? {
        OneOrMany::One(one) => vec![one],
        OneOrMany::Many(many) => many,
    })
}

/// Declares where the metadata of a mod lives and which keys map to which field.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetadataSpec {
    pub file: String,
    pub format: MetadataFormat,
    /// Maps a metadata field (`name`, `version`, ...) to a key in the file.
    #[serde(default)]
    pub fields: BTreeMap<String, String>,
    /// Where the mod was published, read from the file, so Modwake can look
    /// for updates of mods that were not downloaded through it.
    pub update_keys: Option<UpdateKeysSpec>,
}

/// A key of the metadata file that names the mod's pages online, such as
/// SMAPI's `"UpdateKeys": ["Nexus:5098"]`. Each provider maps to a pattern
/// where `{id}` is the mod id on that site.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateKeysSpec {
    pub field: String,
    pub providers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MediaSection {
    pub icon: Option<String>,
    pub banner: Option<String>,
    pub header: Option<String>,
    pub library: Option<String>,
    pub logo: Option<String>,
    #[serde(default)]
    pub logo_position: LogoPositionDef,
}

/// Where the logo sits on the banner. Either a pin name, or Steam's
/// convention: a box of `width_pct` by `height_pct` of the banner, pinned at
/// `pinned_position`, that the logo is fitted into.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(untagged)]
pub enum LogoPositionDef {
    Pin(LogoPinDef),
    Box {
        pinned_position: LogoPinDef,
        width_pct: Option<f32>,
        height_pct: Option<f32>,
    },
}

impl Default for LogoPositionDef {
    fn default() -> Self {
        Self::Pin(LogoPinDef::BottomLeft)
    }
}

/// Mirror of [`LogoPin`] that accepts the casing used in manifests and by Steam.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
pub enum LogoPinDef {
    #[default]
    BottomLeft,
    BottomCenter,
    UpperCenter,
    CenterCenter,
}

impl From<LogoPinDef> for LogoPin {
    fn from(value: LogoPinDef) -> Self {
        match value {
            LogoPinDef::BottomLeft => Self::BottomLeft,
            LogoPinDef::BottomCenter => Self::BottomCenter,
            LogoPinDef::UpperCenter => Self::UpperCenter,
            LogoPinDef::CenterCenter => Self::CenterCenter,
        }
    }
}

impl From<LogoPositionDef> for LogoPosition {
    fn from(value: LogoPositionDef) -> Self {
        let clamp = |pct: Option<f32>| pct.filter(|v| v.is_finite()).map(|v| v.clamp(1.0, 100.0));
        match value {
            LogoPositionDef::Pin(pin) => Self {
                pinned_position: pin.into(),
                width_pct: None,
                height_pct: None,
            },
            LogoPositionDef::Box {
                pinned_position,
                width_pct,
                height_pct,
            } => Self {
                pinned_position: pinned_position.into(),
                width_pct: clamp(width_pct),
                height_pct: clamp(height_pct),
            },
        }
    }
}

/// Capabilities the plugin asks for. Path entries may use `{game}`, `{mod}`,
/// `{profile}`, `{local_appdata}` and `{documents}` placeholders. Nothing is
/// allowed unless it is listed here, and the user can revoke each entry.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PermissionsSection {
    #[serde(default, alias = "fs_read")]
    pub read: Vec<String>,
    #[serde(default, alias = "fs_write")]
    pub write: Vec<String>,
    #[serde(default)]
    pub net: Vec<String>,
    /// Ids of the tools a script may run.
    #[serde(default)]
    pub exec: Vec<String>,
}

/// A program the plugin uses or offers: shipped inside the plugin, installed
/// in the game folder (`{game}/...`), or a shared tool from Modwake's tools
/// folder (`shared = "<id>"`).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolSection {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// Version the plugin was written for, shown to the user.
    pub version: Option<String>,
    /// Where to get the tool when it is missing.
    pub url: Option<String>,
    /// Path relative to the plugin directory, or `{game}/...`. Not used with `shared`.
    #[serde(default)]
    pub path: String,
    /// Id of a shared tool in `%APPDATA%/Modwake/tools/<id>/tool.toml`.
    pub shared: Option<String>,
    /// Arguments passed when the user opens the tool.
    #[serde(default)]
    pub args: Vec<String>,
    /// Hex SHA-256 of the executable. When set, the tool only runs if it matches.
    pub sha256: Option<String>,
    /// Lets the user start the tool from the Tools tab.
    #[serde(default)]
    pub launchable: bool,
    /// Mods of the game need it: it cannot be removed from the Tools tab, and
    /// turning it off asks first.
    #[serde(default)]
    pub required: bool,
    /// Many mods need it: Modwake offers it the first time the game is opened.
    #[serde(default)]
    pub recommended: bool,
    /// The tool's project on mod sites (`nexus = "107"`), so Explore and the
    /// dependencies of mods know it is the same thing.
    #[serde(default)]
    pub projects: BTreeMap<String, String>,
    /// How Modwake gets the tool when it is missing.
    pub download: Option<ToolDownload>,
    /// Operating systems the tool exists on. Elsewhere it is not shown.
    #[serde(default)]
    pub platforms: Vec<String>,
}

/// Where a missing tool comes from. With `url` Modwake downloads it by
/// itself; with only `page` the user downloads it from that page, opened
/// inside Modwake, and Modwake picks the file up.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolDownload {
    /// Direct https link to the file. Its host must be in `permissions.net`.
    pub url: Option<String>,
    /// https page with the download button, for links that expire or need a click.
    pub page: Option<String>,
    /// Hex SHA-256 of the downloaded file. When set, other files are refused.
    pub sha256: Option<String>,
    /// Archive inside the download that holds the tool, such as SMAPI's
    /// `internal/windows/install.dat`. A single top folder of the archive is
    /// dropped first. `*` matches one folder name.
    pub extract: Option<String>,
    /// Folder inside the (inner) archive that holds the tool's files.
    pub root: Option<String>,
    /// Tools in the game folder are installed as a mod of this type, so they
    /// are linked like any mod and can be removed without a trace.
    pub mod_type: Option<String>,
    /// Game files copied into the tool before it is linked: `["{game}/a", "b"]`.
    #[serde(default)]
    pub copy: Vec<[String; 2]>,
    /// Downloaded without asking when the game is added. Default true.
    #[serde(default = "default_true")]
    pub auto: bool,
    /// Another file on one operating system: `[tools.download.platform.linux]`.
    #[serde(default)]
    pub platform: BTreeMap<String, DownloadOverride>,
}

/// What `[tools.download]` changes on one operating system.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DownloadOverride {
    pub url: Option<String>,
    pub page: Option<String>,
    pub sha256: Option<String>,
    pub extract: Option<String>,
    pub root: Option<String>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScriptSection {
    pub entry: String,
}

/// One step run when an event fires.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum EventStep {
    /// A check built into Modwake, such as `check_plugins`.
    Action { action: String },
    /// A function of the plugin script. It returns a warning, a list of them, or nothing.
    Script { script: String },
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EventsSection {
    #[serde(default)]
    pub on_before_launch: Vec<EventStep>,
}

impl Manifest {
    pub fn parse(source: &str) -> Result<Self, String> {
        toml::from_str(source).map_err(|err| err.to_string())
    }

    /// Every platform name used in the manifest is one Modwake knows.
    pub fn check_platforms(&self) -> Result<(), String> {
        let mut names: Vec<&String> = self.game.platforms.iter().collect();
        names.extend(self.launch.platform.keys());
        names.extend(self.launch.alternatives.iter().flat_map(|a| &a.platforms));
        names.extend(self.mod_types.iter().flat_map(|t| &t.platforms));
        names.extend(self.ini.iter().flat_map(|i| &i.platforms));
        names.extend(self.tools.iter().flat_map(|t| &t.platforms));
        names.extend(self.tools.iter().filter_map(|t| t.download.as_ref()).flat_map(|d| d.platform.keys()));
        match names.into_iter().find(|name| !PLATFORMS.contains(&name.as_str())) {
            Some(name) => Err(format!("unknown platform {name:?}: use windows, linux or macos")),
            None => Ok(()),
        }
    }

    /// Whether the plugin supports the operating system `os`.
    pub fn supports(&self, os: &str) -> bool {
        runs_on(&self.game.platforms, os)
    }

    /// The manifest as seen on `os`: entries for other systems are left out
    /// and the `platform.<os>` tables replace the values they name.
    pub fn for_platform(mut self, os: &str) -> Self {
        if let Some(over) = self.launch.platform.get(os).cloned() {
            if let Some(executable) = over.executable {
                self.launch.executable = executable;
            }
            if let Some(files) = over.required_files {
                self.launch.required_files = files;
            }
            if let Some(args) = over.args {
                self.launch.args = args;
            }
        }
        self.launch.alternatives.retain(|alt| runs_on(&alt.platforms, os));
        self.mod_types.retain(|kind| runs_on(&kind.platforms, os));
        self.ini.retain(|ini| runs_on(&ini.platforms, os));
        self.tools.retain(|tool| runs_on(&tool.platforms, os));
        for download in self.tools.iter_mut().filter_map(|tool| tool.download.as_mut()) {
            if let Some(over) = download.platform.get(os).cloned() {
                // A file for this system replaces the default one, hash and all.
                if over.url.is_some() || over.page.is_some() {
                    download.url = over.url;
                    download.page = over.page;
                    download.sha256 = over.sha256;
                }
                if over.extract.is_some() {
                    download.extract = over.extract;
                }
                if over.root.is_some() {
                    download.root = over.root;
                }
            }
        }
        self
    }

    pub fn steam_app_id(&self) -> Option<&str> {
        self.stores
            .steam
            .as_deref()
            .or(self.game.steam_app_id.as_deref())
    }

    pub fn gog_id(&self) -> Option<&str> {
        self.stores.gog.as_deref()
    }

    pub fn has_installer(&self, installer: Installer) -> bool {
        self.mods.installers.contains(&installer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLATFORM_SAMPLE: &str = r#"
        schema = 1

        [game]
        id = "game"
        name = "Game"
        platforms = ["windows", "linux"]

        [launch]
        executable = "Game.exe"

        [launch.platform.linux]
        executable = "game.x86_64"

        [[launch.alternatives]]
        id = "loader"
        executable = "Loader.exe"
        platforms = ["windows"]

        [mods]
        directory = "Mods"

        [[tools]]
        id = "loader"
        name = "Loader"
        path = "{game}/loader"

        [tools.download]
        url = "https://example.com/win.zip"
        sha256 = "aa"

        [tools.download.platform.linux]
        url = "https://example.com/linux.zip"

        [[tools]]
        id = "winonly"
        name = "Windows tool"
        path = "tool.exe"
        platforms = ["windows"]
    "#;

    #[test]
    fn platforms_pick_what_applies() {
        let manifest = Manifest::parse(PLATFORM_SAMPLE).expect("valid");
        manifest.check_platforms().expect("known platforms");
        assert!(manifest.supports("linux") && !manifest.supports("macos"));

        let linux = manifest.clone().for_platform("linux");
        assert_eq!(linux.launch.executable, "game.x86_64");
        assert!(linux.launch.alternatives.is_empty());
        assert_eq!(linux.tools.len(), 1);
        let download = linux.tools[0].download.as_ref().expect("download");
        assert_eq!(download.url.as_deref(), Some("https://example.com/linux.zip"));
        assert_eq!(download.sha256, None);

        let windows = manifest.for_platform("windows");
        assert_eq!(windows.launch.executable, "Game.exe");
        assert_eq!(windows.tools.len(), 2);

        let wrong = Manifest::parse(&PLATFORM_SAMPLE.replace("\"linux\"]", "\"amiga\"]")).expect("parses");
        assert!(wrong.check_platforms().is_err());
    }

    const SAMPLE: &str = r#"
        schema = 1

        [game]
        id = "dontstarvetogether"
        name = "Don't Starve Together"
        steam_app_id = "322330"

        [launch]
        executable = "bin/dontstarve_steam.exe"
        required_files = ["bin/dontstarve_steam.exe"]

        [mods]
        directory = "mods"

        [mods.metadata]
        file = "modinfo.lua"
        format = "lua"
        fields = { name = "name", version = "version" }

        [permissions]
        fs_read = ["{mod}"]
    "#;

    const FULL: &str = r#"
        schema = 1

        [game]
        id = "fallout4"
        name = "Fallout 4"

        [stores]
        steam = "377160"

        [launch]
        executable = "Fallout4.exe"

        [[launch.alternatives]]
        id = "f4se"
        executable = "f4se_loader.exe"
        prefer_if_exists = true

        [mods]
        directory = "Data"
        conflicts = "priority"
        installers = ["fomod"]

        [[mod_types]]
        id = "data"
        detect = ["**/*.{esp,esm}"]
        root = "find_data_root"
        install_to = "{game}/Data"

        [plugins]
        provider = "bethesda"
        extensions = ["esm", "esp", "esl"]
        list_file = "{local_appdata}/Fallout4/plugins.txt"

        [plugins.sort]
        provider = "loot"
        mode = "suggest"

        [[ini]]
        file = "{documents}/My Games/Fallout4/Fallout4Custom.ini"
        section = "Archive"
        set = { bInvalidateOlderFiles = "1" }

        [events]
        on_before_launch = [{ action = "check_plugins" }, { script = "check_f4se" }]

        [permissions]
        read = ["{game}"]
    "#;

    #[test]
    fn parses_a_full_manifest() {
        let manifest = Manifest::parse(SAMPLE).expect("sample parses");
        assert_eq!(manifest.game.id.as_str(), "dontstarvetogether");
        assert_eq!(manifest.steam_app_id(), Some("322330"));
        assert_eq!(manifest.mods.metadata[0].fields.len(), 2);
        assert_eq!(manifest.permissions.read, ["{mod}"]);
    }

    #[test]
    fn parses_loaders_types_and_events() {
        let manifest = Manifest::parse(FULL).expect("sample parses");
        assert_eq!(manifest.steam_app_id(), Some("377160"));
        assert_eq!(manifest.launch.alternatives.len(), 1);
        assert!(manifest.has_installer(Installer::Fomod));
        assert_eq!(manifest.mod_types[0].root, RootStrategy::FindDataRoot);
        assert_eq!(manifest.plugins.expect("plugins").active_prefix, "*");
        assert_eq!(manifest.events.on_before_launch.len(), 2);
        assert!(matches!(
            &manifest.events.on_before_launch[1],
            EventStep::Script { script } if script == "check_f4se"
        ));
    }

    #[test]
    fn rejects_unknown_keys_and_bad_ids() {
        assert!(Manifest::parse(&SAMPLE.replace("[launch]", "[launch]\nfoo = 1")).is_err());
        assert!(Manifest::parse(&SAMPLE.replace("dontstarvetogether", "../evil")).is_err());
    }
}
