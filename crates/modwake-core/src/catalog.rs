use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::GameId;

/// One result of an online catalog search.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogProject {
    pub id: String,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub icon: Option<String>,
    #[ts(type = "number")]
    pub downloads: u64,
    pub project_type: String,
    pub categories: Vec<String>,
    pub url: String,
    #[ts(type = "number")]
    pub follows: u64,
    /// ISO 8601 date of the last change.
    pub updated: String,
    /// Game versions some version of the project supports.
    pub game_versions: Vec<String>,
    /// A wide picture, larger than the icon.
    pub image: Option<String>,
    /// ISO 8601 date the project was published.
    pub created: String,
    /// Size of its main file, in bytes.
    #[ts(type = "number | null")]
    pub size: Option<u64>,
    /// Picture of the author.
    pub avatar: Option<String>,
}

/// Everything the project page of the Explore tab shows.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogDetail {
    pub project: CatalogProject,
    /// Long description, in Markdown (it may contain HTML).
    pub body: String,
    pub gallery: Vec<CatalogImage>,
    pub links: Vec<CatalogLink>,
    pub members: Vec<CatalogMember>,
    pub license: Option<String>,
    pub loaders: Vec<String>,
    /// ISO 8601 date the project was published.
    pub published: String,
    pub client_side: String,
    pub server_side: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogImage {
    pub url: String,
    pub title: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogLink {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogMember {
    pub name: String,
    pub role: String,
    pub avatar: Option<String>,
}

/// One released version of a project.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogVersion {
    pub id: String,
    pub name: String,
    pub version_number: String,
    /// Markdown.
    pub changelog: String,
    pub game_versions: Vec<String>,
    pub loaders: Vec<String>,
    /// `release`, `beta` or `alpha`.
    pub version_type: String,
    pub published: String,
    #[ts(type = "number")]
    pub downloads: u64,
    pub file_name: Option<String>,
    #[ts(type = "number | null")]
    pub size: Option<u64>,
}

/// A category of the catalog, for the filter.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogCategory {
    /// Value sent to the search.
    pub name: String,
    /// Shown in the filter.
    pub label: String,
    /// Group shown as a heading, such as `categories` or `features`.
    pub header: String,
}

/// A newer version of an installed mod, matching the mod's loader and game version.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogUpdate {
    #[ts(type = "number")]
    pub mod_id: i64,
    pub project_id: String,
    pub version_id: String,
    pub version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogPage {
    pub projects: Vec<CatalogProject>,
    pub total: u32,
    pub offset: u32,
    pub limit: u32,
}

/// Filters offered by the game's sources.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogInfo {
    /// Id of the site, as stored with the mods installed from it.
    pub id: String,
    /// Its name.
    pub provider: String,
    /// Every site the game can browse, this one included.
    pub providers: Vec<CatalogSite>,
    /// Why the site cannot be browsed right now.
    pub error: Option<String>,
    /// The site needs an API key the user has not saved yet.
    pub needs_key: bool,
    /// The game's page on the site.
    pub website: Option<String>,
    pub project_types: Vec<CatalogChoice>,
    pub loaders: Vec<String>,
    /// Orders offered by the site; the first is the default.
    pub sorts: Vec<CatalogChoice>,
    /// Sort used while searching text.
    pub search_sort: Option<String>,
    /// The site filters by game version.
    pub game_versions: bool,
}

/// A site the game can browse.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogSite {
    pub id: String,
    pub name: String,
    /// Path of its icon, when the plugin brings one.
    pub icon: Option<String>,
}

/// A filter value: `id` goes to the site, `name` is shown.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CatalogChoice {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum DownloadState {
    Queued,
    Downloading,
    /// Stopped by the user; resumes where it left off.
    Paused,
    Installing,
    Done,
    Failed,
    /// Stopped by the user for good.
    Cancelled,
}

impl DownloadState {
    /// Done, failed or cancelled: nothing more happens to it.
    pub fn finished(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum DownloadKind {
    /// A mod from an online catalog.
    Mod,
    /// A tool a game plugin needs, such as a mod loader.
    Tool,
    /// The plugin that adds support for a game.
    Game,
    /// A newer version of Modwake.
    App,
}

/// A file being downloaded and installed.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DownloadInfo {
    pub id: String,
    pub game_id: GameId,
    pub kind: DownloadKind,
    pub name: String,
    /// Picture shown next to the name, such as a game icon.
    pub icon: Option<String>,
    pub file_name: String,
    pub state: DownloadState,
    #[ts(type = "number")]
    pub received: u64,
    #[ts(type = "number | null")]
    pub total: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum DeployState {
    Queued,
    Running,
}

/// A deployment waiting or running.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeployJob {
    pub game_id: GameId,
    pub game_name: String,
    pub state: DeployState,
    pub done: u32,
    pub total: u32,
}

/// Whether the game folder matches the enabled mods.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeployStatus {
    /// Files to add, change or remove at the next deploy.
    pub pending: u32,
    pub running: bool,
}

/// Something in the game's mods folder that Modwake does not manage yet.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ExternalMod {
    /// Name in the game's mods folder.
    pub name: String,
    pub dir: bool,
    #[ts(type = "number")]
    pub size_bytes: u64,
    /// Display name from the mod's metadata, when found.
    pub title: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    /// Address of its picture.
    pub icon: Option<String>,
    /// It comes from the Steam Workshop.
    pub workshop: bool,
}
