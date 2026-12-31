use std::{
    fs,
    path::{Path, PathBuf},
};

use regex::Regex;

const DEFAULT_ROOTS: &[&str] = &[r"C:\Program Files (x86)\Steam", r"C:\Program Files\Steam"];

/// Steam installation directory, if any.
pub fn steam_root() -> Option<PathBuf> {
    registry_root()
        .into_iter()
        .chain(DEFAULT_ROOTS.iter().map(PathBuf::from))
        .find(|path| path.join("steamapps").is_dir())
}

#[cfg(windows)]
fn registry_root() -> Option<PathBuf> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .ok()?
        .get_value::<String, _>("SteamPath")
        .ok()
        .map(PathBuf::from)
}

#[cfg(not(windows))]
fn registry_root() -> Option<PathBuf> {
    None
}

/// Install directory of a Steam app across every library folder.
pub fn find_steam_game(app_id: &str) -> Option<PathBuf> {
    find_in_root(&steam_root()?, app_id)
}

fn find_in_root(root: &Path, app_id: &str) -> Option<PathBuf> {
    library_folders(root).into_iter().find_map(|library| {
        let manifest = library
            .join("steamapps")
            .join(format!("appmanifest_{app_id}.acf"));
        let install_dir = vdf_value(&fs::read_to_string(manifest).ok()?, "installdir")?;
        let path = library.join("steamapps").join("common").join(install_dir);
        path.is_dir().then_some(path)
    })
}

fn library_folders(root: &Path) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    let file = root.join("steamapps").join("libraryfolders.vdf");
    if let Ok(text) = fs::read_to_string(file) {
        for path in vdf_values(&text, "path") {
            let path = PathBuf::from(path.replace(r"\\", r"\"));
            if !libraries.contains(&path) {
                libraries.push(path);
            }
        }
    }
    libraries
}

fn vdf_values(text: &str, key: &str) -> Vec<String> {
    let pattern = format!(r#""{}"\s+"([^"]*)""#, regex::escape(key));
    match Regex::new(&pattern) {
        Ok(re) => re.captures_iter(text).map(|c| c[1].to_owned()).collect(),
        Err(_) => Vec::new(),
    }
}

fn vdf_value(text: &str, key: &str) -> Option<String> {
    vdf_values(text, key).into_iter().next()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_a_game_in_a_secondary_library() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Steam");
        let second = dir.path().join("Games").join("SteamLibrary");
        fs::create_dir_all(root.join("steamapps")).unwrap();
        fs::create_dir_all(second.join("steamapps/common/Don't Starve Together")).unwrap();

        let vdf = format!(
            "\"libraryfolders\"\n{{\n\"0\" {{ \"path\" \"{}\" }}\n\"1\" {{ \"path\" \"{}\" }}\n}}",
            root.to_string_lossy().replace('\\', r"\\"),
            second.to_string_lossy().replace('\\', r"\\"),
        );
        fs::write(root.join("steamapps/libraryfolders.vdf"), vdf).unwrap();
        fs::write(
            second.join("steamapps/appmanifest_322330.acf"),
            "\"AppState\"\n{\n\"installdir\"\t\t\"Don't Starve Together\"\n}",
        )
        .unwrap();

        let found = find_in_root(&root, "322330").unwrap();
        assert!(found.ends_with("Don't Starve Together"));
        assert!(find_in_root(&root, "1").is_none());
    }
}
