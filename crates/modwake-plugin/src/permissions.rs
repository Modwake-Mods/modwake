use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use thiserror::Error;

use crate::manifest::PermissionsSection;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Read,
    Write,
}

#[derive(Debug, Error)]
pub enum Denied {
    #[error("{access:?} access to {path} is not allowed")]
    Path { access: Access, path: PathBuf },
    #[error("network access to {0} is not allowed")]
    Host(String),
    #[error("running tool {0} is not allowed")]
    Tool(String),
}

/// The resolved capabilities of one plugin invocation. Every host function a
/// plugin can reach asks the sandbox first.
#[derive(Debug, Clone, Default)]
pub struct Sandbox {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    hosts: Vec<String>,
    tools: Vec<String>,
}

impl Sandbox {
    /// Expands the placeholders of a manifest. Entries whose placeholder has no
    /// value in `vars` are dropped, so a grant can never widen by accident.
    pub fn from_manifest(section: &PermissionsSection, vars: &[(&str, &Path)]) -> Self {
        Self::from_manifest_except(section, vars, &[])
    }

    /// Like [`Sandbox::from_manifest`], leaving out the entries the user
    /// revoked. `denied` holds ids as made by [`permission_id`].
    pub fn from_manifest_except(
        section: &PermissionsSection,
        vars: &[(&str, &Path)],
        denied: &[String],
    ) -> Self {
        let keep = |kind: &str, entries: &[String]| -> Vec<String> {
            entries
                .iter()
                // A kind (`net`) revokes every entry; an id (`net:host`) the
                // whole kind too, since plugins need all of them to work.
                .filter(|_| {
                    !denied
                        .iter()
                        .any(|id| id == kind || id.split(':').next() == Some(kind))
                })
                .cloned()
                .collect()
        };
        Self {
            read: expand_all(&keep("read", &section.read), vars),
            write: expand_all(&keep("write", &section.write), vars),
            hosts: keep("net", &section.net)
                .iter()
                .map(|h| h.to_ascii_lowercase())
                .collect(),
            tools: keep("exec", &section.exec),
        }
    }

    /// Lets the invocation read `path` too, such as the mod it works on.
    pub fn allow_read(&mut self, path: &Path) {
        if let Some(path) = resolve(path) {
            self.read.push(path);
        }
    }

    /// Returns the canonical path when `path` lies inside a granted scope.
    pub fn check_path(&self, access: Access, path: &Path) -> Result<PathBuf, Denied> {
        let denied = || Denied::Path {
            access,
            path: path.to_path_buf(),
        };
        let resolved = resolve(path).ok_or_else(denied)?;
        let scopes = match access {
            Access::Read => &self.read,
            Access::Write => &self.write,
        };
        if scopes.iter().any(|scope| resolved.starts_with(scope)) {
            Ok(resolved)
        } else {
            Err(denied())
        }
    }

    pub fn check_tool(&self, id: &str) -> Result<(), Denied> {
        if self.tools.iter().any(|allowed| allowed == id) {
            Ok(())
        } else {
            Err(Denied::Tool(id.to_owned()))
        }
    }

    pub fn check_host(&self, host: &str) -> Result<(), Denied> {
        let host = host.to_ascii_lowercase();
        if self.hosts.iter().any(|allowed| *allowed == host) {
            Ok(())
        } else {
            Err(Denied::Host(host))
        }
    }
}

/// Key that identifies one permission entry, such as `read:{game}`.
pub fn permission_id(kind: &str, entry: &str) -> String {
    format!("{kind}:{entry}")
}

fn expand_all(entries: &[String], vars: &[(&str, &Path)]) -> Vec<PathBuf> {
    entries
        .iter()
        .filter_map(|entry| expand_template(entry, vars))
        .filter_map(|path| resolve(&path))
        .collect()
}

/// Expands a `{placeholder}/rest` path. Returns `None` when the placeholder is
/// unknown or the rest tries to leave it with `..` or an absolute part.
pub fn expand_template(entry: &str, vars: &[(&str, &Path)]) -> Option<PathBuf> {
    let rest = entry.strip_prefix('{')?;
    let (name, tail) = rest.split_once('}')?;
    let base = vars.iter().find(|(key, _)| *key == name)?.1;
    let tail = tail.trim_start_matches(['/', '\\']);
    if tail.is_empty() {
        return Some(base.to_path_buf());
    }
    let normalized = tail.replace('\\', "/");
    let tail = Path::new(&normalized);
    if tail
        .components()
        .any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    Some(base.join(tail))
}

/// Canonicalizes the longest existing prefix of `path` and appends the rest
/// after rejecting any `..` in it, so nonexistent targets can still be checked.
fn resolve(path: &Path) -> Option<PathBuf> {
    let mut existing = path;
    let mut tail = Vec::new();
    let canonical = loop {
        match fs::canonicalize(existing) {
            Ok(found) => break found,
            Err(_) => {
                tail.push(existing.file_name()?);
                existing = existing.parent()?;
            }
        }
    };
    let mut resolved = canonical;
    for part in tail.into_iter().rev() {
        if Path::new(part)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
        {
            return None;
        }
        resolved.push(part);
    }
    Some(resolved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox(read: &[&str], write: &[&str], vars: &[(&str, &Path)]) -> Sandbox {
        let section = PermissionsSection {
            read: read.iter().map(ToString::to_string).collect(),
            write: write.iter().map(ToString::to_string).collect(),
            net: vec!["Example.com".into()],
            exec: vec!["ktech".into()],
        };
        Sandbox::from_manifest(&section, vars)
    }

    #[test]
    fn allows_paths_inside_scope_only() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("mod");
        fs::create_dir(&inside).unwrap();
        fs::write(inside.join("a.txt"), "x").unwrap();
        fs::write(dir.path().join("secret.txt"), "x").unwrap();

        let sb = sandbox(&["{mod}"], &[], &[("mod", &inside)]);
        assert!(sb.check_path(Access::Read, &inside.join("a.txt")).is_ok());
        assert!(sb
            .check_path(Access::Read, &dir.path().join("secret.txt"))
            .is_err());
        assert!(sb.check_path(Access::Write, &inside.join("a.txt")).is_err());
    }

    #[test]
    fn blocks_parent_traversal_even_for_missing_files() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("mod");
        fs::create_dir(&inside).unwrap();
        let sb = sandbox(&["{mod}"], &["{mod}"], &[("mod", &inside)]);

        let escape = inside.join("..").join("secret.txt");
        assert!(sb.check_path(Access::Read, &escape).is_err());
        assert!(sb
            .check_path(Access::Write, &inside.join("new").join("..").join(".."))
            .is_err());
        assert!(sb
            .check_path(Access::Write, &inside.join("new.txt"))
            .is_ok());
    }

    #[test]
    fn unknown_placeholders_grant_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let sb = sandbox(&["{game}", "C:/absolute"], &[], &[]);
        assert!(sb.check_path(Access::Read, dir.path()).is_err());
    }

    #[test]
    fn tools_need_an_explicit_grant() {
        let sb = sandbox(&[], &[], &[]);
        assert!(sb.check_tool("ktech").is_ok());
        assert!(sb.check_tool("other").is_err());
    }

    #[test]
    fn revoked_entries_grant_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let section = PermissionsSection {
            read: vec!["{mod}".into()],
            exec: vec!["ktech".into()],
            ..PermissionsSection::default()
        };
        let denied = [permission_id("read", "{mod}"), permission_id("exec", "ktech")];
        let sb = Sandbox::from_manifest_except(&section, &[("mod", dir.path())], &denied);
        assert!(sb.check_path(Access::Read, dir.path()).is_err());
        assert!(sb.check_tool("ktech").is_err());
    }

    #[test]
    fn templates_cannot_escape_their_base() {
        let base = Path::new("C:/base");
        let vars = [("game", base)];
        assert_eq!(expand_template("{game}/Data", &vars), Some(base.join("Data")));
        assert!(expand_template("{game}/../x", &vars).is_none());
        assert!(expand_template("{other}/x", &vars).is_none());
        assert!(expand_template("C:/abs", &vars).is_none());
    }

    #[test]
    fn hosts_are_case_insensitive() {
        let sb = sandbox(&[], &[], &[]);
        assert!(sb.check_host("example.COM").is_ok());
        assert!(sb.check_host("evil.com").is_err());
    }
}
