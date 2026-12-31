//! Plugin manifests, the permission sandbox and the script host.

mod catalog;
mod error;
mod loaders;
mod manifest;
mod metadata;
mod modtypes;
mod permissions;
mod plugin;
mod script;
mod tools;

pub use catalog::{
    CatalogOption, CatalogSpec, CategoriesSpec, DependenciesSpec, LinkSpec, ProjectFields, ProjectSpec, SearchSpec, VersionsSpec,
};
pub use error::PluginError;
pub use loaders::{LoaderProfileSection, LoaderSection, LoaderStep, RecommendedSpec, RuntimeSection, VersionListSpec};
pub use manifest::{
    current_platform, ChoiceSection, FileAssociationSection, OpensAs, DownloadOverride, EventStep, EventsSection, EnsureFileSection, FileTypeSection, GameSection, IniSection, Installer,
    LaunchAlternative, LaunchOverride, LaunchSection, Manifest, MediaSection, MetadataFormat, MetadataSpec,
    ModTypeSection, ModsSection, PathSection, PermissionsSection, PlaceSection, PluginProvider,
    PluginSortSection, PluginsSection, RootStrategy, ScriptSection, SortMode, SourceProvider,
    SourceSection, StoresSection, ToolDownload, ToolSection, UpdateKeysSpec, InstanceFormat, InstanceSource, InstancesSection, LOOT_GAMES, PLATFORMS, SCHEMA_VERSION,
};
pub use metadata::{declared, Declared, read_mod_file, update_key, update_key_any};
pub use modtypes::{detect_mod_type, detect_mod_types, glob_to_regex, known_folders, ModTypeMatch};
pub use permissions::{expand_template, permission_id, Access, Denied, Sandbox};
pub use plugin::{check_manifest, load_plugins, Plugin, UNOFFICIAL_MARKER};
pub use tools::{ToolSet, SHARED_TOOL_FILE};
