use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A named set of enabled mods, load order and plugin order for one game.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProfileInfo {
    pub name: String,
    pub active: bool,
    pub enabled_mods: u32,
}

/// State saved before a change, so the change can be undone.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RestorePoint {
    #[ts(type = "number")]
    pub id: i64,
    pub label: String,
    /// Unix time in seconds.
    #[ts(type = "number")]
    pub created_at: i64,
}
