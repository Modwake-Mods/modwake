use std::{
    fs,
    path::{Path, PathBuf},
};

use modwake_core::{GameMedia, ModMetadata, ToolInfo};

use crate::{
    catalog::CatalogSpec,
    error::PluginError,
    manifest::{Manifest, SCHEMA_VERSION},
    metadata,
    permissions::{expand_template, Sandbox},
    script::ScriptHost,
    tools::ToolSet,
};

const MANIFEST_FILE: &str = "plugin.toml";

/// File that marks a plugin made with Developer mode. Its games are shown as
/// unofficial. It travels in the exported zip, so a shared plugin keeps it.
pub const UNOFFICIAL_MARKER: &str = ".modwake-unofficial";

/// Every check a manifest goes through when a plugin loads, without the
/// files it points at. Used to report problems while a plugin is edited.
pub fn check_manifest(source: &str) -> Result<Manifest, String> {
    let manifest = Manifest::parse(source)?;
    manifest.check_platforms()?;
    if manifest.schema != SCHEMA_VERSION {
        return Err(format!(
            "schema {} is not supported: use {SCHEMA_VERSION}",
            manifest.schema
        ));
    }
    validate(&manifest)?;
    Ok(manifest)
}

pub struct Plugin {
    pub manifest: Manifest,
    pub root: PathBuf,
    /// The catalog file of an `api` source, when the plugin has one.
    pub catalog: Option<CatalogSpec>,
    script: Option<ScriptHost>,
    tools: ToolSet,
}

/// Largest guide shown.
const MAX_HELP: u64 = 512 * 1024;

impl Plugin {
    pub fn load(root: &Path) -> Result<Self, PluginError> {
        Self::load_with(root, None)
    }

    /// Loads a plugin whose shared tools live in `shared_tools`.
    pub fn load_with(root: &Path, shared_tools: Option<&Path>) -> Result<Self, PluginError> {
        let manifest_path = root.join(MANIFEST_FILE);
        let source = fs::read_to_string(&manifest_path)
            .map_err(|err| PluginError::io(&manifest_path, err))?;
        let manifest = Manifest::parse(&source).map_err(|message| PluginError::Manifest {
            path: manifest_path.clone(),
            message,
        })?;
        manifest.check_platforms().map_err(|message| PluginError::Manifest {
            path: manifest_path.clone(),
            message,
        })?;
        // The rest of Modwake only sees what applies to this computer.
        let manifest = manifest.for_platform(crate::manifest::current_platform());
        if manifest.schema != SCHEMA_VERSION {
            return Err(PluginError::Schema {
                found: manifest.schema,
                expected: SCHEMA_VERSION,
            });
        }

        let script = manifest
            .script
            .as_ref()
            .map(|section| {
                let path = root.join(&section.entry);
                let code = fs::read_to_string(&path).map_err(|err| PluginError::io(&path, err))?;
                ScriptHost::compile(&code)
            })
            .transpose()?;

        validate(&manifest).map_err(|message| PluginError::Manifest {
            path: manifest_path.clone(),
            message,
        })?;

        let catalog = manifest
            .sources
            .iter()
            .find(|source| source.provider == crate::manifest::SourceProvider::Api)
            .map(|source| {
                let file = source.file.as_deref().unwrap_or("catalog.toml");
                if file.contains("..") || Path::new(file).is_absolute() {
                    return Err(PluginError::Manifest {
                        path: manifest_path.clone(),
                        message: format!("catalog file {file:?} must be inside the plugin folder"),
                    });
                }
                let path = root.join(file);
                let text = fs::read_to_string(&path).map_err(|err| PluginError::io(&path, err))?;
                CatalogSpec::parse(&text).map_err(|message| PluginError::Manifest { path, message })
            })
            .transpose()?;

        let tools = ToolSet::resolve(root, &manifest.tools, shared_tools).map_err(|message| {
            PluginError::Manifest {
                path: manifest_path.clone(),
                message,
            }
        })?;

        Ok(Self {
            manifest,
            root: root.to_path_buf(),
            catalog,
            script,
            tools,
        })
    }

    pub fn tools(&self, game_dir: Option<&Path>) -> Vec<ToolInfo> {
        self.tools.with_game(game_dir).info()
    }

    /// Made with Developer mode, not installed from the games repository.
    pub fn is_unofficial(&self) -> bool {
        self.root.join(UNOFFICIAL_MARKER).is_file()
    }

    /// The game's modding guide, `docs/<language>.md`, or the English one.
    /// The first line that is a `# heading` is its title.
    pub fn help(&self, language: &str) -> Option<String> {
        let read = |language: &str| {
            let clean = language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            let path = self.root.join("docs").join(format!("{language}.md"));
            (clean && !language.is_empty() && fs::metadata(&path).ok()?.len() <= MAX_HELP)
                .then(|| fs::read_to_string(path).ok())
                .flatten()
                .filter(|text| !text.trim().is_empty())
        };
        read(language).or_else(|| read("en"))
    }

    /// The icon of the plugin's own catalog.
    pub fn catalog_icon(&self) -> Option<PathBuf> {
        let file = self.catalog.as_ref()?.icon.as_deref()?;
        let path = self.root.join(file);
        (is_safe_relative(file) && path.is_file()).then_some(path)
    }

    pub fn has_tools(&self) -> bool {
        !self.tools.is_empty()
    }

    pub fn tool_set(&self, game_dir: Option<&Path>) -> ToolSet {
        self.tools.with_game(game_dir)
    }

    pub fn launch_tool(&self, id: &str, game_dir: Option<&Path>) -> Result<(), PluginError> {
        self.tools.with_game(game_dir).launch(id)
    }

    /// Values of the `[[paths]]` placeholders. `vars` are the built-in ones.
    /// A path whose candidates all miss is left out.
    pub fn resolve_paths(&self, vars: &[(&str, &Path)]) -> Vec<(String, PathBuf)> {
        self.paths_for(vars, None)
    }

    /// Like [`Plugin::resolve_paths`], but a folder that does not exist yet is
    /// taken from its store's entry, or its first fixed candidate. For files
    /// Modwake writes before the game ever ran.
    pub fn expected_paths(&self, vars: &[(&str, &Path)], store: Option<&str>) -> Vec<(String, PathBuf)> {
        self.paths_for(vars, Some(store))
    }

    /// `expected` is `None` when only folders that exist count.
    fn paths_for(
        &self,
        vars: &[(&str, &Path)],
        expected: Option<Option<&str>>,
    ) -> Vec<(String, PathBuf)> {
        let mut out: Vec<(String, PathBuf)> = Vec::new();
        for section in &self.manifest.paths {
            let mut known: Vec<(&str, &Path)> = vars.to_vec();
            known.extend(out.iter().map(|(key, value)| (key.as_str(), value.as_path())));
            let of_store = expected
                .flatten()
                .and_then(|store| section.stores.get(store))
                .and_then(|path| expand_template(path, &known));
            let found = of_store.or_else(|| {
                section
                    .candidates
                    .iter()
                    .find_map(|candidate| find_candidate(candidate, &known))
            });
            let found = found.or_else(|| {
                expected?;
                let fixed = section.candidates.iter().find(|candidate| !candidate.contains('*'))?;
                expand_template(fixed, &known)
            });
            if let Some(found) = found {
                out.push((section.id.clone(), found));
            }
        }
        out
    }

    /// Artwork paths resolved against the plugin directory. Files that do not
    /// exist are reported as `None`.
    pub fn media(&self) -> GameMedia {
        let media = &self.manifest.media;
        let resolve = |rel: &Option<String>| {
            let path = self.root.join(rel.as_deref()?);
            path.is_file().then(|| path.to_string_lossy().into_owned())
        };
        GameMedia {
            icon: resolve(&media.icon),
            banner: resolve(&media.banner),
            header: resolve(&media.header),
            library: resolve(&media.library),
            logo: resolve(&media.logo),
            logo_position: media.logo_position.into(),
        }
    }

    /// The sandbox for one invocation, without the entries the user revoked.
    pub fn sandbox(&self, vars: &[(&str, &Path)], denied: &[String]) -> Sandbox {
        Sandbox::from_manifest_except(&self.manifest.permissions, vars, denied)
    }

    pub fn has_script_function(&self, name: &str) -> bool {
        self.script.as_ref().is_some_and(|script| script.has_hook(name))
    }

    /// Runs a script check, such as an `on_before_launch` step, and returns its warnings.
    pub fn run_check(
        &self,
        name: &str,
        game_dir: &Path,
        vars: &[(&str, &Path)],
        denied: &[String],
    ) -> Result<Vec<String>, PluginError> {
        let script = self
            .script
            .as_ref()
            .ok_or_else(|| PluginError::Script("the plugin has no script".into()))?;
        script.call_check(
            name,
            game_dir,
            &self.sandbox(vars, denied),
            &self.tools.with_game(Some(game_dir)),
        )
    }

    /// Metadata for one mod folder. The script hook wins over the declarative
    /// spec, field by field.
    pub fn read_mod_metadata(
        &self,
        game_dir: &Path,
        profile_dir: &Path,
        mod_dir: &Path,
        denied: &[String],
    ) -> Result<ModMetadata, PluginError> {
        let mut sandbox = self.sandbox(
            &[
                ("game", game_dir),
                ("profile", profile_dir),
                ("mod", mod_dir),
            ],
            denied,
        );
        // Reading a mod's own files needs no permission: the mod is in
        // Modwake's library, not in the user's files.
        sandbox.allow_read(mod_dir);

        let declared = metadata::extract_any(&self.manifest.mods.metadata, mod_dir, &sandbox)?;

        let folder = mod_dir
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let scripted = match &self.script {
            Some(script) => {
                script.on_mod_load(&folder, mod_dir, &sandbox, &self.tools.with_game(Some(game_dir)))?
            }
            None => None,
        };

        Ok(merge(
            declared.unwrap_or_default(),
            scripted.unwrap_or_default(),
        ))
    }
}

const RESERVED_PLACEHOLDERS: &[&str] = &[
    "game",
    "profile",
    "mod",
    "local_appdata",
    "documents",
    "appdata",
    "program_files",
    "program_files_x86",
    "home",
];

/// Checks what serde cannot: ids are unique and references point somewhere.
/// A relative path without `..`, drive letters or a leading slash.
pub(crate) fn is_safe_relative(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !path.contains(':')
        && path.split(['/', '\\']).all(|part| part != "..")
}

fn validate_download(
    manifest: &Manifest,
    tool: &crate::manifest::ToolSection,
    download: &crate::manifest::ToolDownload,
) -> Result<(), String> {
    let id = &tool.id;
    if download.url.is_none() && download.page.is_none() {
        return Err(format!("tool {id:?}: [tools.download] needs a url or a page"));
    }
    for url in [download.url.as_deref(), download.page.as_deref()].into_iter().flatten() {
        if !url.starts_with("https://") {
            return Err(format!("tool {id:?}: {url:?} must be an https URL"));
        }
    }
    if tool.shared.is_some() {
        return Err(format!("tool {id:?}: shared tools are downloaded from their own tool.toml"));
    }
    for path in [download.extract.as_deref(), download.root.as_deref()].into_iter().flatten() {
        if !is_safe_relative(path) {
            return Err(format!("tool {id:?}: unsafe path {path:?}"));
        }
    }
    if tool.path.starts_with("{game}") {
        let Some(kind) = &download.mod_type else {
            return Err(format!("tool {id:?}: a tool in the game folder needs download.mod_type"));
        };
        if !manifest.mod_types.iter().any(|t| &t.id == kind) {
            return Err(format!("tool {id:?}: unknown mod type {kind:?}"));
        }
    } else if download.mod_type.is_some() {
        return Err(format!("tool {id:?}: download.mod_type is only for tools in the game folder"));
    } else if !tool.path.replace('\\', "/").starts_with(&format!("tools/{id}/")) {
        return Err(format!("tool {id:?}: a downloaded tool's path starts with \"tools/{id}/\""));
    }
    for [from, to] in &download.copy {
        let rest = from.strip_prefix("{game}/").unwrap_or_default();
        if !is_safe_relative(rest) || !is_safe_relative(to) {
            return Err(format!("tool {id:?}: copy entries are [\"{{game}}/file\", \"file\"]"));
        }
    }
    Ok(())
}

/// Extensions a plugin may not take over: programs and scripts, and formats
/// that belong to other programs on every computer.
const REFUSED_EXTENSIONS: &[&str] = &[
    "exe", "com", "bat", "cmd", "ps1", "vbs", "js", "msi", "msix", "scr", "lnk", "reg", "dll", "sys",
    "zip", "7z", "rar", "jar", "txt", "json", "xml", "ini", "html", "htm", "pdf", "png", "jpg",
    "sh", "app", "modwk",
];

fn validate_associations(manifest: &Manifest) -> Result<(), String> {
    let mut seen: Vec<String> = Vec::new();
    for item in &manifest.file_associations {
        let ext = item.extension.to_ascii_lowercase();
        let clean = (1..=16).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric());
        if !clean {
            return Err(format!("file association {:?}: use letters and digits, without the dot", item.extension));
        }
        if REFUSED_EXTENSIONS.contains(&ext.as_str()) {
            return Err(format!(".{ext} files cannot be associated with Modwake"));
        }
        if seen.contains(&ext) {
            return Err(format!(".{ext} is associated twice"));
        }
        if item.name.trim().is_empty() || item.name.chars().any(char::is_control) {
            return Err(format!("file association {ext:?} needs a name"));
        }
        match item.opens {
            crate::manifest::OpensAs::Modpack => {
                if manifest.instances.is_none() || ext != "mrpack" {
                    return Err("opens = \"modpack\" is for .mrpack files of games with [instances]".into());
                }
            }
            crate::manifest::OpensAs::Mod => {
                let mods = &manifest.mods;
                let accepted = mods
                    .extensions
                    .iter()
                    .chain(mods.file_types.iter().flat_map(|kind| &kind.extensions))
                    .any(|known| known.trim_start_matches('.').eq_ignore_ascii_case(&ext));
                if !accepted {
                    return Err(format!(".{ext} must also be in mods.extensions or mods.file_types"));
                }
            }
        }
        if let Some(kind) = &item.mod_type {
            // Types of other systems are gone here, so only the id is checked.
            if kind.trim().is_empty() {
                return Err(format!("file association {ext:?}: empty mod_type"));
            }
        }
        seen.push(ext);
    }
    Ok(())
}

fn validate(manifest: &Manifest) -> Result<(), String> {
    if let Some(sort) = manifest.plugins.as_ref().and_then(|p| p.sort.as_ref()) {
        if sort.provider.eq_ignore_ascii_case("loot") {
            match sort.game.as_deref() {
                Some(game) if crate::manifest::LOOT_GAMES.contains(&game) => {}
                other => return Err(format!("[plugins.sort] game {other:?} is not a game LOOT knows")),
            }
            for url in [sort.masterlist.as_deref(), sort.prelude.as_deref()].into_iter().flatten() {
                if !url.starts_with("https://") {
                    return Err(format!("[plugins.sort] {url:?} must be an https URL"));
                }
            }
            if sort.masterlist.is_none() {
                return Err("[plugins.sort] needs a masterlist URL with provider \"loot\"".into());
            }
        }
    }
    let valid_id = |id: &str| {
        !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    };
    for tool in &manifest.tools {
        if let Some(download) = &tool.download {
            validate_download(manifest, tool, download)?;
        }
    }
    for section in &manifest.paths {
        if !valid_id(&section.id) || RESERVED_PLACEHOLDERS.contains(&section.id.as_str()) {
            return Err(format!("invalid path id {:?}", section.id));
        }
    }
    for section in &manifest.mod_types {
        if !valid_id(&section.id) {
            return Err(format!("invalid mod type id {:?}", section.id));
        }
        if let Some(choice) = &section.choice {
            if !manifest.choices.iter().any(|c| &c.id == choice) {
                return Err(format!(
                    "mod type {:?} names the unknown choice {choice:?}",
                    section.id
                ));
            }
        }
    }
    if manifest.stores.nexus.is_none()
        && manifest
            .sources
            .iter()
            .any(|source| source.provider == crate::manifest::SourceProvider::Nexus)
    {
        return Err("the nexus source needs the game's domain in [stores] nexus".into());
    }
    validate_associations(manifest)?;
    if let Some(instances) = &manifest.instances {
        for source in &instances.sources {
            if source.launcher.trim().is_empty() {
                return Err("[[instances.sources]] needs a launcher name".into());
            }
            if source.folders.is_empty() == source.list.is_none() {
                return Err(format!(
                    "instance source {:?} needs either folders or a list",
                    source.launcher
                ));
            }
            if source.list.is_some() && source.entries.is_none() {
                return Err(format!("instance source {:?}: a list needs entries", source.launcher));
            }
            for path in [source.file.as_deref(), source.game_dir.as_deref()].into_iter().flatten() {
                if !is_safe_relative(path) {
                    return Err(format!("instance source {:?}: unsafe path {path:?}", source.launcher));
                }
            }
            if let Some(launch) = &source.launch {
                if !manifest.launch.alternatives.iter().any(|alt| &alt.id == launch) {
                    return Err(format!(
                        "instance source {:?} names the unknown launcher {launch:?}",
                        source.launcher
                    ));
                }
            }
        }
    }
    crate::loaders::validate(
        &manifest.loaders,
        &manifest.runtimes,
        manifest.game_versions.as_ref(),
        manifest.loader_profile.as_ref(),
        &manifest.permissions.exec,
    )?;
    for choice in &manifest.choices {
        if let Some(default) = &choice.default {
            let known = manifest
                .mod_types
                .iter()
                .any(|t| &t.id == default && t.choice.as_ref() == Some(&choice.id));
            if default != "ask" && !known {
                return Err(format!("choice {:?} defaults to unknown type {default:?}", choice.id));
            }
        }
    }
    Ok(())
}

/// Expands a candidate path. A `*` in the last segment matches any name,
/// case-insensitively; the first existing match in name order wins.
fn find_candidate(candidate: &str, vars: &[(&str, &Path)]) -> Option<PathBuf> {
    let normalized = candidate.replace('\\', "/");
    let (head, last) = normalized.rsplit_once('/').unwrap_or(("", normalized.as_str()));
    if !last.contains('*') {
        return expand_template(&normalized, vars).filter(|path| path.exists());
    }
    let parent = expand_template(head, vars)?;
    let pattern = regex::Regex::new(&crate::modtypes::glob_to_regex(last)).ok()?;
    let mut names: Vec<String> = fs::read_dir(&parent)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| pattern.is_match(name))
        .collect();
    names.sort();
    names.into_iter().map(|name| parent.join(name)).find(|path| path.exists())
}

fn merge(base: ModMetadata, over: ModMetadata) -> ModMetadata {
    ModMetadata {
        name: over.name.or(base.name),
        version: over.version.or(base.version),
        author: over.author.or(base.author),
        description: over.description.or(base.description),
        icon: over.icon.or(base.icon),
    }
}

/// Loads every `<dir>/<plugin>/plugin.toml`. A broken plugin never stops the
/// others from loading, so failures are returned next to the successes.
pub fn load_plugins(
    dir: &Path,
    shared_tools: Option<&Path>,
) -> (Vec<Plugin>, Vec<(PathBuf, PluginError)>) {
    let mut loaded = Vec::new();
    let mut failed = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return (loaded, failed);
    };
    let mut roots: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.join(MANIFEST_FILE).is_file())
        .collect();
    roots.sort();
    for root in roots {
        match Plugin::load_with(&root, shared_tools) {
            Ok(plugin) => loaded.push(plugin),
            Err(err) => failed.push((root, err)),
        }
    }
    (loaded, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = r#"
        schema = 1
        [game]
        id = "demo"
        name = "Demo"
        [launch]
        executable = "demo.exe"
        [mods]
        directory = "mods"
        [mods.metadata]
        file = "modinfo.lua"
        format = "lua"
        [permissions]
        fs_read = ["{mod}"]
    "#;

    #[test]
    fn file_associations_are_checked() {
        let with = |extra: &str| check_manifest(&format!("{MANIFEST}\n{extra}")).map(drop);
        let accepted = MANIFEST.replace("directory = \"mods\"", "directory = \"mods\"\nextensions = [\"package\"]");
        let entry = "[[file_associations]]\nextension = \"package\"\nname = \"Package\"";
        assert!(check_manifest(&format!("{accepted}\n{entry}")).is_ok());
        // Not something the game installs.
        assert!(with(entry).is_err());
        assert!(with("[[file_associations]]\nextension = \"exe\"\nname = \"x\"").is_err());
        assert!(with("[[file_associations]]\nextension = \"a/b\"\nname = \"x\"").is_err());
        // Modpacks need instances.
        assert!(with("[[file_associations]]\nextension = \"mrpack\"\nname = \"x\"\nopens = \"modpack\"").is_err());
    }

    #[test]
    fn a_nexus_source_needs_the_domain() {
        let source = "[[sources]]\nprovider = \"nexus\"";
        assert!(check_manifest(&format!("{MANIFEST}\n{source}")).is_err());
        assert!(check_manifest(&format!("{MANIFEST}\n[stores]\nnexus = \"demo\"\n{source}")).is_ok());
    }

    #[test]
    fn declarative_metadata_is_read_from_the_mod_folder() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("plugin.toml"), MANIFEST).unwrap();
        let mod_dir = root.path().join("m1");
        fs::create_dir(&mod_dir).unwrap();
        fs::write(
            mod_dir.join("modinfo.lua"),
            "name = \"Nice\"\nversion = \"3\"",
        )
        .unwrap();

        let plugin = Plugin::load(root.path()).unwrap();
        let meta = plugin
            .read_mod_metadata(root.path(), root.path(), &mod_dir, &[])
            .unwrap();
        assert_eq!(meta.name.as_deref(), Some("Nice"));
        assert_eq!(meta.version.as_deref(), Some("3"));
    }

    #[test]
    fn mod_metadata_needs_no_read_permission() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("plugin.toml"), MANIFEST).unwrap();
        let mod_dir = root.path().join("m1");
        fs::create_dir(&mod_dir).unwrap();
        fs::write(mod_dir.join("modinfo.lua"), "name = \"Nice\"").unwrap();

        // A mod's own files are in Modwake's library, so revoking reads of
        // the user's files does not hide them.
        let plugin = Plugin::load(root.path()).unwrap();
        let denied = ["read".to_owned()];
        let meta = plugin
            .read_mod_metadata(root.path(), root.path(), &mod_dir, &denied)
            .unwrap();
        assert_eq!(meta.name.as_deref(), Some("Nice"));
    }

    #[test]
    fn path_candidates_take_the_first_existing_folder() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("Electronic Arts/Die Sims 4")).unwrap();
        let vars = [("documents", dir.path())];
        assert_eq!(
            find_candidate("{documents}/Electronic Arts/The Sims 4", &vars),
            None
        );
        assert_eq!(
            find_candidate("{documents}/Electronic Arts/*Sims 4", &vars),
            Some(dir.path().join("Electronic Arts/Die Sims 4"))
        );
    }

    #[test]
    fn help_falls_back_to_english() {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("plugin.toml"), MANIFEST).unwrap();
        let plugin = Plugin::load(root.path()).unwrap();
        assert_eq!(plugin.help("es"), None);
        fs::create_dir(root.path().join("docs")).unwrap();
        fs::write(root.path().join("docs/en.md"), "# Modding").unwrap();
        assert_eq!(plugin.help("es").as_deref(), Some("# Modding"));
        fs::write(root.path().join("docs/es.md"), "# Mods").unwrap();
        assert_eq!(plugin.help("es").as_deref(), Some("# Mods"));
        assert_eq!(plugin.help("../plugin").as_deref(), Some("# Modding"));
    }

    #[test]
    fn expected_paths_name_folders_that_do_not_exist_yet() {
        let root = tempfile::tempdir().unwrap();
        let manifest = format!(
            "{MANIFEST}\n[[paths]]\nid = \"data\"\ncandidates = [\"{{home}}/Game\"]\nstores = {{ gog = \"{{home}}/Game GOG\" }}\n"
        );
        fs::write(root.path().join("plugin.toml"), manifest).unwrap();
        let plugin = Plugin::load(root.path()).unwrap();
        let vars = [("home", root.path())];
        let path = |store| plugin.expected_paths(&vars, store)[0].1.clone();
        assert!(plugin.resolve_paths(&vars).is_empty());
        assert_eq!(path(None), root.path().join("Game"));
        assert_eq!(path(Some("gog")), root.path().join("Game GOG"));
    }

    #[test]
    fn a_broken_plugin_does_not_hide_the_good_ones() {
        let root = tempfile::tempdir().unwrap();
        for (name, body) in [("good", MANIFEST), ("bad", "schema = 1\nnonsense")] {
            let dir = root.path().join(name);
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("plugin.toml"), body).unwrap();
        }
        let (loaded, failed) = load_plugins(root.path(), None);
        assert_eq!(loaded.len(), 1);
        assert_eq!(failed.len(), 1);
    }
}

#[cfg(test)]
mod installed_tests {
    /// Loads every plugin in `MW_PLUGINS` (a plugins folder) and fails on any error.
    #[test]
    #[ignore = "needs MW_PLUGINS"]
    fn installed_plugins_load() {
        let dir = std::env::var("MW_PLUGINS").expect("MW_PLUGINS");
        let (plugins, failed) = super::load_plugins(std::path::Path::new(&dir), None);
        assert!(failed.is_empty(), "{failed:?}");
        assert!(!plugins.is_empty());
    }
}
