//! Recognises the kind of a freshly extracted mod from the files it contains.

use std::{
    fs,
    path::{Path, PathBuf},
};

use regex::Regex;

use crate::manifest::{ModTypeSection, RootStrategy};

const MAX_FILES: usize = 200_000;

/// The mod type that matched and the folder whose contents should be kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModTypeMatch {
    pub id: String,
    pub root: PathBuf,
    pub install_to: String,
    pub choice: Option<String>,
}

/// Returns the first type in `types` with a pattern matching a file of
/// `staged`. `extra_exts` are file extensions that also mark a data root,
/// usually the plugin extensions of the game.
pub fn detect_mod_type(
    types: &[ModTypeSection],
    staged: &Path,
    extra_exts: &[String],
) -> Option<ModTypeMatch> {
    detect_mod_types(types, staged, extra_exts, &[]).into_iter().next()
}

/// The first matching type, followed by every other matching type of the same
/// choice, in manifest order. Files with an extension in `inspect` are zip
/// archives whose entries are listed as if the file were a folder.
pub fn detect_mod_types(
    types: &[ModTypeSection],
    staged: &Path,
    extra_exts: &[String],
    inspect: &[String],
) -> Vec<ModTypeMatch> {
    let files = list_files_inspecting(staged, inspect);
    let mut found: Vec<ModTypeMatch> = Vec::new();
    for section in types {
        if let Some(first) = found.first() {
            if first.choice.is_none() || section.choice != first.choice {
                continue;
            }
        }
        if let Some(matched) = match_section(section, staged, &files, extra_exts) {
            found.push(matched);
            if found[0].choice.is_none() {
                break;
            }
        }
    }
    found
}

fn match_section(
    section: &ModTypeSection,
    staged: &Path,
    files: &[String],
    extra_exts: &[String],
) -> Option<ModTypeMatch> {
    {
        let patterns: Vec<Regex> = section
            .detect
            .iter()
            .filter_map(|glob| Regex::new(&glob_to_regex(glob)).ok())
            .collect();
        let matched = files
            .iter()
            .find(|file| patterns.iter().any(|re| re.is_match(file)))?;
        let relative_root = match section.root {
            RootStrategy::AsIs => String::new(),
            RootStrategy::ParentOfMatch => parent(matched).to_owned(),
            RootStrategy::FindDataRoot => {
                let (mut exts, dirs) = pattern_hints(&section.detect);
                exts.extend(extra_exts.iter().map(|ext| ext.to_ascii_lowercase()));
                find_data_root(files, &exts, &dirs).unwrap_or_default()
            }
        };
        let mut root = if relative_root.is_empty() {
            staged.to_path_buf()
        } else {
            staged.join(&relative_root)
        };
        // Files placed elsewhere must not be left behind with a wrapper folder.
        let placed: Vec<Regex> = section
            .place
            .iter()
            .flat_map(|place| &place.files)
            .filter_map(|glob| Regex::new(&glob_to_regex(glob)).ok())
            .collect();
        let prefix = format!("{relative_root}/");
        if !relative_root.is_empty()
            && files
                .iter()
                .any(|file| !file.starts_with(&prefix) && placed.iter().any(|re| re.is_match(file)))
        {
            root = staged.to_path_buf();
        }
        // A match inside an inspected archive names the archive, not a folder.
        while !root.is_dir() && root.starts_with(staged) && root != staged {
            root = root.parent().map_or_else(|| staged.to_path_buf(), Path::to_path_buf);
        }
        Some(ModTypeMatch {
            id: section.id.clone(),
            root,
            install_to: section.install_to.clone(),
            choice: section.choice.clone(),
        })
    }
}

fn list_files_inspecting(root: &Path, inspect: &[String]) -> Vec<String> {
    let mut files = list_files(root);
    if inspect.is_empty() {
        return files;
    }
    let mut extra = Vec::new();
    for file in &files {
        let ext = file.rsplit_once('.').map(|(_, ext)| ext).unwrap_or_default();
        if !inspect
            .iter()
            .any(|allowed| allowed.trim_start_matches('.').eq_ignore_ascii_case(ext))
        {
            continue;
        }
        for entry in archive_entries(&root.join(file)) {
            extra.push(format!("{file}/{entry}"));
            if files.len() + extra.len() >= MAX_FILES {
                break;
            }
        }
    }
    files.extend(extra);
    files
}

/// Names of the files inside a zip based archive such as a `.jar`.
fn archive_entries(path: &Path) -> Vec<String> {
    let Ok(file) = fs::File::open(path) else {
        return Vec::new();
    };
    let Ok(mut zip) = zip::ZipArchive::new(file) else {
        return Vec::new();
    };
    (0..zip.len().min(MAX_FILES))
        .filter_map(|index| {
            let entry = zip.by_index_raw(index).ok()?;
            if entry.is_dir() {
                return None;
            }
            Some(entry.name().ok()?.replace('\\', "/"))
        })
        .filter(|name| !name.split('/').any(|part| part == ".."))
        .collect()
}

/// Every file below `root`, relative and with `/` separators.
fn list_files(root: &Path) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::new()];
    while let Some(relative) = stack.pop() {
        let Ok(entries) = fs::read_dir(root.join(&relative)) else {
            continue;
        };
        for entry in entries.filter_map(Result::ok) {
            let rel = relative.join(entry.file_name());
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => stack.push(rel),
                Ok(kind) if kind.is_file() => {
                    out.push(rel.to_string_lossy().replace('\\', "/"));
                    if out.len() >= MAX_FILES {
                        return out;
                    }
                }
                _ => {}
            }
        }
    }
    out.sort();
    out
}

fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// Converts a glob into an anchored, case-insensitive regex.
/// `**/` matches any number of folders, `*` stays inside one, `{a,b}` lists choices.
pub fn glob_to_regex(glob: &str) -> String {
    let mut out = String::from("(?i)^");
    let chars: Vec<char> = glob.chars().collect();
    let mut braces = 0usize;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        match c {
            '*' if chars.get(i + 1) == Some(&'*') => {
                i += 1;
                if matches!(chars.get(i + 1), Some('/') | Some('\\')) {
                    i += 1;
                    out.push_str("(?:.*/)?");
                } else {
                    out.push_str(".*");
                }
            }
            '*' => out.push_str("[^/]*"),
            '?' => out.push_str("[^/]"),
            '{' => {
                braces += 1;
                out.push_str("(?:");
            }
            '}' if braces > 0 => {
                braces -= 1;
                out.push(')');
            }
            ',' if braces > 0 => out.push('|'),
            '/' | '\\' => out.push('/'),
            other => out.push_str(&regex::escape(&other.to_string())),
        }
        i += 1;
    }
    for _ in 0..braces {
        out.push(')');
    }
    out.push('$');
    out
}

/// Folders the mod types look for (`**/{bin,mods}/**`), lowercase. An archive
/// with only one of them at the top must keep it.
pub fn known_folders(types: &[ModTypeSection]) -> Vec<String> {
    types.iter().flat_map(|section| pattern_hints(&section.detect).1).collect()
}

/// Extensions (`**/*.{a,b}`) and folder names (`**/{A,B}/**`) named by the
/// patterns, used to recognise a data folder.
fn pattern_hints(patterns: &[String]) -> (Vec<String>, Vec<String>) {
    let mut exts = Vec::new();
    let mut dirs = Vec::new();
    for pattern in patterns {
        let pattern = pattern.replace('\\', "/");
        let body = pattern.trim_start_matches("**/");
        if let Some(ext) = body.strip_prefix("*.") {
            exts.extend(alternatives(ext));
        } else if let Some(dir) = body.strip_suffix("/**") {
            if !dir.contains('/') && !dir.contains('*') {
                dirs.extend(alternatives(dir));
            }
        }
    }
    (exts, dirs)
}

fn alternatives(text: &str) -> Vec<String> {
    let inner = text
        .strip_prefix('{')
        .and_then(|rest| rest.strip_suffix('}'))
        .unwrap_or(text);
    inner
        .split(',')
        .map(|part| part.trim().to_ascii_lowercase())
        .filter(|part| !part.is_empty())
        .collect()
}

/// The shallowest folder that directly holds a data file or a data folder.
fn find_data_root(files: &[String], exts: &[String], dirs: &[String]) -> Option<String> {
    let mut best: Option<Vec<&str>> = None;
    for file in files {
        let parts: Vec<&str> = file.split('/').collect();
        let Some((name, folders)) = parts.split_last() else {
            continue;
        };
        let mut candidate: Option<Vec<&str>> = None;
        if let Some(index) = folders
            .iter()
            .position(|folder| dirs.contains(&folder.to_ascii_lowercase()))
        {
            candidate = Some(folders[..index].to_vec());
        }
        let ext = name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if exts.contains(&ext) {
            let here = folders.to_vec();
            if candidate.as_ref().is_none_or(|current| here.len() < current.len()) {
                candidate = Some(here);
            }
        }
        if let Some(candidate) = candidate {
            if best.as_ref().is_none_or(|current| candidate.len() < current.len()) {
                best = Some(candidate);
            }
        }
    }
    best.map(|parts| parts.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn matches(glob: &str, path: &str) -> bool {
        Regex::new(&glob_to_regex(glob)).unwrap().is_match(path)
    }

    #[test]
    fn globs_behave_like_the_manifest_docs() {
        assert!(matches("**/*.{esp,esm}", "a.esp"));
        assert!(matches("**/*.{esp,esm}", "Mod/Data/a.ESM"));
        assert!(!matches("**/*.{esp,esm}", "a.esl"));
        assert!(matches("**/f4se_loader.exe", "f4se_0_6/f4se_loader.exe"));
        assert!(matches("**/{Meshes,Textures}/**", "Data/textures/x.dds"));
        assert!(!matches("*.esp", "dir/a.esp"));
    }

    #[test]
    fn known_folders_come_from_the_patterns() {
        let types = [section("game", &["**/{bin,R6}/**", "**/info.json"], RootStrategy::FindDataRoot)];
        assert_eq!(known_folders(&types), ["bin", "r6"]);
    }

    fn section(id: &str, detect: &[&str], root: RootStrategy) -> ModTypeSection {
        ModTypeSection {
            id: id.into(),
            name: None,
            color: None,
            choice: None,
            detect: detect.iter().map(ToString::to_string).collect(),
            root,
            install_to: "{game}".into(),
            place: Vec::new(),
            platforms: Vec::new(),
        }
    }

    fn touch(root: &Path, rel: &str) {
        let path = root.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    #[test]
    fn first_matching_type_wins_and_roots_are_found() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "f4se_0_6_23/f4se_loader.exe");
        touch(dir.path(), "f4se_0_6_23/Data/Scripts/a.pex");
        let types = [
            section("f4se", &["**/f4se_loader.exe"], RootStrategy::ParentOfMatch),
            section("data", &["**/*.esp"], RootStrategy::FindDataRoot),
        ];
        let found = detect_mod_type(&types, dir.path(), &[]).unwrap();
        assert_eq!(found.id, "f4se");
        assert_eq!(found.root, dir.path().join("f4se_0_6_23"));
    }

    #[test]
    fn data_root_strips_wrapper_folders() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "Cool Mod v2/Data/Cool.esp");
        touch(dir.path(), "Cool Mod v2/Data/Textures/a.dds");
        touch(dir.path(), "Cool Mod v2/readme.txt");
        let types = [section(
            "data",
            &["**/*.{esp,esm}", "**/{Meshes,Textures}/**"],
            RootStrategy::FindDataRoot,
        )];
        let found = detect_mod_type(&types, dir.path(), &[]).unwrap();
        assert_eq!(found.root, dir.path().join("Cool Mod v2/Data"));
    }

    #[test]
    fn placed_files_are_not_left_behind() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "Mods/Cool/cool.ts4script");
        let mut script = section("script", &["**/*.ts4script"], RootStrategy::ParentOfMatch);
        script.place = vec![crate::manifest::PlaceSection {
            files: vec!["**/*.trayitem".into()],
            install_to: "{user}/Tray".into(),
        }];
        let root = || detect_mod_type(std::slice::from_ref(&script), dir.path(), &[]).unwrap().root;
        assert_eq!(root(), dir.path().join("Mods/Cool"));
        touch(dir.path(), "Tray/house.trayitem");
        assert_eq!(root(), dir.path());
    }

    #[test]
    fn types_of_one_choice_are_all_returned() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "script.cs");
        let mut cleo = section("cleo", &["**/*.cs"], RootStrategy::AsIs);
        cleo.choice = Some("loader".into());
        let mut modloader = section("modloader", &["**/*"], RootStrategy::AsIs);
        modloader.choice = Some("loader".into());
        let other = section("other", &["**/*"], RootStrategy::AsIs);
        let found = detect_mod_types(&[cleo, other, modloader], dir.path(), &[], &[]);
        let ids: Vec<&str> = found.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["cleo", "modloader"]);
    }

    #[test]
    fn inspected_archives_are_seen_as_folders() {
        use std::io::Write;
        let dir = tempfile::tempdir().unwrap();
        let file = fs::File::create(dir.path().join("sodium.jar")).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"{}").unwrap();
        zip.finish().unwrap();
        let types = [section("fabric", &["**/fabric.mod.json"], RootStrategy::ParentOfMatch)];
        assert!(detect_mod_types(&types, dir.path(), &[], &[]).is_empty());
        let found = detect_mod_types(&types, dir.path(), &[], &["jar".into()]);
        assert_eq!(found[0].root, dir.path());
    }

    #[test]
    fn nothing_matches_gives_none() {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), "readme.txt");
        let types = [section("data", &["**/*.esp"], RootStrategy::FindDataRoot)];
        assert!(detect_mod_type(&types, dir.path(), &[]).is_none());
    }
}
