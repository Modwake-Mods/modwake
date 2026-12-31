//! Modrinth modpacks (`.mrpack`). A pack is a zip with `modrinth.index.json`,
//! which lists the files to download with their hashes, and `overrides/`
//! (plus `client-overrides/`) with files copied as they are, mostly configs.
//!
//! Each pack goes into a new instance, made for the game version and loader
//! the pack asks for. Every listed file becomes its own mod in the library,
//! so it can be turned off, updated or replaced alone; the overrides become
//! one more mod. All of them are grouped under a separator named after the
//! pack.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

use modwake_core::{DownloadKind, DownloadState, GameId};
use modwake_plugin::Plugin;
use serde::Deserialize;
use sha2::{Digest, Sha512};

use crate::{
    catalog::{agent, USER_AGENT},
    commands::mods::classify,
    downloads,
    error::{CommandError, CommandResult},
    instances,
    library::{self, ModSource, RemoteSource},
    separators, service,
    state::{lock, now, AppState},
};

const INDEX: &str = "modrinth.index.json";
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

fn read_index(pack: &Path) -> CommandResult<Index> {
    let file = File::open(pack)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| bad_pack())?;
    let entry = zip.by_name(INDEX).map_err(|_| bad_pack())?;
    if entry.size() > MAX_INDEX {
        return Err(bad_pack());
    }
    let mut text = String::new();
    entry.take(MAX_INDEX).read_to_string(&mut text)?;
    let index: Index = serde_json::from_str(&text).map_err(|_| bad_pack())?;
    if index.files.len() > MAX_FILES {
        return Err(CommandError::Message(
            "This modpack lists too many files.".into(),
        ));
    }
    Ok(index)
}

fn bad_pack() -> CommandError {
    CommandError::Message("This file is not a Modrinth modpack (.mrpack).".into())
}

fn sha512_of(path: &Path) -> CommandResult<String> {
    let mut hasher = Sha512::new();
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

/// One downloaded file, ready to become a mod.
struct Fetched {
    /// Path inside the instance, without a `.disabled` suffix.
    target: PathBuf,
    local: PathBuf,
    disabled: bool,
    url: String,
}

/// Downloads the pack's files in parallel into `dir`. Files the client does
/// not use and files from hosts the format does not allow are skipped.
fn fetch_all(
    state: &AppState,
    job: &str,
    plugin: &Plugin,
    index: &Index,
    dir: &Path,
) -> CommandResult<(Vec<Fetched>, usize)> {
    let denied = state.settings().denied(&plugin.manifest.game.id);
    let sandbox = plugin.sandbox(&[], &denied);
    let mut wanted = Vec::new();
    let mut skipped = 0;
    for (n, file) in index.files.iter().enumerate() {
        if file
            .env
            .as_ref()
            .is_some_and(|env| env.client == "unsupported")
        {
            continue;
        }
        let Some(target) = safe_path(&file.path) else {
            skipped += 1;
            continue;
        };
        let url = file.downloads.iter().find(|url| {
            host_of(url).is_some_and(|host| {
                ALLOWED_HOSTS.contains(&host) && sandbox.check_host(host).is_ok()
            })
        });
        let (Some(url), Some(hash)) = (url, file.hashes.get("sha512")) else {
            skipped += 1;
            continue;
        };
        let name = target.to_string_lossy().into_owned();
        let disabled = name.ends_with(".disabled");
        let target = if disabled {
            PathBuf::from(name.trim_end_matches(".disabled"))
        } else {
            target
        };
        wanted.push((
            n,
            url.clone(),
            hash.to_ascii_lowercase(),
            target,
            disabled,
            file.file_size,
        ));
    }

    let total: u64 = wanted.iter().map(|item| item.5).sum();
    downloads::update(state, job, |item| {
        downloads::started(item);
        item.total = Some(total);
        item.received = 0;
        item.file_name = format!("{} files", wanted.len());
    });

    let counter = AtomicU64::new(0);
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Fetched>> = Mutex::new(Vec::new());
    let failure: Mutex<Option<CommandError>> = Mutex::new(None);
    let done = std::sync::atomic::AtomicBool::new(false);

    let (counter, next, results_ref, failure_ref, done_ref, wanted_ref) =
        (&counter, &next, &results, &failure, &done, &wanted);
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
                    let Some((n, url, hash, target, disabled, _)) = wanted_ref.get(at) else {
                        break;
                    };
                    let local = dir
                        .join("files")
                        .join(n.to_string())
                        .join(target.file_name().unwrap_or_default());
                    let outcome = fetch(url, &local, counter).and_then(|()| {
                        if sha512_of(&local)? == *hash {
                            Ok(())
                        } else {
                            Err(CommandError::Message(format!(
                                "{} does not match the modpack's hash, so nothing was installed.",
                                target.display()
                            )))
                        }
                    });
                    match outcome {
                        Ok(()) => lock(results_ref).push(Fetched {
                            target: target.clone(),
                            local,
                            disabled: *disabled,
                            url: url.clone(),
                        }),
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
    fetched.sort_by(|a, b| a.target.cmp(&b.target));
    Ok((fetched, skipped))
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

/// Copies `overrides/` and then `client-overrides/` from the pack into
/// `dest`, keeping their folders. Returns whether anything was copied.
fn extract_overrides(pack: &Path, dest: &Path) -> CommandResult<bool> {
    let file = File::open(pack)?;
    let mut zip = zip::ZipArchive::new(file).map_err(|_| bad_pack())?;
    let mut written = 0u64;
    let mut any = false;
    for prefix in ["overrides/", "client-overrides/"] {
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i).map_err(|_| bad_pack())?;
            let Some(name) = entry.enclosed_name() else {
                continue;
            };
            let name = name.to_string_lossy().replace('\\', "/");
            let Some(rest) = name.strip_prefix(prefix) else {
                continue;
            };
            let Some(relative) = safe_path(rest) else {
                continue;
            };
            let out = dest.join(relative);
            if entry.is_dir() {
                fs::create_dir_all(&out)?;
                continue;
            }
            written += entry.size();
            if written > MAX_OVERRIDES {
                return Err(CommandError::Message(
                    "The modpack's extra files are too large.".into(),
                ));
            }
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

/// Installs a downloaded `.mrpack` into a new instance of `game`. Progress
/// goes to download entry `job`.
/// Installs a downloaded `.mrpack` into `game`: into a new instance made
/// for the pack, or with `here`, into the instance in use.
pub fn install_file(
    state: &AppState,
    job: &str,
    game: &GameId,
    pack: &Path,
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
    let index = read_index(pack)?;
    let name = if index.name.trim().is_empty() {
        "Modpack".to_owned()
    } else {
        index.name.trim().to_owned()
    };
    let label = if index.version_id.is_empty() {
        name.clone()
    } else {
        format!("{name} {}", index.version_id)
    };
    downloads::update(state, job, |item| item.name = label.clone());
    let needs = requirements(&index);

    let (fetched, skipped) = fetch_all(state, job, &plugin, &index, dir)?;
    downloads::update(state, job, |item| item.state = DownloadState::Installing);

    // A new instance for the pack, which becomes the one in use, unless the
    // user keeps the current one.
    let target = if here {
        let settings = state.settings().clone();
        let current = instances::active(&plugin, &settings).ok_or_else(|| {
            CommandError::Message("Pick an instance next to Play first.".into())
        })?;
        current.path
    } else {
        let created = instances::create(
            state,
            game,
            &label,
            needs.game_version.clone(),
            needs.loader.clone(),
            needs.loader_version.clone(),
        )?;
        instances::switch(state, game, &created.id)?;
        created.path
    };
    state.wait_deployed(game, Duration::from_secs(300));

    service::record(state, game, &format!("Before installing {label}"))?;
    let mods_dir = state.dirs.mods_dir(game);
    fs::create_dir_all(&mods_dir)?;
    let root = root_type(&plugin);
    let mut folders: Vec<String> = Vec::new();
    let mut disabled: Vec<String> = Vec::new();
    for item in &fetched {
        let is_mod = item.target.starts_with("mods")
            && item.target.extension().is_some_and(|ext| ext == "jar");
        if !is_mod && root.is_none() {
            continue;
        }
        let dest = modwake_install::unique_dir(&mods_dir, &display_name(&item.target));
        fs::create_dir_all(&dest)?;
        let inside = if is_mod {
            dest.join(item.target.file_name().unwrap_or_default())
        } else {
            dest.join(&item.target)
        };
        if let Some(parent) = inside.parent() {
            fs::create_dir_all(parent)?;
        }
        if fs::rename(&item.local, &inside).is_err() {
            fs::copy(&item.local, &inside)?;
        }
        if is_mod {
            classify(&plugin, &dest)?;
        } else if let Some(kind) = &root {
            library::write_mod_type(&dest, kind)?;
        }
        let ids = modrinth_ids(&item.url);
        library::write_source(
            &dest,
            &ModSource {
                installed_at: Some(now()),
                remote: ids.map(|(project_id, version_id)| RemoteSource {
                    provider: "modrinth".into(),
                    project_id,
                    version_id,
                    title: display_name(&item.target),
                    loader: needs.loader.clone(),
                    game_versions: needs.game_version.clone().into_iter().collect(),
                    ..RemoteSource::default()
                }),
                ..ModSource::default()
            },
        )?;
        let folder = dest
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if item.disabled {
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
        if extract_overrides(pack, &dest)? {
            library::write_mod_type(&dest, kind)?;
            library::write_source(
                &dest,
                &ModSource {
                    installed_at: Some(now()),
                    ..ModSource::default()
                },
            )?;
            folders.push(
                dest.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default(),
            );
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
    separators::add_group(state, game, &name, &folders)?;
    service::request_deploy(state, game);
    state.emit("mods-changed", game.clone());

    let mut message = if here {
        format!("{label} is installed in the instance in use: {target}.")
    } else {
        format!("{label} is installed in a new instance: {target}.")
    };
    if let (Some(version), Some(loader)) = (&needs.game_version, &needs.loader) {
        let loader_version = needs.loader_version.as_deref().unwrap_or("");
        message.push_str(&format!(
            " It needs Minecraft {version} with {loader} {loader_version}: set that up in your launcher for this folder."
        ));
    }
    if skipped > 0 {
        message.push_str(&format!(
            " {skipped} files from unknown sites were skipped."
        ));
    }
    if let Some(summary) = index.summary.filter(|s| !s.is_empty()) {
        state.log(&format!("modpack {label}: {summary}"));
    }
    state.notice(
        "info",
        &message,
        Some((&format!("/game/{game}"), "Open game")),
    );
    Ok(())
}

/// Installs a `.mrpack` file from disk in the background.
pub fn start_local(
    state: &Arc<AppState>,
    game: &GameId,
    pack: PathBuf,
    here: bool,
) -> CommandResult<String> {
    let index = read_index(&pack)?;
    let name = if index.name.is_empty() {
        "Modpack".to_owned()
    } else {
        index.name
    };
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
