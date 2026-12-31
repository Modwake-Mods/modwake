use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use modwake_core::{ToolDownloadMode, ToolInfo, ToolSource};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::{
    error::PluginError,
    manifest::{ToolDownload, ToolSection},
    permissions::expand_template,
};

/// Name of the manifest of a shared tool, in `tools/<id>/`.
pub const SHARED_TOOL_FILE: &str = "tool.toml";

/// `tools/<id>/tool.toml`: a program several game plugins can use, such as a script extender shared by game editions.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct SharedToolManifest {
    name: Option<String>,
    description: Option<String>,
    version: Option<String>,
    url: Option<String>,
    /// Path relative to the tool folder.
    path: String,
    sha256: Option<String>,
}

#[derive(Debug, Clone)]
enum Location {
    /// Resolved and confined when the plugin loaded.
    Fixed(PathBuf),
    /// Relative to the game folder, resolved on use.
    Game(String),
    /// A plugin tool that may not be downloaded yet: plugin root and path.
    Plugin(PathBuf, String),
    /// A shared tool that is not installed.
    Missing,
}

const RUN_TIMEOUT: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(20);

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct Tool {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub launchable: bool,
    pub version: Option<String>,
    pub url: Option<String>,
    args: Vec<String>,
    source: ToolSource,
    location: Location,
    sha256: Option<String>,
    pub download: Option<ToolDownload>,
    pub required: bool,
    pub recommended: bool,
    projects: BTreeMap<String, String>,
}

/// The tools of one plugin. Plugin tools are confined to the plugin
/// directory, game tools to the game folder, shared tools to their folder.
#[derive(Debug, Clone, Default)]
pub struct ToolSet {
    tools: Vec<Tool>,
    game_dir: Option<PathBuf>,
}

impl ToolSet {
    pub fn resolve(
        root: &Path,
        sections: &[ToolSection],
        shared_dir: Option<&Path>,
    ) -> Result<Self, String> {
        let root = fs::canonicalize(root).map_err(|err| err.to_string())?;
        let mut tools: Vec<Tool> = Vec::new();
        for section in sections {
            if tools.iter().any(|tool| tool.id == section.id) {
                return Err(format!("duplicate tool id {:?}", section.id));
            }
            let mut tool = Tool {
                id: section.id.clone(),
                name: section.name.clone(),
                description: section.description.clone(),
                launchable: section.launchable,
                version: section.version.clone(),
                url: section.url.clone(),
                args: section.args.clone(),
                source: ToolSource::Plugin,
                location: Location::Missing,
                sha256: section.sha256.as_ref().map(|hash| hash.to_ascii_lowercase()),
                download: section.download.clone(),
                required: section.required,
                recommended: section.recommended,
                projects: section.projects.clone(),
            };
            if let Some(shared) = &section.shared {
                tool.source = ToolSource::Shared;
                if let Some(found) = shared_dir.and_then(|dir| load_shared(dir, shared)) {
                    tool.location = Location::Fixed(found.0);
                    tool.version = found.1.version.or(tool.version);
                    tool.url = tool.url.or(found.1.url);
                    tool.description = tool.description.or(found.1.description);
                    if tool.sha256.is_none() {
                        tool.sha256 = found.1.sha256.map(|hash| hash.to_ascii_lowercase());
                    }
                    if let Some(name) = found.1.name.filter(|_| section.name.is_empty()) {
                        tool.name = name;
                    }
                }
            } else if let Some(rest) = section.path.strip_prefix("{game}") {
                tool.source = ToolSource::Game;
                let rest = rest.trim_start_matches(['/', '\\']).to_owned();
                if expand_template(&section.path, &[("game", Path::new("game"))]).is_none() || rest.is_empty() {
                    return Err(format!("tool {:?} has an unsafe path", section.id));
                }
                tool.location = Location::Game(rest);
            } else if section.download.is_some() && !root.join(&section.path).is_file() {
                // Downloaded later into the plugin folder; checked again on use.
                if !crate::plugin::is_safe_relative(&section.path) {
                    return Err(format!("tool {:?} has an unsafe path", section.id));
                }
                tool.location = Location::Plugin(root.clone(), section.path.clone());
            } else {
                let path = fs::canonicalize(root.join(&section.path))
                    .map_err(|err| format!("tool {:?}: {err}", section.id))?;
                if !path.starts_with(&root) || !path.is_file() {
                    return Err(format!("tool {:?} must be a file inside the plugin", section.id));
                }
                tool.location = Location::Fixed(path);
            }
            tools.push(tool);
        }
        Ok(Self {
            tools,
            game_dir: None,
        })
    }

    /// A copy that resolves game tools against `game_dir`.
    pub fn with_game(&self, game_dir: Option<&Path>) -> Self {
        Self {
            tools: self.tools.clone(),
            game_dir: game_dir.map(Path::to_path_buf),
        }
    }

    pub fn info(&self) -> Vec<ToolInfo> {
        self.tools
            .iter()
            .map(|tool| ToolInfo {
                id: tool.id.clone(),
                name: tool.name.clone(),
                description: tool.description.clone(),
                launchable: tool.launchable,
                version: tool.version.clone(),
                url: tool.url.clone(),
                available: tool.path(self.game_dir.as_deref()).is_some(),
                source: tool.source,
                download: tool.download.as_ref().map(|download| {
                    if download.url.is_some() {
                        ToolDownloadMode::Direct
                    } else {
                        ToolDownloadMode::Page
                    }
                }),
                downloading: false,
                required: tool.required,
                recommended: tool.recommended,
                projects: tool.projects.clone(),
                broken: false,
                mod_id: None,
                enabled: None,
            })
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// Every tool, for the downloader.
    pub fn list(&self) -> &[Tool] {
        &self.tools
    }

    /// Whether Modwake downloads the tool without asking.
    pub fn downloads_itself(&self, id: &str) -> bool {
        self.tools.iter().any(|tool| {
            tool.id == id && tool.download.as_ref().is_some_and(|d| d.auto && d.url.is_some())
        })
    }

    /// Whether the tool's file exists.
    pub fn is_available(&self, id: &str) -> bool {
        self.executable(id).is_some()
    }

    /// The executable of a tool, when it exists.
    pub fn executable(&self, id: &str) -> Option<PathBuf> {
        self.get(id).ok()?.path(self.game_dir.as_deref())
    }

    fn get(&self, id: &str) -> Result<&Tool, PluginError> {
        self.tools
            .iter()
            .find(|tool| tool.id == id)
            .ok_or_else(|| PluginError::Tool(format!("unknown tool {id:?}")))
    }

    /// Runs a tool to completion and returns its stdout. Arguments are passed
    /// as-is, never through a shell.
    pub fn run(&self, id: &str, args: &[String]) -> Result<String, PluginError> {
        self.run_for(id, args, RUN_TIMEOUT)
    }

    /// Like [`ToolSet::run`] with a custom time limit, for slow tools such as sorters.
    pub fn run_for(&self, id: &str, args: &[String], limit: Duration) -> Result<String, PluginError> {
        let tool = self.get(id)?;
        let path = self.verified(tool)?;

        let mut child = Tool::command(&path)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| PluginError::Tool(format!("{id}: {err}")))?;

        let stdout = drain(child.stdout.take());
        let stderr = drain(child.stderr.take());
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < limit => thread::sleep(POLL_INTERVAL),
                Ok(None) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(PluginError::Tool(format!("{id} timed out")));
                }
                Err(err) => return Err(PluginError::Tool(format!("{id}: {err}"))),
            }
        };

        let out = stdout.join().unwrap_or_default();
        let err = stderr.join().unwrap_or_default();
        if status.success() {
            Ok(out)
        } else {
            Err(PluginError::Tool(format!("{id} failed ({status}): {}", err.trim())))
        }
    }

    /// Starts a tool the user picked and leaves it running on its own.
    pub fn launch(&self, id: &str) -> Result<(), PluginError> {
        let tool = self.get(id)?;
        if !tool.launchable {
            return Err(PluginError::Tool(format!("{id} cannot be started by hand")));
        }
        let path = self.verified(tool)?;
        // `{game}` in the arguments is the game folder, as in `[plugins.sort] args`.
        let game = self.game_dir.as_deref().map(|dir| dir.to_string_lossy().into_owned());
        let args: Vec<String> = tool
            .args
            .iter()
            .map(|arg| match &game {
                Some(game) => arg.replace("{game}", game),
                None => arg.clone(),
            })
            .collect();
        Tool::command(&path)
            .args(&args)
            .spawn()
            .map(drop)
            .map_err(|err| PluginError::Tool(format!("{id}: {err}")))
    }

    fn verified(&self, tool: &Tool) -> Result<PathBuf, PluginError> {
        let path = tool
            .path(self.game_dir.as_deref())
            .ok_or_else(|| PluginError::ToolMissing(tool.name.clone()))?;
        tool.verify(&path)?;
        Ok(path)
    }
}

fn load_shared(dir: &Path, id: &str) -> Option<(PathBuf, SharedToolManifest)> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let root = fs::canonicalize(dir.join(id)).ok()?;
    let text = fs::read_to_string(root.join(SHARED_TOOL_FILE)).ok()?;
    let manifest: SharedToolManifest = toml::from_str(&text).ok()?;
    let path = fs::canonicalize(root.join(&manifest.path)).ok()?;
    (path.starts_with(&root) && path.is_file()).then_some((path, manifest))
}

impl Tool {
    /// Folder a missing plugin tool is unpacked into: `<plugin>/tools/<id>`.
    /// `None` for tools in the game folder, shared tools and tools present.
    pub fn download_dir(&self) -> Option<PathBuf> {
        match &self.location {
            Location::Plugin(root, _) => Some(root.join("tools").join(&self.id)),
            _ => None,
        }
    }

    pub fn is_game_tool(&self) -> bool {
        self.source == ToolSource::Game
    }

    fn path(&self, game_dir: Option<&Path>) -> Option<PathBuf> {
        match &self.location {
            Location::Fixed(path) => path.is_file().then(|| path.clone()),
            Location::Game(rest) => {
                let game = fs::canonicalize(game_dir?).ok()?;
                let path = fs::canonicalize(game.join(rest)).ok()?;
                (path.starts_with(&game) && path.is_file()).then_some(path)
            }
            Location::Plugin(root, rest) => {
                let path = fs::canonicalize(root.join(rest)).ok()?;
                (path.starts_with(root) && path.is_file()).then_some(path)
            }
            Location::Missing => None,
        }
    }

    fn command(path: &Path) -> Command {
        let mut command = Command::new(path);
        if let Some(dir) = path.parent() {
            command.current_dir(dir);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command
    }

    fn verify(&self, path: &Path) -> Result<(), PluginError> {
        let Some(expected) = &self.sha256 else {
            return Ok(());
        };
        let bytes = fs::read(path).map_err(|err| PluginError::io(path, err))?;
        let actual = hex(&Sha256::digest(bytes));
        if &actual == expected {
            Ok(())
        } else {
            Err(PluginError::Tool(format!(
                "{} does not match its declared sha256",
                self.id
            )))
        }
    }
}

fn drain<R: Read + Send + 'static>(stream: Option<R>) -> thread::JoinHandle<String> {
    thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stream) = stream {
            let mut bytes = Vec::new();
            let _ = stream.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
        text
    })
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn section(id: &str, path: &str, sha: Option<&str>) -> ToolSection {
        ToolSection {
            id: id.into(),
            name: id.into(),
            description: None,
            version: None,
            url: None,
            path: path.into(),
            shared: None,
            args: Vec::new(),
            sha256: sha.map(Into::into),
            launchable: false,
            required: false,
            recommended: false,
            projects: BTreeMap::new(),
            download: None,
            platforms: Vec::new(),
        }
    }

    #[test]
    fn tools_must_live_inside_the_plugin() {
        let dir = tempfile::tempdir().unwrap();
        let plugin = dir.path().join("plugin");
        fs::create_dir(&plugin).unwrap();
        fs::write(dir.path().join("outside.exe"), "x").unwrap();
        fs::write(plugin.join("inside.exe"), "x").unwrap();

        assert!(ToolSet::resolve(&plugin, &[section("a", "inside.exe", None)], None).is_ok());
        assert!(ToolSet::resolve(&plugin, &[section("a", "../outside.exe", None)], None).is_err());
        assert!(ToolSet::resolve(&plugin, &[section("a", "missing.exe", None)], None).is_err());
    }

    #[test]
    fn duplicate_ids_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("t.exe"), "x").unwrap();
        let sections = [section("a", "t.exe", None), section("a", "t.exe", None)];
        assert!(ToolSet::resolve(dir.path(), &sections, None).is_err());
    }

    #[test]
    fn a_wrong_hash_blocks_execution() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("t.exe"), "x").unwrap();
        let tools = ToolSet::resolve(dir.path(), &[section("a", "t.exe", Some("00"))], None).unwrap();
        assert!(matches!(tools.run("a", &[]), Err(PluginError::Tool(_))));
    }

    #[test]
    fn game_and_shared_tools_may_be_missing() {
        let dir = tempfile::tempdir().unwrap();
        let mut game = section("smapi", "{game}/StardewModdingAPI.exe", None);
        game.launchable = true;
        let mut shared = section("loot", "", None);
        shared.shared = Some("loot".into());
        let tools = ToolSet::resolve(dir.path(), &[game, shared], Some(dir.path())).unwrap();
        assert!(tools.info().iter().all(|tool| !tool.available));

        let game_dir = dir.path().join("game");
        fs::create_dir(&game_dir).unwrap();
        fs::write(game_dir.join("StardewModdingAPI.exe"), "x").unwrap();
        let tools = tools.with_game(Some(&game_dir));
        assert!(tools.executable("smapi").is_some());

        fs::create_dir(dir.path().join("loot")).unwrap();
        fs::write(dir.path().join("loot/LOOT.exe"), "x").unwrap();
        fs::write(dir.path().join("loot/tool.toml"), "path = \"LOOT.exe\"\nversion = \"0.24\"").unwrap();
        let mut shared = section("loot", "", None);
        shared.shared = Some("loot".into());
        let tools = ToolSet::resolve(dir.path(), &[shared], Some(dir.path())).unwrap();
        assert_eq!(tools.info()[0].version.as_deref(), Some("0.24"));
        assert!(tools.executable("loot").is_some());
    }

    #[test]
    fn game_tools_cannot_escape() {
        let dir = tempfile::tempdir().unwrap();
        assert!(ToolSet::resolve(dir.path(), &[section("x", "{game}/../x.exe", None)], None).is_err());
    }

    #[test]
    fn hash_helper_matches_known_value() {
        let digest = Sha256::digest(b"abc");
        assert_eq!(
            hex(&digest),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
