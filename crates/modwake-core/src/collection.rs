use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A mod list published on Nexus Mods, being installed into a game.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Collection {
    pub name: String,
    pub author: String,
    pub summary: String,
    pub image: Option<String>,
    pub url: String,
    pub revision: u32,
    pub mods: Vec<CollectionMod>,
    /// What the collection needs from elsewhere, for the user to get.
    pub manual: Vec<CollectionLink>,
    /// The user pressed Install.
    pub started: bool,
    /// It is being installed right now.
    pub running: bool,
    /// The account downloads without visiting each mod's page.
    pub direct: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CollectionMod {
    #[ts(type = "number")]
    pub mod_id: u64,
    #[ts(type = "number")]
    pub file_id: u64,
    pub name: String,
    /// The file, when it is not named like the mod.
    pub file_name: String,
    pub version: String,
    #[ts(type = "number")]
    pub size: u64,
    pub optional: bool,
    pub selected: bool,
    pub installed: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CollectionLink {
    pub name: String,
    pub url: Option<String>,
    pub note: String,
}
