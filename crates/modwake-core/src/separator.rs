use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// A named group of mods in the mods list. Purely visual: it never changes
/// where files go.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct Separator {
    pub id: String,
    pub name: String,
    /// The group is folded: its mods are hidden in every view.
    pub collapsed: bool,
    /// Folders of the mods put in the group. Only these belong to it.
    pub members: Vec<String>,
}

/// The separators of a game. A group sits where its first mod is in the
/// load order. `order` interleaves `s:<separator id>` and `m:<mod folder>`
/// entries as last saved, which places groups that hold no mods yet.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
#[serde(rename_all = "camelCase", default)]
pub struct SeparatorLayout {
    pub separators: Vec<Separator>,
    pub order: Vec<String>,
}
