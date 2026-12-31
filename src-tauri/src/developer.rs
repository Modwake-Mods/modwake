//! Developer mode: game plugins made inside Modwake.
//!
//! A project is an ordinary plugin folder in the plugins directory with a
//! marker file, so its game shows up like any other, labelled unofficial.
//! The editor works on the manifest as JSON, in the same shape as the TOML
//! file; the conversion keeps the order of the keys it is given.

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use modwake_core::GameId;
use modwake_plugin::{check_manifest, Plugin, UNOFFICIAL_MARKER};
use serde::Serialize;

use crate::{
    error::{CommandError, CommandResult},
    state::AppState,
};

const MANIFEST_FILE: &str = "plugin.toml";
/// Kinds of artwork a manifest names in `[media]`.
const IMAGE_SLOTS: &[&str] = &["icon", "library", "banner", "header", "logo"];
const IMAGE_EXTENSIONS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "svg", "ico"];
/// Text files besides the manifest that the editor may open: scripts and catalogs.
const TEXT_EXTENSIONS: &[&str] = &["rhai", "toml", "json", "md", "txt"];
const MAX_TEXT: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevProject {
    pub id: String,
    pub name: String,
    pub version: Option<String>,
    /// Absolute path of the icon, when the plugin has one.
    pub icon: Option<String>,
    pub dir: String,
    /// The plugin loads, so its game is in the library.
    pub loaded: bool,
    /// Why the plugin does not load.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevDocument {
    /// The manifest as JSON text, keys in the order of the file.
    pub manifest: String,
    pub dir: String,
    /// Every file of the plugin, relative to its folder, with `/`.
    pub files: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevCheck {
    /// The manifest as it would be written.
    pub toml: String,
    /// The first problem found, as the plugin loader reports it.
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DevImage {
    /// Path relative to the plugin, for the manifest.
    pub path: String,
    pub absolute: String,
}

fn message(text: impl Into<String>) -> CommandError {
    CommandError::Message(text.into())
}

/// A relative path without `..`, drive letters or a leading slash.
fn safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !path.contains(':')
        && path
            .split(['/', '\\'])
            .all(|part| !part.is_empty() && part != ".." && part != ".")
}

fn plugin_dir(state: &AppState, id: &str) -> CommandResult<PathBuf> {
    let id = GameId::new(id.to_owned())?;
    Ok(state.dirs.plugins().join(id.as_str()))
}

/// The folder of a project. Plugins without the marker are not projects, so
/// the editor never changes a plugin that came from the games repository.
fn project_dir(state: &AppState, id: &str) -> CommandResult<PathBuf> {
    let dir = plugin_dir(state, id)?;
    if !dir.join(UNOFFICIAL_MARKER).is_file() {
        return Err(message(
            "This plugin was not made in Developer mode, so it cannot be edited here.",
        ));
    }
    Ok(dir)
}

fn json_to_toml(json: &str) -> CommandResult<String> {
    let table: toml::Table = serde_json::from_str(json)
        .map_err(|err| message(format!("The manifest could not be read: {err}")))?;
    toml::to_string(&table)
        .map_err(|err| message(format!("The manifest could not be written: {err}")))
}

fn toml_to_json(text: &str) -> CommandResult<String> {
    let table: toml::Table = toml::from_str(text)
        .map_err(|err| message(format!("plugin.toml is not valid TOML: {err}")))?;
    serde_json::to_string(&table).map_err(|err| CommandError::Internal(err.to_string()))
}

/// Files under `dir`, relative and with `/`, sorted.
fn list_files(dir: &Path) -> Vec<String> {
    fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.filter_map(Result::ok) {
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                walk(root, &path, out);
            } else if kind.is_file() {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, dir, &mut out);
    out.sort();
    out
}

fn reload(state: &AppState, id: &str) {
    state.reload_plugins();
    if let Ok(id) = GameId::new(id.to_owned()) {
        state.emit("games-changed", id);
    }
}

/// Every project, including the ones that do not load yet.
pub fn list(state: &AppState) -> Vec<DevProject> {
    let Ok(entries) = fs::read_dir(state.dirs.plugins()) else {
        return Vec::new();
    };
    let mut out: Vec<DevProject> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|dir| dir.join(UNOFFICIAL_MARKER).is_file() && dir.join(MANIFEST_FILE).is_file())
        .filter_map(|dir| {
            let id = dir.file_name()?.to_string_lossy().into_owned();
            let text = fs::read_to_string(dir.join(MANIFEST_FILE)).unwrap_or_default();
            let table: Option<toml::Table> = toml::from_str(&text).ok();
            let game = table
                .as_ref()
                .and_then(|t| t.get("game"))
                .and_then(toml::Value::as_table);
            let read = |key: &str| {
                game.and_then(|g| g.get(key))
                    .and_then(toml::Value::as_str)
                    .map(str::to_owned)
            };
            let icon = table
                .as_ref()
                .and_then(|t| t.get("media"))
                .and_then(|m| m.get("icon"))
                .and_then(toml::Value::as_str)
                .filter(|rel| safe_relative(rel))
                .map(|rel| dir.join(rel))
                .filter(|path| path.is_file())
                .map(|path| path.to_string_lossy().into_owned());
            let (loaded, error) = match Plugin::load_with(&dir, Some(&state.dirs.tools())) {
                Ok(plugin) => {
                    let shown = state
                        .plugin(&plugin.manifest.game.id)
                        .is_ok_and(|p| p.root == dir);
                    let error = (!shown).then(|| {
                        format!(
                            "Another plugin already adds the game {:?}.",
                            plugin.manifest.game.id.as_str()
                        )
                    });
                    (shown, error)
                }
                Err(err) => (false, Some(err.to_string())),
            };
            Some(DevProject {
                name: read("name").unwrap_or_else(|| id.clone()),
                version: read("version"),
                id,
                icon,
                dir: dir.to_string_lossy().into_owned(),
                loaded,
                error,
            })
        })
        .collect();
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

/// Starts a project. With `template`, the files of that game's plugin are
/// the starting point.
pub fn create(
    state: &AppState,
    id: &str,
    name: &str,
    template: Option<&GameId>,
) -> CommandResult<()> {
    let name = name.trim();
    if name.is_empty() {
        return Err(message("Give the game a name."));
    }
    let game_id = GameId::new(id.to_owned())
        .map_err(|_| message("Use lowercase letters, digits, - and _ for the id."))?;
    let dir = plugin_dir(state, id)?;
    if dir.exists() || state.plugin(&game_id).is_ok() {
        return Err(message(format!(
            "A plugin with the id {id} already exists."
        )));
    }
    let text = match template {
        Some(source) => {
            let plugin = state.plugin(source)?;
            let text = fs::read_to_string(plugin.root.join(MANIFEST_FILE))?;
            let mut table: toml::Table = toml::from_str(&text)
                .map_err(|err| message(format!("The template is not valid TOML: {err}")))?;
            if let Some(game) = table.get_mut("game").and_then(toml::Value::as_table_mut) {
                game.insert("id".into(), id.into());
                game.insert("name".into(), name.into());
            }
            modwake_install::install_dir(&plugin.root, &dir)?;
            toml::to_string(&table).map_err(|err| CommandError::Internal(err.to_string()))?
        }
        None => {
            let mut table = toml::Table::new();
            table.insert(
                "schema".into(),
                i64::from(modwake_plugin::SCHEMA_VERSION).into(),
            );
            let mut game = toml::Table::new();
            game.insert("id".into(), id.into());
            game.insert("name".into(), name.into());
            game.insert("version".into(), "0.1.0".into());
            table.insert("game".into(), game.into());
            let mut launch = toml::Table::new();
            launch.insert("executable".into(), "".into());
            table.insert("launch".into(), launch.into());
            let mut mods = toml::Table::new();
            mods.insert("directory".into(), "Mods".into());
            mods.insert("layout".into(), "folder".into());
            table.insert("mods".into(), mods.into());
            fs::create_dir_all(dir.join("media"))?;
            toml::to_string(&table).map_err(|err| CommandError::Internal(err.to_string()))?
        }
    };
    fs::write(dir.join(MANIFEST_FILE), text)?;
    fs::write(
        dir.join(UNOFFICIAL_MARKER),
        "Made with Modwake Developer mode.\n",
    )?;
    reload(state, id);
    Ok(())
}

pub fn read(state: &AppState, id: &str) -> CommandResult<DevDocument> {
    let dir = project_dir(state, id)?;
    let text = fs::read_to_string(dir.join(MANIFEST_FILE))?;
    Ok(DevDocument {
        manifest: toml_to_json(&text)?,
        dir: dir.to_string_lossy().into_owned(),
        files: list_files(&dir)
            .into_iter()
            .filter(|f| f != UNOFFICIAL_MARKER)
            .collect(),
    })
}

/// The TOML for `manifest` and what the loader would say about it.
pub fn check(manifest: &str) -> CommandResult<DevCheck> {
    let toml = json_to_toml(manifest)?;
    let error = check_manifest(&toml).err();
    Ok(DevCheck { toml, error })
}

/// Writes the manifest, even when it has problems, so no work is lost. The
/// result says whether the plugin loads, now with the files it points at.
pub fn save(state: &AppState, id: &str, manifest: &str) -> CommandResult<DevCheck> {
    let dir = project_dir(state, id)?;
    let toml = json_to_toml(manifest)?;
    let table: toml::Table =
        toml::from_str(&toml).map_err(|err| CommandError::Internal(err.to_string()))?;
    let written_id = table
        .get("game")
        .and_then(|g| g.get("id"))
        .and_then(toml::Value::as_str);
    if written_id != Some(id) {
        return Err(message(format!("The game id must stay {id}.")));
    }
    let temp = dir.join(".plugin.toml.tmp");
    fs::write(&temp, &toml)?;
    fs::rename(&temp, dir.join(MANIFEST_FILE))?;
    let error = Plugin::load_with(&dir, Some(&state.dirs.tools()))
        .err()
        .map(|err| err.to_string());
    reload(state, id);
    Ok(DevCheck { toml, error })
}

/// Copies a picture into `media/` as the artwork of `slot`.
pub fn set_image(state: &AppState, id: &str, slot: &str, source: &Path) -> CommandResult<DevImage> {
    let dir = project_dir(state, id)?;
    if !IMAGE_SLOTS.contains(&slot) {
        return Err(message(format!("Unknown kind of artwork: {slot}.")));
    }
    let ext = source
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .filter(|e| IMAGE_EXTENSIONS.contains(&e.as_str()))
        .ok_or_else(|| message("Pick a PNG, JPG, WebP, GIF, SVG or ICO picture."))?;
    let media = dir.join("media");
    fs::create_dir_all(&media)?;
    // The previous picture of this slot goes, whatever its format.
    for old in IMAGE_EXTENSIONS {
        let _ = fs::remove_file(media.join(format!("{slot}.{old}")));
    }
    let rel = format!("media/{slot}.{ext}");
    let target = dir.join(&rel);
    fs::copy(source, &target)?;
    Ok(DevImage {
        path: rel,
        absolute: target.to_string_lossy().into_owned(),
    })
}

fn checked_file(dir: &Path, rel: &str, extensions: &[&str]) -> CommandResult<PathBuf> {
    let ext = Path::new(rel)
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let reserved = rel.eq_ignore_ascii_case(MANIFEST_FILE) || rel == UNOFFICIAL_MARKER;
    if !safe_relative(rel) || reserved || !extensions.contains(&ext.as_str()) {
        return Err(message(format!("{rel} cannot be changed here.")));
    }
    Ok(dir.join(rel))
}

pub fn remove_file(state: &AppState, id: &str, rel: &str) -> CommandResult<()> {
    let dir = project_dir(state, id)?;
    let path = checked_file(dir.as_path(), rel, IMAGE_EXTENSIONS)?;
    match fs::remove_file(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
        _ => Ok(()),
    }
}

/// A text file of the plugin, such as its script. Missing files read empty.
pub fn read_text(state: &AppState, id: &str, rel: &str) -> CommandResult<String> {
    let dir = project_dir(state, id)?;
    let path = checked_file(&dir, rel, TEXT_EXTENSIONS)?;
    match fs::metadata(&path) {
        Ok(meta) if meta.len() > MAX_TEXT => {
            Err(message(format!("{rel} is too large to edit here.")))
        }
        Ok(_) => Ok(fs::read_to_string(&path)?),
        Err(_) => Ok(String::new()),
    }
}

pub fn write_text(state: &AppState, id: &str, rel: &str, content: &str) -> CommandResult<()> {
    let dir = project_dir(state, id)?;
    let path = checked_file(&dir, rel, TEXT_EXTENSIONS)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, content)?;
    reload(state, id);
    Ok(())
}

/// Packs the plugin into a zip with one top folder named after the id, ready
/// to unpack into the plugins folder. Tools Modwake downloads by itself are
/// left out. Returns the number of files.
pub fn export(state: &AppState, id: &str, dest: &Path) -> CommandResult<usize> {
    let dir = project_dir(state, id)?;
    let plugin = Plugin::load_with(&dir, Some(&state.dirs.tools()))
        .map_err(|err| message(format!("Fix the plugin before exporting it: {err}")))?;
    let downloaded: Vec<String> = plugin
        .manifest
        .tools
        .iter()
        .filter(|tool| tool.download.is_some() && !tool.path.starts_with("{game}"))
        .map(|tool| format!("tools/{}/", tool.id))
        .collect();
    let files: Vec<String> = list_files(&dir)
        .into_iter()
        .filter(|rel| !rel.ends_with(".tmp"))
        .filter(|rel| !downloaded.iter().any(|prefix| rel.starts_with(prefix)))
        .collect();

    let file = fs::File::create(dest)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    for rel in &files {
        zip.start_file(format!("{id}/{rel}"), options)
            .map_err(|err| CommandError::Internal(err.to_string()))?;
        zip.write_all(&fs::read(dir.join(rel))?)?;
    }
    zip.finish()
        .map_err(|err| CommandError::Internal(err.to_string()))?;
    Ok(files.len())
}

/// Deletes a project. Its game leaves the library the way Remove game does:
/// links in the game folder go, the mods stay in the library.
pub fn delete(state: &AppState, id: &str) -> CommandResult<()> {
    let dir = project_dir(state, id)?;
    let game_id = GameId::new(id.to_owned())?;
    match state.plugin(&game_id) {
        Ok(plugin) if plugin.root == dir => crate::repo::remove(state, &game_id),
        _ => {
            fs::remove_dir_all(&dir)?;
            reload(state, id);
            Ok(())
        }
    }
}

pub fn folder(state: &AppState, id: &str) -> CommandResult<PathBuf> {
    project_dir(state, id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_keeps_key_order() {
        let json = r#"{"schema":1,"game":{"name":"Demo","id":"demo"},"launch":{"executable":"a.exe"},"mods":{"directory":"Mods"}}"#;
        let toml = json_to_toml(json).unwrap();
        assert!(toml.find("name").unwrap() < toml.find("id = ").unwrap());
        assert!(check_manifest(&toml).is_ok());
        let back = toml_to_json(&toml).unwrap();
        assert_eq!(back, json);
    }

    /// Every kind of value the editor writes turns into a manifest that loads.
    #[test]
    fn a_full_editor_manifest_loads() {
        let json = r#"{
            "schema": 1,
            "game": {"id": "demo", "name": "Demo", "version": "0.1.0", "platforms": ["windows", "linux"]},
            "stores": {"steam": "123", "paths": ["{appdata}/Demo"]},
            "paths": [{"id": "user", "candidates": ["{documents}/Demo", "{documents}/*Demo"]}],
            "launch": {
                "executable": "Demo.exe",
                "required_files": ["Demo.exe"],
                "alternatives": [{"id": "loader", "executable": "Loader.exe", "prefer_if_exists": true}],
                "platform": {"linux": {"executable": "demo.x86_64"}}
            },
            "mods": {
                "directory": "Data", "layout": "merge", "conflicts": "priority", "installers": ["fomod"],
                "file_types": [{"name": "Packages", "extensions": ["package"]}],
                "metadata": {"file": "*/manifest.json", "format": "json", "fields": {"name": "Name"},
                    "update_keys": {"field": "UpdateKeys", "providers": {"nexus": "Nexus:{id}"}}}
            },
            "mod_types": [
                {"id": "fabric", "name": "Fabric", "color": "accent", "choice": "loader", "detect": ["**/*.jar"], "root": "parent_of_match", "install_to": "{game}/mods"},
                {"id": "tool", "detect": ["Tool.exe"], "install_to": "{game}"}
            ],
            "choices": [{"id": "loader", "name": "Loader", "default": "fabric"}],
            "plugins": {"provider": "bethesda", "extensions": ["esp"], "list_file": "{local_appdata}/Demo/plugins.txt", "max_full": 255,
                "sort": {"provider": "loot", "game": "Fallout4", "masterlist": "https://raw.githubusercontent.com/loot/fallout4/v0.29/masterlist.yaml"}},
            "ini": [{"file": "{documents}/Demo.ini", "section": "General", "set": {"bLoose": "1"}}],
            "sources": [{"provider": "modrinth", "project_types": ["mod"]}],
            "tools": [{"id": "tool", "name": "Tool", "path": "{game}/Tool.exe",
                "download": {"url": "https://example.com/tool.zip", "mod_type": "tool", "copy": [["{game}/a.json", "b.json"]], "auto": false}}],
            "media": {"logo_position": {"pinned_position": "BottomCenter", "width_pct": 40, "height_pct": 24.5}},
            "events": {"on_before_launch": [{"action": "check_plugins"}]},
            "permissions": {"read": ["{game}"], "net": ["raw.githubusercontent.com", "example.com"]}
        }"#;
        let toml = json_to_toml(json).unwrap();
        let manifest = check_manifest(&toml).unwrap_or_else(|err| panic!("{err}\n{toml}"));
        assert_eq!(manifest.mod_types.len(), 2);
        assert_eq!(manifest.tools[0].download.as_ref().unwrap().copy.len(), 1);
        assert!(toml.find("[game]").unwrap() < toml.find("[launch]").unwrap());
    }

    #[test]
    fn editor_paths_stay_inside() {
        let dir = Path::new("x");
        assert!(checked_file(dir, "main.rhai", TEXT_EXTENSIONS).is_ok());
        assert!(checked_file(dir, "plugin.toml", TEXT_EXTENSIONS).is_err());
        assert!(checked_file(dir, "../main.rhai", TEXT_EXTENSIONS).is_err());
        assert!(checked_file(dir, "media/a.exe", IMAGE_EXTENSIONS).is_err());
    }
}
