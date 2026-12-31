use std::{fs, io, path::Path};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListEntry {
    pub name: String,
    pub active: bool,
}

/// Reads a `plugins.txt`. Lines starting with `prefix` are active; `#` starts a comment.
/// A missing file is an empty list.
pub fn read_plugins_txt(path: &Path, prefix: &str) -> io::Result<Vec<ListEntry>> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let text = String::from_utf8_lossy(&bytes);
    let mut out: Vec<ListEntry> = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, active) = match line.strip_prefix(prefix).filter(|_| !prefix.is_empty()) {
            Some(rest) => (rest.trim(), true),
            None => (line, false),
        };
        if !out.iter().any(|entry| entry.name.eq_ignore_ascii_case(name)) {
            out.push(ListEntry {
                name: name.to_owned(),
                active,
            });
        }
    }
    Ok(out)
}

/// Writes a `plugins.txt` in the given order.
pub fn write_plugins_txt(path: &Path, prefix: &str, entries: &[ListEntry]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut text = String::from("# This file is used by the game to keep track of your plugins.\r\n# Written by Modwake.\r\n");
    for entry in entries {
        if entry.active {
            text.push_str(prefix);
        }
        text.push_str(&entry.name);
        text.push_str("\r\n");
    }
    let temp = path.with_extension("modwake-tmp");
    fs::write(&temp, text)?;
    fs::rename(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrips_active_flags_and_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Fallout4/plugins.txt");
        assert!(read_plugins_txt(&path, "*").unwrap().is_empty());

        let entries = vec![
            ListEntry { name: "B.esp".into(), active: true },
            ListEntry { name: "A.esp".into(), active: false },
        ];
        write_plugins_txt(&path, "*", &entries).unwrap();
        assert_eq!(read_plugins_txt(&path, "*").unwrap(), entries);
    }

    #[test]
    fn ignores_comments_and_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("plugins.txt");
        fs::write(&path, "# header\n*A.esp\n\na.esp\nB.esm\n").unwrap();
        let read = read_plugins_txt(&path, "*").unwrap();
        assert_eq!(read.len(), 2);
        assert!(read[0].active);
        assert!(!read[1].active);
    }
}
