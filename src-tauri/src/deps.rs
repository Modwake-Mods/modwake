//! What installed mods need. Sites say it when a mod is downloaded, and it is
//! kept in the mod's `.modwake` folder; mods from elsewhere may name others in
//! their own files.

use std::{collections::HashMap, path::Path};

use modwake_core::{
    Dependency, DependencyKind, DependencyReport, GameId, IncompatibleMods, MissingDependency,
    ModEntry, ToolInfo,
};
use modwake_plugin::{declared, Declared, Plugin};

use crate::{
    catalog,
    error::CommandResult,
    library::{self, ModSource},
    service,
    state::AppState,
    updates,
};

/// Dependencies the mod's own files name, without a site.
const BY_ID: &str = "id";

/// Asks the site of a mod what it needs, unless that is already known.
pub fn learn(state: &AppState, plugin: &Plugin, mod_dir: &Path) {
    let source = library::read_source(mod_dir);
    let Some(remote) = source.remote.filter(|_| source.dependencies.is_none()) else {
        return;
    };
    match catalog::dependencies(state, plugin, &remote) {
        Ok(Some(found)) => {
            // Read again: the request took a while.
            let mut source = library::read_source(mod_dir);
            source.dependencies = Some(found);
            if let Err(err) = library::write_source(mod_dir, &source) {
                state.log(&format!("dependencies of {}: {err}", mod_dir.display()));
            }
        }
        Ok(None) => {}
        Err(err) => state.log(&format!("dependencies of {}: {err}", mod_dir.display())),
    }
}

struct Installed {
    entry: ModEntry,
    source: ModSource,
    declared: Declared,
}

pub fn report(state: &AppState, game: &GameId) -> CommandResult<DependencyReport> {
    let plugin = &state.plugin(game)?;
    let mods_dir = state.dirs.mods_dir(game);
    let mods: Vec<Installed> = service::refresh_mods(state, game)?
        .into_iter()
        .map(|entry| {
            let dir = mods_dir.join(&entry.folder);
            Installed {
                source: library::read_source(&dir),
                declared: declared(&plugin.manifest.mods.metadata, &dir),
                entry,
            }
        })
        .collect();
    let game_dir = library::install_path(plugin, &state.settings());
    let tools = plugin.tools(game_dir.as_deref());
    Ok(resolve(&mods, &tools, |provider| {
        updates::is_catalog(plugin, provider)
    }))
}

fn key(dependency: &Dependency) -> String {
    format!("{}:{}", dependency.provider, dependency.project_id).to_lowercase()
}

fn resolve(
    mods: &[Installed],
    tools: &[ToolInfo],
    direct: impl Fn(&str) -> bool,
) -> DependencyReport {
    let mut report = DependencyReport::default();
    let mut at: HashMap<String, usize> = HashMap::new();
    for user in mods.iter().filter(|m| m.entry.enabled) {
        for dependency in needs(user) {
            let key = key(&dependency);
            let provider = provider_of(mods, user, &dependency);
            if dependency.kind == DependencyKind::Incompatible {
                if let Some(other) = provider.filter(|other| other.entry.enabled) {
                    report.incompatible.push(IncompatibleMods {
                        mod_id: user.entry.id,
                        name: user.entry.name.clone(),
                        other_id: other.entry.id,
                        other_name: other.entry.name.clone(),
                    });
                }
                continue;
            }
            if dependency.kind == DependencyKind::Optional
                || user.source.ignored_dependencies.contains(&key)
                || provider.is_some_and(|other| other.entry.enabled)
            {
                continue;
            }
            let tool = tools.iter().find(|tool| provides(tool, &dependency));
            if tool.is_some_and(|tool| tool.available) {
                continue;
            }
            let index = *at.entry(key).or_insert_with(|| {
                report.missing.push(MissingDependency {
                    direct: direct(&dependency.provider),
                    disabled_mod: provider.map(|other| other.entry.id),
                    tool: tool.map(|tool| tool.id.clone()),
                    dependency,
                    needed_by: Vec::new(),
                    needed_by_names: Vec::new(),
                });
                report.missing.len() - 1
            });
            let missing = &mut report.missing[index];
            missing.needed_by.push(user.entry.id);
            missing.needed_by_names.push(user.entry.name.clone());
        }
    }
    report
}

/// What the site says; if it says nothing, what the mod's files name.
fn needs(user: &Installed) -> Vec<Dependency> {
    match &user.source.dependencies {
        Some(listed) if !listed.is_empty() => listed.clone(),
        _ => user
            .declared
            .requires
            .iter()
            .map(|id| Dependency {
                provider: BY_ID.into(),
                project_id: id.clone(),
                name: id.clone(),
                ..Dependency::default()
            })
            .collect(),
    }
}

/// The installed mod that is the dependency, an enabled one if there are
/// several.
fn provider_of<'a>(
    mods: &'a [Installed],
    user: &Installed,
    dependency: &Dependency,
) -> Option<&'a Installed> {
    let wanted = plain(&dependency.name);
    let matches = |other: &&Installed| {
        if other.entry.id == user.entry.id {
            return false;
        }
        if dependency.provider == BY_ID {
            return other
                .declared
                .ids
                .iter()
                .any(|id| id.eq_ignore_ascii_case(&dependency.project_id));
        }
        // By name too: it may have been installed by hand or from another site.
        other.entry.origin.as_ref().is_some_and(|origin| {
            origin.provider == dependency.provider && origin.project_id == dependency.project_id
        }) || !wanted.is_empty() && plain(&other.entry.name) == wanted
    };
    mods.iter()
        .filter(matches)
        .max_by_key(|other| other.entry.enabled)
}

/// Letters and digits only, in lowercase.
fn plain(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Whether a tool of the plugin is the dependency. Sites use longer names,
/// such as "SMAPI - Stardew Modding API".
fn provides(tool: &ToolInfo, dependency: &Dependency) -> bool {
    if tool.projects.get(&dependency.provider) == Some(&dependency.project_id) {
        return true;
    }
    let names = [plain(&tool.id), plain(&tool.name)];
    dependency
        .name
        .split(" - ")
        .flat_map(|part| part.split(['(', ')', ':', '/']))
        .chain([dependency.name.as_str()])
        .map(plain)
        .any(|part| !part.is_empty() && names.contains(&part))
}

/// Stops asking for a dependency of these mods.
pub fn ignore(
    state: &AppState,
    game: &GameId,
    mods: &[i64],
    dependency: &Dependency,
) -> CommandResult<()> {
    let mods_dir = state.dirs.mods_dir(game);
    let key = key(dependency);
    for entry in service::refresh_mods(state, game)? {
        if !mods.contains(&entry.id) {
            continue;
        }
        let dir = mods_dir.join(&entry.folder);
        let mut source = library::read_source(&dir);
        if !source.ignored_dependencies.contains(&key) {
            source.ignored_dependencies.push(key.clone());
            library::write_source(&dir, &source)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use modwake_core::{ModOrigin, ToolSource};

    fn installed(id: i64, name: &str, enabled: bool, project: &str) -> Installed {
        Installed {
            entry: ModEntry {
                id,
                game_id: GameId::new("game").unwrap(),
                folder: name.into(),
                name: name.into(),
                version: None,
                author: None,
                description: None,
                icon: None,
                enabled,
                priority: 0,
                size_bytes: 0,
                label: None,
                reinstallable: false,
                origin: Some(ModOrigin {
                    provider: "nexus".into(),
                    project_id: project.into(),
                    version_id: String::new(),
                    version: String::new(),
                    url: String::new(),
                    redownloadable: false,
                }),
                update: None,
                unknown: false,
                blocked: false,
            },
            source: ModSource::default(),
            declared: Declared::default(),
        }
    }

    fn needs_mod(project: &str, name: &str, kind: DependencyKind) -> Dependency {
        Dependency {
            provider: "nexus".into(),
            project_id: project.into(),
            name: name.into(),
            kind,
            ..Dependency::default()
        }
    }

    fn tool(id: &str, available: bool) -> ToolInfo {
        ToolInfo {
            id: id.into(),
            name: id.to_uppercase(),
            description: None,
            launchable: true,
            version: None,
            url: None,
            available,
            source: ToolSource::Plugin,
            download: None,
            downloading: false,
            required: false,
            recommended: false,
            projects: Default::default(),
            broken: false,
            mod_id: None,
            enabled: None,
        }
    }

    #[test]
    fn finds_what_is_missing_once() {
        let mut a = installed(1, "A", true, "1");
        a.source.dependencies = Some(vec![
            needs_mod("9", "Library", DependencyKind::Required),
            needs_mod("3", "Off", DependencyKind::Required),
            needs_mod("8", "Nice", DependencyKind::Optional),
            needs_mod("2400", "SMAPI - Stardew Modding API", DependencyKind::Required),
        ]);
        let mut b = installed(2, "B", true, "2");
        b.source.dependencies = Some(vec![
            needs_mod("9", "Library", DependencyKind::Required),
            needs_mod("1", "A", DependencyKind::Incompatible),
        ]);
        let off = installed(3, "Off", false, "3");
        let report = resolve(&[a, b, off], &[tool("smapi", true)], |_| true);
        let found: Vec<(&str, usize, Option<i64>)> = report
            .missing
            .iter()
            .map(|m| (m.dependency.name.as_str(), m.needed_by.len(), m.disabled_mod))
            .collect();
        assert_eq!(found, [("Library", 2, None), ("Off", 1, Some(3))]);
        assert_eq!(report.incompatible.len(), 1);
    }

    #[test]
    fn ignored_and_hand_installed_are_quiet() {
        let mut a = installed(1, "A", true, "1");
        a.source.dependencies = Some(vec![
            needs_mod("9", "Library", DependencyKind::Required),
            needs_mod("7", "Content Patcher", DependencyKind::Required),
        ]);
        a.source.ignored_dependencies = vec!["nexus:9".into()];
        let mut by_hand = installed(2, "ContentPatcher", true, "");
        by_hand.entry.origin = None;
        assert!(resolve(&[a, by_hand], &[], |_| true).missing.is_empty());
    }

    #[test]
    fn files_speak_when_the_site_does_not() {
        let mut a = installed(1, "A", true, "1");
        a.declared.requires = vec!["b.lib".into(), "c.lib".into()];
        let mut b = installed(2, "B", true, "2");
        b.declared.ids = vec!["B.Lib".into()];
        let report = resolve(&[a, b], &[], |_| true);
        assert_eq!(report.missing.len(), 1);
        assert_eq!(report.missing[0].dependency.project_id, "c.lib");
    }
}
