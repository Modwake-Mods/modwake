use std::path::{Path, PathBuf};

use modwake_core::ModMetadata;
use regex::Regex;

use crate::{
    error::PluginError,
    manifest::{MetadataFormat, MetadataSpec},
    permissions::{Access, Sandbox},
};

/// Largest metadata file or icon read from a mod, inside an archive or not.
const MAX_READ: u64 = 4 * 1024 * 1024;

/// Reads the first metadata file of `specs` the mod at `mod_dir` has.
/// Returns `Ok(None)` when the mod has none of them.
pub fn extract_any(
    specs: &[MetadataSpec],
    mod_dir: &Path,
    sandbox: &Sandbox,
) -> Result<Option<ModMetadata>, PluginError> {
    for spec in specs {
        if let Some(found) = extract(spec, mod_dir, sandbox)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// Reads the metadata file declared by the plugin for the mod at `mod_dir`.
/// Returns `Ok(None)` when the mod has no such file. A part of the path that
/// is a zip based file, such as `*.jar/fabric.mod.json`, is read inside it.
pub fn extract(
    spec: &MetadataSpec,
    mod_dir: &Path,
    sandbox: &Sandbox,
) -> Result<Option<ModMetadata>, PluginError> {
    let Some(source) = find_source(mod_dir, &spec.file) else {
        return Ok(None);
    };
    let checked = sandbox.check_path(Access::Read, source.path())?;
    let Some(bytes) = source.read_from(&checked) else {
        return Ok(None);
    };
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let tree = match spec.format {
        MetadataFormat::Lua => None,
        MetadataFormat::Json => json_value(&text),
        MetadataFormat::Toml => toml::from_str::<serde_json::Value>(&text).ok(),
    };

    let lookup = |field: &str| -> Option<String> {
        let key = spec.fields.get(field).map_or(field, String::as_str);
        let value = match (&tree, spec.format) {
            (_, MetadataFormat::Lua) => lua_string(&text, key),
            (Some(tree), _) => value_at(tree, key).and_then(|v| flatten(v, field == "icon")),
            (None, _) => None,
        };
        // Build tools leave placeholders such as ${file.jarVersion} in some files.
        value.filter(|v| !v.trim().is_empty() && !v.contains("${"))
    };

    // An icon path is relative to the archive or folder the file was found in.
    let icon = lookup("icon").map(|icon| {
        let icon = icon.trim_start_matches(['/', '\\']);
        match source.base(mod_dir) {
            Some(base) if !base.is_empty() => format!("{base}/{icon}"),
            _ => icon.to_owned(),
        }
    });

    Ok(Some(ModMetadata {
        name: lookup("name"),
        version: lookup("version"),
        author: lookup("author"),
        description: lookup("description"),
        icon,
    }))
}

/// A mod's page on a site, as `(provider, id)`, from the first of `specs`
/// that has `update_keys` and whose file the mod has.
pub fn update_key_any(specs: &[MetadataSpec], mod_dir: &Path) -> Option<(String, String)> {
    specs.iter().find_map(|spec| update_key(spec, mod_dir))
}

/// A mod's page on a site, as `(provider, id)`, from the `update_keys` of the
/// metadata spec. The file is the mod's own, inside the mod folder.
pub fn update_key(spec: &MetadataSpec, mod_dir: &Path) -> Option<(String, String)> {
    let keys = spec.update_keys.as_ref()?;
    if spec.format == MetadataFormat::Lua || !is_relative(&spec.file) {
        return None;
    }
    let source = find_source(mod_dir, &spec.file)?;
    let bytes = source.read_from(source.path())?;
    let text = String::from_utf8_lossy(&bytes);
    let value = match spec.format {
        MetadataFormat::Toml => toml::from_str::<serde_json::Value>(&text).ok()?,
        _ => json_value(&text)?,
    };
    let values: Vec<String> = match value_at(&value, &keys.field)? {
        serde_json::Value::String(one) => vec![one.clone()],
        serde_json::Value::Array(many) => many.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect(),
        _ => return None,
    };
    keys.providers.iter().find_map(|(provider, pattern)| {
        let (before, after) = pattern.split_once("{id}")?;
        let regex = Regex::new(&format!(
            r"(?i)^{}([A-Za-z0-9_.-]+){}$",
            regex::escape(before),
            regex::escape(after)
        ))
        .ok()?;
        values.iter().find_map(|value| {
            let id = regex.captures(value.trim())?.get(1)?.as_str().to_owned();
            Some((provider.clone(), id))
        })
    })
}

/// What the metadata files of a mod say about it and other mods, by the ids
/// the game's mods use among themselves.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Declared {
    /// Ids of the mods in the folder.
    pub ids: Vec<String>,
    /// Ids they need.
    pub requires: Vec<String>,
}

/// Reads the `id` and `requires` fields of the metadata specs. `requires`
/// lists one or more keys, separated by commas; each holds an id, a list of
/// ids, or objects whose id is at the same key as the mod's own.
/// `requires_flag` names a key of those objects that is `false` when the
/// other mod is optional. A folder may hold several mods, one level down.
pub fn declared(specs: &[MetadataSpec], mod_dir: &Path) -> Declared {
    let mut out = Declared::default();
    for spec in specs.iter().filter(|s| s.format != MetadataFormat::Lua) {
        let Some(id_key) = spec.fields.get("id") else {
            continue;
        };
        let inside = id_key.rsplit('.').next().unwrap_or(id_key);
        let mut sources = candidates(mod_dir, &spec.file);
        sources.extend(candidates(mod_dir, &format!("*/{}", spec.file)));
        for source in sources {
            let Some(bytes) = source.read_from(source.path()) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes);
            let tree = match spec.format {
                MetadataFormat::Toml => toml::from_str::<serde_json::Value>(&text).ok(),
                _ => json_value(&text),
            };
            let Some(tree) = tree else { continue };
            if let Some(id) = value_at(&tree, id_key).and_then(serde_json::Value::as_str) {
                out.ids.push(id.to_owned());
            }
            let flag = spec.fields.get("requires_flag");
            for key in spec.fields.get("requires").into_iter().flat_map(|keys| keys.split(',')) {
                if let Some(value) = value_at(&tree, key.trim()) {
                    collect_ids(value, inside, flag, &mut out.requires);
                }
            }
        }
    }
    let ids = out.ids.clone();
    let mut seen: Vec<String> = Vec::new();
    out.requires.retain(|id| {
        let lower = id.to_lowercase();
        let own = ids.iter().any(|mine| mine.eq_ignore_ascii_case(id));
        let fresh = !own && !seen.contains(&lower);
        seen.push(lower);
        fresh
    });
    out
}

fn collect_ids(value: &serde_json::Value, key: &str, flag: Option<&String>, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(id) => out.push(id.clone()),
        serde_json::Value::Array(items) => {
            for item in items {
                collect_ids(item, key, flag, out);
            }
        }
        serde_json::Value::Object(map) => {
            let optional = flag
                .and_then(|flag| map.iter().find(|(name, _)| name.eq_ignore_ascii_case(flag)))
                .is_some_and(|(_, value)| value.as_bool() == Some(false));
            let id = map.iter().find(|(name, _)| name.eq_ignore_ascii_case(key));
            if let (false, Some(id)) = (optional, id.and_then(|(_, id)| id.as_str())) {
                out.push(id.to_owned());
            }
        }
        _ => {}
    }
}

/// Reads a file of a mod by a path relative to its folder, looking inside zip
/// based files on the way, as for an icon at `sodium.jar/assets/icon.png`.
pub fn read_mod_file(mod_dir: &Path, rel: &str) -> Option<Vec<u8>> {
    let source = find_source(mod_dir, rel)?;
    source.read_from(source.path())
}

/// Where a metadata file was found.
enum Source {
    File(PathBuf),
    /// An entry of a zip based file, such as `fabric.mod.json` in a `.jar`.
    Inner { archive: PathBuf, entry: String },
}

impl Source {
    fn path(&self) -> &Path {
        match self {
            Self::File(path) | Self::Inner { archive: path, .. } => path,
        }
    }

    /// Reads the file, with `checked` as the path the sandbox approved.
    fn read_from(&self, checked: &Path) -> Option<Vec<u8>> {
        use std::io::Read;
        match self {
            Self::File(_) => {
                let file = std::fs::File::open(checked).ok()?;
                let mut bytes = Vec::new();
                file.take(MAX_READ).read_to_end(&mut bytes).ok()?;
                Some(bytes)
            }
            Self::Inner { entry, .. } => {
                let mut zip = zip::ZipArchive::new(std::fs::File::open(checked).ok()?).ok()?;
                let name = zip
                    .file_names()
                    .filter_map(Result::ok)
                    .find(|name| name.eq_ignore_ascii_case(entry))?
                    .into_owned();
                let file = zip.by_name(&name).ok()?;
                if file.size() > MAX_READ {
                    return None;
                }
                let mut bytes = Vec::new();
                file.take(MAX_READ).read_to_end(&mut bytes).ok()?;
                Some(bytes)
            }
        }
    }

    /// The folder or archive the file sits in, relative to the mod, with `/`.
    fn base(&self, mod_dir: &Path) -> Option<String> {
        let base = match self {
            Self::File(path) => path.parent()?,
            Self::Inner { archive, entry } => {
                let archive = archive.strip_prefix(mod_dir).ok()?.to_string_lossy().replace('\\', "/");
                let folder = entry.rsplit_once('/').map(|(folder, _)| folder);
                return Some(match folder {
                    Some(folder) => format!("{archive}/{folder}"),
                    None => archive,
                });
            }
        };
        Some(base.strip_prefix(mod_dir).ok()?.to_string_lossy().replace('\\', "/"))
    }
}

/// The metadata file of a mod: the first candidate that can be read. See
/// [`candidates`].
fn find_source(mod_dir: &Path, file: &str) -> Option<Source> {
    candidates(mod_dir, file).into_iter().find(|source| source.read_from(source.path()).is_some())
}

/// Places a metadata file may be. A `*` in a name matches anything, as in
/// `*/manifest.json` for loaders that keep it next to the mod's DLL, or
/// `*.jar/fabric.mod.json`, where the rest of the path is read inside the
/// jar. Candidates come in name order, so the result does not change.
fn candidates(mod_dir: &Path, file: &str) -> Vec<Source> {
    let mut found = Vec::new();
    if !is_relative(file) {
        return found;
    }
    let mut dirs = vec![mod_dir.to_path_buf()];
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    for (index, part) in parts.iter().enumerate() {
        let last = index + 1 == parts.len();
        let mut next = Vec::new();
        for dir in dirs.iter().filter(|dir| dir.is_dir()) {
            if part.contains('*') {
                let Ok(regex) = Regex::new(&format!("(?i)^{}$", regex::escape(part).replace(r"\*", ".*"))) else {
                    return found;
                };
                let mut names: Vec<_> = std::fs::read_dir(dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|entry| regex.is_match(&entry.file_name().to_string_lossy()))
                    .map(|entry| entry.path())
                    .collect();
                names.sort();
                next.extend(names);
            } else {
                next.push(dir.join(part));
            }
        }
        if last {
            found.extend(next.into_iter().filter(|p| p.is_file()).map(Source::File));
            return found;
        }
        // A file where a folder was expected is an archive holding the rest.
        let rest = parts[index + 1..].join("/");
        found.extend(next.iter().filter(|p| p.is_file() && is_zip(p)).map(|archive| Source::Inner {
            archive: archive.clone(),
            entry: rest.clone(),
        }));
        dirs = next;
    }
    found
}

fn is_zip(path: &Path) -> bool {
    use std::io::Read;
    let mut magic = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut file| file.read_exact(&mut magic))
        .is_ok()
        && magic == *b"PK\x03\x04"
}

/// The value at a dotted path: `quilt_loader.metadata.name`. A number picks
/// an item of a list; any other key on a list looks in its first item, so
/// `mods.displayName` reads the first `[[mods]]` of a mods.toml.
fn value_at<'a>(root: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    let mut current = root;
    for key in path.split('.') {
        current = match current {
            serde_json::Value::Array(items) => match key.parse::<usize>() {
                Ok(index) => items.get(index)?,
                Err(_) => items.first()?.get(key)?,
            },
            other => other.get(key)?,
        };
    }
    Some(current)
}

/// A value as text. Lists of names (`["A", {"name": "B"}]`) and maps of
/// names to roles (`{"A": "Owner"}`) become `A, B`. An icon given per size
/// (`{"16": "a.png", "128": "b.png"}`) gives the largest.
fn flatten(value: &serde_json::Value, icon: bool) -> Option<String> {
    use serde_json::Value;
    let name_of = |item: &Value| match item {
        Value::String(text) => Some(text.clone()),
        Value::Object(map) => map.get("name").and_then(Value::as_str).map(str::to_owned),
        _ => None,
    };
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Array(items) => {
            let names: Vec<String> = items.iter().filter_map(name_of).collect();
            (!names.is_empty()).then(|| names.join(", "))
        }
        Value::Object(map) if icon => map
            .iter()
            .filter_map(|(size, path)| Some((size.parse::<u32>().unwrap_or(0), path.as_str()?)))
            .max_by_key(|(size, _)| *size)
            .map(|(_, path)| path.to_owned()),
        Value::Object(map) => {
            let names: Vec<&str> = map.keys().map(String::as_str).collect();
            (!names.is_empty()).then(|| names.join(", "))
        }
        _ => None,
    }
}

fn is_relative(file: &str) -> bool {
    !file.is_empty()
        && !file.starts_with(['/', '\\'])
        && !file.contains(':')
        && file.split(['/', '\\']).all(|part| part != "..")
}

fn json_value(source: &str) -> Option<serde_json::Value> {
    serde_json::from_str(source)
        .or_else(|_| serde_json::from_str(&relax_json(source)))
        .ok()
}

fn lua_string(source: &str, key: &str) -> Option<String> {
    let pattern = format!(
        r#"(?m)^\s*{}\s*=\s*(?:"((?:[^"\\]|\\.)*)"|'((?:[^'\\]|\\.)*)')"#,
        regex::escape(key)
    );
    let captures = Regex::new(&pattern).ok()?.captures(source)?;
    let raw = captures.get(1).or_else(|| captures.get(2))?.as_str();
    Some(
        raw.replace("\\\"", "\"")
            .replace("\\'", "'")
            .replace("\\n", "\n"),
    )
}

#[cfg(test)]
fn json_string(source: &str, key: &str) -> Option<String> {
    json_value(source)?.get(key)?.as_str().map(str::to_owned)
}

/// Removes comments and trailing commas, which some games accept in their
/// JSON files (SMAPI's `manifest.json`, for one). Strings are left alone.
fn relax_json(source: &str) -> String {
    let chars: Vec<char> = source.trim_start_matches('\u{feff}').chars().collect();
    let mut out = String::with_capacity(chars.len());
    let mut i = 0;
    let mut in_string = false;
    while i < chars.len() {
        let c = chars[i];
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(next) = chars.get(i + 1) {
                    out.push(*next);
                    i += 1;
                }
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        } else if c == '/' && chars.get(i + 1) == Some(&'*') {
            i += 2;
            while i + 1 < chars.len() && !(chars[i] == '*' && chars[i + 1] == '/') {
                i += 1;
            }
            i += 2;
            continue;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|ch| !ch.is_whitespace());
            if !matches!(next, Some('}') | Some(']')) {
                out.push(c);
            }
        } else {
            out.push(c);
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lua_assignments() {
        let src = "name = \"Global Positions\"\n  version = '1.7.5'\nauthor = \"rezecib\"\n";
        assert_eq!(lua_string(src, "name").as_deref(), Some("Global Positions"));
        assert_eq!(lua_string(src, "version").as_deref(), Some("1.7.5"));
        assert_eq!(lua_string(src, "missing"), None);
    }

    #[test]
    fn reads_json_with_comments_and_trailing_commas() {
        let src = "\u{feff}{\n  // SMAPI\n  \"Name\": \"Lookup // Anything\",\n  /* x */ \"Version\": \"1.4\",\n}";
        assert_eq!(json_string(src, "Name").as_deref(), Some("Lookup // Anything"));
        assert_eq!(json_string(src, "Version").as_deref(), Some("1.4"));
    }

    #[test]
    fn finds_files_with_a_wildcard_folder() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("Signs")).unwrap();
        std::fs::write(dir.path().join("Signs/manifest.json"), "{}").unwrap();
        std::fs::write(dir.path().join("Signs.dll"), "").unwrap();
        assert!(matches!(
            find_source(dir.path(), "*/manifest.json"),
            Some(Source::File(path)) if path == dir.path().join("Signs").join("manifest.json")
        ));
        assert!(find_source(dir.path(), "../x.json").is_none());
    }

    #[test]
    fn finds_update_keys() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("manifest.json"),
            "{ /* built */ \"UpdateKeys\": [\"GitHub:x/y\", \"Nexus:5098\"] }",
        )
        .unwrap();
        let spec = MetadataSpec {
            file: "manifest.json".into(),
            format: MetadataFormat::Json,
            fields: Default::default(),
            update_keys: Some(crate::manifest::UpdateKeysSpec {
                field: "UpdateKeys".into(),
                providers: [("nexus".to_owned(), "Nexus:{id}".to_owned())].into(),
            }),
        };
        assert_eq!(update_key(&spec, dir.path()), Some(("nexus".into(), "5098".into())));
    }

    #[test]
    fn reads_the_ids_a_mod_declares() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("[CP] Pack")).unwrap();
        std::fs::write(
            dir.path().join("manifest.json"),
            r#"{"UniqueID": "a.main", "Dependencies": [{"UniqueID": "b.lib"}, {"UniqueID": "c.extra", "IsRequired": false}]}"#,
        )
        .unwrap();
        std::fs::write(
            dir.path().join("[CP] Pack/manifest.json"),
            r#"{"UniqueID": "a.pack", "ContentPackFor": {"UniqueID": "Pathoschild.ContentPatcher"}, "Dependencies": [{"UniqueID": "A.Main"}]}"#,
        )
        .unwrap();
        let spec = MetadataSpec {
            file: "manifest.json".into(),
            format: MetadataFormat::Json,
            fields: [
                ("id".to_owned(), "UniqueID".to_owned()),
                ("requires".to_owned(), "Dependencies, ContentPackFor".to_owned()),
                ("requires_flag".to_owned(), "IsRequired".to_owned()),
            ]
            .into(),
            update_keys: None,
        };
        let found = declared(&[spec], dir.path());
        assert_eq!(found.ids, ["a.main", "a.pack"]);
        assert_eq!(found.requires, ["b.lib", "Pathoschild.ContentPatcher"]);
    }

    fn jar(dir: &Path, name: &str, files: &[(&str, &str)]) {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(dir.join(name)).unwrap());
        for (path, body) in files {
            zip.start_file(*path, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn reads_metadata_inside_jars() {
        let dir = tempfile::tempdir().unwrap();
        jar(
            dir.path(),
            "sodium.jar",
            &[(
                "fabric.mod.json",
                r#"{"name": "Sodium", "version": "0.6", "authors": ["JellySquid", {"name": "IMS"}], "icon": "assets/sodium/icon.png"}"#,
            )],
        );
        jar(
            dir.path(),
            "jei.jar",
            &[("META-INF/mods.toml", "[[mods]]\nmodId = \"jei\"\ndisplayName = \"JEI\"\nversion = \"${file.jarVersion}\"\n")],
        );
        let mut sandbox = Sandbox::default();
        sandbox.allow_read(dir.path());
        let fabric = MetadataSpec {
            file: "*.jar/fabric.mod.json".into(),
            format: MetadataFormat::Json,
            fields: [("author".to_owned(), "authors".to_owned())].into(),
            update_keys: None,
        };
        let forge = MetadataSpec {
            file: "*.jar/META-INF/mods.toml".into(),
            format: MetadataFormat::Toml,
            fields: [("name".to_owned(), "mods.displayName".to_owned()), ("version".to_owned(), "mods.version".to_owned())].into(),
            update_keys: None,
        };
        let meta = extract_any(&[forge.clone(), fabric.clone()], dir.path(), &sandbox).unwrap().unwrap();
        assert_eq!(meta.name.as_deref(), Some("JEI"));
        assert_eq!(meta.version, None);
        let meta = extract(&fabric, dir.path(), &sandbox).unwrap().unwrap();
        assert_eq!(meta.name.as_deref(), Some("Sodium"));
        assert_eq!(meta.author.as_deref(), Some("JellySquid, IMS"));
        assert_eq!(meta.icon.as_deref(), Some("sodium.jar/assets/sodium/icon.png"));
    }

    #[test]
    fn ignores_commented_and_nested_keys() {
        let src = "-- name = \"old\"\nconfiguration_options = {\n}\nname = \"real\"\n";
        assert_eq!(lua_string(src, "name").as_deref(), Some("real"));
    }
}
