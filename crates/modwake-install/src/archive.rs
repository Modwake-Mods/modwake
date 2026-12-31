use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Component, Path, PathBuf},
};

use zip::ZipArchive;

use crate::error::InstallError;

/// Archive formats Modwake can unpack, by extension.
pub const ARCHIVE_EXTENSIONS: &[&str] = &["zip", "7z", "rar"];

/// Whether `path` names an archive Modwake can unpack.
pub fn is_archive(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase())
        .is_some_and(|ext| ARCHIVE_EXTENSIONS.contains(&ext.as_str()))
}

/// Unpacks a zip, 7z or rar archive into `dest`, unwrapping a single top
/// level folder. The format is picked from the file contents, so a renamed
/// archive still works.
pub fn install_archive(archive: &Path, dest: &Path) -> Result<(), InstallError> {
    install_archive_keeping(archive, dest, &[])
}

/// Like [`install_archive`], but a single top level folder named in `keep`
/// (lowercase) stays: it is part of the mod, such as the game's own `bin`.
pub fn install_archive_keeping(
    archive: &Path,
    dest: &Path,
    keep: &[String],
) -> Result<(), InstallError> {
    let mut magic = [0u8; 6];
    let read = File::open(archive)
        .and_then(|mut file| file.read(&mut magic))
        .map_err(|err| InstallError::io(archive, err))?;
    let magic = &magic[..read];
    if magic.starts_with(b"7z\xBC\xAF\x27\x1C") {
        extract_7z(archive, dest, keep)
    } else if magic.starts_with(b"Rar!") {
        extract_rar(archive, dest, keep)
    } else if magic.starts_with(b"PK") {
        extract_zip(archive, dest, Some(keep))
    } else {
        Err(InstallError::Archive("unknown archive format".into()))
    }
}

/// Extracts a 7z archive. Paths are checked like zip entries.
pub fn install_7z(archive: &Path, dest: &Path) -> Result<(), InstallError> {
    extract_7z(archive, dest, &[])
}

fn extract_7z(archive: &Path, dest: &Path, keep: &[String]) -> Result<(), InstallError> {
    let raw = dest.with_extension("unpack");
    fs::create_dir_all(&raw).map_err(|err| InstallError::io(&raw, err))?;
    let mut reader = sevenz_rust2::ArchiveReader::<File>::open(archive, sevenz_rust2::Password::empty())
        .map_err(|err| InstallError::Archive(err.to_string()))?;
    let mut budget = MAX_EXTRACTED_BYTES;
    let mut count = 0usize;
    let mut failure: Option<InstallError> = None;
    let result = reader.for_each_entries(&mut |entry: &sevenz_rust2::ArchiveEntry, data: &mut dyn Read| -> Result<bool, sevenz_rust2::Error> {
        count += 1;
        if count > MAX_ENTRIES {
            failure = Some(InstallError::Archive("too many entries".into()));
            return Ok(false);
        }
        let relative = match safe_path(entry.name()) {
            Ok(path) => path,
            Err(err) => {
                failure = Some(err);
                return Ok(false);
            }
        };
        if relative.as_os_str().is_empty() {
            return Ok(true);
        }
        let out = raw.join(&relative);
        if entry.is_directory() {
            fs::create_dir_all(&out)?;
            return Ok(true);
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut target = File::create(&out)?;
        let written = io::copy(&mut data.take(budget + 1), &mut target)?;
        if written > budget {
            failure = Some(InstallError::TooLarge(MAX_EXTRACTED_BYTES));
            return Ok(false);
        }
        budget -= written;
        Ok(true)
    });
    if let Some(err) = failure {
        let _ = fs::remove_dir_all(&raw);
        return Err(err);
    }
    if let Err(err) = result {
        let _ = fs::remove_dir_all(&raw);
        return Err(InstallError::Archive(err.to_string()));
    }
    finish_unpack(&raw, dest, keep)
}

/// Extracts a rar archive with the UnRAR library.
pub fn install_rar(archive: &Path, dest: &Path) -> Result<(), InstallError> {
    extract_rar(archive, dest, &[])
}

fn extract_rar(archive: &Path, dest: &Path, keep: &[String]) -> Result<(), InstallError> {
    let raw = dest.with_extension("unpack");
    fs::create_dir_all(&raw).map_err(|err| InstallError::io(&raw, err))?;
    let outcome = (|| -> Result<(), InstallError> {
        let bad = |err: unrar::error::UnrarError| InstallError::Archive(err.to_string());
        let mut cursor = unrar::Archive::new(archive).open_for_processing().map_err(bad)?;
        let mut budget = MAX_EXTRACTED_BYTES;
        let mut count = 0usize;
        while let Some(header) = cursor.read_header().map_err(bad)? {
            count += 1;
            if count > MAX_ENTRIES {
                return Err(InstallError::Archive("too many entries".into()));
            }
            let entry = header.entry();
            let relative = safe_path(&entry.filename.to_string_lossy())?;
            if relative.as_os_str().is_empty() || !entry.is_file() {
                if entry.is_directory() && !relative.as_os_str().is_empty() {
                    let dir = raw.join(&relative);
                    fs::create_dir_all(&dir).map_err(|err| InstallError::io(&dir, err))?;
                }
                cursor = header.skip().map_err(bad)?;
                continue;
            }
            if entry.unpacked_size > budget {
                return Err(InstallError::TooLarge(MAX_EXTRACTED_BYTES));
            }
            budget -= entry.unpacked_size;
            let out = raw.join(&relative);
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent).map_err(|err| InstallError::io(parent, err))?;
            }
            cursor = header.extract_to(&out).map_err(bad)?;
        }
        Ok(())
    })();
    if let Err(err) = outcome {
        let _ = fs::remove_dir_all(&raw);
        return Err(err);
    }
    finish_unpack(&raw, dest, keep)
}

/// Moves an unpacked folder to `dest`, unwrapping a single top level folder.
fn finish_unpack(raw: &Path, dest: &Path, keep: &[String]) -> Result<(), InstallError> {
    let entries: Vec<PathBuf> = fs::read_dir(raw)
        .map_err(|err| InstallError::io(raw, err))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    let root = match entries.as_slice() {
        [only] if only.is_dir() && !is_kept(only, keep) => only.clone(),
        _ => raw.to_path_buf(),
    };
    promote(raw, &root, dest)
}

fn is_kept(folder: &Path, keep: &[String]) -> bool {
    folder
        .file_name()
        .is_some_and(|name| keep.contains(&name.to_string_lossy().to_ascii_lowercase()))
}

const MAX_EXTRACTED_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const MAX_ENTRIES: usize = 200_000;
const FORBIDDEN: &[char] = &[':', '<', '>', '"', '|', '?', '*', '\\'];

/// Extracts a zip into `dest`. A single top level folder is unwrapped, since
/// most mod archives ship as `Name/files`. Nothing outside `dest` is written.
pub fn install_zip(archive: &Path, dest: &Path) -> Result<(), InstallError> {
    extract_zip(archive, dest, Some(&[]))
}

/// Extracts a zip into `dest` exactly as it is.
pub fn unpack_zip(archive: &Path, dest: &Path) -> Result<(), InstallError> {
    extract_zip(archive, dest, None)
}

/// `unwrap` drops a single top level folder, except the ones it names.
fn extract_zip(archive: &Path, dest: &Path, unwrap: Option<&[String]>) -> Result<(), InstallError> {
    let file = File::open(archive).map_err(|err| InstallError::io(archive, err))?;
    let mut zip = ZipArchive::new(file).map_err(|err| InstallError::Archive(err.to_string()))?;
    if zip.len() > MAX_ENTRIES {
        return Err(InstallError::Archive("too many entries".into()));
    }

    let mut entries = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        let entry = zip
            .by_index(index)
            .map_err(|err| InstallError::Archive(err.to_string()))?;
        let name = entry
            .name()
            .map_err(|err| InstallError::Archive(err.to_string()))?;
        let path = safe_path(&name)?;
        entries.push((index, path, entry.is_dir()));
    }
    let strip = unwrap.and_then(|keep| common_root(&entries).filter(|root| !is_kept(root, keep)));

    fs::create_dir_all(dest).map_err(|err| InstallError::io(dest, err))?;
    let mut budget = MAX_EXTRACTED_BYTES;
    for (index, path, is_dir) in entries {
        let relative: PathBuf = match &strip {
            Some(root) => path.strip_prefix(root).unwrap_or(&path).to_path_buf(),
            None => path,
        };
        if relative.as_os_str().is_empty() {
            continue;
        }
        let out = dest.join(&relative);
        if is_dir {
            fs::create_dir_all(&out).map_err(|err| InstallError::io(&out, err))?;
            continue;
        }
        if let Some(parent) = out.parent() {
            fs::create_dir_all(parent).map_err(|err| InstallError::io(parent, err))?;
        }
        let mut entry = zip
            .by_index(index)
            .map_err(|err| InstallError::Archive(err.to_string()))?;
        let mut target = File::create(&out).map_err(|err| InstallError::io(&out, err))?;
        let written = io::copy(&mut (&mut entry).take(budget + 1), &mut target)
            .map_err(|err| InstallError::io(&out, err))?;
        if written > budget {
            return Err(InstallError::TooLarge(MAX_EXTRACTED_BYTES));
        }
        budget -= written;
    }
    Ok(())
}

/// Copies a folder into `dest`.
pub fn install_dir(source: &Path, dest: &Path) -> Result<(), InstallError> {
    fs::create_dir_all(dest).map_err(|err| InstallError::io(dest, err))?;
    for entry in fs::read_dir(source).map_err(|err| InstallError::io(source, err))? {
        let entry = entry.map_err(|err| InstallError::io(source, err))?;
        let target = dest.join(entry.file_name());
        let kind = entry
            .file_type()
            .map_err(|err| InstallError::io(entry.path(), err))?;
        if kind.is_dir() {
            install_dir(&entry.path(), &target)?;
        } else if kind.is_file() {
            fs::copy(entry.path(), &target).map_err(|err| InstallError::io(&target, err))?;
        }
    }
    Ok(())
}

/// Copies a single file mod into its own folder `dest`.
pub fn install_file(source: &Path, dest: &Path) -> Result<(), InstallError> {
    fs::create_dir_all(dest).map_err(|err| InstallError::io(dest, err))?;
    let name = source
        .file_name()
        .ok_or_else(|| InstallError::UnsafePath(source.display().to_string()))?;
    let target = dest.join(name);
    fs::copy(source, &target)
        .map(drop)
        .map_err(|err| InstallError::io(target, err))
}

/// Moves the extracted folder `root` (which may be `staged` itself or a
/// folder inside it) to `dest`, then deletes what is left of `staged`.
/// Everything lives under the app data folder, so this is a rename.
pub fn promote(staged: &Path, root: &Path, dest: &Path) -> Result<(), InstallError> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|err| InstallError::io(parent, err))?;
    }
    if fs::rename(root, dest).is_err() {
        // Different volumes: fall back to a copy.
        install_dir(root, dest)?;
    }
    if staged.exists() {
        let _ = fs::remove_dir_all(staged);
    }
    Ok(())
}

fn safe_path(name: &str) -> Result<PathBuf, InstallError> {
    let unsafe_path = || InstallError::UnsafePath(name.to_owned());
    let normalized = name.replace('\\', "/");
    let mut clean = PathBuf::new();
    for part in Path::new(&normalized).components() {
        match part {
            Component::Normal(piece) => {
                let text = piece.to_string_lossy();
                if text.contains(FORBIDDEN) || text.ends_with('.') || text.ends_with(' ') {
                    return Err(unsafe_path());
                }
                clean.push(piece);
            }
            Component::CurDir => {}
            _ => return Err(unsafe_path()),
        }
    }
    Ok(clean)
}

/// The shared top level folder, when every entry lives under the same one.
fn common_root(entries: &[(usize, PathBuf, bool)]) -> Option<PathBuf> {
    let mut root: Option<PathBuf> = None;
    let mut nested = false;
    for (_, path, is_dir) in entries {
        let mut parts = path.components();
        let first = PathBuf::from(parts.next()?.as_os_str());
        let has_more = parts.next().is_some();
        if !has_more && !is_dir {
            return None;
        }
        nested |= has_more;
        match &root {
            None => root = Some(first),
            Some(existing) if *existing == first => {}
            Some(_) => return None,
        }
    }
    nested.then_some(root).flatten()
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use zip::{write::SimpleFileOptions, ZipWriter};

    use super::*;

    fn make_zip(path: &Path, entries: &[(&str, &str)]) {
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        for (name, body) in entries {
            writer.start_file(*name, SimpleFileOptions::default()).unwrap();
            writer.write_all(body.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }

    #[test]
    fn unwraps_a_single_top_level_folder() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("a.zip");
        make_zip(&zip, &[("Cool/modinfo.lua", "x"), ("Cool/scripts/a.lua", "y")]);
        let out = dir.path().join("out");
        install_zip(&zip, &out).unwrap();
        assert!(out.join("modinfo.lua").is_file());
        assert!(out.join("scripts/a.lua").is_file());
    }

    #[test]
    fn keeps_a_top_level_folder_of_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("a.zip");
        make_zip(&zip, &[("red4ext/plugins/a.dll", "x")]);
        let keep = ["red4ext".to_owned()];
        install_archive_keeping(&zip, &dir.path().join("kept"), &keep).unwrap();
        assert!(dir.path().join("kept/red4ext/plugins/a.dll").is_file());

        make_zip(&zip, &[("Mod 1.0/red4ext/plugins/a.dll", "x")]);
        install_archive_keeping(&zip, &dir.path().join("wrapped"), &keep).unwrap();
        assert!(dir.path().join("wrapped/red4ext/plugins/a.dll").is_file());
    }

    #[test]
    fn keeps_flat_archives_as_they_are() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("a.zip");
        make_zip(&zip, &[("modinfo.lua", "x"), ("scripts/a.lua", "y")]);
        let out = dir.path().join("out");
        install_zip(&zip, &out).unwrap();
        assert!(out.join("modinfo.lua").is_file());
        assert!(out.join("scripts/a.lua").is_file());
    }

    #[test]
    fn rejects_traversal_and_stream_names() {
        let dir = tempfile::tempdir().unwrap();
        for bad in ["../evil.txt", "/abs.txt", "a/../../b.txt", "file.txt:stream"] {
            let zip = dir.path().join("bad.zip");
            make_zip(&zip, &[(bad, "x")]);
            let out = dir.path().join("out");
            assert!(install_zip(&zip, &out).is_err(), "{bad} should be rejected");
            assert!(!dir.path().join("evil.txt").exists());
        }
    }

    #[test]
    fn promote_moves_a_nested_root_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let staged = dir.path().join("staging/1");
        fs::create_dir_all(staged.join("Wrapper/Data")).unwrap();
        fs::write(staged.join("Wrapper/Data/a.esp"), "x").unwrap();
        fs::write(staged.join("Wrapper/readme.txt"), "x").unwrap();
        let dest = dir.path().join("mods/Cool");
        promote(&staged, &staged.join("Wrapper/Data"), &dest).unwrap();
        assert!(dest.join("a.esp").is_file());
        assert!(!dest.join("readme.txt").exists());
        assert!(!staged.exists());
    }

    #[test]
    fn archives_are_recognised_by_content() {
        let dir = tempfile::tempdir().unwrap();
        let zip = dir.path().join("renamed.7z");
        make_zip(&zip, &[("Cool/a.txt", "x")]);
        let out = dir.path().join("out");
        install_archive(&zip, &out).unwrap();
        assert!(out.join("a.txt").is_file());

        let junk = dir.path().join("junk.rar");
        fs::write(&junk, "not an archive").unwrap();
        assert!(matches!(
            install_archive(&junk, &dir.path().join("o2")),
            Err(InstallError::Archive(_))
        ));
    }

    #[test]
    fn extracts_7z_archives() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("Wrap/sub")).unwrap();
        fs::write(src.join("Wrap/sub/a.txt"), "x").unwrap();
        let archive = dir.path().join("m.7z");
        sevenz_rust2::compress_to_path(&src, &archive).unwrap();
        let out = dir.path().join("out");
        install_archive(&archive, &out).unwrap();
        assert!(out.join("sub/a.txt").is_file());
    }

    /// Needs a rar made with WinRAR: `MW_RAR_FIXTURE=path cargo test -- --ignored`.
    /// The archive must hold `Wrap/sub/a.txt`.
    #[test]
    #[ignore]
    fn extracts_rar_archives() {
        let fixture = std::env::var("MW_RAR_FIXTURE").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out");
        install_archive(Path::new(&fixture), &out).unwrap();
        assert!(out.join("sub/a.txt").is_file());
    }

    #[test]
    fn unpacked_single_folders_are_unwrapped() {
        let dir = tempfile::tempdir().unwrap();
        let raw = dir.path().join("raw");
        fs::create_dir_all(raw.join("Wrapper/sub")).unwrap();
        fs::write(raw.join("Wrapper/sub/a.txt"), "x").unwrap();
        let dest = dir.path().join("dest");
        finish_unpack(&raw, &dest, &[]).unwrap();
        assert!(dest.join("sub/a.txt").is_file());
        assert!(!raw.exists());
    }

    #[test]
    fn copies_folders_and_single_files() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("sub/a.txt"), "x").unwrap();
        install_dir(&src, &dir.path().join("dst")).unwrap();
        assert!(dir.path().join("dst/sub/a.txt").is_file());

        let single = dir.path().join("m.package");
        fs::write(&single, "x").unwrap();
        install_file(&single, &dir.path().join("pkg")).unwrap();
        assert!(dir.path().join("pkg/m.package").is_file());
    }
}
