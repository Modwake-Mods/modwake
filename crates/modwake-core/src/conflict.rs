use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ConflictPolicy;

/// Two mods that provide at least one same file.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConflictPair {
    /// The mod whose files end up in the game folder.
    #[ts(type = "number")]
    pub winner: i64,
    #[ts(type = "number")]
    pub loser: i64,
    /// Shared files relative to the game folder. Capped, see `file_count`.
    pub files: Vec<String>,
    pub file_count: u32,
    /// Both mods are enabled, so the conflict affects the game right now.
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ConflictReport {
    pub policy: ConflictPolicy,
    pub pairs: Vec<ConflictPair>,
}
