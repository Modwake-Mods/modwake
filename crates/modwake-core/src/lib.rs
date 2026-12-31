//! Domain types shared by every Modwake crate. No IO happens here.

mod catalog;
mod collection;
mod conflict;
mod dependency;
mod deploy;
mod fomod;
mod game;
mod history;
mod id;
mod loader;
mod loadorder;
mod manage;
mod mods;
mod repo;
mod separator;
mod tool;

pub use catalog::{
    CatalogCategory, CatalogChoice, CatalogDetail, CatalogImage, CatalogInfo, CatalogLink, CatalogSite,
    CatalogMember, CatalogPage, CatalogProject, CatalogUpdate, CatalogVersion, DeployJob,
    DeployState, DeployStatus, DownloadInfo, DownloadKind, DownloadState, ExternalMod,
};
pub use collection::{Collection, CollectionLink, CollectionMod};
pub use conflict::{ConflictPair, ConflictReport};
pub use dependency::{
    Dependency, DependencyKind, DependencyReport, IncompatibleMods, MissingDependency,
};
pub use deploy::{
    DeployReport, ExistingChoice, ExistingFile, ExistingFiles, FileStamp, Layout, LinkKind,
    LinkMode, LinkRecord,
};
pub use fomod::{
    FomodChoice, FomodCondition, FomodFlag, FomodGroup, FomodGroupKind, FomodOperator, FomodOption,
    FomodOptionKind, FomodPattern, FomodStep, FomodWizard, InstallOutcome, InstallWaiting,
};
pub use game::{FileType, GameMedia, GameStatus, GameSummary, InstanceInfo, LogoPin, LogoPosition};
pub use history::{ProfileInfo, RestorePoint};
pub use id::{GameId, InvalidId};
pub use loader::{InstalledLoader, LoaderInfo, RuntimeInfo, VersionChoice};
pub use loadorder::{LoadOrder, PluginFile, SortSuggestion};
pub use manage::{
    ChoiceInfo, ChoiceOption, ConflictPolicy, FileAssociation, GameDetails, IniTweakInfo, IniValue,
    IssueSeverity, LaunchIssue, LauncherInfo, LauncherKind, PermissionInfo, PermissionKind,
    StoreInfo,
};
pub use mods::{
    ModEntry, ModFile, ModLabel, ModMetadata, ModOrigin, ModProperties, ModUpdate, ModUserMeta,
    PackageResult,
};
pub use repo::RepoGame;
pub use separator::{Separator, SeparatorLayout};
pub use tool::{ToolDownloadMode, ToolInfo, ToolSource};
