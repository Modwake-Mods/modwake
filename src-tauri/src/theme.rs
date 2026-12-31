use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::error::{CommandError, CommandResult};
use modwake_storage::AppDirs;
use serde::{Deserialize, Serialize};

const THEME_FILE: &str = "main.css";

/// Folders with themes: the ones that come with Modwake, then the user's own
/// in the data folder. Modwake's win when a name is in both, so an old copy
/// of a bundled theme never hides the updated one.
fn folders(bundled: Option<&Path>, dirs: &AppDirs) -> Vec<PathBuf> {
    bundled
        .map(Path::to_path_buf)
        .into_iter()
        .chain([dirs.themes()])
        .collect()
}

/// A theme as the user picks it. `id` is its folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Theme {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Default, Deserialize)]
struct Manifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    description: String,
}

/// Every theme, with what its `manifest.json` says. One without a manifest
/// goes by the name of its folder.
pub fn list(bundled: Option<&Path>, dirs: &AppDirs) -> Vec<Theme> {
    let folders = folders(bundled, dirs);
    let mut themes: Vec<Theme> = ids(&folders)
        .into_iter()
        .map(|id| {
            let manifest: Manifest = folders
                .iter()
                .map(|folder| folder.join(&id))
                .find(|dir| dir.join(THEME_FILE).is_file())
                .and_then(|dir| fs::read_to_string(dir.join("manifest.json")).ok())
                .and_then(|text| serde_json::from_str(text.trim_start_matches('\u{feff}')).ok())
                .unwrap_or_default();
            Theme {
                name: Some(manifest.name).filter(|name| !name.trim().is_empty()).unwrap_or_else(|| id.clone()),
                description: manifest.description,
                id,
            }
        })
        .collect();
    themes.sort_by_key(|theme| theme.name.to_lowercase());
    themes
}

fn ids(folders: &[PathBuf]) -> Vec<String> {
    let mut names: Vec<String> = folders
        .iter()
        .filter_map(|folder| fs::read_dir(folder).ok())
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join(THEME_FILE).is_file())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect();
    names.sort();
    names.dedup();
    names
}

pub fn load(bundled: Option<&Path>, dirs: &AppDirs, name: &str) -> CommandResult<String> {
    let valid = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !valid {
        return Err(CommandError::InvalidTheme);
    }
    let file = folders(bundled, dirs)
        .into_iter()
        .map(|folder| folder.join(name).join(THEME_FILE))
        .find(|file| file.is_file())
        .ok_or(CommandError::InvalidTheme)?;
    let css = fs::read_to_string(file)?;
    check_css(&css)?;
    Ok(css)
}

/// Themes are plain CSS. They may not pull anything from the network.
fn check_css(css: &str) -> CommandResult<()> {
    let lower = css.to_ascii_lowercase();
    let external =
        lower.contains("@import") || lower.contains("http://") || lower.contains("https://");
    if external {
        Err(CommandError::ThemeExternalResource)
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_external_resources() {
        assert!(check_css("body { color: red }").is_ok());
        assert!(check_css("@import url(x.css);").is_err());
        assert!(check_css("a { background: url(HTTPS://evil/x.png) }").is_err());
    }

    /// The themes in the repository are the ones the installer ships.
    #[test]
    fn bundled_themes_load() {
        let bundled = Path::new(env!("CARGO_MANIFEST_DIR")).join("../themes");
        let dirs = AppDirs::new(std::env::temp_dir().join("modwake-no-themes"));
        let themes = list(Some(&bundled), &dirs);
        let names: Vec<&str> = themes.iter().map(|theme| theme.name.as_str()).collect();
        assert_eq!(names, ["Dark", "Epic", "Forge", "Vertex"]);
        for theme in themes {
            assert!(load(Some(&bundled), &dirs, &theme.id).is_ok(), "{}", theme.id);
        }
    }

    #[test]
    fn rejects_path_like_names() {
        let dirs = AppDirs::new(std::env::temp_dir());
        assert!(load(None, &dirs, "../x").is_err());
        assert!(load(None, &dirs, "").is_err());
    }
}
