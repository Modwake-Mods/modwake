//! Modpacks, from Modrinth (`.mrpack`) and CurseForge. A pack is a zip with a
//! list of files to download (`modrinth.index.json` with their addresses and
//! hashes, or `manifest.json` with CurseForge project and file numbers) and
//! `overrides/` with files copied as they are, mostly configs. CurseForge
//! packs are also taken from a folder, already unpacked.
//!
//! A pack goes into a new instance, made for the game version and loader it
//! asks for, or into the one in use. Every listed file becomes its own mod in
//! the library, so it can be turned off, updated or replaced alone; the
//! overrides become one more mod. In an instance that has other mods, all of
//! them are grouped under a separator named after the pack.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

use modwake_core::{DownloadKind, DownloadState, GameId};
use modwake_plugin::Plugin;
use serde::Deserialize;
use sha1::Sha1;
use sha2::{Digest, Sha512};

use crate::{
    catalog::{agent, USER_AGENT},
    commands::mods::classify,
    curseforge, downloads,
    error::{CommandError, CommandResult},
    instances,
    library::{self, ModSource, RemoteSource},
    separators, service,
    state::{lock, now, AppState},
};

const INDEX: &str = "modrinth.index.json";
const MANIFEST: &str = "manifest.json";
/// How a CurseForge manifest names itself. Bedrock packs have a file with
/// the same name and nothing like it inside.
const MANIFEST_TYPE: &str = "minecraftModpack";
const MAX_INDEX: u64 = 16 * 1024 * 1024;
const MAX_FILES: usize = 5000;
const MAX_FILE: u64 = 1024 * 1024 * 1024;
const MAX_OVERRIDES: u64 = 4 * 1024 * 1024 * 1024;
const WORKERS: usize = 6;
/// Hosts the Modrinth format allows downloads from.
const ALLOWED_HOSTS: &[&str] = &[
    "cdn.modrinth.com",
    "github.com",
    "raw.githubusercontent.com",
    "gitlab.com",
];

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version_id: String,
    #[serde(default)]
    summary: Option<String>,
    #[serde(default)]
    files: Vec<PackFile>,
    #[serde(default)]
    dependencies: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackFile {
    path: String,
    #[serde(default)]
    hashes: HashMap<String, String>,
    #[serde(default)]
    env: Option<Env>,
    #[serde(default)]
    downloads: Vec<String>,
    #[serde(default)]
    file_size: u64,
}

#[derive(Debug, Deserialize)]
struct Env {
    #[serde(default)]
    client: String,
}

/// The `manifest.json` of a CurseForge modpack.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    #[serde(default)]
    manifest_type: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: String,
    minecraft: ManifestGame,
    #[serde(default)]
    files: Vec<ManifestFile>,
    #[serde(default = "default_overrides")]
    overrides: String,
}

fn default_overrides() -> String {
    "overrides".into()
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ManifestGame {
    #[serde(default)]
    version: String,
    #[serde(default)]
    mod_loaders: Vec<ManifestLoader>,
}

#[derive(Debug, Deserialize)]
struct ManifestLoader {
    id: String,
    #[serde(default)]
    primary: bool,
}

#[derive(Debug, Deserialize)]
struct ManifestFile {
    #[serde(rename = "projectID")]
    project: u64,
    #[serde(rename = "fileID")]
    file: u64,
}

enum Listing {
    Modrinth(Index),
    CurseForge(Manifest),
}

/// A pack that was read and can be installed.
struct Pack {
    path: PathBuf,
    listing: Listing,
    /// Folder everything is in, for packs zipped with their folder. Empty or
    /// ending in `/`.
    prefix: String,
}

impl Pack {
    fn name(&self) -> &str {
        let name = match &self.listing {
            Listing::Modrinth(index) => index.name.trim(),
            Listing::CurseForge(manifest) => manifest.name.trim(),
        };
        if name.is_empty() {
            "Modpack"
        } else {
            name
        }
    }

    /// The name with its version.
    fn label(&self) -> String {
        let version = match &self.listing {
            Listing::Modrinth(index) => index.version_id.trim(),
            Listing::CurseForge(manifest) => manifest.version.trim(),
        };
        if version.is_empty() {
            self.name().to_owned()
        } else {
            format!("{} {version}", self.name())
        }
    }

    fn requirements(&self) -> Requirements {
        match &self.listing {
            Listing::Modrinth(index) => requirements(index),
            Listing::CurseForge(manifest) => manifest_requirements(manifest),
        }
    }

    /// Folders whose contents are copied as they are, later ones on top.
    fn overrides(&self) -> Vec<String> {
        match &self.listing {
            Listing::Modrinth(_) => vec!["overrides/".into(), "client-overrides/".into()],
            Listing::CurseForge(manifest) => safe_path(&manifest.overrides)
                .map(|path| path.to_string_lossy().replace('\\', "/"))
                .map(|path| format!("{}{path}/", self.prefix))
                .into_iter()
                .collect(),
        }
    }
}

/// What the pack needs: game version and loader.
struct Requirements {
    game_version: Option<String>,
    loader: Option<String>,
    loader_version: Option<String>,
}

fn requirements(index: &Index) -> Requirements {
    let mut loader = None;
    let mut loader_version = None;
    for (key, value) in &index.dependencies {
        let name = match key.as_str() {
            "fabric-loader" => "fabric",
            "quilt-loader" => "quilt",
            "forge" => "forge",
            "neoforge" => "neoforge",
            _ => continue,
        };
        loader = Some(name.to_owned());
        loader_version = Some(value.clone());
    }
    Requirements {
        game_version: index.dependencies.get("minecraft").cloned(),
        loader,
        loader_version,
    }
}

/// CurseForge writes the loader and its version together: `fabric-0.19.5`.
fn manifest_requirements(manifest: &Manifest) -> Requirements {
    let loaders = &manifest.minecraft.mod_loaders;
    let chosen = loaders
        .iter()
        .find(|loader| loader.primary)
        .or_else(|| loaders.first());
    let (loader, loader_version) = match chosen.map(|loader| loader.id.to_ascii_lowercase()) {
        Some(id) => match id.split_once('-') {
            Some((name, version)) => (Some(name.to_owned()), Some(version.to_owned())),
            None => (Some(id), None),
        },
        None => (None, None),
    };
    Requirements {
        game_version: Some(manifest.minecraft.version.clone()).filter(|v| !v.is_empty()),
        loader,
        loader_version,
    }
}

fn host_of(url: &str) -> Option<&str> {
    url.strip_prefix("https://")?.split(['/', '?', '#']).next()
}

/// A relative path from the pack, refused when it climbs out of its folder.
fn safe_path(path: &str) -> Option<PathBuf> {
    let path = path.replace('\\', "/");
    if path.is_empty() || path.starts_with('/') || path.contains(':') {
        return None;
    }
    let mut out = PathBuf::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            part => out.push(part),
        }
    }
    (!out.as_os_str().is_empty()).then_some(out)
}

/// `(project id, version id)` of a Modrinth CDN address, for updates.
fn modrinth_ids(url: &str) -> Option<(String, String)> {
    let rest = url.strip_prefix("https://cdn.modrinth.com/data/")?;
    let mut parts = rest.split('/');
    let project = parts.next()?.to_owned();
    (parts.next()? == "versions").then_some(())?;
    let version = parts.next()?.to_owned();
    Some((project, version))
}

fn is_zip(path: &Path) -> bool {
    path.extension().is_some_and(|ext| {
        ext.eq_ignore_ascii_case("zip") || ext.eq_ignore_ascii_case("mrpack")
    })
}

/// Whether a file or folder is a modpack, told by what is inside.
pub fn is_pack(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("mrpack"))
        || (path.is_dir() || is_zip(path)) && read_pack(path).is_ok()
}

fn read_text(reader: impl Read) -> CommandResult<String> {
    let mut text = String::new();
    reader.take(MAX_INDEX).read_to_string(&mut text)?;
    Ok(text)
}

fn read_pack(path: &Path) -> CommandResult<Pack> {
    if path.is_dir() {
        let text = read_text(File::open(path.join(MANIFEST)).map_err(|_| bad_pack())?)?;
        return Ok(Pack {
            path: path.to_path_buf(),
            listing: Listing::CurseForge(parse_manifest(&text)?),
            prefix: String::new(),
        });
    }
    let mut zip = zip::ZipArchive::new(File::open(path)?).map_err(|_| bad_pack())?;
    let index = zip.by_name(INDEX).ok().map(read_text).transpose()?;
    if let Some(text) = index {
        let index: Index = serde_json::from_str(&text).map_err(|_| bad_pack())?;
        check_count(index.files.len())?;
        return Ok(Pack {
            path: path.to_path_buf(),
            listing: Listing::Modrinth(index),
            prefix: String::new(),
        });
    }
    // At the top, or inside the one folder that was zipped.
    let name = zip
        .file_names()
        .filter_map(|name| Some(name.ok()?.into_owned()))
        .filter(|name| {
            name.strip_suffix(MANIFEST)
                .is_some_and(|folder| folder.is_empty() || folder.find('/') == Some(folder.len() - 1))
        })
        .min_by_key(String::len)
        .ok_or_else(bad_pack)?;
    let text = read_text(zip.by_name(&name).map_err(|_| bad_pack())?)?;
    Ok(Pack {
        path: path.to_path_buf(),
        listing: Listing::CurseForge(parse_manifest(&text)?),
        prefix: name.strip_suffix(MANIFEST).unwrap_or_default().to_owned(),
    })
}

fn parse_manifest(text: &str) -> CommandResult<Manifest> {
    let manifest: Manifest =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| bad_pack())?;
    if manifest.manifest_type != MANIFEST_TYPE {
        return Err(bad_pack());
    }
    check_count(manifest.files.len())?;
    Ok(manifest)
}

fn check_count(files: usize) -> CommandResult<()> {
    if files > MAX_FILES {
        return Err(CommandError::Message(
            "This modpack lists too many files.".into(),
        ));
    }
    Ok(())
}

fn bad_pack() -> CommandError {
    CommandError::Message("This file is not a Modrinth or CurseForge modpack.".into())
}

/// The hash a downloaded file must have.
enum Expected {
    Sha512(String),
    Sha1(String),
}

impl Expected {
    fn matches(&self, path: &Path) -> CommandResult<bool> {
        Ok(match self {
            Self::Sha512(hash) => hash_of::<Sha512>(path)? == *hash,
            Self::Sha1(hash) => hash_of::<Sha1>(path)? == *hash,
        })
    }
}

fn hash_of<D: Digest>(path: &Path) -> CommandResult<String> {
    let mut hasher = D::new();
    let mut file = File::open(path)?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// Downloads one file, adding the bytes received to `counter`.
fn fetch(url: &str, path: &Path, counter: &AtomicU64) -> CommandResult<()> {
    let mut response = agent()
        .get(url)
        .header("User-Agent", USER_AGENT)
        .config()
        .timeout_global(Some(Duration::from_secs(900)))
        .build()
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?;
    let mut reader = response.body_mut().as_reader();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut out = File::create(path)?;
    let mut buffer = vec![0u8; 64 * 1024];
    let mut received = 0u64;
    loop {
        let read = reader
            .read(&mut buffer)
            .map_err(|err| CommandError::Network(err.to_string()))?;
        if read == 0 {
            break;
        }
        out.write_all(&buffer[..read])?;
        received += read as u64;
        counter.fetch_add(read as u64, Ordering::Relaxed);
        if received > MAX_FILE {
            return Err(CommandError::Message("A modpack file is too large.".into()));
        }
    }
    Ok(())
}

/// One file to download.
struct Wanted {
    url: String,
    hash: Expected,
    /// Path inside the instance, without a `.disabled` suffix.
    target: PathBuf,
    disabled: bool,
    size: u64,
    remote: Option<RemoteSource>,
}

/// One downloaded file, ready to become a mod.
struct Fetched<'a> {
    file: &'a Wanted,
    local: PathBuf,
}

/// What a pack's list comes down to.
#[derive(Default)]
struct Selection {
    wanted: Vec<Wanted>,
    /// Files that cannot be used: from unknown sites, gone, or of a kind an
    /// instance has no place for.
    skipped: usize,
    /// Mods whose authors only allow downloads from the website, with their
    /// page.
    manual: Vec<(String, String)>,
}

/// The files of a Modrinth pack. Those the client does not use and those
/// from hosts the format does not allow are left out.
fn select_modrinth(state: &AppState, plugin: &Plugin, index: &Index) -> Selection {
    let denied = state.settings().denied(&plugin.manifest.game.id);
    let sandbox = plugin.sandbox(&[], &denied);
    let needs = requirements(index);
    let mut out = Selection::default();
    for file in &index.files {
        if file
            .env
            .as_ref()
            .is_some_and(|env| env.client == "unsupported")
        {
            continue;
        }
        let Some(target) = safe_path(&file.path) else {
            out.skipped += 1;
            continue;
        };
        let url = file.downloads.iter().find(|url| {
            host_of(url).is_some_and(|host| {
                ALLOWED_HOSTS.contains(&host) && sandbox.check_host(host).is_ok()
            })
        });
        let (Some(url), Some(hash)) = (url, file.hashes.get("sha512")) else {
            out.skipped += 1;
            continue;
        };
        let name = target.to_string_lossy().into_owned();
        let disabled = name.ends_with(".disabled");
        let target = if disabled {
            PathBuf::from(name.trim_end_matches(".disabled"))
        } else {
            target
        };
        let remote = modrinth_ids(url).map(|(project_id, version_id)| RemoteSource {
            provider: "modrinth".into(),
            project_id,
            version_id,
            title: display_name(&target),
            loader: needs.loader.clone(),
            game_versions: needs.game_version.clone().into_iter().collect(),
            ..RemoteSource::default()
        });
        out.wanted.push(Wanted {
            url: url.clone(),
            hash: Expected::Sha512(hash.to_ascii_lowercase()),
            target,
            disabled,
            size: file.file_size,
            remote,
        });
    }
    out
}

/// The files of a CurseForge pack, looked up with the user's API key.
fn select_curseforge(
    state: &AppState,
    plugin: &Plugin,
    manifest: &Manifest,
) -> CommandResult<Selection> {
    if !state.settings().permits(&plugin.manifest.game.id, "net") {
        return Err(CommandError::PermissionRevoked("net".into()));
    }
    let loader = manifest_requirements(manifest).loader;
    let listed: Vec<(u64, u64)> = manifest
        .files
        .iter()
        .map(|file| (file.project, file.file))
        .collect();
    let (files, missing) = curseforge::pack_files(state, &listed)?;
    let mut out = Selection {
        skipped: missing,
        ..Selection::default()
    };
    for file in files {
        // A bare file name: it must not lead anywhere else.
        let name = safe_path(&file.file_name).filter(|path| path.components().count() == 1);
        let (Some(folder), Some(name)) = (file.folder, name) else {
            out.skipped += 1;
            continue;
        };
        let (Some(url), Some(hash)) = (file.url, file.sha1) else {
            let page = format!("{}/files/{}", file.remote.url, file.remote.version_id);
            out.manual.push((file.remote.title, page));
            continue;
        };
        out.wanted.push(Wanted {
            url,
            hash: Expected::Sha1(hash),
            target: Path::new(folder).join(name),
            disabled: false,
            size: file.size,
            remote: Some(RemoteSource {
                loader: loader.clone().filter(|_| folder == "mods"),
                ..file.remote
            }),
        });
    }
    Ok(out)
}

/// Downloads files in parallel into `dir`.
fn fetch_all<'a>(
    state: &AppState,
    job: &str,
    wanted: &'a [Wanted],
    dir: &Path,
) -> CommandResult<Vec<Fetched<'a>>> {
    let total: u64 = wanted.iter().map(|item| item.size).sum();
    downloads::update(state, job, |item| {
        downloads::started(item);
        item.total = Some(total);
        item.received = 0;
        item.file_name = format!("{} files", wanted.len());
    });

    let counter = AtomicU64::new(0);
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Fetched<'a>>> = Mutex::new(Vec::new());
    let failure: Mutex<Option<CommandError>> = Mutex::new(None);
    let done = std::sync::atomic::AtomicBool::new(false);

    let (counter, next, results_ref, failure_ref, done_ref) =
        (&counter, &next, &results, &failure, &done);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..WORKERS)
            .map(|_| {
                scope.spawn(move || loop {
                    if lock(failure_ref).is_some() {
                        break;
                    }
                    if let Err(err) = downloads::checkpoint(job) {
                        let _ = lock(failure_ref).get_or_insert(err);
                        break;
                    }
                    let at = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = wanted.get(at) else {
                        break;
                    };
                    let local = dir
                        .join("files")
                        .join(at.to_string())
                        .join(file.target.file_name().unwrap_or_default());
                    let outcome = fetch(&file.url, &local, counter).and_then(|()| {
                        if file.hash.matches(&local)? {
                            Ok(())
                        } else {
                            Err(CommandError::Message(format!(
                                "{} does not match the modpack's hash, so nothing was installed.",
                                file.target.display()
                            )))
                        }
                    });
                    match outcome {
                        Ok(()) => lock(results_ref).push(Fetched { file, local }),
                        Err(err) => {
                            let _ = lock(failure_ref).get_or_insert(err);
                            break;
                        }
                    }
                })
            })
            .collect();
        let progress = scope.spawn(move || {
            while !done_ref.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(250));
                let received = counter.load(Ordering::Relaxed);
                downloads::update(state, job, |item| item.received = received);
            }
        });
        for worker in workers {
            let _ = worker.join();
        }
        done_ref.store(true, Ordering::Relaxed);
        let _ = progress.join();
    });

    if let Some(err) = lock(&failure).take() {
        return Err(err);
    }
    let mut fetched = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    fetched.sort_by(|a, b| a.file.target.cmp(&b.file.target));
    Ok(fetched)
}

/// The mod type that deploys to the root of the game folder, for files
/// that are not mods (resource packs, shaders, configs).
fn root_type(plugin: &Plugin) -> Option<String> {
    plugin
        .manifest
        .mod_types
        .iter()
        .find(|section| section.install_to.trim_end_matches('/') == "{game}")
        .map(|section| section.id.clone())
}

fn display_name(target: &Path) -> String {
    let name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = name
        .strip_suffix(".jar")
        .or_else(|| name.strip_suffix(".zip"))
        .unwrap_or(&name);
    modwake_install::sanitize_name(stem)
}

/// Copies the pack's own files into `dest`, keeping their folders. Returns
/// whether anything was copied.
fn extract_overrides(pack: &Pack, dest: &Path) -> CommandResult<bool> {
    let mut written = 0u64;
    let mut any = false;
    if pack.path.is_dir() {
        for folder in pack.overrides() {
            any |= copy_overrides(&pack.path.join(folder), dest, &mut written)?;
        }
        return Ok(any);
    }
    let mut zip = zip::ZipArchive::new(File::open(&pack.path)?).map_err(|_| bad_pack())?;
    for prefix in pack.overrides() {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|_| bad_pack())?;
            let Some(name) = entry.enclosed_name() else {
                continue;
            };
            let name = name.to_string_lossy().replace('\\', "/");
            let Some(relative) = name.strip_prefix(&prefix).and_then(safe_path) else {
                continue;
            };
            let out = dest.join(relative);
            if entry.is_dir() {
                fs::create_dir_all(&out)?;
                continue;
            }
            count_override(&mut written, entry.size())?;
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut target = File::create(&out)?;
            std::io::copy(&mut entry, &mut target)?;
            any = true;
        }
    }
    Ok(any)
}

fn count_override(written: &mut u64, size: u64) -> CommandResult<()> {
    *written += size;
    if *written > MAX_OVERRIDES {
        return Err(CommandError::Message(
            "The modpack's extra files are too large.".into(),
        ));
    }
    Ok(())
}

fn copy_overrides(from: &Path, to: &Path, written: &mut u64) -> CommandResult<bool> {
    let Ok(entries) = fs::read_dir(from) else {
        return Ok(false);
    };
    let mut any = false;
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        let dest = to.join(entry.file_name());
        if kind.is_dir() {
            any |= copy_overrides(&entry.path(), &dest, written)?;
        } else if kind.is_file() {
            count_override(written, entry.metadata()?.len())?;
            fs::create_dir_all(to)?;
            fs::copy(entry.path(), dest)?;
            any = true;
        }
    }
    Ok(any)
}

/// Held while a pack is put in place: two at once would fight over which
/// instance is in use.
static PLACING: Mutex<()> = Mutex::new(());

/// Waits for the other downloads of the game that are being installed right
/// now, before the instance in use changes under them.
fn wait_installs(state: &AppState, game: &GameId, job: &str) {
    let started = Instant::now();
    let installing = || {
        lock(&state.downloads).iter().any(|item| {
            item.id != job && &item.game_id == game && item.state == DownloadState::Installing
        })
    };
    while installing() && started.elapsed() < Duration::from_secs(300) {
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// Installs a modpack into `game`: into a new instance made for the pack, or
/// with `here`, into the instance in use. Progress goes to download `job`.
pub fn install_file(
    state: &AppState,
    job: &str,
    game: &GameId,
    path: &Path,
    dir: &Path,
    here: bool,
) -> CommandResult<()> {
    let plugin = state.plugin(game)?;
    if plugin.manifest.instances.is_none() {
        return Err(CommandError::Message(format!(
            "{} has no instances for modpacks.",
            plugin.manifest.game.name
        )));
    }
    let pack = read_pack(path)?;
    let name = pack.name().to_owned();
    let label = pack.label();
    downloads::update(state, job, |item| item.name = label.clone());
    let needs = pack.requirements();

    let selection = match &pack.listing {
        Listing::Modrinth(index) => select_modrinth(state, &plugin, index),
        Listing::CurseForge(manifest) => select_curseforge(state, &plugin, manifest)?,
    };
    let fetched = fetch_all(state, job, &selection.wanted, dir)?;

    let _placing = lock(&PLACING);
    // A new instance for the pack, which becomes the one in use, unless the
    // user keeps the current one.
    let target = if here {
        downloads::update(state, job, |item| item.state = DownloadState::Installing);
        let settings = state.settings().clone();
        let current = instances::active(&plugin, &settings).ok_or_else(|| {
            CommandError::Message("Pick an instance next to Play first.".into())
        })?;
        current.name
    } else {
        wait_installs(state, game, job);
        downloads::update(state, job, |item| item.state = DownloadState::Installing);
        let created = instances::create(
            state,
            game,
            &label,
            needs.game_version.clone(),
            needs.loader.clone(),
            needs.loader_version.clone(),
        )?;
        instances::switch_now(state, game, &created.id)?;
        created.name
    };
    state.wait_deployed(game, Duration::from_secs(300));

    service::record(state, game, &format!("Before installing {label}"))?;
    let mods_dir = state.dirs.mods_dir(game);
    fs::create_dir_all(&mods_dir)?;
    let root = root_type(&plugin);
    let mut folders: Vec<String> = Vec::new();
    let mut disabled: Vec<String> = Vec::new();
    for Fetched { file, local } in &fetched {
        let is_mod = file.target.starts_with("mods")
            && file.target.extension().is_some_and(|ext| ext == "jar");
        if !is_mod && root.is_none() {
            continue;
        }
        let dest = modwake_install::unique_dir(&mods_dir, &display_name(&file.target));
        fs::create_dir_all(&dest)?;
        let inside = if is_mod {
            dest.join(file.target.file_name().unwrap_or_default())
        } else {
            dest.join(&file.target)
        };
        if let Some(parent) = inside.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::rename(local, &inside).is_err() {
            fs::copy(local, &inside)?;
        }
        if is_mod {
            classify(&plugin, &dest)?;
        } else if let Some(kind) = &root {
            library::write_mod_type(&dest, kind)?;
        }
        library::write_source(
            &dest,
            &ModSource {
                installed_at: Some(now()),
                remote: file.remote.clone(),
                ..ModSource::default()
            },
        )?;
        let folder = folder_of(&dest);
        if file.disabled {
            disabled.push(folder.clone());
        }
        folders.push(folder);
    }

    if let Some(kind) = &root {
        let dest = modwake_install::unique_dir(
            &mods_dir,
            &modwake_install::sanitize_name(&format!("{name} files")),
        );
        fs::create_dir_all(&dest)?;
        if extract_overrides(&pack, &dest)? {
            library::write_mod_type(&dest, kind)?;
            library::write_source(
                &dest,
                &ModSource {
                    installed_at: Some(now()),
                    ..ModSource::default()
                },
            )?;
            folders.push(folder_of(&dest));
        } else {
            let _ = fs::remove_dir_all(&dest);
        }
    }

    let entries = service::refresh_mods(state, game)?;
    let enable: Vec<i64> = entries
        .iter()
        .filter(|entry| folders.contains(&entry.folder) && !disabled.contains(&entry.folder))
        .map(|entry| entry.id)
        .collect();
    state.mods().set_enabled_many(&enable, true)?;
    if here {
        // Alone in a new instance, the pack needs nothing to tell it apart.
        separators::add_group(state, game, &name, &folders)?;
    }
    service::request_deploy(state, game);
    state.emit("mods-changed", game.clone());

    if let Listing::Modrinth(Index {
        summary: Some(summary),
        ..
    }) = &pack.listing
    {
        state.log(&format!("modpack {label}: {summary}"));
    }
    report(state, game, &label, &target, here, &needs, &selection);
    Ok(())
}

fn folder_of(dest: &Path) -> String {
    dest.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Tells the user where the pack went and what is left to do.
fn report(
    state: &AppState,
    game: &GameId,
    label: &str,
    target: &str,
    here: bool,
    needs: &Requirements,
    selection: &Selection,
) {
    let route = format!("/game/{game}");
    let page = Some((route.as_str(), "Open game"));
    let message = if here {
        format!("{label} is installed in the instance {target}.")
    } else {
        format!("{label} is installed in its own instance.")
    };
    state.notice("success", &message, page);
    if let (Some(version), Some(loader)) = (&needs.game_version, &needs.loader) {
        let loader = match &needs.loader_version {
            Some(number) => format!("{loader} {number}"),
            None => loader.clone(),
        };
        state.notice(
            "info",
            &format!("The modpack needs version {version} with {loader}."),
            page,
        );
    }
    if selection.skipped > 0 {
        state.notice(
            "warning",
            &format!("Files of the modpack left out: {}.", selection.skipped),
            None,
        );
    }
    if !selection.manual.is_empty() {
        const SHOWN: usize = 5;
        for (name, page) in &selection.manual {
            state.log(&format!("{label}: download {name} by hand from {page}"));
        }
        let names: Vec<&str> = selection
            .manual
            .iter()
            .take(SHOWN)
            .map(|(name, _)| name.as_str())
            .collect();
        let more = selection.manual.len().saturating_sub(SHOWN);
        let more = if more > 0 {
            format!(" (+{more})")
        } else {
            String::new()
        };
        state.notice(
            "warning",
            &format!(
                "Their authors only allow downloads from CurseForge, so get them there: {}{more}.",
                names.join(", ")
            ),
            None,
        );
    }
}

/// Installs a modpack from disk in the background.
pub fn start_local(
    state: &Arc<AppState>,
    game: &GameId,
    pack: PathBuf,
    here: bool,
) -> CommandResult<String> {
    let name = read_pack(&pack)?.label();
    let job = downloads::begin(state, game, DownloadKind::Mod, &name, None);
    let game = game.clone();
    downloads::spawn(state, job.clone(), move |state, job, dir| {
        install_file(state, job, &game, &pack, dir, here)
    });
    Ok(job)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_paths_stay_inside() {
        assert_eq!(
            safe_path("mods/a.jar"),
            Some(PathBuf::from("mods").join("a.jar"))
        );
        assert!(safe_path("../a.jar").is_none());
        assert!(safe_path("/etc/a").is_none());
        assert!(safe_path("C:/a").is_none());
    }

    #[test]
    fn modrinth_ids_come_from_cdn_urls() {
        assert_eq!(
            modrinth_ids("https://cdn.modrinth.com/data/EsAfCjCV/versions/N5XeV21r/appleskin.jar"),
            Some(("EsAfCjCV".into(), "N5XeV21r".into()))
        );
        assert_eq!(modrinth_ids("https://github.com/a/b.jar"), None);
    }

    const MANIFEST_TEXT: &str = r#"{
        "minecraft": {
            "version": "1.21.1",
            "modLoaders": [{ "id": "fabric-0.19.5", "primary": true }],
            "recommendedRam": 8192
        },
        "manifestType": "minecraftModpack",
        "manifestVersion": 1,
        "name": "Heroes",
        "version": "2.7.5",
        "overrides": "overrides",
        "files": [{ "projectID": 324717, "fileID": 8591528, "required": true, "isLocked": false }]
    }"#;

    fn zip_with(path: &Path, files: &[(&str, &str)]) {
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn curseforge_packs_are_told_apart_from_bedrock() {
        let dir = tempfile::tempdir().unwrap();
        for (file, prefix) in [("top.zip", ""), ("nested.zip", "Heroes-2.7.5/")] {
            let path = dir.path().join(file);
            zip_with(
                &path,
                &[
                    (&format!("{prefix}manifest.json"), MANIFEST_TEXT),
                    (&format!("{prefix}overrides/config/a.json"), "{}"),
                    (&format!("{prefix}modlist.html"), ""),
                ],
            );
            assert!(is_pack(&path), "{file}");
            let pack = read_pack(&path).unwrap();
            assert_eq!(pack.label(), "Heroes 2.7.5");
            let needs = pack.requirements();
            assert_eq!(needs.loader.as_deref(), Some("fabric"));
            assert_eq!(needs.loader_version.as_deref(), Some("0.19.5"));
            assert_eq!(needs.game_version.as_deref(), Some("1.21.1"));
            let out = dir.path().join(format!("{file}-out"));
            assert!(extract_overrides(&pack, &out).unwrap());
            assert!(out.join("config/a.json").is_file());
            assert!(!out.join("modlist.html").exists());
        }

        let bedrock = dir.path().join("bedrock.zip");
        zip_with(
            &bedrock,
            &[("manifest.json", r#"{"format_version":2,"header":{},"modules":[]}"#)],
        );
        assert!(!is_pack(&bedrock));
        assert!(!is_pack(&dir.path().join("missing.zip")));
    }

    #[test]
    fn unpacked_curseforge_packs_work_too() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join(MANIFEST), MANIFEST_TEXT).unwrap();
        fs::create_dir_all(dir.path().join("overrides/config")).unwrap();
        fs::write(dir.path().join("overrides/config/a.json"), "{}").unwrap();
        assert!(is_pack(dir.path()));
        let pack = read_pack(dir.path()).unwrap();
        let out = tempfile::tempdir().unwrap();
        assert!(extract_overrides(&pack, out.path()).unwrap());
        assert!(out.path().join("config/a.json").is_file());
    }

    /// Reads a real CurseForge pack, zipped or not, given in `MW_CF_PACK`.
    #[test]
    #[ignore = "needs MW_CF_PACK"]
    fn reads_a_real_curseforge_pack() {
        let path = PathBuf::from(std::env::var("MW_CF_PACK").expect("MW_CF_PACK"));
        let pack = read_pack(&path).expect("read");
        let Listing::CurseForge(manifest) = &pack.listing else {
            panic!("not CurseForge");
        };
        assert!(!manifest.files.is_empty());
        println!("{} with {} files", pack.label(), manifest.files.len());
    }

    /// Looks up a real pack with the key in `MW_CF_KEY`, and downloads its
    /// three smallest files.
    #[test]
    #[ignore = "needs MW_CF_PACK, MW_CF_KEY and the network"]
    fn looks_up_a_real_curseforge_pack() {
        let path = PathBuf::from(std::env::var("MW_CF_PACK").expect("MW_CF_PACK"));
        let pack = read_pack(&path).expect("read");
        let Listing::CurseForge(manifest) = &pack.listing else {
            panic!("not CurseForge");
        };
        let root = tempfile::tempdir().unwrap();
        let state = AppState::load(modwake_storage::AppDirs::new(root.path())).unwrap();
        state.settings().curseforge_api_key = std::env::var("MW_CF_KEY").ok();
        let listed: Vec<(u64, u64)> = manifest
            .files
            .iter()
            .map(|file| (file.project, file.file))
            .collect();
        let (mut files, missing) = curseforge::pack_files(&state, &listed).expect("look up");
        let count = |folder| files.iter().filter(|file| file.folder == folder).count();
        println!(
            "{} listed, {missing} missing, {} without download, {} mods, {} resource packs, {} shaders, {} other",
            listed.len(),
            files.iter().filter(|file| file.url.is_none()).count(),
            count(Some("mods")),
            count(Some("resourcepacks")),
            count(Some("shaderpacks")),
            count(None),
        );
        assert!(files.iter().filter(|f| f.url.is_some()).all(|f| f.sha1.is_some()));
        files.retain(|file| file.url.is_some());
        files.sort_by_key(|file| file.size);
        let wanted: Vec<Wanted> = files
            .into_iter()
            .take(3)
            .map(|file| Wanted {
                url: file.url.unwrap(),
                hash: Expected::Sha1(file.sha1.unwrap()),
                target: PathBuf::from("mods").join(file.file_name),
                disabled: false,
                size: file.size,
                remote: None,
            })
            .collect();
        assert_eq!(fetch_all(&state, "job", &wanted, root.path()).unwrap().len(), 3);
    }

    #[test]
    fn requirements_name_the_loader() {
        let index: Index = serde_json::from_str(
            r#"{"name":"P","files":[],"dependencies":{"fabric-loader":"0.19.3","minecraft":"1.20.1"}}"#,
        )
        .unwrap();
        let needs = requirements(&index);
        assert_eq!(needs.loader.as_deref(), Some("fabric"));
        assert_eq!(needs.loader_version.as_deref(), Some("0.19.3"));
        assert_eq!(needs.game_version.as_deref(), Some("1.20.1"));
    }
}
