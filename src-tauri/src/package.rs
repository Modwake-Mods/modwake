//! Modwake packages (`.modwk`): a zip where each folder at the top is one
//! mod of the game. Modwake exports them with each mod's own details (name,
//! icon, type and where it came from), and installs any zip made this way,
//! with or without those details.

use std::{
    collections::HashSet,
    fs::{self, File},
    io,
    path::{Path, PathBuf},
};

use modwake_core::{GameId, InstallWaiting, ModEntry, PackageResult};
use modwake_install::sanitize_name;
use zip::{write::SimpleFileOptions, ZipWriter};

use crate::{
    commands::mods::{install_packaged, Packaged},
    error::{CommandError, CommandResult},
    library::{self, ModSource},
    service,
    state::AppState,
};

/// Above this size a zip entry needs the larger header.
const LARGE_FILE: u64 = u32::MAX as u64;

fn zip_error(err: zip::result::ZipError) -> CommandError {
    CommandError::Internal(err.to_string())
}

/// Writes the mods with these ids into a package at `dest`.
pub fn export(state: &AppState, game: &GameId, ids: &[i64], dest: &Path) -> CommandResult<u32> {
    let wanted: HashSet<i64> = ids.iter().copied().collect();
    let entries: Vec<ModEntry> = service::refresh_mods(state, game)?
        .into_iter()
        .filter(|entry| wanted.contains(&entry.id))
        .collect();
    if entries.is_empty() {
        return Err(CommandError::Message(
            "Pick at least one mod to export.".into(),
        ));
    }
    // Written aside first, so a failure never leaves half a package.
    let temp = dest.with_extension("modwk-part");
    let result = write_package(&state.dirs.mods_dir(game), &entries, &temp)
        .and_then(|()| Ok(fs::rename(&temp, dest)?));
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result?;
    Ok(u32::try_from(entries.len()).unwrap_or(u32::MAX))
}

fn write_package(mods_dir: &Path, entries: &[ModEntry], dest: &Path) -> CommandResult<()> {
    let mut zip = ZipWriter::new(File::create(dest)?);
    for entry in entries {
        let dir = library::confined(mods_dir, &entry.folder)?;
        write_mod(&mut zip, &dir, &entry.folder)?;
    }
    zip.finish().map_err(zip_error)?;
    Ok(())
}

fn write_mod(zip: &mut ZipWriter<File>, dir: &Path, folder: &str) -> CommandResult<()> {
    add_dir(zip, dir, folder)?;
    let meta = dir.join(library::META_DIR);
    if meta.is_dir() {
        add_dir_filtered(
            zip,
            &meta,
            &format!("{}/{}", folder, library::META_DIR),
            &|name| name != library::SOURCE_FILE,
        )?;
    }
    let source = shareable(library::read_source(dir));
    zip.start_file(
        format!("{}/{}/{}", folder, library::META_DIR, library::SOURCE_FILE),
        SimpleFileOptions::default(),
    )
    .map_err(zip_error)?;
    serde_json::to_writer_pretty(zip, &source)
        .map_err(|err| CommandError::Internal(err.to_string()))?;
    Ok(())
}

/// Where a mod came from, without what only makes sense on this computer
/// (the path of the kept archive names the user's folder).
pub(crate) fn shareable(source: ModSource) -> ModSource {
    ModSource {
        archive: None,
        fomod: false,
        choices: Vec::new(),
        installed_at: None,
        remote: source
            .remote
            .filter(|remote| remote.url.is_empty() || remote.url.starts_with("https://")),
        tool: None,
        ..ModSource::default()
    }
}

fn add_dir(zip: &mut ZipWriter<File>, dir: &Path, name: &str) -> CommandResult<()> {
    zip.add_directory(name, SimpleFileOptions::default())
        .map_err(zip_error)?;
    add_dir_filtered(zip, dir, name, &|name| name != library::META_DIR)
}

fn add_dir_filtered(
    zip: &mut ZipWriter<File>,
    dir: &Path,
    name: &str,
    keep: &dyn Fn(&str) -> bool,
) -> CommandResult<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let file = entry.file_name().to_string_lossy().into_owned();
        if !keep(&file) {
            continue;
        }
        let path = format!("{name}/{file}");
        let kind = entry.file_type()?;
        if kind.is_dir() {
            zip.add_directory(&path, SimpleFileOptions::default())
                .map_err(zip_error)?;
            add_dir_filtered(zip, &entry.path(), &path, &|_| true)?;
        } else if kind.is_file() {
            let options =
                SimpleFileOptions::default().large_file(entry.metadata()?.len() >= LARGE_FILE);
            zip.start_file(&path, options).map_err(zip_error)?;
            io::copy(&mut File::open(entry.path())?, zip)?;
        }
    }
    Ok(())
}

/// The mod folders of an unpacked package, by name.
fn mod_folders(root: &Path) -> CommandResult<Vec<PathBuf>> {
    let mut folders: Vec<PathBuf> = fs::read_dir(root)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_dir()
                && path
                    .file_name()
                    .is_some_and(|name| name != library::META_DIR && name != "__MACOSX")
        })
        .collect();
    folders.sort();
    Ok(folders)
}

/// Installs every mod of a package with a single restore point. Mods that
/// need answers are queued for the game's page.
pub fn install(state: &AppState, game: &GameId, path: &Path) -> CommandResult<PackageResult> {
    state.ensure_idle(game)?;
    let root = state.dirs.staging().join(state.unique_id());
    let result = modwake_install::unpack_zip(path, &root)
        .map_err(CommandError::from)
        .and_then(|()| install_unpacked(state, game, path, &root));
    let _ = fs::remove_dir_all(&root);
    result
}

fn install_unpacked(
    state: &AppState,
    game: &GameId,
    path: &Path,
    root: &Path,
) -> CommandResult<PackageResult> {
    let folders = mod_folders(root)?;
    if folders.is_empty() {
        return Err(CommandError::Message(
            "This package has no mods.".into(),
        ));
    }
    let title = path
        .file_stem()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    service::record(state, game, &format!("Before installing {title}"))?;
    let mut done = Vec::new();
    let mut waiting = 0;
    let mut failed = Vec::new();
    for folder in folders {
        let name = folder
            .file_name()
            .map(|name| sanitize_name(&name.to_string_lossy()))
            .unwrap_or_default();
        // Its own staging folder: an installer keeps it until it is answered.
        let staged = state.dirs.staging().join(state.unique_id());
        let placed = fs::rename(&folder, &staged)
            .map_err(CommandError::from)
            .and_then(|()| install_packaged(state, game, &staged, &name));
        match placed {
            Ok(Packaged::Placed(folder)) => done.push(folder),
            Ok(Packaged::Waiting(outcome)) => {
                waiting += 1;
                state.emit(
                    "install-waiting",
                    InstallWaiting {
                        game_id: game.clone(),
                        outcome,
                    },
                );
            }
            Err(err) => {
                eprintln!("package mod {name} not installed: {err}");
                let _ = fs::remove_dir_all(&staged);
                failed.push(name);
            }
        }
    }
    let installed = service::refresh_mods(state, game)?
        .into_iter()
        .filter(|entry| done.contains(&entry.folder))
        .map(|entry| entry.name)
        .collect();
    Ok(PackageResult {
        installed,
        waiting,
        failed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_keeps_each_mod_apart_and_no_local_paths() {
        let root = std::env::temp_dir().join(format!("modwake-package-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mod_dir = root.join("mods/One");
        fs::create_dir_all(mod_dir.join("data")).unwrap();
        fs::write(mod_dir.join("data/a.txt"), "a").unwrap();
        library::write_mod_type(&mod_dir, "script").unwrap();
        library::write_source(
            &mod_dir,
            &ModSource {
                archive: Some("C:/Users/someone/one.zip".into()),
                remote: Some(library::RemoteSource {
                    provider: "nexus".into(),
                    url: "https://www.nexusmods.com/x/mods/1".into(),
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .unwrap();

        let mut zip = ZipWriter::new(File::create(root.join("x.modwk")).unwrap());
        write_mod(&mut zip, &mod_dir, "One").unwrap();
        zip.finish().unwrap();
        let out = root.join("out");
        modwake_install::unpack_zip(&root.join("x.modwk"), &out).unwrap();

        // A single mod still has its own folder.
        assert_eq!(mod_folders(&out).unwrap(), [out.join("One")]);
        assert_eq!(fs::read_to_string(out.join("One/data/a.txt")).unwrap(), "a");
        assert_eq!(
            library::mod_type(&out.join("One")).as_deref(),
            Some("script")
        );
        let source = library::read_source(&out.join("One"));
        assert_eq!(source.archive, None);
        assert_eq!(source.remote.unwrap().provider, "nexus");
        fs::remove_dir_all(&root).unwrap();
    }
}
