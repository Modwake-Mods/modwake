use std::{fs, path::PathBuf};

use regex::Regex;

/// Install directory of an Epic Games Store game, from the manifests the Epic
/// Games Launcher keeps. `app_name` is the manifest's `AppName`.
pub fn find_epic_game(app_name: &str) -> Option<PathBuf> {
    if app_name.is_empty() {
        return None;
    }
    let dir = manifests_dir()?;
    fs::read_dir(dir).ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        if path.extension().is_none_or(|ext| !ext.eq_ignore_ascii_case("item")) {
            return None;
        }
        let text = fs::read_to_string(&path).ok()?;
        (json_string(&text, "AppName")? == app_name)
            .then(|| json_string(&text, "InstallLocation"))
            .flatten()
            .map(PathBuf::from)
            .filter(|path| path.is_dir())
    })
}

fn manifests_dir() -> Option<PathBuf> {
    let data = std::env::var_os("PROGRAMDATA").map_or_else(|| PathBuf::from(r"C:\ProgramData"), PathBuf::from);
    let dir = data.join(r"Epic\EpicGamesLauncher\Data\Manifests");
    dir.is_dir().then_some(dir)
}

/// A top level string of a JSON object, unescaped.
fn json_string(text: &str, key: &str) -> Option<String> {
    let pattern = format!(r#""{}"\s*:\s*"((?:[^"\\]|\\.)*)""#, regex::escape(key));
    let raw = Regex::new(&pattern).ok()?.captures(text)?.get(1)?.as_str().to_owned();
    Some(raw.replace(r"\\", "\u{0}").replace(r#"\""#, "\"").replace(r"\/", "/").replace('\u{0}', r"\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_manifest_strings() {
        let text = r#"{ "AppName": "Fortnite", "InstallLocation": "D:\\Epic Games\\Fortnite" }"#;
        assert_eq!(json_string(text, "AppName").as_deref(), Some("Fortnite"));
        assert_eq!(json_string(text, "InstallLocation").as_deref(), Some(r"D:\Epic Games\Fortnite"));
    }
}
