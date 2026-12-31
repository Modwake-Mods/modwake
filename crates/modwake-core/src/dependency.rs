use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum DependencyKind {
    #[default]
    Required,
    Optional,
    Incompatible,
}

/// Another mod a mod names, as the site it came from lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", default)]
#[ts(export)]
pub struct Dependency {
    /// Site of the other mod, `web` for a page elsewhere, or `id` when the
    /// mod's own files name it by its internal id.
    pub provider: String,
    pub project_id: String,
    pub name: String,
    pub url: String,
    pub kind: DependencyKind,
    /// What the author says about it.
    pub note: String,
}

/// Something enabled mods need that is not there.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MissingDependency {
    pub dependency: Dependency,
    /// Mods that need it.
    #[ts(type = "Array<number>")]
    pub needed_by: Vec<i64>,
    pub needed_by_names: Vec<String>,
    /// It is installed, but turned off.
    #[ts(type = "number | null")]
    pub disabled_mod: Option<i64>,
    /// The tool of the game's plugin that provides it.
    pub tool: Option<String>,
    /// Modwake can look for it on its site by itself.
    pub direct: bool,
}

/// Two enabled mods that do not work together, according to one of them.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct IncompatibleMods {
    #[ts(type = "number")]
    pub mod_id: i64,
    pub name: String,
    #[ts(type = "number")]
    pub other_id: i64,
    pub other_name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DependencyReport {
    pub missing: Vec<MissingDependency>,
    pub incompatible: Vec<IncompatibleMods>,
}
