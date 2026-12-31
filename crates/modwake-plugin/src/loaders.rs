//! Mod loaders Modwake installs by itself, such as a launcher version that
//! runs mods. Nothing here is specific to one game: a plugin describes where
//! the versions are listed, which files make an install and which program,
//! if any, runs the loader's own installer.

use std::collections::BTreeMap;

use serde::Deserialize;

/// A list of versions read from a JSON document.
///
/// `items` and the other paths are `/`-separated keys. A `*` segment takes
/// every element of an array (or every value of an object) and
/// `name[key=value]` takes the elements of array `name` whose `key` is
/// `value`. Paths may hold `{game_version}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionListSpec {
    /// https URL of the JSON document. May hold `{game_version}`.
    pub url: String,
    /// Path to the versions, from the document root. Default `*`: the root
    /// is the array of versions.
    #[serde(default = "every")]
    pub items: String,
    /// Path to the version string inside each item. Empty: the item is the
    /// string.
    #[serde(default)]
    pub version: String,
    /// Text removed from the start of each version, such as
    /// `{game_version}-` in `1.20.1-47.4.0`.
    pub strip: Option<String>,
    /// Path to a field that marks stable versions: a boolean, or a string
    /// equal to `stable_value`. Without it, versions with a pre-release
    /// tag (`-beta`, `-rc`...) are the unstable ones.
    pub stable: Option<String>,
    pub stable_value: Option<String>,
    /// Where the publisher names its recommended version, when it does.
    pub recommended: Option<RecommendedSpec>,
}

fn every() -> String {
    "*".to_owned()
}

/// One value in another JSON document, such as Forge's promotions file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecommendedSpec {
    pub url: String,
    pub path: String,
}

/// A program the installers of some loaders need, such as Java. Modwake
/// looks for it and never downloads it.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuntimeSection {
    pub id: String,
    pub name: String,
    /// Paths with placeholders; a `*` segment matches any one folder name.
    /// Newer-looking matches are tried first.
    #[serde(default)]
    pub candidates: Vec<String>,
    /// Environment variables naming a home folder, with the program's path
    /// inside it: `{ JAVA_HOME = "bin/java.exe" }`.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Program name looked for on `PATH`, such as `java`.
    pub command: Option<String>,
    /// What to tell the user when the program is not found.
    pub missing: Option<String>,
}

/// One mod loader the user can install into the game or an instance.
///
/// Templates may use `{root}` (the game folder the plugin finds, where a
/// launcher keeps its versions), `{instance}` (the folder mods go to),
/// `{instance_id}`, `{instance_name}`, `{game_version}`, `{loader_version}`,
/// `{version_id}`, `{loader_name}`, `{file}` (the last download) and the
/// usual system folders. Files inside `{root}` or `{instance}` may always be written;
/// anywhere else needs `permissions.write`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoaderSection {
    /// Lower case, the same id mods and catalogs use, such as `fabric`.
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    /// Suggested to people who do not know which one to pick.
    #[serde(default)]
    pub recommended: bool,
    pub versions: VersionListSpec,
    /// Game versions this loader is not offered for, such as ones where
    /// its files live elsewhere.
    #[serde(default)]
    pub unsupported: Vec<String>,
    /// Name of what the install creates, such as the launcher version id.
    pub version_id: String,
    /// A file that exists once this version is installed. When it does,
    /// the steps are skipped.
    pub installed: Option<String>,
    /// Steps of the install, in order.
    pub install: Vec<LoaderStep>,
    /// Paths deleted when the loader is removed and no other instance
    /// uses the same version.
    #[serde(default)]
    pub remove: Vec<String>,
}

/// One step of an install. Exactly one of `create`, `fetch` or `run`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoaderStep {
    /// Writes `content` to this path when the file does not exist.
    pub create: Option<String>,
    pub content: Option<String>,
    /// Downloads this https URL, to `to` or to a scratch file (`{file}`).
    pub fetch: Option<String>,
    pub to: Option<String>,
    /// Runs a `[[runtimes]]` program with `args`. Its id must be in
    /// `permissions.exec`.
    pub run: Option<String>,
    #[serde(default)]
    pub args: Vec<String>,
}

/// An entry written to a launcher's list after a loader is installed, so
/// the launcher shows the instance with that loader.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoaderProfileSection {
    /// JSON file to change, such as `{root}/launcher_profiles.json`.
    pub file: String,
    /// `/`-separated path of the entry, such as `profiles/modwake-{instance_id}`.
    pub key: String,
    /// String fields of the entry. A field whose value is empty is left out.
    pub value: BTreeMap<String, String>,
}

/// Checks a `[[loaders]]` section. `runtimes` are the declared runtime ids.
pub(crate) fn validate(
    loaders: &[LoaderSection],
    runtimes: &[RuntimeSection],
    game_versions: Option<&VersionListSpec>,
    profile: Option<&LoaderProfileSection>,
    exec: &[String],
) -> Result<(), String> {
    let https = |what: &str, url: &str| {
        if url.starts_with("https://") {
            Ok(())
        } else {
            Err(format!("{what}: {url:?} must be an https URL"))
        }
    };
    let list = |what: &str, spec: &VersionListSpec| {
        https(what, &spec.url)?;
        if let Some(recommended) = &spec.recommended {
            https(what, &recommended.url)?;
        }
        Ok::<(), String>(())
    };
    if let Some(spec) = game_versions {
        list("[game_versions]", spec)?;
    }
    for (index, runtime) in runtimes.iter().enumerate() {
        if runtimes[..index].iter().any(|other| other.id == runtime.id) {
            return Err(format!("runtime {:?} is declared twice", runtime.id));
        }
        if runtime.candidates.is_empty() && runtime.env.is_empty() && runtime.command.is_none() {
            return Err(format!("runtime {:?} needs candidates, env or a command", runtime.id));
        }
    }
    if !loaders.is_empty() && game_versions.is_none() {
        return Err("[[loaders]] need a [game_versions] list".into());
    }
    if let Some(profile) = profile {
        if profile.key.trim_matches('/').is_empty() {
            return Err("[loader_profile] needs a key".into());
        }
    }
    for (index, loader) in loaders.iter().enumerate() {
        let id = &loader.id;
        if id.is_empty() || id.chars().any(|c| !c.is_ascii_lowercase() && !c.is_ascii_digit() && c != '-' && c != '_') {
            return Err(format!("loader id {id:?} must be lower case letters, digits, - or _"));
        }
        if loaders[..index].iter().any(|other| &other.id == id) {
            return Err(format!("loader {id:?} is declared twice"));
        }
        list(&format!("loader {id:?}"), &loader.versions)?;
        if loader.install.is_empty() {
            return Err(format!("loader {id:?} needs install steps"));
        }
        for step in &loader.install {
            let kinds = [step.create.is_some(), step.fetch.is_some(), step.run.is_some()];
            if kinds.iter().filter(|set| **set).count() != 1 {
                return Err(format!("loader {id:?}: each step needs one of create, fetch or run"));
            }
            if step.create.is_some() && step.content.is_none() {
                return Err(format!("loader {id:?}: a create step needs content"));
            }
            if let Some(url) = &step.fetch {
                https(&format!("loader {id:?}"), url)?;
            }
            if let Some(runtime) = &step.run {
                if !runtimes.iter().any(|known| &known.id == runtime) {
                    return Err(format!("loader {id:?} runs the unknown runtime {runtime:?}"));
                }
                if !exec.contains(runtime) {
                    return Err(format!("loader {id:?} runs {runtime:?}: add it to permissions.exec"));
                }
            }
        }
    }
    Ok(())
}
