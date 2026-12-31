//! Languages of the interface: one JSON file each, next to the program. A file
//! maps the English text to its translation; `$name` is the language's own
//! name.

use std::{collections::BTreeMap, fs, path::Path};

use serde::Serialize;

use crate::error::{CommandError, CommandResult};

const NAME: &str = "$name";

#[derive(Debug, Serialize)]
pub struct Locale {
    /// Language code, such as `es`: the file's name.
    pub id: String,
    pub name: String,
}

type Texts = BTreeMap<String, String>;

fn read(path: &Path) -> Option<Texts> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

/// The languages in a folder, by name. A file that cannot be read is left out.
pub fn list(dir: &Path) -> Vec<Locale> {
    let mut found: Vec<Locale> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension()? != "json" {
                return None;
            }
            let id = path.file_stem()?.to_str()?.to_owned();
            let name = read(&path)?.remove(NAME)?;
            Some(Locale { id, name })
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

pub fn load(dir: &Path, id: &str) -> CommandResult<Texts> {
    let unknown = || CommandError::Message(format!("The language {id:?} is not available."));
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(unknown());
    }
    read(&dir.join(format!("{id}.json"))).ok_or_else(unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn placeholders(text: &str) -> Vec<&str> {
        let mut found: Vec<&str> = text
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
            .collect();
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The languages in the repository are the ones the installer ships.
    #[test]
    fn bundled_languages_are_sound() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../locales");
        let found = list(&dir);
        assert!(found.iter().any(|locale| locale.id == "es"));
        for locale in found {
            for (english, text) in load(&dir, &locale.id).unwrap() {
                assert!(!text.trim().is_empty(), "{}: {english:?} is empty", locale.id);
                if english != NAME {
                    assert_eq!(placeholders(&english), placeholders(&text), "{english:?}");
                }
            }
        }
        assert!(load(&dir, "../themes").is_err());
    }
}
