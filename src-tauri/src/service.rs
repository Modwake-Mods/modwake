//! Operations shared by several commands.

use std::{
    collections::{BTreeMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use modwake_core::{
    ConflictPair, ConflictPolicy, ConflictReport, DeployReport, DeployStatus, ExternalMod, GameId,
    IssueSeverity, LaunchIssue, Layout, ModEntry, ProfileInfo,
};
use modwake_install::{find_conflicts, ini, unique_dir, ConflictInput, DeployMod};
use modwake_plugin::EventStep;
use modwake_storage::{Snapshot, TrashEntry};
use serde::{Deserialize, Serialize};

use crate::{
    error::{CommandError, CommandResult},
    existing,
    library::{self, PathVars, Targets},
    loadorder,
    state::{now, AppState},
};

/// Restore points kept per game. Older ones are deleted with their trash.
const KEEP_RESTORE_POINTS: u32 = 50;
const MAX_CONFLICT_FILES: usize = 200;
const MAX_PROFILE_NAME: usize = 48;

/// Rescans the mods folder of a game and returns the stored list.
pub fn refresh_mods(state: &AppState, game: &GameId) -> CommandResult<Vec<ModEntry>> {
    let plugin = &state.plugin(game)?;
    let (game_dir, denied) = {
        let settings = state.settings();
        (
            library::install_path(plugin, &settings).unwrap_or_default(),
            settings.denied(game),
        )
    };
    let (mods_dir, mut entries) = loop {
        let profile_dir = state.dirs.profile_dir(game);
        let mods_dir = state.dirs.mods_dir(game);
        let scanned = library::scan_mods(plugin, &game_dir, &profile_dir, &mods_dir, &denied);
        let mut mods = state.mods();
        // The user may have changed instance during the scan: these folders
        // are not those of the rows in use any more.
        if state.dirs.mods_dir(game) == mods_dir {
            let entries = mods.sync(game, &scanned)?;
            break (mods_dir, entries);
        }
    };
    let updates = crate::state::lock(&state.updates)
        .get(game)
        .cloned()
        .unwrap_or_default();
    let block_unknown = state.settings().block_unknown_mods;
    for entry in &mut entries {
        let dir = mods_dir.join(&entry.folder);
        entry.label = library::mod_label(plugin, &dir);
        let source = library::read_source(&dir);
        entry.unknown = library::is_unknown(plugin, &dir, &source);
        entry.blocked = entry.unknown && block_unknown;
        entry.reinstallable = library::source_archive(&dir).is_some();
        entry.origin =
            crate::updates::origin(plugin, &dir, source.remote, entry.version.as_deref());
        entry.update = updates
            .get(&entry.folder)
            .filter(|update| {
                entry
                    .origin
                    .as_ref()
                    .is_some_and(|origin| crate::updates::is_pending(origin, update))
            })
            .cloned();
    }
    Ok(entries)
}

/// Ids of the mods that install a plugin tool (SMAPI, for one), by tool id.
/// The Tools tab manages them, not the mods list.
pub fn tool_mods(state: &AppState, game: &GameId) -> CommandResult<Vec<(String, ModEntry)>> {
    let mods_dir = state.dirs.mods_dir(game);
    Ok(refresh_mods(state, game)?
        .into_iter()
        .filter_map(|entry| {
            library::read_source(&mods_dir.join(&entry.folder))
                .tool
                .map(|tool| (tool, entry))
        })
        .collect())
}

/// Resolves deploy targets for a game.
pub fn targets(state: &AppState, game: &GameId, game_dir: &Path) -> CommandResult<Targets> {
    let plugin = &state.plugin(game)?;
    let denied = state.settings().denied(game);
    Ok(Targets::new(
        plugin,
        game_dir,
        &state.dirs.profile_dir(game),
        &denied,
    ))
}

/// Where each mod deploys: its type's folder, or the layout's.
fn deploy_mods(
    state: &AppState,
    game: &GameId,
    targets: &Targets,
    entries: Vec<ModEntry>,
) -> CommandResult<Vec<(ModEntry, DeployMod)>> {
    let plugin = &state.plugin(game)?;
    let mods_dir = state.dirs.mods_dir(game);
    let exclude = globs(&plugin.manifest.mods.exclude);
    entries
        .into_iter()
        .map(|entry| {
            let dir = mods_dir.join(&entry.folder);
            let base = library::mod_base(plugin, targets, &dir)?;
            let route = route(plugin, targets, &dir, &exclude)?;
            let item = DeployMod {
                folder: entry.folder.clone(),
                dir,
                base,
                route,
            };
            Ok((entry, item))
        })
        .collect()
}

fn globs(patterns: &[String]) -> Vec<regex::Regex> {
    patterns
        .iter()
        .filter_map(|glob| regex::Regex::new(&modwake_plugin::glob_to_regex(glob)).ok())
        .collect()
}

/// The files of a mod that its type sends elsewhere, and those left out.
/// A tool, such as a mod loader, is deployed whole.
fn route(
    plugin: &modwake_plugin::Plugin,
    targets: &Targets,
    mod_dir: &Path,
    exclude: &[regex::Regex],
) -> CommandResult<modwake_install::Route> {
    let mut route = modwake_install::Route::default();
    if library::read_source(mod_dir).tool.is_none() {
        route.exclude = exclude.to_vec();
    }
    let kind = library::mod_type(mod_dir);
    let folder = mod_dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    for section in &plugin.manifest.mod_types {
        if Some(&section.id) != kind.as_ref() {
            continue;
        }
        for place in &section.place {
            let target = targets.resolve(&place.install_to, folder.as_deref())?;
            route
                .place
                .extend(globs(&place.files).into_iter().map(|re| (re, target.clone())));
        }
    }
    Ok(route)
}

/// Creates the files the game needs to find mods when it has none of its own.
fn ensure_files(plugin: &modwake_plugin::Plugin, targets: &Targets) -> CommandResult<()> {
    for section in &plugin.manifest.ensure_files {
        let path = targets.resolve(&section.file, None)?;
        // Without the folder the game has not run yet, and makes its own.
        let ready = path
            .parent()
            .and_then(Path::parent)
            .is_some_and(Path::is_dir);
        if path.exists() || !ready {
            continue;
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&path, &section.content)?;
    }
    Ok(())
}

/// Deletes the caches the game keeps of its mods; it builds them again.
fn clear_cache(plugin: &modwake_plugin::Plugin, targets: &Targets) {
    for file in &plugin.manifest.mods.clear_cache {
        if let Ok(path) = targets.resolve(file, None) {
            if path.is_file() {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// What a deployment of the enabled mods would do.
struct Planned {
    plan: modwake_install::Plan,
    prune_root: PathBuf,
}

fn plan_game(state: &AppState, game: &GameId, game_dir: &Path) -> CommandResult<Planned> {
    let plugin = &state.plugin(game)?;
    let settings = state.settings().clone();
    let targets = targets(state, game, game_dir)?;
    let target_root = library::mods_root(plugin, &targets)?;
    let policy = library::conflict_policy(plugin, &settings);

    let mods_dir = state.dirs.mods_dir(game);
    let skipped = skipped_loaders(plugin, &settings);
    let enabled: Vec<ModEntry> = state
        .mods()
        .list(game)?
        .into_iter()
        .filter(|entry| {
            let dir = mods_dir.join(&entry.folder);
            entry.enabled
                && !(settings.block_unknown_mods
                    && library::is_unknown(plugin, &dir, &library::read_source(&dir)))
                && (skipped.is_empty()
                    || !library::mod_type(&dir)
                        .is_some_and(|kind| skipped.contains(&kind.to_ascii_lowercase())))
        })
        .collect();
    let mut mods: Vec<DeployMod> = deploy_mods(state, game, &targets, enabled)?
        .into_iter()
        .map(|(_, item)| item)
        .collect();
    if policy == ConflictPolicy::First {
        // The plan lets later mods win; reversing makes the first one win.
        mods.reverse();
    }
    // Empty folders are pruned up to the deepest folder that holds every
    // target, so typed mods can deploy anywhere they are allowed to.
    let bases: Vec<PathBuf> = mods.iter().filter_map(|item| item.base.clone()).collect();
    let prune_root = library::common_ancestor(
        std::iter::once(target_root.as_path()).chain(bases.iter().map(PathBuf::as_path)),
    )
    .unwrap_or_else(|| target_root.clone());

    let plan = modwake_install::plan(&target_root, plugin.manifest.mods.layout, &mods)?;
    Ok(Planned { plan, prune_root })
}

/// Loaders whose enabled mods stay out of the deployment: the ones the
/// plugin knows that the instance in use does not run, when the game asks
/// to skip them. Empty otherwise.
fn skipped_loaders(
    plugin: &modwake_plugin::Plugin,
    settings: &modwake_storage::Settings,
) -> Vec<String> {
    if !settings.game(&plugin.manifest.game.id).skip_incompatible {
        return Vec::new();
    }
    let Some(instance) = crate::instances::active(plugin, settings) else {
        return Vec::new();
    };
    if instance.accepts.is_empty() {
        return Vec::new();
    }
    crate::instances::loaders(plugin)
        .into_iter()
        .filter(|loader| !instance.accepts.contains(loader))
        .collect()
}

/// Makes the game folder reflect the enabled mods, reporting progress as
/// `(done, total)`. Does nothing when the game has not been located yet.
pub fn deploy_game_with(
    state: &AppState,
    game: &GameId,
    progress: &mut dyn FnMut(usize, usize),
) -> CommandResult<DeployReport> {
    let plugin = &state.plugin(game)?;
    // Before reading the folder: the instance in use changes under this lock.
    let _guard = crate::state::lock(&state.deploy_lock);
    let settings = state.settings().clone();
    let Some(game_dir) = library::install_path(plugin, &settings) else {
        return Ok(DeployReport::default());
    };
    let targets = targets(state, game, &game_dir)?;
    if let Err(err) = ensure_files(plugin, &targets) {
        state.log(&format!("files the game needs were not created: {err}"));
    }
    let Planned { plan, prune_root } = plan_game(state, game, &game_dir)?;
    let previous = state.mods().deployed(game)?;
    let decisions = existing::Decisions::load(state, game);
    let (records, report) = modwake_install::apply_with(
        &modwake_install::ApplyOptions {
            mode: settings.link_mode,
            target_root: &prune_root,
            backups: Some(&state.dirs.replaced_dir(game)),
            existing: &|target| decisions.decide(target),
        },
        &previous,
        &plan,
        progress,
    );
    state.mods().set_deployed(game, &records)?;
    decisions.after(state, game, &plan)?;
    if report.linked > 0 || report.removed > 0 {
        clear_cache(plugin, &targets);
    }
    Ok(report)
}

/// Removes every link Modwake made in the game folder, before the game's
/// plugin is removed. The mods stay in the library.
pub fn undeploy_all(state: &AppState, game: &GameId) -> CommandResult<()> {
    crate::instances::undeploy_all_parked(state, game)?;
    let plugin = &state.plugin(game)?;
    let settings = state.settings().clone();
    let previous = state.mods().deployed(game)?;
    let Some(game_dir) = library::install_path(plugin, &settings).filter(|_| !previous.is_empty())
    else {
        return Ok(());
    };
    let _guard = crate::state::lock(&state.deploy_lock);
    let empty = modwake_install::plan(&game_dir, plugin.manifest.mods.layout, &[])?;
    let (records, _) =
        modwake_install::apply(settings.link_mode, &previous, &empty, &game_dir);
    state.mods().set_deployed(game, &records)?;
    Ok(())
}

pub fn deploy_game(state: &AppState, game: &GameId) -> CommandResult<DeployReport> {
    deploy_game_with(state, game, &mut |_, _| {})
}

/// Queues a deployment of the game, whatever the automatic setting says.
pub fn request_deploy(state: &AppState, game: &GameId) {
    state.deploys.push(game);
    state.emit_deploy_queue();
}

/// Queues a deployment when the user keeps automatic deployment on. The
/// result arrives later as a `deploy-finished` event.
pub fn auto_deploy(state: &AppState, game: &GameId) -> CommandResult<DeployReport> {
    if state.settings().auto_deploy {
        request_deploy(state, game);
    }
    Ok(DeployReport::default())
}

/// How far the game folder is from the enabled mods.
pub fn deploy_status(state: &AppState, game: &GameId) -> CommandResult<DeployStatus> {
    let plugin = &state.plugin(game)?;
    let running = state.deploys.is_busy(game);
    let Some(game_dir) = library::install_path(plugin, &state.settings()) else {
        return Ok(DeployStatus {
            pending: 0,
            running,
        });
    };
    let Planned { plan, .. } = plan_game(state, game, &game_dir)?;
    let previous = state.mods().deployed(game)?;
    let pending = modwake_install::pending_changes(&previous, &plan);
    Ok(DeployStatus {
        pending: u32::try_from(pending).unwrap_or(u32::MAX),
        running,
    })
}

/// Every pair of mods that share files, winners decided by the policy.
pub fn conflicts(state: &AppState, game: &GameId) -> CommandResult<ConflictReport> {
    let plugin = &state.plugin(game)?;
    let settings = state.settings().clone();
    let policy = library::conflict_policy(plugin, &settings);
    // Conflicts depend only on relative paths, so a stand-in root works when
    // the game was not located yet.
    let game_dir =
        library::install_path(plugin, &settings).unwrap_or_else(|| PathBuf::from("game"));
    let targets = targets(state, game, &game_dir)?;
    let target_root = library::mods_root(plugin, &targets)?;
    let layout = plugin.manifest.mods.layout;

    let entries = state.mods().list(game)?;
    let typed = deploy_mods(state, game, &targets, entries)?;
    let inputs: Vec<ConflictInput> = typed
        .iter()
        .map(|(entry, item)| ConflictInput {
            id: entry.id,
            base: item.target_base(&target_root, layout),
            dir: item.dir.clone(),
            route: item.route.clone(),
        })
        .collect();
    let enabled: HashSet<i64> = typed
        .iter()
        .filter(|(entry, _)| entry.enabled)
        .map(|(entry, _)| entry.id)
        .collect();

    let pairs = find_conflicts(&inputs, &game_dir, MAX_CONFLICT_FILES)?
        .into_iter()
        .map(|raw| {
            let (winner, loser) = if policy == ConflictPolicy::First {
                (raw.earlier, raw.later)
            } else {
                (raw.later, raw.earlier)
            };
            ConflictPair {
                winner,
                loser,
                active: enabled.contains(&winner) && enabled.contains(&loser),
                files: raw.files,
                file_count: raw.count,
            }
        })
        .collect();
    Ok(ConflictReport { policy, pairs })
}

/// Enables or disables many mods with one restore point and one deploy.
/// Under the `disable` policy, enabled mods that conflict with the newly
/// enabled ones are turned off.
pub fn set_enabled(
    state: &AppState,
    game: &GameId,
    ids: &[i64],
    enabled: bool,
) -> CommandResult<DeployReport> {
    state.ensure_idle(game)?;
    let allowed = if enabled {
        allowed(state, game, ids)?
    } else {
        ids.to_vec()
    };
    let ids = allowed.as_slice();
    let names = mod_names(state, game, ids)?;
    let label = match (enabled, names.as_slice()) {
        (true, [one]) => format!("Before enabling {one}"),
        (false, [one]) => format!("Before disabling {one}"),
        (true, _) => format!("Before enabling {} mods", names.len()),
        (false, _) => format!("Before disabling {} mods", names.len()),
    };
    record(state, game, &label)?;
    state.mods().set_enabled_many(ids, enabled)?;

    let mut disabled_names = Vec::new();
    let plugin = &state.plugin(game)?;
    let policy = library::conflict_policy(plugin, &state.settings());
    if enabled && policy == ConflictPolicy::Disable {
        let chosen: HashSet<i64> = ids.iter().copied().collect();
        let mut losers: Vec<i64> = Vec::new();
        for pair in conflicts(state, game)?.pairs.iter().filter(|p| p.active) {
            for (mine, other) in [(pair.winner, pair.loser), (pair.loser, pair.winner)] {
                if chosen.contains(&mine) && !chosen.contains(&other) && !losers.contains(&other) {
                    losers.push(other);
                }
            }
        }
        if !losers.is_empty() {
            disabled_names = mod_names(state, game, &losers)?;
            state.mods().set_enabled_many(&losers, false)?;
        }
    }

    let mut report = auto_deploy(state, game)?;
    report.disabled = disabled_names;
    Ok(report)
}

/// The mods that can be turned on. Fails when none can: they are unknown,
/// and the user does not allow those.
fn allowed(state: &AppState, game: &GameId, ids: &[i64]) -> CommandResult<Vec<i64>> {
    if !state.settings().block_unknown_mods {
        return Ok(ids.to_vec());
    }
    let plugin = &state.plugin(game)?;
    let mods_dir = state.dirs.mods_dir(game);
    let blocked: Vec<ModEntry> = state
        .mods()
        .list(game)?
        .into_iter()
        .filter(|entry| ids.contains(&entry.id))
        .filter(|entry| {
            let dir = mods_dir.join(&entry.folder);
            library::is_unknown(plugin, &dir, &library::read_source(&dir))
        })
        .collect();
    let allowed: Vec<i64> = ids
        .iter()
        .copied()
        .filter(|id| !blocked.iter().any(|entry| entry.id == *id))
        .collect();
    match blocked.first() {
        Some(first) if allowed.is_empty() => Err(CommandError::Message(format!(
            "{} is not a mod for this game, so it stays off. You can allow unknown mods in Settings › General.",
            first.name
        ))),
        _ => Ok(allowed),
    }
}

fn mod_names(state: &AppState, game: &GameId, ids: &[i64]) -> CommandResult<Vec<String>> {
    Ok(state
        .mods()
        .list(game)?
        .into_iter()
        .filter(|entry| ids.contains(&entry.id))
        .map(|entry| entry.name)
        .collect())
}

/// The full state of a game right now, plugin list included.
pub fn current_snapshot(state: &AppState, game: &GameId) -> CommandResult<Snapshot> {
    let mut snapshot = state.mods().snapshot(game)?;
    snapshot.plugins = loadorder::read_text(state, game);
    Ok(snapshot)
}

/// Saves a restore point before a change and returns it, so callers can add
/// trash entries once they move files away.
pub fn record(state: &AppState, game: &GameId, label: &str) -> CommandResult<(i64, Snapshot)> {
    let snapshot = current_snapshot(state, game)?;
    let id = state
        .mods()
        .add_restore_point(game, label, now(), &snapshot)?;
    let removed = state
        .mods()
        .prune_restore_points(game, KEEP_RESTORE_POINTS)?;
    let trash_root = state.dirs.trash_dir(game);
    for old in removed {
        for entry in old.trash {
            let path = PathBuf::from(&entry.path);
            if path.starts_with(&trash_root) && path.is_dir() {
                let _ = fs::remove_dir_all(&path);
                if let Some(parent) = path.parent() {
                    let _ = fs::remove_dir(parent);
                }
            }
        }
    }
    Ok((id, snapshot))
}

/// Moves a mod folder out of the library so a restore point can bring it
/// back, or deletes it when the user chose to delete mods permanently.
pub fn move_to_trash(
    state: &AppState,
    game: &GameId,
    folder: &str,
) -> CommandResult<Option<TrashEntry>> {
    let source = library::confined(&state.dirs.mods_dir(game), folder)?;
    if !source.is_dir() {
        return Ok(None);
    }
    existing::remember_links(state, game, &source)?;
    // Deleted for good: undo brings back the list, not these files.
    if state.settings().delete_permanently {
        fs::remove_dir_all(&source)?;
        return Ok(None);
    }
    let dest = library::confined(&state.dirs.trash_dir(game).join(state.unique_id()), folder)?;
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    if fs::rename(&source, &dest).is_err() {
        modwake_install::install_dir(&source, &dest)?;
        fs::remove_dir_all(&source)?;
    }
    Ok(Some(TrashEntry {
        folder: folder.to_owned(),
        path: dest.to_string_lossy().into_owned(),
    }))
}

/// Undoes changes back to a restore point: the point and every newer one are
/// walked back newest first and then dropped, like an undo stack. Undoing
/// does not add a point of its own, so the history never grows by undoing.
pub fn restore(state: &AppState, point: i64) -> CommandResult<(GameId, DeployReport)> {
    let game = state
        .mods()
        .restore_point(point)?
        .ok_or(CommandError::UnknownRestorePoint)?
        .0;
    state.ensure_idle(&game)?;
    let (_, snapshots) = state
        .mods()
        .take_restore_points_from(point)?
        .ok_or(CommandError::UnknownRestorePoint)?;
    let Some(target) = snapshots.last().cloned() else {
        return Err(CommandError::UnknownRestorePoint);
    };

    let mods_dir = state.dirs.mods_dir(&game);
    let trash_root = state.dirs.trash_dir(&game);
    // Newest first: each step brings back what its change removed.
    for snapshot in &snapshots {
        for entry in &snapshot.trash {
            let source = PathBuf::from(&entry.path);
            if !source.starts_with(&trash_root) || !source.is_dir() {
                continue;
            }
            let dest = library::confined(&mods_dir, &entry.folder)?;
            if dest.exists() {
                // A newer version installed after the point gives way.
                existing::remember_links(state, &game, &dest)?;
                let _ = fs::remove_dir_all(&dest);
            }
            fs::create_dir_all(&mods_dir)?;
            if fs::rename(&source, &dest).is_err() {
                modwake_install::install_dir(&source, &dest)?;
                let _ = fs::remove_dir_all(&source);
            }
            if let Some(parent) = source.parent() {
                let _ = fs::remove_dir(parent);
            }
        }
    }

    refresh_mods(state, &game)?;
    state.mods().apply_state(&game, &target.mods)?;
    if let Some(text) = &target.plugins {
        // A revoked permission only skips the plugin list, not the restore.
        let _ = loadorder::write_text(state, &game, text);
    }
    let report = auto_deploy(state, &game)?;
    Ok((game, report))
}

fn valid_profile_name(name: &str) -> CommandResult<String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_PROFILE_NAME
        || name.chars().any(char::is_control)
    {
        return Err(CommandError::InvalidProfileName);
    }
    Ok(name.to_owned())
}

/// `base`, or `base (2)`, `base (3)`... when a profile already has that name.
pub fn free_profile_name(state: &AppState, game: &GameId, base: &str) -> CommandResult<String> {
    let base: String = base
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_PROFILE_NAME - 5)
        .collect();
    let base = if base.is_empty() {
        "Profile".to_owned()
    } else {
        base
    };
    let mut name = base.clone();
    let mut count = 2;
    while state.mods().profile(game, &name)?.is_some() {
        name = format!("{base} ({count})");
        count += 1;
    }
    Ok(name)
}

/// Profiles of a game. The active one is created on first use.
pub fn profiles(state: &AppState, game: &GameId) -> CommandResult<Vec<ProfileInfo>> {
    let plugin = &state.plugin(game)?;
    let active = library::active_profile(&state.settings(), plugin);
    if state.mods().profile(game, &active)?.is_none() {
        let snapshot = current_snapshot(state, game)?;
        state.mods().save_profile(game, &active, &snapshot)?;
    }
    let live = state.mods().snapshot(game)?.enabled_count();
    let order = state
        .settings()
        .games
        .get(game)
        .map(|g| g.profile_order.clone())
        .unwrap_or_default();
    let mut list: Vec<ProfileInfo> = state
        .mods()
        .profiles(game)?
        .into_iter()
        .map(|(name, snapshot)| ProfileInfo {
            active: name == active,
            enabled_mods: if name == active {
                live
            } else {
                snapshot.enabled_count()
            },
            name,
        })
        .collect();
    // The user's order first; the rest keep the store's order (by name).
    list.sort_by_key(|profile| {
        order
            .iter()
            .position(|name| *name == profile.name)
            .unwrap_or(usize::MAX)
    });
    Ok(list)
}

/// Copies a profile under a new name. The profile in use is copied as it
/// is now, with unsaved changes.
pub fn duplicate_profile(
    state: &AppState,
    game: &GameId,
    from: &str,
    to: &str,
) -> CommandResult<()> {
    let to = valid_profile_name(to)?;
    profiles(state, game)?;
    if state.mods().profile(game, &to)?.is_some() {
        return Err(CommandError::ProfileExists(to));
    }
    let plugin = &state.plugin(game)?;
    let snapshot = if library::active_profile(&state.settings(), plugin) == from {
        current_snapshot(state, game)?
    } else {
        state
            .mods()
            .profile(game, from)?
            .ok_or_else(|| CommandError::UnknownProfile(from.to_owned()))?
    };
    state.mods().save_profile(game, &to, &snapshot)?;
    // The copy goes right after the original.
    let names: Vec<String> = profiles(state, game)?.into_iter().map(|p| p.name).collect();
    let mut settings = state.settings();
    let entry = settings.game_mut(game);
    let mut order: Vec<String> = names.into_iter().filter(|name| *name != to).collect();
    let at = order
        .iter()
        .position(|name| name == from)
        .map_or(order.len(), |i| i + 1);
    order.insert(at, to);
    entry.profile_order = order;
    state.persist_settings(&settings)?;
    Ok(())
}

/// Saves the order of the profiles. Unknown names are dropped.
pub fn set_profile_order(state: &AppState, game: &GameId, order: Vec<String>) -> CommandResult<()> {
    let known: Vec<String> = state
        .mods()
        .profiles(game)?
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let mut clean: Vec<String> = Vec::new();
    for name in order {
        if known.contains(&name) && !clean.contains(&name) {
            clean.push(name);
        }
    }
    let mut settings = state.settings();
    settings.game_mut(game).profile_order = clean;
    state.persist_settings(&settings)?;
    Ok(())
}

/// Creates a profile. A clone copies the current state; a new one starts
/// with every mod disabled.
pub fn create_profile(
    state: &AppState,
    game: &GameId,
    name: &str,
    clone: bool,
) -> CommandResult<()> {
    let name = valid_profile_name(name)?;
    profiles(state, game)?;
    if state.mods().profile(game, &name)?.is_some() {
        return Err(CommandError::ProfileExists(name));
    }
    let mut snapshot = current_snapshot(state, game)?;
    if !clone {
        for item in &mut snapshot.mods {
            item.enabled = false;
        }
        snapshot.plugins = None;
    }
    state.mods().save_profile(game, &name, &snapshot)?;
    Ok(())
}

pub fn switch_profile(state: &AppState, game: &GameId, name: &str) -> CommandResult<DeployReport> {
    state.ensure_idle(game)?;
    let plugin = &state.plugin(game)?;
    let active = library::active_profile(&state.settings(), plugin);
    if active == name {
        return Ok(DeployReport::default());
    }
    let target = state
        .mods()
        .profile(game, name)?
        .ok_or_else(|| CommandError::UnknownProfile(name.to_owned()))?;

    record(state, game, &format!("Before switching to profile {name}"))?;
    let current = current_snapshot(state, game)?;
    state.mods().save_profile(game, &active, &current)?;

    state.mods().apply_state(game, &target.mods)?;
    if let Some(text) = &target.plugins {
        let _ = loadorder::write_text(state, game, text);
    }
    {
        let mut settings = state.settings();
        let instance = crate::instances::active_id(&settings, game);
        let entry = settings.game_mut(game);
        entry.active_profile = Some(name.to_owned());
        // The instance in use remembers the profile it was left with.
        entry.instance_profiles.insert(instance, name.to_owned());
        state.persist_settings(&settings)?;
    }
    request_deploy(state, game);
    Ok(DeployReport::default())
}

pub fn rename_profile(state: &AppState, game: &GameId, from: &str, to: &str) -> CommandResult<()> {
    let to = valid_profile_name(to)?;
    if from == to {
        return Ok(());
    }
    if state.mods().profile(game, &to)?.is_some() {
        return Err(CommandError::ProfileExists(to));
    }
    if !state.mods().rename_profile(game, from, &to)? {
        return Err(CommandError::UnknownProfile(from.to_owned()));
    }
    let plugin = &state.plugin(game)?;
    let mut settings = state.settings();
    let active = library::active_profile(&settings, plugin) == from;
    let instance = crate::instances::active_id(&settings, game);
    let entry = settings.game_mut(game);
    // Other instances may have a profile of their own with the same name.
    if let Some(profile) = entry.instance_profiles.get_mut(&instance) {
        if profile == from {
            *profile = to.clone();
        }
    }
    for profile in entry.profile_order.iter_mut() {
        if profile == from {
            *profile = to.clone();
        }
    }
    if active {
        entry.active_profile = Some(to);
    }
    state.persist_settings(&settings)?;
    Ok(())
}

pub fn delete_profile(state: &AppState, game: &GameId, name: &str) -> CommandResult<()> {
    let plugin = &state.plugin(game)?;
    if library::active_profile(&state.settings(), plugin) == name {
        return Err(CommandError::ActiveProfile);
    }
    state.mods().delete_profile(game, name)?;
    let mut settings = state.settings();
    let entry = settings.game_mut(game);
    if entry.profile_order.iter().any(|profile| profile == name) {
        entry.profile_order.retain(|profile| profile != name);
        state.persist_settings(&settings)?;
    }
    Ok(())
}

/// Original values of INI keys changed by tweaks, by tweak index.
#[derive(Debug, Default, Serialize, Deserialize)]
struct IniBackup {
    tweaks: BTreeMap<String, IniBackupEntry>,
}

#[derive(Debug, Serialize, Deserialize)]
struct IniBackupEntry {
    file: String,
    section: String,
    original: BTreeMap<String, Option<String>>,
}

fn load_ini_backup(state: &AppState, game: &GameId) -> IniBackup {
    fs::read_to_string(state.dirs.ini_backup_file(game))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_ini_backup(state: &AppState, game: &GameId, backup: &IniBackup) -> CommandResult<()> {
    let path = state.dirs.ini_backup_file(game);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(backup)
        .map_err(|err| CommandError::Internal(err.to_string()))?;
    fs::write(path, json)?;
    Ok(())
}

pub fn applied_ini_tweaks(state: &AppState, game: &GameId) -> HashSet<usize> {
    load_ini_backup(state, game)
        .tweaks
        .keys()
        .filter_map(|key| key.parse().ok())
        .collect()
}

/// Applies or reverts an INI tweak. The original values are kept so turning
/// the tweak off restores exactly what was there.
pub fn set_ini_tweak(
    state: &AppState,
    game: &GameId,
    index: usize,
    applied: bool,
) -> CommandResult<()> {
    let plugin = &state.plugin(game)?;
    let tweak = plugin
        .manifest
        .ini
        .get(index)
        .ok_or(CommandError::UnknownTweak)?;
    let mut backup = load_ini_backup(state, game);
    let key = index.to_string();

    if !applied {
        if let Some(entry) = backup.tweaks.remove(&key) {
            ini::write_values(Path::new(&entry.file), &entry.section, &entry.original)?;
            save_ini_backup(state, game, &backup)?;
        }
        return Ok(());
    }
    if backup.tweaks.contains_key(&key) {
        return Ok(());
    }

    let settings = state.settings().clone();
    let feature = library::feature_ini(index);
    if !library::permitted(&settings, game, &feature) {
        return Err(CommandError::PermissionRevoked(feature));
    }
    let game_dir = library::install_path(plugin, &settings);
    let vars = PathVars::for_plugin(plugin, game_dir.as_deref(), &state.dirs.profile_dir(game));
    let path = vars
        .expand(&tweak.file)
        .ok_or_else(|| CommandError::UnsafePath(tweak.file.clone()))?;
    let keys: Vec<String> = tweak.set.keys().cloned().collect();
    let original = ini::read_values(&path, &tweak.section, &keys)?;
    let values: BTreeMap<String, Option<String>> = tweak
        .set
        .iter()
        .map(|(k, v)| (k.clone(), Some(v.clone())))
        .collect();
    ini::write_values(&path, &tweak.section, &values)?;
    backup.tweaks.insert(
        key,
        IniBackupEntry {
            file: path.to_string_lossy().into_owned(),
            section: tweak.section.clone(),
            original,
        },
    );
    save_ini_backup(state, game, &backup)
}

/// Writes the INI tweaks that are on again when the game changed them back,
/// as The Sims 4 does after every update. The original values stay as saved.
pub fn refresh_ini_tweaks(state: &AppState, game: &GameId) -> CommandResult<()> {
    let plugin = &state.plugin(game)?;
    let settings = state.settings().clone();
    for (key, entry) in load_ini_backup(state, game).tweaks {
        let Some((index, tweak)) = key
            .parse::<usize>()
            .ok()
            .and_then(|index| Some((index, plugin.manifest.ini.get(index)?)))
        else {
            continue;
        };
        let path = Path::new(&entry.file);
        let allowed = library::permitted(&settings, game, &library::feature_ini(index));
        if !allowed || entry.section != tweak.section || !path.is_file() {
            continue;
        }
        let wanted: BTreeMap<String, Option<String>> = tweak
            .set
            .iter()
            .map(|(k, v)| (k.clone(), Some(v.clone())))
            .collect();
        let keys: Vec<String> = tweak.set.keys().cloned().collect();
        if ini::read_values(path, &tweak.section, &keys)? != wanted {
            ini::write_values(path, &tweak.section, &wanted)?;
        }
    }
    Ok(())
}

/// Problems worth knowing about before starting the game: the plugin's
/// `on_before_launch` checks plus missing game files.
pub fn launch_issues(state: &AppState, game: &GameId) -> CommandResult<Vec<LaunchIssue>> {
    let plugin = &state.plugin(game)?;
    let settings = state.settings().clone();
    let mut issues = Vec::new();
    let Some(game_dir) = library::install_path(plugin, &settings) else {
        issues.push(LaunchIssue {
            severity: IssueSeverity::Error,
            message: "Locate the game folder in Manage game first.".to_owned(),
        });
        return Ok(issues);
    };
    if let modwake_core::GameStatus::MissingFiles { files } =
        library::status(plugin, Some(&game_dir))
    {
        issues.push(LaunchIssue {
            severity: IssueSeverity::Error,
            message: format!("The game folder is missing {}.", files.join(", ")),
        });
    }

    let denied = settings.denied(game);
    let vars = PathVars::for_plugin(plugin, Some(&game_dir), &state.dirs.profile_dir(game));
    for step in &plugin.manifest.events.on_before_launch {
        match step {
            EventStep::Action { action } if action == "check_plugins" => {
                issues.extend(loadorder::check(state, game));
            }
            EventStep::Action { action } => issues.push(LaunchIssue {
                severity: IssueSeverity::Warning,
                message: format!("Unknown check {action:?} in the plugin."),
            }),
            EventStep::Script { script } => {
                match plugin.run_check(script, &game_dir, &vars.pairs(), &denied) {
                    Ok(warnings) => {
                        issues.extend(warnings.into_iter().map(|message| LaunchIssue {
                            severity: IssueSeverity::Warning,
                            message,
                        }))
                    }
                    Err(err) => issues.push(LaunchIssue {
                        severity: IssueSeverity::Warning,
                        message: format!("The check {script:?} failed: {err}"),
                    }),
                }
            }
        }
    }
    Ok(issues)
}

/// Names Modwake already put in a folder: the first path part of every file
/// it deployed below `root`, lowercase.
fn deployed_names(state: &AppState, game: &GameId, root: &Path) -> HashSet<String> {
    state
        .mods()
        .deployed(game)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|record| {
            let rest = record.target.strip_prefix(root).ok()?;
            let first = rest.components().next()?;
            Some(first.as_os_str().to_string_lossy().to_ascii_lowercase())
        })
        .collect()
}

fn ignored(plugin: &modwake_plugin::Plugin, name: &str) -> bool {
    plugin.manifest.mods.ignore.iter().any(|glob| {
        regex::Regex::new(&modwake_plugin::glob_to_regex(glob)).is_ok_and(|re| re.is_match(name))
    })
}

fn has_accepted_extension(plugin: &modwake_plugin::Plugin, name: &str) -> bool {
    let accepted = library::accepted_extensions(plugin);
    name.rsplit_once('.')
        .is_some_and(|(_, ext)| accepted.contains(&ext.to_ascii_lowercase()))
}

/// Mods in the game's own mods folder that Modwake does not manage, such as
/// those installed before Modwake. Folders count when each mod keeps its
/// folder (`layout = "folder"`); loose files count when their type is one
/// the plugin installs.
pub fn scan_external(state: &AppState, game: &GameId) -> CommandResult<Vec<ExternalMod>> {
    let plugin = &state.plugin(game)?;
    let settings = state.settings().clone();
    let game_dir =
        library::install_path(plugin, &settings).ok_or(CommandError::GameNotInstalled)?;
    let targets = targets(state, game, &game_dir)?;
    let root = library::mods_root(plugin, &targets)?;
    let owned = deployed_names(state, game, &root);
    let folder_layout = plugin.manifest.mods.layout == Layout::Folder;
    let profile_dir = state.dirs.profile_dir(game);
    let denied = settings.denied(game);

    let Ok(entries) = fs::read_dir(&root) else {
        return Ok(Vec::new());
    };
    let mut found: Vec<ExternalMod> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.')
            || owned.contains(&name.to_ascii_lowercase())
            || ignored(plugin, &name)
        {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if kind.is_dir() && folder_layout {
            let metadata = plugin
                .read_mod_metadata(&game_dir, &profile_dir, &path, &denied)
                .unwrap_or_default();
            found.push(ExternalMod {
                size_bytes: library::dir_size(&path),
                title: metadata.name,
                version: metadata.version,
                author: metadata.author,
                icon: None,
                workshop: false,
                name,
                dir: true,
            });
        } else if kind.is_file() && has_accepted_extension(plugin, &name) {
            found.push(ExternalMod {
                size_bytes: entry.metadata().map(|m| m.len()).unwrap_or_default(),
                title: None,
                version: None,
                author: None,
                icon: None,
                workshop: false,
                name,
                dir: false,
            });
        }
    }
    found.sort_by_key(|item| item.name.to_ascii_lowercase());
    Ok(found)
}

/// Moves mods found by [`scan_external`] into the library, enables them and
/// deploys them back to where they were. The originals are deleted only after
/// they are copied.
pub fn import_external(state: &AppState, game: &GameId, names: &[String]) -> CommandResult<u32> {
    state.ensure_idle(game)?;
    let plugin = &state.plugin(game)?;
    let settings = state.settings().clone();
    let game_dir =
        library::install_path(plugin, &settings).ok_or(CommandError::GameNotInstalled)?;
    let targets = targets(state, game, &game_dir)?;
    let root = library::mods_root(plugin, &targets)?;
    let candidates = scan_external(state, game)?;
    let mods_dir = state.dirs.mods_dir(game);
    fs::create_dir_all(&mods_dir)?;

    let label = match names {
        [one] => format!("Before importing {one}"),
        many => format!("Before importing {} mods", many.len()),
    };
    record(state, game, &label)?;

    let mut folders: Vec<String> = Vec::new();
    for item in candidates.iter().filter(|item| names.contains(&item.name)) {
        let source = library::confined(&root, &item.name)?;
        let stem = if item.dir {
            item.name.clone()
        } else {
            Path::new(&item.name)
                .file_stem()
                .map_or_else(|| item.name.clone(), |s| s.to_string_lossy().into_owned())
        };
        let dest = unique_dir(&mods_dir, &modwake_install::sanitize_name(&stem));
        let copied = if item.dir {
            modwake_install::install_dir(&source, &dest)
        } else {
            modwake_install::install_file(&source, &dest)
        };
        if let Err(err) = copied {
            let _ = fs::remove_dir_all(&dest);
            return Err(err.into());
        }
        if !item.dir {
            crate::commands::mods::classify(plugin, &dest)?;
        }
        let removed = if item.dir {
            fs::remove_dir_all(&source)
        } else {
            fs::remove_file(&source)
        };
        if let Err(err) = removed {
            let _ = fs::remove_dir_all(&dest);
            return Err(err.into());
        }
        if let Some(folder) = dest.file_name() {
            folders.push(folder.to_string_lossy().into_owned());
        }
    }

    crate::workshop::learn(state, game);
    let entries = refresh_mods(state, game)?;
    let ids: Vec<i64> = entries
        .iter()
        .filter(|entry| folders.contains(&entry.folder))
        .map(|entry| entry.id)
        .collect();
    state.mods().set_enabled_many(&ids, true)?;
    // The files were taken out of the game folder, so they go back now.
    request_deploy(state, game);
    Ok(u32::try_from(ids.len()).unwrap_or(u32::MAX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_names_are_checked() {
        assert_eq!(valid_profile_name("  Survival ").unwrap(), "Survival");
        assert!(valid_profile_name("").is_err());
        assert!(valid_profile_name("a\nb").is_err());
        assert!(valid_profile_name(&"x".repeat(49)).is_err());
    }
}
