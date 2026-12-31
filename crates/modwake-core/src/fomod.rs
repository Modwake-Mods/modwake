use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::ModEntry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FomodOptionKind {
    Required,
    Optional,
    Recommended,
    NotUsable,
    CouldBeUsable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FomodGroupKind {
    SelectExactlyOne,
    SelectAtMostOne,
    SelectAtLeastOne,
    SelectAll,
    SelectAny,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum FomodOperator {
    And,
    Or,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodFlag {
    pub name: String,
    pub value: String,
}

/// A condition tree. File and game checks are evaluated when the installer is
/// opened and arrive as `fixed`; flag checks depend on the user's choices.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodCondition {
    pub op: FomodOperator,
    pub flags: Vec<FomodFlag>,
    pub fixed: Vec<bool>,
    pub nested: Vec<FomodCondition>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodPattern {
    pub condition: FomodCondition,
    pub kind: FomodOptionKind,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodOption {
    pub name: String,
    pub description: Option<String>,
    /// Absolute path of the preview image.
    pub image: Option<String>,
    /// Type used when no pattern matches.
    pub kind: FomodOptionKind,
    pub patterns: Vec<FomodPattern>,
    /// Flags set when the option is selected.
    pub flags: Vec<FomodFlag>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodGroup {
    pub name: String,
    pub kind: FomodGroupKind,
    pub options: Vec<FomodOption>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodStep {
    pub name: String,
    pub visible: Option<FomodCondition>,
    pub groups: Vec<FomodGroup>,
}

/// A FOMOD installer waiting for the user's choices.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodWizard {
    pub session: String,
    pub name: String,
    pub image: Option<String>,
    pub steps: Vec<FomodStep>,
    /// Options picked last time, when the mod is installed again.
    #[serde(default)]
    pub preset: Vec<FomodChoice>,
}

/// One selected option, by position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FomodChoice {
    pub step: u32,
    pub group: u32,
    pub option: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum InstallOutcome {
    Installed { entry: ModEntry },
    Fomod { wizard: FomodWizard },
    /// Several mod types accept the mod and the user asked to be asked.
    ChooseType {
        session: String,
        name: String,
        question: String,
        options: Vec<crate::ChoiceOption>,
    },
}

/// A background install (a download) that needs the user's answers, sent
/// to the window as an `install-waiting` event.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct InstallWaiting {
    pub game_id: crate::GameId,
    pub outcome: InstallOutcome,
}
