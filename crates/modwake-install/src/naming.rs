use std::path::{Path, PathBuf};

const FALLBACK: &str = "mod";
const MAX_LEN: usize = 80;

/// Turns arbitrary text into a safe folder name.
pub fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '(' | ')') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    let name: String = trimmed.chars().take(MAX_LEN).collect();
    if name.is_empty() {
        FALLBACK.to_owned()
    } else {
        name
    }
}

/// `parent/name`, or `parent/name (2)` and so on when taken.
pub fn unique_dir(parent: &Path, name: &str) -> PathBuf {
    let first = parent.join(name);
    if !first.exists() {
        return first;
    }
    (2..)
        .map(|n| parent.join(format!("{name} ({n})")))
        .find(|path| !path.exists())
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_hostile_names() {
        assert_eq!(sanitize_name("../../evil"), "_.._evil");
        assert_eq!(sanitize_name("a:b*c"), "a_b_c");
        assert_eq!(sanitize_name("  "), "mod");
        assert_eq!(sanitize_name("..."), "mod");
        assert_eq!(sanitize_name("Cool Mod (v2)"), "Cool Mod (v2)");
    }

    #[test]
    fn picks_a_free_name() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("m")).unwrap();
        std::fs::create_dir(dir.path().join("m (2)")).unwrap();
        assert_eq!(unique_dir(dir.path(), "m"), dir.path().join("m (3)"));
        assert_eq!(unique_dir(dir.path(), "x"), dir.path().join("x"));
    }
}
