use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::GameId;

/// A game offered by the games repository (Add game).
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RepoGame {
    pub id: GameId,
    pub name: String,
    pub publisher: Option<String>,
    pub category: Option<String>,
    /// Version of the plugin in the repository.
    pub version: String,
    /// https URLs of the pictures.
    pub icon: Option<String>,
    pub cover: Option<String>,
    /// Stores the game is sold in, such as `steam` or `gog`.
    pub stores: Vec<String>,
    /// Version of the plugin installed, if any.
    pub installed: Option<String>,
    /// The game was found on this computer.
    pub found: bool,
}
