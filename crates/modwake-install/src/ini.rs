//! Minimal INI editing that keeps every line it does not change.

use std::{collections::BTreeMap, fs, io, path::Path};

/// Current values of `keys` in `[section]`. Missing keys map to `None`.
pub fn read_values(
    path: &Path,
    section: &str,
    keys: &[String],
) -> io::Result<BTreeMap<String, Option<String>>> {
    let text = read_or_empty(path)?;
    let mut values: BTreeMap<String, Option<String>> =
        keys.iter().map(|key| (key.clone(), None)).collect();
    let mut inside = false;
    for line in text.lines() {
        if let Some(name) = section_name(line) {
            inside = name.eq_ignore_ascii_case(section);
            continue;
        }
        if !inside {
            continue;
        }
        if let Some((key, value)) = key_value(line) {
            if let Some(slot) = values
                .iter_mut()
                .find(|(wanted, _)| wanted.eq_ignore_ascii_case(key))
                .map(|(_, slot)| slot)
            {
                *slot = Some(value.to_owned());
            }
        }
    }
    Ok(values)
}

/// Sets each key of `values` in `[section]`. `None` removes the key. The
/// section is created when missing, and so is the file.
pub fn write_values(
    path: &Path,
    section: &str,
    values: &BTreeMap<String, Option<String>>,
) -> io::Result<()> {
    let text = read_or_empty(path)?;
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let mut pending: BTreeMap<&str, &Option<String>> =
        values.iter().map(|(key, value)| (key.as_str(), value)).collect();

    let mut inside = false;
    let mut section_end: Option<usize> = None;
    let mut index = 0;
    while index < lines.len() {
        if let Some(name) = section_name(&lines[index]) {
            if inside {
                section_end.get_or_insert(index);
            }
            inside = name.eq_ignore_ascii_case(section);
            if inside {
                section_end = None;
            }
            index += 1;
            continue;
        }
        if inside {
            let found = key_value(&lines[index]).and_then(|(key, _)| {
                pending
                    .keys()
                    .find(|wanted| wanted.eq_ignore_ascii_case(key))
                    .copied()
            });
            if let Some(key) = found {
                match pending.remove(key).cloned().flatten() {
                    Some(value) => lines[index] = format!("{key}={value}"),
                    None => {
                        lines.remove(index);
                        continue;
                    }
                }
            }
        }
        index += 1;
    }
    if inside {
        section_end.get_or_insert(lines.len());
    }

    let additions: Vec<String> = pending
        .into_iter()
        .filter_map(|(key, value)| value.as_ref().map(|value| format!("{key}={value}")))
        .collect();
    if !additions.is_empty() {
        match section_end {
            Some(mut at) => {
                // Insert before the blank lines that separate sections.
                while at > 0 && lines[at - 1].trim().is_empty() {
                    at -= 1;
                }
                for (offset, line) in additions.into_iter().enumerate() {
                    lines.insert(at + offset, line);
                }
            }
            None => {
                if lines.last().is_some_and(|line| !line.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(format!("[{section}]"));
                lines.extend(additions);
            }
        }
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut output = lines.join(newline);
    output.push_str(newline);
    let temp = path.with_extension("modwake-tmp");
    fs::write(&temp, output)?;
    fs::rename(&temp, path)
}

fn read_or_empty(path: &Path) -> io::Result<String> {
    match fs::read(path) {
        Ok(bytes) => Ok(String::from_utf8_lossy(&bytes)
            .trim_start_matches('\u{feff}')
            .to_owned()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        Err(err) => Err(err),
    }
}

fn section_name(line: &str) -> Option<&str> {
    let trimmed = line.trim();
    trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .map(str::trim)
}

fn key_value(line: &str) -> Option<(&str, &str)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with(';') || trimmed.starts_with('#') {
        return None;
    }
    let (key, value) = trimmed.split_once('=')?;
    Some((key.trim(), value.trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(pairs: &[(&str, Option<&str>)]) -> BTreeMap<String, Option<String>> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.map(str::to_owned)))
            .collect()
    }

    #[test]
    fn creates_updates_and_restores_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("My Games/Custom.ini");
        let keys = vec!["bInvalidateOlderFiles".to_owned(), "sResourceDataDirsFinal".to_owned()];

        let before = read_values(&path, "Archive", &keys).unwrap();
        assert!(before.values().all(Option::is_none));

        write_values(
            &path,
            "Archive",
            &map(&[("bInvalidateOlderFiles", Some("1")), ("sResourceDataDirsFinal", Some(""))]),
        )
        .unwrap();
        let after = read_values(&path, "archive", &keys).unwrap();
        assert_eq!(after["bInvalidateOlderFiles"].as_deref(), Some("1"));
        assert_eq!(after["sResourceDataDirsFinal"].as_deref(), Some(""));

        write_values(&path, "Archive", &before).unwrap();
        let restored = read_values(&path, "Archive", &keys).unwrap();
        assert!(restored.values().all(Option::is_none));
    }

    #[test]
    fn keeps_other_sections_and_comments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.ini");
        fs::write(&path, "[Display]\r\niSize=1\r\n\r\n[Archive]\r\n; note\r\nbX=0\r\n\r\n[Other]\r\nk=v\r\n").unwrap();
        write_values(&path, "Archive", &map(&[("bX", Some("1")), ("bNew", Some("2"))])).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("[Display]\r\niSize=1"));
        assert!(text.contains("; note\r\nbX=1\r\nbNew=2\r\n\r\n[Other]"));
    }
}
