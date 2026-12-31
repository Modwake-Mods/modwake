use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use modwake_core::{
    DeployReport, ExistingFile, FileStamp, Layout, LinkKind, LinkMode, LinkRecord,
};
use regex::Regex;
use same_file::is_same_file;

/// Folder inside a mod where Modwake keeps its own bookkeeping.
const META_DIR: &str = ".modwake";

/// A mod ready to be deployed. `dir` is its staging folder.
#[derive(Debug, Clone)]
pub struct DeployMod {
    pub folder: String,
    pub dir: PathBuf,
    /// Where the files go, overriding the layout. Set for typed mods.
    pub base: Option<PathBuf>,
    pub route: Route,
}

/// Files of a mod that do not follow the rest: left out, or put in a folder
/// of their own. Patterns match the path inside the mod, with `/`.
#[derive(Debug, Clone, Default)]
pub struct Route {
    pub exclude: Vec<Regex>,
    pub place: Vec<(Regex, PathBuf)>,
}

impl Route {
    /// Where `relative` goes, `None` when it stays out of the game.
    pub fn target(&self, base: &Path, relative: &Path) -> Option<PathBuf> {
        if self.exclude.is_empty() && self.place.is_empty() {
            return Some(base.join(relative));
        }
        let name = relative.to_string_lossy().replace('\\', "/");
        if self.exclude.iter().any(|re| re.is_match(&name)) {
            return None;
        }
        match (self.place.iter().find(|(re, _)| re.is_match(&name)), relative.file_name()) {
            (Some((_, folder)), Some(file)) => Some(folder.join(file)),
            _ => Some(base.join(relative)),
        }
    }
}

impl DeployMod {
    /// The folder the files of this mod are linked into.
    pub fn target_base(&self, target_root: &Path, layout: Layout) -> PathBuf {
        match (&self.base, layout) {
            (Some(base), _) => base.clone(),
            (None, Layout::Folder) => target_root.join(&self.folder),
            (None, Layout::Merge) => target_root.to_path_buf(),
        }
    }
}

/// The files that should exist in the game folder: target to source.
#[derive(Debug, Default)]
pub struct Plan {
    files: BTreeMap<String, (PathBuf, PathBuf)>,
}

impl Plan {
    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Whether the plan puts a file at `target`.
    pub fn contains(&self, target: &Path) -> bool {
        self.files.contains_key(&key(target))
    }
}

/// What to do with a file already at a path the plan needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Existing {
    /// Leave it and report it as a question for the user.
    Ask,
    /// Leave it and say so in the report.
    Skip,
    /// Leave it without a word: the user already decided.
    Ignore,
    /// Replace it, keeping it aside to put it back later.
    Overwrite,
    /// Replace it for good: it is a leftover of the mod itself.
    Adopt,
}

pub struct ApplyOptions<'a> {
    pub mode: LinkMode,
    /// Folder empty directories are pruned up to.
    pub target_root: &'a Path,
    /// Where replaced files are kept. Without it nothing is replaced.
    pub backups: Option<&'a Path>,
    pub existing: &'a dyn Fn(&Path) -> Existing,
}

/// Builds the plan for `mods`, given in ascending priority. When two mods
/// provide the same target the later one wins.
pub fn plan(target_root: &Path, layout: Layout, mods: &[DeployMod]) -> io::Result<Plan> {
    let mut plan = Plan::default();
    for item in mods.iter().filter(|item| item.dir.is_dir()) {
        let base = item.target_base(target_root, layout);
        walk(&item.dir, Path::new(""), &mut |relative, source| {
            if let Some(target) = item.route.target(&base, relative) {
                plan.files.insert(key(&target), (target, source.to_path_buf()));
            }
        })?;
    }
    Ok(plan)
}

pub(crate) fn walk(
    root: &Path,
    relative: &Path,
    visit: &mut dyn FnMut(&Path, &Path),
) -> io::Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let name = entry.file_name();
        if relative.as_os_str().is_empty() && name == META_DIR {
            continue;
        }
        let rel = relative.join(&name);
        let kind = entry.file_type()?;
        if kind.is_dir() {
            walk(root, &rel, visit)?;
        } else if kind.is_file() {
            visit(&rel, &entry.path());
        }
    }
    Ok(())
}

/// [`apply_with`] leaving every file Modwake did not create where it is.
pub fn apply(
    mode: LinkMode,
    previous: &[LinkRecord],
    plan: &Plan,
    target_root: &Path,
) -> (Vec<LinkRecord>, DeployReport) {
    let options = ApplyOptions {
        mode,
        target_root,
        backups: None,
        existing: &|_| Existing::Skip,
    };
    apply_with(&options, previous, plan, &mut |_, _| {})
}

/// How many files `apply` would add, change or remove.
pub fn pending_changes(previous: &[LinkRecord], plan: &Plan) -> usize {
    let mut kept: HashSet<String> = HashSet::new();
    let mut changes = 0;
    for record in previous {
        let id = key(&record.target);
        let unchanged = plan
            .files
            .get(&id)
            .is_some_and(|(_, source)| *source == record.source)
            && is_current(record);
        if unchanged {
            kept.insert(id);
        } else {
            changes += 1;
        }
    }
    changes
        + plan
            .files
            .iter()
            .filter(|(id, (target, _))| !kept.contains(*id) && target.symlink_metadata().is_err())
            .count()
}

/// Makes the game folder match `plan`. Files Modwake put there earlier are
/// updated or removed. Files it did not create are only replaced when
/// `options.existing` says so, and come back once the mod leaves the folder.
/// Calls `progress(done, total)` as files are handled. Returns the records
/// to remember and a summary.
pub fn apply_with(
    options: &ApplyOptions<'_>,
    previous: &[LinkRecord],
    plan: &Plan,
    progress: &mut dyn FnMut(usize, usize),
) -> (Vec<LinkRecord>, DeployReport) {
    let total = previous.len() + plan.files.len();
    let mut done = 0usize;
    progress(0, total);
    let mut tick = |done: &mut usize| {
        *done += 1;
        if *done % 64 == 0 || *done == total {
            progress(*done, total);
        }
    };
    let mut report = DeployReport::default();
    let mut current: Vec<LinkRecord> = Vec::new();
    let mut kept: HashSet<String> = HashSet::new();
    // Files put aside by a record whose target the plan still uses.
    let mut backups: HashMap<String, PathBuf> = HashMap::new();
    let mode = options.mode;

    for record in previous {
        tick(&mut done);
        let id = key(&record.target);
        let unchanged = plan
            .files
            .get(&id)
            .is_some_and(|(_, source)| *source == record.source)
            && is_current(record);
        if unchanged {
            kept.insert(id);
            let mut record = record.clone();
            if record.stamp.is_none() && record.kind != LinkKind::Symlink {
                record.stamp = stamp(&record.target);
            }
            current.push(record);
            continue;
        }
        let gone = record.target.symlink_metadata().is_err();
        if remove_ours(record) || gone {
            if !gone {
                report.removed += 1;
            }
            match &record.backup {
                Some(backup) if plan.files.contains_key(&id) => {
                    backups.insert(id, backup.clone());
                }
                Some(backup) => {
                    if let Err(err) = move_file(backup, &record.target) {
                        report.skipped.push(format!(
                            "{} (the original could not be put back: {err})",
                            record.target.display()
                        ));
                    }
                }
                None => {}
            }
            prune_empty_dirs(&record.target, options.target_root);
        } else if is_ours(record) {
            // In use by another program, say: still Modwake's, so it is
            // remembered and handled the next time.
            report
                .skipped
                .push(format!("{} (in use, could not be removed)", record.target.display()));
            kept.insert(id);
            current.push(record.clone());
        } else if !plan.files.contains_key(&id) {
            report
                .skipped
                .push(format!("{} (changed outside Modwake, left in place)", record.target.display()));
        }
    }

    for (id, (target, source)) in &plan.files {
        tick(&mut done);
        if kept.contains(id) {
            continue;
        }
        let mut backup = backups.remove(id);
        if target.symlink_metadata().is_ok() {
            // Already a link to this very file: only the record was lost.
            let linked = is_same_file(target, source).unwrap_or(false);
            let action = if linked { Existing::Adopt } else { (options.existing)(target) };
            let replaced = match (action, options.backups) {
                (Existing::Overwrite, Some(dir)) => put_aside(target, dir).map(|path| {
                    backup.get_or_insert(path);
                }),
                (Existing::Adopt, _) => fs::remove_file(target),
                (Existing::Ignore, _) => continue,
                (Existing::Ask, _) => {
                    report.existing.push(ExistingFile {
                        path: target.to_string_lossy().into_owned(),
                        same: same_content(target, source),
                    });
                    continue;
                }
                (Existing::Skip | Existing::Overwrite, _) => {
                    report
                        .skipped
                        .push(format!("{} (already exists)", target.display()));
                    continue;
                }
            };
            if let Err(err) = replaced {
                report.skipped.push(format!("{} ({err})", target.display()));
                continue;
            }
        }
        match create(mode, source, target) {
            Ok(kind) => {
                report.linked += 1;
                if kind == LinkKind::Copy && mode != LinkMode::Copy {
                    report.copied += 1;
                }
                current.push(LinkRecord {
                    target: target.clone(),
                    source: source.clone(),
                    kind,
                    stamp: (kind != LinkKind::Symlink).then(|| stamp(target)).flatten(),
                    backup,
                });
            }
            Err(err) => {
                report.skipped.push(format!("{} ({err})", target.display()));
                if let Some(backup) = backup {
                    let _ = move_file(&backup, target);
                }
            }
        }
    }
    (current, report)
}

fn create(mode: LinkMode, source: &Path, target: &Path) -> io::Result<LinkKind> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    match mode {
        LinkMode::Hardlink => match fs::hard_link(source, target) {
            Ok(()) => Ok(LinkKind::Hardlink),
            Err(_) => fs::copy(source, target).map(|_| LinkKind::Copy),
        },
        LinkMode::Symlink => symlink(source, target).map(|()| LinkKind::Symlink),
        LinkMode::Copy => fs::copy(source, target).map(|_| LinkKind::Copy),
    }
}

#[cfg(windows)]
fn symlink(source: &Path, target: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_file(source, target)
}

#[cfg(not(windows))]
fn symlink(source: &Path, target: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(source, target)
}

/// The size and time of a file right now.
fn stamp(path: &Path) -> Option<FileStamp> {
    let meta = fs::metadata(path).ok()?;
    let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(FileStamp {
        len: meta.len(),
        modified: i64::try_from(since.as_nanos()).ok()?,
    })
}

/// Whether the target holds what the library has now. A replaced mod has new
/// files, so its links point to the old ones until they are made again.
fn is_current(record: &LinkRecord) -> bool {
    match (record.kind, record.stamp) {
        (LinkKind::Copy, Some(copied)) => {
            // Compared with the source: a copy the user edited stays, as long
            // as the mod itself did not change. Disks round times differently.
            const ROUNDING: i64 = 2_000_000_000;
            record.target.is_file()
                && stamp(&record.source).is_some_and(|source| {
                    source.len == copied.len
                        && (source.modified - copied.modified).abs() <= ROUNDING
                })
        }
        (LinkKind::Hardlink, _) => is_same_file(&record.target, &record.source).unwrap_or(false),
        _ => is_ours(record),
    }
}

/// Updates the fingerprints of the links whose source is inside `folder`.
/// Called before that folder is replaced or deleted: afterwards only the
/// fingerprint tells that the files in the game folder are Modwake's.
/// Returns whether any record changed.
pub fn refresh_stamps(records: &mut [LinkRecord], folder: &Path) -> bool {
    let prefix = key(&folder.join(""));
    let mut changed = false;
    for record in records {
        if record.kind == LinkKind::Hardlink
            && key(&record.source).starts_with(&prefix)
            && is_same_file(&record.target, &record.source).unwrap_or(false)
        {
            let now = stamp(&record.target);
            changed |= now != record.stamp;
            record.stamp = now;
        }
    }
    changed
}

/// Moves a file into `dir` under a free name and returns its new place.
fn put_aside(target: &Path, dir: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut count = 1;
    let mut dest = dir.join(format!("{count}-{name}"));
    while dest.symlink_metadata().is_ok() {
        count += 1;
        dest = dir.join(format!("{count}-{name}"));
    }
    move_file(target, &dest)?;
    Ok(dest)
}

/// Moves a file, across drives too. Never replaces an existing one.
fn move_file(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(from, to).is_ok() {
        return Ok(());
    }
    fs::copy(from, to)?;
    if let Err(err) = fs::remove_file(from) {
        let _ = fs::remove_file(to);
        return Err(err);
    }
    Ok(())
}

fn same_content(a: &Path, b: &Path) -> bool {
    fn compare(a: &Path, b: &Path) -> io::Result<bool> {
        let (mut a, mut b) = (File::open(a)?, File::open(b)?);
        if a.metadata()?.len() != b.metadata()?.len() {
            return Ok(false);
        }
        let mut left = Vec::new();
        let mut right = Vec::new();
        loop {
            left.clear();
            right.clear();
            a.by_ref().take(64 * 1024).read_to_end(&mut left)?;
            b.by_ref().take(64 * 1024).read_to_end(&mut right)?;
            if left != right {
                return Ok(false);
            }
            if left.is_empty() {
                return Ok(true);
            }
        }
    }
    compare(a, b).unwrap_or(false)
}

/// Whether the target is still the file Modwake put there.
fn is_ours(record: &LinkRecord) -> bool {
    let untouched = record.stamp.is_some() && stamp(&record.target) == record.stamp;
    match record.kind {
        _ if untouched => true,
        LinkKind::Copy if record.stamp.is_some() => false,
        LinkKind::Hardlink => is_same_file(&record.target, &record.source).unwrap_or(false),
        LinkKind::Symlink => fs::read_link(&record.target).is_ok_and(|to| to == record.source),
        LinkKind::Copy => match (fs::metadata(&record.target), fs::metadata(&record.source)) {
            (Ok(target), Ok(source)) => target.len() == source.len(),
            (Ok(_), Err(_)) => true,
            _ => false,
        },
    }
}

/// Deletes a file Modwake created. A link whose source vanished is still ours.
fn remove_ours(record: &LinkRecord) -> bool {
    let source_gone = !record.source.exists();
    if !(is_ours(record) || source_gone && record.target.symlink_metadata().is_ok()) {
        return false;
    }
    fs::remove_file(&record.target).is_ok()
}

fn prune_empty_dirs(removed: &Path, root: &Path) {
    let mut dir = removed.parent();
    while let Some(current) = dir {
        if current == root || !current.starts_with(root) || fs::remove_dir(current).is_err() {
            break;
        }
        dir = current.parent();
    }
}

pub(crate) fn key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    struct Fixture {
        dir: tempfile::TempDir,
    }

    impl Fixture {
        fn new() -> Self {
            Self {
                dir: tempfile::tempdir().unwrap(),
            }
        }
        fn staging(&self, name: &str) -> DeployMod {
            DeployMod {
                folder: name.into(),
                dir: self.dir.path().join("staging").join(name),
                base: None,
                route: Route::default(),
            }
        }
        fn game(&self) -> PathBuf {
            self.dir.path().join("game/mods")
        }
    }

    #[test]
    fn routes_leave_files_out_or_place_them_elsewhere() {
        let fx = Fixture::new();
        let mut a = fx.staging("a");
        for file in ["icon.png", "sub/icon.png", "sub/house.trayitem", "b.package"] {
            write(&a.dir.join(file), "x");
        }
        let tray = fx.dir.path().join("Tray");
        a.route = Route {
            exclude: vec![Regex::new("(?i)^icon.png$").unwrap()],
            place: vec![(Regex::new("(?i)^(?:.*/)?[^/]*[.]trayitem$").unwrap(), tray.clone())],
        };
        let plan = plan(&fx.game(), Layout::Folder, &[a]).unwrap();
        assert_eq!(plan.len(), 3);
        assert!(plan.contains(&tray.join("house.trayitem")));
        assert!(plan.contains(&fx.game().join("a").join("sub").join("icon.png")));
        assert!(!plan.contains(&fx.game().join("a").join("icon.png")));
    }

    #[test]
    fn folder_layout_links_files_and_skips_metadata() {
        let fx = Fixture::new();
        let a = fx.staging("a");
        write(&a.dir.join("modinfo.lua"), "A");
        write(&a.dir.join("scripts/x.lua"), "X");
        write(&a.dir.join(".modwake/info.json"), "{}");

        let plan = plan(&fx.game(), Layout::Folder, &[a]).unwrap();
        assert_eq!(plan.len(), 2);
        let (records, report) = apply(LinkMode::Hardlink, &[], &plan, &fx.game());

        assert_eq!(report.linked, 2);
        assert_eq!(fs::read_to_string(fx.game().join("a/scripts/x.lua")).unwrap(), "X");
        assert!(!fx.game().join("a/.modwake").exists());
        assert!(records.iter().all(|r| r.kind == LinkKind::Hardlink));
    }

    #[test]
    fn later_mods_win_in_merge_layout() {
        let fx = Fixture::new();
        let low = fx.staging("low");
        let high = fx.staging("high");
        write(&low.dir.join("data/a.esp"), "low");
        write(&high.dir.join("data/a.esp"), "high");

        let plan = plan(&fx.game(), Layout::Merge, &[low, high]).unwrap();
        apply(LinkMode::Copy, &[], &plan, &fx.game());
        assert_eq!(fs::read_to_string(fx.game().join("data/a.esp")).unwrap(), "high");
    }

    #[test]
    fn disabling_removes_only_our_files_and_empty_folders() {
        let fx = Fixture::new();
        let a = fx.staging("a");
        write(&a.dir.join("sub/f.txt"), "1");
        let game = fx.game();
        let first = plan(&game, Layout::Folder, std::slice::from_ref(&a)).unwrap();
        let (records, _) = apply(LinkMode::Hardlink, &[], &first, &game);

        let empty = plan(&game, Layout::Folder, &[]).unwrap();
        let (records, report) = apply(LinkMode::Hardlink, &records, &empty, &game);

        assert_eq!(report.removed, 1);
        assert!(records.is_empty());
        assert!(!game.join("a").exists());
        assert!(game.exists(), "the mods root itself is never removed");
        assert!(a.dir.join("sub/f.txt").exists(), "staging is untouched");
    }

    #[test]
    fn foreign_files_are_never_overwritten() {
        let fx = Fixture::new();
        let a = fx.staging("a");
        write(&a.dir.join("f.txt"), "mod");
        write(&fx.game().join("a/f.txt"), "user");

        let plan = plan(&fx.game(), Layout::Folder, &[a]).unwrap();
        let (records, report) = apply(LinkMode::Hardlink, &[], &plan, &fx.game());

        assert_eq!(report.skipped.len(), 1);
        assert!(records.is_empty());
        assert_eq!(fs::read_to_string(fx.game().join("a/f.txt")).unwrap(), "user");
    }

    #[test]
    fn redeploying_is_stable_and_picks_up_priority_changes() {
        let fx = Fixture::new();
        let (a, b) = (fx.staging("a"), fx.staging("b"));
        write(&a.dir.join("f.txt"), "from a");
        write(&b.dir.join("f.txt"), "from b");
        let game = fx.game();

        let p1 = plan(&game, Layout::Merge, &[a.clone(), b.clone()]).unwrap();
        let (r1, _) = apply(LinkMode::Hardlink, &[], &p1, &game);
        assert_eq!(fs::read_to_string(game.join("f.txt")).unwrap(), "from b");

        let (r2, again) = apply(LinkMode::Hardlink, &r1, &p1, &game);
        assert_eq!((again.linked, again.removed), (0, 0));

        let p2 = plan(&game, Layout::Merge, &[b, a]).unwrap();
        let (_, swapped) = apply(LinkMode::Hardlink, &r2, &p2, &game);
        assert_eq!((swapped.linked, swapped.removed), (1, 1));
        assert_eq!(fs::read_to_string(game.join("f.txt")).unwrap(), "from a");
    }

    #[test]
    fn typed_mods_go_to_their_own_base() {
        let fx = Fixture::new();
        let mut loader = fx.staging("loader");
        write(&loader.dir.join("loader.exe"), "exe");
        let root = fx.dir.path().join("game");
        loader.base = Some(root.clone());

        let plan = plan(&fx.game(), Layout::Merge, &[loader]).unwrap();
        apply(LinkMode::Copy, &[], &plan, &root);
        assert!(root.join("loader.exe").is_file());
    }

    #[test]
    fn a_file_the_user_replaced_is_left_alone() {
        let fx = Fixture::new();
        let a = fx.staging("a");
        write(&a.dir.join("f.txt"), "mod");
        let game = fx.game();
        let p = plan(&game, Layout::Folder, std::slice::from_ref(&a)).unwrap();
        let (records, _) = apply(LinkMode::Hardlink, &[], &p, &game);

        fs::remove_file(game.join("a/f.txt")).unwrap();
        write(&game.join("a/f.txt"), "user replaced it");

        let empty = plan(&game, Layout::Folder, &[]).unwrap();
        let (_, report) = apply(LinkMode::Hardlink, &records, &empty, &game);
        assert_eq!(report.removed, 0);
        assert_eq!(fs::read_to_string(game.join("a/f.txt")).unwrap(), "user replaced it");
    }

    /// Replaces the mod's files the way a reinstall does.
    fn reinstall(item: &DeployMod, file: &str, body: &str) {
        fs::remove_dir_all(&item.dir).unwrap();
        write(&item.dir.join(file), body);
    }

    #[test]
    fn a_reinstalled_mod_keeps_its_files_tracked() {
        for mode in [LinkMode::Hardlink, LinkMode::Copy] {
            let fx = Fixture::new();
            let a = fx.staging("a");
            write(&a.dir.join("f.txt"), "old");
            let game = fx.game();
            let first = plan(&game, Layout::Folder, std::slice::from_ref(&a)).unwrap();
            let (records, _) = apply(mode, &[], &first, &game);

            reinstall(&a, "f.txt", "newer");
            let again = plan(&game, Layout::Folder, std::slice::from_ref(&a)).unwrap();
            assert_eq!(pending_changes(&records, &again), 1);
            let (records, report) = apply(mode, &records, &again, &game);
            assert!(report.skipped.is_empty(), "{:?}", report.skipped);
            assert_eq!(fs::read_to_string(game.join("a/f.txt")).unwrap(), "newer");

            let empty = plan(&game, Layout::Folder, &[]).unwrap();
            let (records, report) = apply(mode, &records, &empty, &game);
            assert!(records.is_empty() && report.skipped.is_empty());
            assert!(!game.join("a").exists());
        }
    }

    #[test]
    fn old_records_and_edited_links_survive_a_reinstall() {
        let fx = Fixture::new();
        let a = fx.staging("a");
        write(&a.dir.join("f.cfg"), "default");
        let game = fx.game();
        let first = plan(&game, Layout::Folder, std::slice::from_ref(&a)).unwrap();
        let (mut records, _) = apply(LinkMode::Hardlink, &[], &first, &game);
        records[0].stamp = None;
        // The game writes its settings through the link.
        fs::write(game.join("a/f.cfg"), "edited by the game").unwrap();

        assert!(refresh_stamps(&mut records, &a.dir));
        reinstall(&a, "f.cfg", "default");
        let (_, report) = apply(LinkMode::Hardlink, &records, &first, &game);
        assert!(report.skipped.is_empty());
        assert_eq!(fs::read_to_string(game.join("a/f.cfg")).unwrap(), "default");
    }

    #[test]
    fn overwritten_files_come_back() {
        let fx = Fixture::new();
        let (a, b) = (fx.staging("a"), fx.staging("b"));
        write(&a.dir.join("f.txt"), "from a");
        write(&b.dir.join("f.txt"), "from b");
        let game = fx.game();
        write(&game.join("f.txt"), "original");
        let backups = fx.dir.path().join("replaced");
        let run = |previous: &[LinkRecord], mods: &[DeployMod], existing: Existing| {
            let options = ApplyOptions {
                mode: LinkMode::Hardlink,
                target_root: &game,
                backups: Some(&backups),
                existing: &|_| existing,
            };
            let plan = plan(&game, Layout::Merge, mods).unwrap();
            apply_with(&options, previous, &plan, &mut |_, _| {})
        };
        let read = || fs::read_to_string(game.join("f.txt")).unwrap();

        let (records, report) = run(&[], std::slice::from_ref(&a), Existing::Ask);
        assert!(records.is_empty() && report.skipped.is_empty());
        assert_eq!(report.existing.len(), 1);
        assert!(!report.existing[0].same);
        assert_eq!(read(), "original");

        let (records, _) = run(&[], std::slice::from_ref(&a), Existing::Overwrite);
        assert_eq!(read(), "from a");
        // Another mod takes over: the original is still remembered.
        let (records, _) = run(&records, std::slice::from_ref(&b), Existing::Ask);
        assert_eq!(read(), "from b");
        let (records, report) = run(&records, &[], Existing::Ask);
        assert!(records.is_empty() && report.skipped.is_empty());
        assert_eq!(read(), "original");
    }

    #[test]
    fn an_adopted_leftover_leaves_with_the_mod() {
        let fx = Fixture::new();
        let a = fx.staging("a");
        write(&a.dir.join("f.txt"), "mod");
        let game = fx.game();
        write(&game.join("a/f.txt"), "mod");
        let first = plan(&game, Layout::Folder, std::slice::from_ref(&a)).unwrap();
        let options = ApplyOptions {
            mode: LinkMode::Hardlink,
            target_root: &game,
            backups: None,
            existing: &|_| Existing::Adopt,
        };
        let (records, _) = apply_with(&options, &[], &first, &mut |_, _| {});
        assert_eq!(records.len(), 1);
        let empty = plan(&game, Layout::Folder, &[]).unwrap();
        apply(LinkMode::Hardlink, &records, &empty, &game);
        assert!(!game.join("a").exists());
    }
}
