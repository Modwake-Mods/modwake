//! Getting mods onto disk and into the game folder.

mod archive;
mod conflicts;
mod deploy;
mod error;
mod fomod;
pub mod ini;
mod naming;
pub mod xml;

pub use archive::{
    install_7z, install_archive, install_archive_keeping, install_dir, install_file, install_rar, install_zip, is_archive,
    promote, ARCHIVE_EXTENSIONS, unpack_zip,
};
pub use conflicts::{find_conflicts, ConflictInput, RawConflict};
pub use deploy::{
    apply, apply_with, pending_changes, plan, refresh_stamps, ApplyOptions, DeployMod, Existing, Plan,
    Route,
};
pub use error::InstallError;
pub use fomod::{evaluate as evaluate_fomod_condition, find_fomod, FileCheck, FomodInstaller, FomodLocation};
pub use naming::{sanitize_name, unique_dir};
