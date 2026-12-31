//! The mods of Baldur's Gate 3: every `.pak` in its Mods folder, turned on
//! and ordered by `modsettings.lsx`. The file only names active mods, so
//! Modwake remembers which ones it has seen to tell new from turned off.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::SystemTime,
};

use modwake_core::{GameId, LoadOrder, PluginFile};
use modwake_loadorder::larian::{read_pak, read_settings, write_settings, Module, PakMeta};
use modwake_plugin::PluginProvider;

use crate::{
    error::{CommandError, CommandResult},
    loadorder::{context, has_extension, providers, Context},
    state::{lock, AppState},
};

type Stamp = (u64, Option<SystemTime>);

/// Packages already read, by path. Reading one means unpacking its file list.
static PAKS: Mutex<Option<HashMap<PathBuf, (Stamp, Option<PakMeta>)>>> = Mutex::new(None);

struct Pak {
    file: String,
    /// `None`: the game loads it without listing it.
    meta: Option<PakMeta>,
}

fn meta_of(path: &Path) -> Option<PakMeta> {
    let stat = fs::metadata(path).ok()?;
    let stamp = (stat.len(), stat.modified().ok());
    if let Some((seen, meta)) = lock(&PAKS).get_or_insert_with(HashMap::new).get(path) {
        if *seen == stamp {
            return meta.clone();
        }
    }
    let meta = read_pak(path).unwrap_or_else(|err| {
        eprintln!("{} could not be read: {err}", path.display());
        None
    });
    lock(&PAKS)
        .get_or_insert_with(HashMap::new)
        .insert(path.to_path_buf(), (stamp, meta.clone()));
    meta
}

fn paks(ctx: &Context) -> Vec<Pak> {
    let mut files: Vec<String> = fs::read_dir(&ctx.data_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| has_extension(name, &ctx.section.extensions))
        .collect();
    files.sort_by_key(|name| name.to_ascii_lowercase());
    files
        .into_iter()
        .map(|file| Pak {
            meta: meta_of(&ctx.data_dir.join(&file)),
            file,
        })
        .collect()
}

fn listed(ctx: &Context) -> CommandResult<Vec<Module>> {
    match (&ctx.list_file, ctx.permitted) {
        (Some(path), true) => Ok(read_settings(path)?),
        _ => Ok(Vec::new()),
    }
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

pub fn read(state: &AppState, game: &GameId, ctx: &Context) -> CommandResult<LoadOrder> {
    let listed = listed(ctx)?;
    let mut paks = paks(ctx);
    let place = |pak: &Pak| match &pak.meta {
        None => 0,
        Some(meta) => listed
            .iter()
            .position(|m| same(&m.uuid, &meta.module.uuid))
            .map_or(usize::MAX, |index| index + 1),
    };
    paks.sort_by_key(place);
    let providers = providers(state, game, &ctx.data_dir);
    let file_of = |uuid: &str| {
        paks.iter()
            .find(|pak| pak.meta.as_ref().is_some_and(|m| same(&m.module.uuid, uuid)))
            .map(|pak| pak.file.clone())
    };
    let is_on = |uuid: &str| listed.iter().any(|m| same(&m.uuid, uuid));
    let plugins: Vec<PluginFile> = paks
        .iter()
        .map(|pak| {
            let needs = pak
                .meta
                .as_ref()
                .map(|meta| meta.dependencies.as_slice())
                .unwrap_or_default();
            let active = pak.meta.as_ref().is_none_or(|m| is_on(&m.module.uuid));
            let label = |m: &Module| file_of(&m.uuid).unwrap_or_else(|| m.name.clone());
            PluginFile {
                provider: providers.get(&pak.file.to_ascii_lowercase()).cloned(),
                name: pak.file.clone(),
                active,
                master: false,
                light: false,
                implicit: pak.meta.is_none(),
                masters: needs.iter().map(label).collect(),
                missing_masters: needs
                    .iter()
                    .filter(|m| active && ctx.section.check_masters && !is_on(&m.uuid))
                    .map(label)
                    .collect(),
            }
        })
        .collect();
    Ok(LoadOrder {
        full_count: u32::try_from(plugins.iter().filter(|p| p.active).count()).unwrap_or(u32::MAX),
        light_count: 0,
        max_full: None,
        max_light: None,
        plugins,
        writable: ctx.permitted && ctx.list_file.is_some(),
        list_file: ctx
            .list_file
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    })
}

fn seen_file(state: &AppState, game: &GameId) -> PathBuf {
    state.dirs.profile_dir(game).join("seen-paks.json")
}

pub fn write(
    state: &AppState,
    game: &GameId,
    ctx: &Context,
    entries: &[(String, bool)],
) -> CommandResult<()> {
    let path = ctx.list_file.as_ref().ok_or(CommandError::NoPluginList)?;
    let paks = paks(ctx);
    let mut modules: Vec<Module> = Vec::new();
    for (name, active) in entries {
        let module = paks
            .iter()
            .find(|pak| same(&pak.file, name))
            .and_then(|pak| pak.meta.as_ref())
            .map(|meta| &meta.module);
        // Two files with the same mod would make the game drop the list.
        if let Some(module) = module.filter(|_| *active) {
            if !modules.iter().any(|m| same(&m.uuid, &module.uuid)) {
                modules.push(module.clone());
            }
        }
    }
    write_settings(path, &modules)?;
    let seen: Vec<String> = paks
        .iter()
        .filter_map(|pak| Some(pak.meta.as_ref()?.module.uuid.clone()))
        .collect();
    let json =
        serde_json::to_string(&seen).map_err(|err| CommandError::Internal(err.to_string()))?;
    fs::write(seen_file(state, game), json)?;
    Ok(())
}

/// Brings the list in line with the Mods folder: mods that left are dropped
/// and mods Modwake just deployed are turned on, after the others.
pub fn sync(state: &AppState, game: &GameId) {
    if let Err(err) = try_sync(state, game) {
        state.log(&format!("the mod list of {game} was not updated: {err}"));
    }
}

fn try_sync(state: &AppState, game: &GameId) -> CommandResult<()> {
    let plugin = &state.plugin(game)?;
    let larian = plugin
        .manifest
        .plugins
        .as_ref()
        .is_some_and(|section| section.provider == PluginProvider::Larian);
    if !larian {
        return Ok(());
    }
    let ctx = context(state, plugin)?;
    // Without its folder the game has not run yet.
    let ready = ctx
        .list_file
        .as_deref()
        .and_then(Path::parent)
        .is_some_and(Path::is_dir);
    if !ctx.permitted || !ready {
        return Ok(());
    }
    let seen: HashSet<String> = fs::read_to_string(seen_file(state, game))
        .ok()
        .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|uuid| uuid.to_ascii_lowercase())
        .collect();
    let uuids: HashMap<String, String> = paks(&ctx)
        .into_iter()
        .filter_map(|pak| Some((pak.file, pak.meta?.module.uuid.to_ascii_lowercase())))
        .collect();
    let mut changed = listed(&ctx)?
        .iter()
        .any(|m| !m.is_campaign() && !uuids.values().any(|uuid| same(uuid, &m.uuid)));
    let entries: Vec<(String, bool)> = read(state, game, &ctx)?
        .plugins
        .into_iter()
        .map(|p| {
            let fresh = !p.active
                && p.provider.is_some()
                && uuids.get(&p.name).is_some_and(|uuid| !seen.contains(uuid));
            changed |= fresh;
            (p.name, p.active || fresh)
        })
        .collect();
    if changed {
        write(state, game, &ctx, &entries)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreadable_packages_are_left_to_the_game() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.pak");
        fs::write(&path, "nothing").unwrap();
        assert!(meta_of(&path).is_none());
        assert!(meta_of(&dir.path().join("missing.pak")).is_none());
    }
}
