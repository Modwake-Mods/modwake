//! Finds mods that provide the same file in the game folder.

use std::{
    collections::{BTreeMap, HashMap},
    io,
    path::{Path, PathBuf},
};

use crate::deploy::{key, walk, Route};

/// One mod as seen by the conflict finder.
#[derive(Debug, Clone)]
pub struct ConflictInput {
    pub id: i64,
    /// The mod's files in the library.
    pub dir: PathBuf,
    /// Where those files land in the game folder.
    pub base: PathBuf,
    pub route: Route,
}

/// Mods `earlier` and `later` share files. `earlier` comes first in the
/// priority order passed to [`find_conflicts`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawConflict {
    pub earlier: i64,
    pub later: i64,
    /// Shared paths relative to `display_root`, at most `max_files` of them.
    pub files: Vec<String>,
    pub count: u32,
}

/// Compares the files of `mods`, given in ascending priority. Missing mod
/// folders are skipped. Paths are reported relative to `display_root`.
pub fn find_conflicts(
    mods: &[ConflictInput],
    display_root: &Path,
    max_files: usize,
) -> io::Result<Vec<RawConflict>> {
    let mut owners: HashMap<String, (String, Vec<usize>)> = HashMap::new();
    for (index, item) in mods.iter().enumerate() {
        if !item.dir.is_dir() {
            continue;
        }
        walk(&item.dir, Path::new(""), &mut |relative, _| {
            let Some(target) = item.route.target(&item.base, relative) else {
                return;
            };
            let entry = owners
                .entry(key(&target))
                .or_insert_with(|| (display(&target, display_root), Vec::new()));
            if entry.1.last() != Some(&index) {
                entry.1.push(index);
            }
        })?;
    }

    let mut pairs: BTreeMap<(usize, usize), (Vec<String>, u32)> = BTreeMap::new();
    for (path, indices) in owners.into_values() {
        if indices.len() < 2 {
            continue;
        }
        for (a, first) in indices.iter().enumerate() {
            for second in &indices[a + 1..] {
                let entry = pairs.entry((*first, *second)).or_default();
                entry.1 += 1;
                if entry.0.len() < max_files {
                    entry.0.push(path.clone());
                }
            }
        }
    }

    Ok(pairs
        .into_iter()
        .map(|((first, second), (mut files, count))| {
            files.sort();
            RawConflict {
                earlier: mods[first].id,
                later: mods[second].id,
                files,
                count,
            }
        })
        .collect())
}

fn display(target: &Path, root: &Path) -> String {
    target
        .strip_prefix(root)
        .unwrap_or(target)
        .to_string_lossy()
        .replace('\\', "/")
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
    }

    #[test]
    fn reports_each_pair_with_its_shared_files() {
        let dir = tempfile::tempdir().unwrap();
        let game = dir.path().join("game");
        let lib = dir.path().join("lib");
        write(&lib.join("a/textures/rock.dds"));
        write(&lib.join("a/only_a.txt"));
        write(&lib.join("b/textures/rock.dds"));
        write(&lib.join("c/textures/rock.dds"));
        write(&lib.join("c/meshes/tree.nif"));
        write(&lib.join("b/meshes/tree.nif"));

        let input = |id: i64, name: &str| ConflictInput {
            id,
            dir: lib.join(name),
            base: game.join("Data"),
            route: Route::default(),
        };
        let found = find_conflicts(&[input(1, "a"), input(2, "b"), input(3, "c")], &game, 10)
            .unwrap();

        let ab = found.iter().find(|c| (c.earlier, c.later) == (1, 2)).unwrap();
        assert_eq!(ab.count, 1);
        assert_eq!(ab.files, ["Data/textures/rock.dds"]);
        let ac = found.iter().find(|c| (c.earlier, c.later) == (1, 3)).unwrap();
        assert_eq!(ac.count, 1);
        let bc = found.iter().find(|c| (c.earlier, c.later) == (2, 3)).unwrap();
        assert!(bc.files.iter().any(|f| f.ends_with("tree.nif")));
        assert!(found.iter().all(|c| !c.files.iter().any(|f| f.ends_with("only_a.txt"))));
    }

    #[test]
    fn separate_bases_never_conflict() {
        let dir = tempfile::tempdir().unwrap();
        let lib = dir.path().join("lib");
        write(&lib.join("a/f.txt"));
        write(&lib.join("b/f.txt"));
        let found = find_conflicts(
            &[
                ConflictInput { id: 1, dir: lib.join("a"), base: dir.path().join("x/a"), route: Route::default() },
                ConflictInput { id: 2, dir: lib.join("b"), base: dir.path().join("x/b"), route: Route::default() },
            ],
            dir.path(),
            10,
        )
        .unwrap();
        assert!(found.is_empty());
    }
}
