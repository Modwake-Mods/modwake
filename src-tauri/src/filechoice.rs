//! Which file of a project fits the game. Games with instances have mods for
//! several loaders and game versions: the wrong file breaks the game, so when
//! nothing fits, or Modwake cannot tell, the user picks the file.

use modwake_core::GameId;
use modwake_plugin::Plugin;
use serde::Serialize;

use crate::{downloads, instances, state::AppState};

/// Loaders and game version a file must support.
#[derive(Debug, Clone, Default)]
pub struct Wanted {
    /// Loaders that run it, the best one first. Empty when unknown.
    pub loaders: Vec<String>,
    /// Game version. `None` when unknown.
    pub version: Option<String>,
    /// Every loader the game's catalogs know.
    known: Vec<String>,
    /// The game has loaders and versions to tell apart.
    matters: bool,
}

impl Wanted {
    /// What the user filtered by; without a filter, the instance in use.
    pub fn new(
        state: &AppState,
        plugin: &Plugin,
        loader: Option<&str>,
        version: Option<&str>,
    ) -> Self {
        let instance = instances::active(plugin, &state.settings());
        let filled = |text: &&str| !text.is_empty();
        let loader = loader
            .filter(filled)
            .map(str::to_ascii_lowercase)
            .or_else(|| instance.as_ref().and_then(|i| i.loader.clone()));
        Self {
            loaders: instances::accepts(plugin, loader.as_deref()),
            version: version
                .filter(filled)
                .map(str::to_owned)
                .or_else(|| instance.and_then(|i| i.version)),
            known: instances::loaders(plugin),
            matters: plugin.manifest.instances.is_some(),
        }
    }

    /// The loaders among the labels of a file.
    fn loaders_in(&self, labels: &[String]) -> Vec<String> {
        labels
            .iter()
            .map(|label| label.to_ascii_lowercase())
            .filter(|label| self.known.contains(label))
            .collect()
    }

    /// Index of the file to install, from newest to oldest. `None`: ask.
    /// `labels` gives a file's loaders and game versions, mixed or not.
    pub fn pick<T>(&self, files: &[T], labels: impl Fn(&T) -> Vec<String>) -> Option<usize> {
        if !self.matters {
            return (!files.is_empty()).then_some(0);
        }
        let fitting: Vec<(usize, Vec<String>, Vec<String>)> = files
            .iter()
            .enumerate()
            .map(|(index, file)| {
                let labels = labels(file);
                let versions: Vec<String> = labels
                    .iter()
                    .filter(|label| label.starts_with(|c: char| c.is_ascii_digit()))
                    .cloned()
                    .collect();
                (index, self.loaders_in(&labels), versions)
            })
            .filter(|(_, loaders, versions)| {
                let runs = loaders.is_empty()
                    || self.loaders.is_empty()
                    || loaders.iter().any(|loader| self.loaders.contains(loader));
                let fits = versions.is_empty()
                    || self.version.as_ref().is_none_or(|v| versions.contains(v));
                runs && fits
            })
            .collect();
        let several = |values: Vec<&String>| -> bool {
            values.first().is_some_and(|first| values.iter().any(|value| value != first))
        };
        if self.loaders.is_empty() && several(fitting.iter().flat_map(|f| &f.1).collect())
            || self.version.is_none() && several(fitting.iter().flat_map(|f| &f.2).collect())
        {
            return None;
        }
        self.loaders
            .iter()
            .find_map(|loader| fitting.iter().find(|(_, loaders, _)| loaders.contains(loader)))
            .or_else(|| fitting.first())
            .map(|(index, ..)| *index)
    }

    /// The loader a file is installed for: the instance's when the file has
    /// it, else the file's own.
    pub fn loader_of(&self, labels: &[String]) -> Option<String> {
        let has = self.loaders_in(labels);
        self.loaders
            .iter()
            .find(|loader| has.contains(loader))
            .or_else(|| has.first())
            .cloned()
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Question<'a> {
    game_id: &'a GameId,
    provider: &'a str,
    project_id: &'a str,
    title: &'a str,
    loader: Option<&'a str>,
    game_version: Option<&'a str>,
    replace: Option<i64>,
}

/// Drops the download and has the window ask which file to install.
pub fn ask(
    state: &AppState,
    job: &str,
    game: &GameId,
    (provider, project, title): (&str, &str, &str),
    wanted: &Wanted,
    replace: Option<i64>,
) {
    downloads::dismiss(state, job);
    state.emit(
        "choose-file",
        Question {
            game_id: game,
            provider,
            project_id: project,
            title,
            loader: wanted.loaders.first().map(String::as_str),
            game_version: wanted.version.as_deref(),
            replace,
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted(loaders: &[&str], version: Option<&str>) -> Wanted {
        let owned = |list: &[&str]| list.iter().map(ToString::to_string).collect();
        Wanted {
            loaders: owned(loaders),
            version: version.map(Into::into),
            known: owned(&["forge", "neoforge", "fabric", "quilt"]),
            matters: true,
        }
    }

    fn pick(wanted: &Wanted, files: &[&[&str]]) -> Option<usize> {
        wanted.pick(files, |labels| labels.iter().map(ToString::to_string).collect())
    }

    const BACKPACKS: &[&[&str]] = &[
        &["1.20.1", "Forge"],
        &["1.21.1", "NeoForge", "Client"],
        &["1.20.1", "Forge", "NeoForge"],
    ];

    #[test]
    fn takes_the_file_of_the_instance() {
        assert_eq!(pick(&wanted(&["neoforge"], Some("1.21.1")), BACKPACKS), Some(1));
        assert_eq!(pick(&wanted(&["neoforge"], Some("1.20.1")), BACKPACKS), Some(2));
        assert_eq!(pick(&wanted(&["forge"], Some("1.20.1")), BACKPACKS), Some(0));
        // Quilt runs Fabric mods, but its own come first.
        let files: &[&[&str]] = &[&["1.21", "Fabric"], &["1.21", "Quilt"]];
        assert_eq!(pick(&wanted(&["quilt", "fabric"], Some("1.21")), files), Some(1));
        assert_eq!(pick(&wanted(&["quilt", "fabric"], Some("1.21")), &files[..1]), Some(0));
    }

    #[test]
    fn asks_instead_of_guessing() {
        assert_eq!(pick(&wanted(&["fabric"], Some("1.21.1")), BACKPACKS), None);
        assert_eq!(pick(&wanted(&["neoforge"], Some("1.19")), BACKPACKS), None);
        assert_eq!(pick(&wanted(&[], Some("1.20.1")), BACKPACKS), None);
        assert_eq!(pick(&wanted(&["neoforge"], None), BACKPACKS), None);
    }

    #[test]
    fn nothing_to_ask_when_there_is_no_difference() {
        assert_eq!(pick(&wanted(&[], None), &[&["1.21", "Fabric"]]), Some(0));
        // Resource packs name no loader.
        assert_eq!(pick(&wanted(&["fabric"], Some("1.21")), &[&["1.21"]]), Some(0));
        let mut plain = wanted(&[], None);
        plain.matters = false;
        assert_eq!(pick(&plain, BACKPACKS), Some(0));
        assert_eq!(pick(&plain, &[]), None);
    }
}
