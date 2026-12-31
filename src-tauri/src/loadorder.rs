//! The plugin load order of Bethesda style games, read from the data folder
//! and the plugin list file. Separate from the mod priority.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

use modwake_core::{GameId, IssueSeverity, LaunchIssue, LoadOrder, PluginFile, SortSuggestion};
use modwake_loadorder::{
    read_header, read_plugins_txt, suggest_order, write_plugins_txt, ListEntry, SortInput,
};
use modwake_plugin::{Plugin, PluginProvider, PluginSortSection, PluginsSection};

use crate::{
    error::{CommandError, CommandResult},
    library::{self, PathVars, FEATURE_PLUGINS},
    state::AppState,
};

pub(crate) struct Context<'a> {
    pub section: &'a PluginsSection,
    pub data_dir: PathBuf,
    pub list_file: Option<PathBuf>,
    pub permitted: bool,
    /// Plugins the game always loads, in order.
    implicit: Vec<String>,
}

pub(crate) fn context<'a>(state: &AppState, plugin: &'a Plugin) -> CommandResult<Context<'a>> {
    let section = plugin
        .manifest
        .plugins
        .as_ref()
        .ok_or(CommandError::NoPluginList)?;
    let settings = state.settings().clone();
    let game = &plugin.manifest.game.id;
    let game_dir =
        library::install_path(plugin, &settings).ok_or(CommandError::GameNotInstalled)?;
    let vars = PathVars::for_plugin(plugin, Some(&game_dir), &state.dirs.profile_dir(game));
    // The game makes this folder the first time it runs; Modwake may be first.
    let list_file = vars.expand(&section.list_file).or_else(|| {
        PathVars::expected(plugin, &settings, &game_dir, &state.dirs.profile_dir(game))
            .expand(&section.list_file)
    });
    let folder = section
        .data_dir
        .as_deref()
        .unwrap_or(&plugin.manifest.mods.directory);
    let data_dir = if folder.starts_with('{') {
        vars.expand(folder)
            .ok_or_else(|| CommandError::UnsafePath(folder.to_owned()))?
    } else {
        library::confined(&game_dir, folder)?
    };
    let mut implicit = section.implicit.clone();
    if let Some(path) = section
        .implicit_file
        .as_deref()
        .and_then(|file| vars.expand(file))
        .filter(|path| path.starts_with(&game_dir))
    {
        for name in fs::read_to_string(path).unwrap_or_default().lines() {
            let name = name.trim();
            if !name.is_empty() && !implicit.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                implicit.push(name.to_owned());
            }
        }
    }
    Ok(Context {
        section,
        data_dir,
        list_file,
        permitted: library::permitted(&settings, game, FEATURE_PLUGINS),
        implicit,
    })
}

pub(crate) fn has_extension(name: &str, extensions: &[String]) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        extensions
            .iter()
            .any(|allowed| allowed.trim_start_matches('.').eq_ignore_ascii_case(ext))
    })
}

/// Plugin file name (lowercase) to the name of the mod that deployed it.
pub(crate) fn providers(state: &AppState, game: &GameId, data_dir: &Path) -> HashMap<String, String> {
    let mods_dir = state.dirs.mods_dir(game);
    let store = state.mods();
    let names: HashMap<String, String> = store
        .list(game)
        .unwrap_or_default()
        .into_iter()
        .map(|entry| (entry.folder, entry.name))
        .collect();
    store
        .deployed(game)
        .unwrap_or_default()
        .into_iter()
        .filter(|record| record.target.parent() == Some(data_dir))
        .filter_map(|record| {
            let file = record
                .target
                .file_name()?
                .to_string_lossy()
                .to_ascii_lowercase();
            let folder = record
                .source
                .strip_prefix(&mods_dir)
                .ok()?
                .components()
                .next()?
                .as_os_str()
                .to_string_lossy()
                .into_owned();
            Some((file, names.get(&folder).cloned().unwrap_or(folder)))
        })
        .collect()
}

pub fn read(state: &AppState, game: &GameId) -> CommandResult<LoadOrder> {
    let plugin = &state.plugin(game)?;
    let ctx = context(state, plugin)?;
    if ctx.section.provider == PluginProvider::Larian {
        return crate::larian::read(state, game, &ctx);
    }
    let section = ctx.section;

    let listed = match (&ctx.list_file, ctx.permitted) {
        (Some(path), true) => read_plugins_txt(path, &section.active_prefix)?,
        _ => Vec::new(),
    };
    let mut files: Vec<String> = fs::read_dir(&ctx.data_dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .filter(|name| has_extension(name, &section.extensions))
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_key(|name| name.to_ascii_lowercase());
    let present: HashMap<String, String> = files
        .iter()
        .map(|name| (name.to_ascii_lowercase(), name.clone()))
        .collect();

    // Implicit plugins first, then the list order, then files the list does not know.
    let mut order: Vec<(String, bool, bool)> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for name in &ctx.implicit {
        if let Some(real) = present.get(&name.to_ascii_lowercase()) {
            if seen.insert(real.to_ascii_lowercase()) {
                order.push((real.clone(), true, true));
            }
        }
    }
    for entry in &listed {
        if let Some(real) = present.get(&entry.name.to_ascii_lowercase()) {
            if seen.insert(real.to_ascii_lowercase()) {
                order.push((real.clone(), entry.active, false));
            }
        }
    }
    for name in &files {
        if seen.insert(name.to_ascii_lowercase()) {
            order.push((name.clone(), false, false));
        }
    }

    let providers = providers(state, game, &ctx.data_dir);
    let active: HashSet<String> = order
        .iter()
        .filter(|(_, active, _)| *active)
        .map(|(name, _, _)| name.to_ascii_lowercase())
        .collect();

    let mut plugins = Vec::with_capacity(order.len());
    let (mut full_count, mut light_count) = (0u32, 0u32);
    for (name, is_active, implicit) in order {
        let header = read_header(&ctx.data_dir.join(&name)).unwrap_or_default();
        let ext_master = name.to_ascii_lowercase().ends_with(".esm");
        let missing_masters = if section.check_masters && is_active {
            header
                .masters
                .iter()
                .filter(|master| !active.contains(&master.to_ascii_lowercase()))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        if is_active {
            if header.light {
                light_count += 1;
            } else {
                full_count += 1;
            }
        }
        plugins.push(PluginFile {
            provider: providers.get(&name.to_ascii_lowercase()).cloned(),
            name,
            active: is_active,
            master: header.master || ext_master,
            light: header.light,
            implicit,
            masters: header.masters,
            missing_masters,
        });
    }

    Ok(LoadOrder {
        plugins,
        full_count,
        light_count,
        max_full: section.max_full,
        max_light: section.max_light,
        writable: ctx.permitted && ctx.list_file.is_some(),
        list_file: ctx.list_file.map(|p| p.to_string_lossy().into_owned()),
    })
}

/// Saves a new order. `entries` lists plugin names with their active flag;
/// implicit plugins are left out of the file because the game adds them.
pub fn write(state: &AppState, game: &GameId, entries: &[(String, bool)]) -> CommandResult<()> {
    let plugin = &state.plugin(game)?;
    let ctx = context(state, plugin)?;
    if !ctx.permitted {
        return Err(CommandError::PermissionRevoked(FEATURE_PLUGINS.to_owned()));
    }
    if ctx.section.provider == PluginProvider::Larian {
        return crate::larian::write(state, game, &ctx, entries);
    }
    let path = ctx.list_file.ok_or(CommandError::NoPluginList)?;
    let implicit: HashSet<String> = ctx
        .implicit
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let list: Vec<ListEntry> = entries
        .iter()
        .filter(|(name, _)| !implicit.contains(&name.to_ascii_lowercase()))
        .filter(|(name, _)| {
            has_extension(name, &ctx.section.extensions) && !name.contains(['/', '\\'])
        })
        .map(|(name, active)| ListEntry {
            name: name.clone(),
            active: *active,
        })
        .collect();
    write_plugins_txt(&path, &ctx.section.active_prefix, &list)?;
    Ok(())
}

/// The order proposed by the plugin's sorter. With `provider = "loot"` it is
/// libloot with LOOT's masterlist; when that fails, the built-in sorter is
/// used and the reason is reported.
pub fn suggest(state: &AppState, game: &GameId) -> CommandResult<SortSuggestion> {
    let plugin = &state.plugin(game)?;
    let sort = plugin
        .manifest
        .plugins
        .as_ref()
        .and_then(|p| p.sort.as_ref());
    let mut note = None;
    if let Some(sort) = sort.filter(|sort| sort.provider.eq_ignore_ascii_case("loot")) {
        match loot_order(state, game, plugin, sort) {
            Ok(order) => {
                return Ok(SortSuggestion {
                    order,
                    sorter: "LOOT".into(),
                    note: None,
                })
            }
            Err(err) => {
                eprintln!("LOOT sort failed: {err}");
                note = Some(format!(
                    "{} The basic sorter was used instead.",
                    err.user_message()
                ));
            }
        }
    }
    Ok(SortSuggestion {
        order: builtin_order(state, game)?,
        sorter: "Modwake".into(),
        note,
    })
}

/// Sorts the current plugins with libloot. Nothing is written.
fn loot_order(
    state: &AppState,
    game: &GameId,
    plugin: &Plugin,
    sort: &PluginSortSection,
) -> CommandResult<Vec<String>> {
    let ctx = context(state, plugin)?;
    if !ctx.permitted {
        return Err(CommandError::PermissionRevoked(FEATURE_PLUGINS.to_owned()));
    }
    let list_file = ctx.list_file.clone().ok_or(CommandError::NoPluginList)?;
    let game_dir =
        library::install_path(plugin, &state.settings()).ok_or(CommandError::GameNotInstalled)?;
    let names: Vec<String> = read(state, game)?
        .plugins
        .into_iter()
        .map(|p| p.name)
        .collect();
    let sorted = crate::loot::sort(
        state,
        game,
        plugin,
        sort,
        &game_dir,
        &ctx.data_dir,
        &list_file,
        &names,
    )?;

    let current = read(state, game)?;
    let mut order: Vec<String> = current
        .plugins
        .iter()
        .filter(|p| p.implicit)
        .map(|p| p.name.clone())
        .collect();
    let present: HashMap<String, String> = current
        .plugins
        .iter()
        .map(|p| (p.name.to_ascii_lowercase(), p.name.clone()))
        .collect();
    let mut seen: HashSet<String> = order.iter().map(|n| n.to_ascii_lowercase()).collect();
    for name in sorted {
        if let Some(real) = present.get(&name.to_ascii_lowercase()) {
            if seen.insert(real.to_ascii_lowercase()) {
                order.push(real.clone());
            }
        }
    }
    for p in current.plugins {
        if seen.insert(p.name.to_ascii_lowercase()) {
            order.push(p.name);
        }
    }
    Ok(order)
}

/// Runs after every deployment: activates the plugins of newly deployed
/// mods and sorts the list, when the user turned those options on.
pub fn after_deploy(state: &AppState, game: &GameId) {
    let Ok(plugin) = state.plugin(game) else {
        return;
    };
    if plugin.manifest.plugins.is_none() {
        return;
    }
    crate::larian::sync(state, game);
    let options = state.settings().game(game);
    if options.auto_enable_plugins {
        if let Err(err) = activate_new(state, game, &plugin) {
            eprintln!("activating new plugins failed: {err}");
        }
    }
    if options.auto_sort_plugins {
        let sorted = suggest(state, game).and_then(|suggestion| {
            let order = read(state, game)?;
            let active: HashSet<String> = order
                .plugins
                .iter()
                .filter(|p| p.active)
                .map(|p| p.name.clone())
                .collect();
            let entries: Vec<(String, bool)> = suggestion
                .order
                .into_iter()
                .map(|name| {
                    let on = active.contains(&name);
                    (name, on)
                })
                .collect();
            write(state, game, &entries)
        });
        if let Err(err) = sorted {
            eprintln!("sorting plugins after deploy failed: {err}");
        }
    }
}

/// Plugins deployed by a mod that the list does not mention yet become active.
/// Plugins the user turned off are listed, so they stay off.
fn activate_new(state: &AppState, game: &GameId, plugin: &Plugin) -> CommandResult<()> {
    let ctx = context(state, plugin)?;
    // BG3 lists only the active mods; `larian::sync` turns new ones on.
    if !ctx.permitted || ctx.section.provider == PluginProvider::Larian {
        return Ok(());
    }
    let listed: HashSet<String> = match &ctx.list_file {
        Some(path) => read_plugins_txt(path, &ctx.section.active_prefix)?
            .into_iter()
            .map(|entry| entry.name.to_ascii_lowercase())
            .collect(),
        None => return Ok(()),
    };
    let order = read(state, game)?;
    let mut changed = false;
    let entries: Vec<(String, bool)> = order
        .plugins
        .into_iter()
        .map(|p| {
            let fresh = !p.implicit
                && p.provider.is_some()
                && !listed.contains(&p.name.to_ascii_lowercase());
            changed |= fresh && !p.active;
            let active = p.active || fresh;
            (p.name, active)
        })
        .collect();
    if changed {
        write(state, game, &entries)?;
    }
    Ok(())
}

/// The basic sorter: masters first, dependencies before dependents.
fn builtin_order(state: &AppState, game: &GameId) -> CommandResult<Vec<String>> {
    let order = read(state, game)?;
    let (implicit, rest): (Vec<PluginFile>, Vec<PluginFile>) =
        order.plugins.into_iter().partition(|p| p.implicit);
    let inputs: Vec<SortInput> = rest
        .iter()
        .map(|p| SortInput {
            name: p.name.clone(),
            master: p.master,
            masters: p.masters.clone(),
        })
        .collect();
    Ok(implicit
        .into_iter()
        .map(|p| p.name)
        .chain(suggest_order(&inputs))
        .collect())
}

/// The raw list file, for restore points and profiles. `None` when the game
/// has no list, the permission was revoked, or the file does not exist.
pub fn read_text(state: &AppState, game: &GameId) -> Option<String> {
    let plugin = state.plugin(game).ok()?;
    let ctx = context(state, &plugin).ok()?;
    if !ctx.permitted {
        return None;
    }
    fs::read_to_string(ctx.list_file?).ok()
}

pub fn write_text(state: &AppState, game: &GameId, text: &str) -> CommandResult<()> {
    let plugin = &state.plugin(game)?;
    let ctx = context(state, plugin)?;
    if !ctx.permitted {
        return Err(CommandError::PermissionRevoked(FEATURE_PLUGINS.to_owned()));
    }
    let path = ctx.list_file.ok_or(CommandError::NoPluginList)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, text)?;
    Ok(())
}

/// Active plugin names in lowercase, for FOMOD file checks.
pub fn active_names(state: &AppState, game: &GameId) -> Option<Vec<String>> {
    let order = read(state, game).ok()?;
    Some(
        order
            .plugins
            .into_iter()
            .filter(|p| p.active)
            .map(|p| p.name.to_ascii_lowercase())
            .collect(),
    )
}

/// The built-in `check_plugins` action: missing masters and limits.
pub fn check(state: &AppState, game: &GameId) -> Vec<LaunchIssue> {
    let order = match read(state, game) {
        Ok(order) => order,
        Err(CommandError::NoPluginList) => return Vec::new(),
        Err(err) => {
            return vec![LaunchIssue {
                severity: IssueSeverity::Warning,
                message: format!("The plugin list could not be read: {err}"),
            }]
        }
    };
    let mut issues = Vec::new();
    for plugin in order
        .plugins
        .iter()
        .filter(|p| !p.missing_masters.is_empty())
    {
        issues.push(LaunchIssue {
            severity: IssueSeverity::Error,
            message: format!(
                "{} needs {}, which is missing or inactive.",
                plugin.name,
                plugin.missing_masters.join(", ")
            ),
        });
    }
    if let Some(max) = order.max_full.filter(|max| order.full_count > *max) {
        issues.push(LaunchIssue {
            severity: IssueSeverity::Error,
            message: format!(
                "{} full plugins are active; the game loads at most {max}.",
                order.full_count
            ),
        });
    }
    if let Some(max) = order.max_light.filter(|max| order.light_count > *max) {
        issues.push(LaunchIssue {
            severity: IssueSeverity::Error,
            message: format!(
                "{} light plugins are active; the game loads at most {max}.",
                order.light_count
            ),
        });
    }
    let mut seen_regular = false;
    for plugin in order.plugins.iter().filter(|p| p.active) {
        if !plugin.master {
            seen_regular = true;
        } else if seen_regular {
            issues.push(LaunchIssue {
                severity: IssueSeverity::Warning,
                message: format!(
                    "{} is a master but loads after regular plugins. Try Sort.",
                    plugin.name
                ),
            });
        }
    }
    issues
}
