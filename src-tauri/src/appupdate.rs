//! Updates of Modwake itself, from the latest release of
//! github.com/Modwake-Mods/modwake.
//!
//! When a release is newer than this build, its Windows installer (the NSIS
//! `*-setup.exe` Tauri builds) is downloaded in the background, checked
//! against the SHA-256 GitHub lists for the file, and kept in the `updates`
//! folder. It runs when the user clicks Install, or at the next start.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use modwake_core::{DownloadKind, GameId};
use serde::{Deserialize, Serialize};

use crate::{
    catalog::{agent, USER_AGENT},
    downloads,
    error::{CommandError, CommandResult},
    state::{lock, AppState},
    updates::is_newer,
};

const LATEST: &str = "https://api.github.com/repos/Modwake-Mods/modwake/releases/latest";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// Wait after start before looking, so the first screen loads first.
const FIRST_CHECK: Duration = Duration::from_secs(10);
/// Installer options: no questions (passive) and open Modwake again after.
const INSTALLER_ARGS: &[&str] = &["/P", "/R"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateState {
    Downloading,
    Ready,
    Failed,
}

/// A newer Modwake, as the window shows it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppUpdate {
    pub version: String,
    /// Release notes, in Markdown.
    pub notes: String,
    /// The release page.
    pub page: String,
    pub state: UpdateState,
}

/// The downloaded installer waiting to run (`updates/pending.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Pending {
    version: String,
    file: String,
    sha256: String,
    #[serde(default)]
    notes: String,
    #[serde(default)]
    page: String,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    /// `sha256:<hex>`, computed by GitHub.
    digest: Option<String>,
}

static STATUS: Mutex<Option<AppUpdate>> = Mutex::new(None);

pub fn current_version() -> &'static str {
    CURRENT
}

pub fn status() -> Option<AppUpdate> {
    lock(&STATUS).clone()
}

fn set_status(state: &AppState, update: Option<AppUpdate>) {
    *lock(&STATUS) = update.clone();
    state.emit("app-update", update);
}

fn updates_dir(state: &AppState) -> PathBuf {
    state.dirs.root().join("updates")
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.chars().all(|c| c.is_ascii_hexdigit())
}

/// The downloaded installer, if it is newer than this build and intact.
fn read_pending(state: &AppState) -> Option<(Pending, PathBuf)> {
    let dir = updates_dir(state);
    let pending: Pending =
        serde_json::from_str(&fs::read_to_string(dir.join("pending.json")).ok()?).ok()?;
    let name = Path::new(&pending.file).file_name()?;
    let path = dir.join(name);
    let usable = is_newer(&pending.version, CURRENT)
        && is_hash(&pending.sha256)
        && path.is_file()
        && downloads::verify(&path, &pending.sha256).is_ok();
    usable.then_some((pending, path))
}

/// Looks for an update at start: a downloaded one installs now, else the
/// newest release is downloaded for later.
pub fn start(state: &Arc<AppState>) {
    if !cfg!(target_os = "windows") {
        return;
    }
    let state = Arc::clone(state);
    thread::spawn(move || {
        let automatic = state.settings().auto_update_app;
        match read_pending(&state) {
            Some((pending, path)) => {
                if automatic {
                    // The user did not click Install last time: install now.
                    if let Err(err) = run_installer(&state, &path) {
                        state.log(&format!("update installer did not start: {err}"));
                    }
                    return;
                }
                set_status(&state, Some(ready(&pending)));
                return;
            }
            // Old installers are no longer needed.
            None => {
                let _ = fs::remove_dir_all(updates_dir(&state));
            }
        }
        if !automatic {
            return;
        }
        thread::sleep(FIRST_CHECK);
        if let Err(err) = check(&state) {
            state.log(&format!("update check failed: {err}"));
        }
    });
}

fn ready(pending: &Pending) -> AppUpdate {
    AppUpdate {
        version: pending.version.clone(),
        notes: pending.notes.clone(),
        page: pending.page.clone(),
        state: UpdateState::Ready,
    }
}

fn fetch_release() -> CommandResult<Release> {
    agent()
        .get(LATEST)
        .header("User-Agent", USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|err| CommandError::Network(err.to_string()))?
        .body_mut()
        .read_json()
        .map_err(|err| CommandError::Network(err.to_string()))
}

/// The SHA-256 of an asset: GitHub's digest, else a `<name>.sha256` asset.
fn asset_hash(release: &Release, asset: &Asset) -> Option<String> {
    if let Some(hex) = asset
        .digest
        .as_deref()
        .and_then(|d| d.strip_prefix("sha256:"))
    {
        return is_hash(hex).then(|| hex.to_ascii_lowercase());
    }
    let side = release
        .assets
        .iter()
        .find(|a| a.name == format!("{}.sha256", asset.name))?;
    let text = agent()
        .get(&side.browser_download_url)
        .header("User-Agent", USER_AGENT)
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    let hex = text.split_whitespace().next()?.to_ascii_lowercase();
    is_hash(&hex).then_some(hex)
}

/// Asks GitHub for the newest release and downloads it when it is newer.
/// Returns the update, or `None` when Modwake is up to date.
pub fn check(state: &Arc<AppState>) -> CommandResult<Option<AppUpdate>> {
    if let Some(current) = status().filter(|u| u.state != UpdateState::Failed) {
        return Ok(Some(current));
    }
    if !cfg!(target_os = "windows") {
        return Err(CommandError::Message(
            "Updates are only offered for Windows so far.".into(),
        ));
    }
    let release = fetch_release()?;
    let version = release
        .tag_name
        .trim()
        .trim_start_matches(['v', 'V'])
        .to_owned();
    if release.draft || release.prerelease || !is_newer(&version, CURRENT) {
        set_status(state, None);
        return Ok(None);
    }
    let asset = release
        .assets
        .iter()
        .find(|a| {
            a.name.to_ascii_lowercase().ends_with("-setup.exe")
                && a.browser_download_url.starts_with("https://")
        })
        .ok_or_else(|| {
            CommandError::Message(format!(
                "Modwake {version} has no Windows installer yet. Try again later."
            ))
        })?;
    let sha256 = asset_hash(&release, asset).ok_or_else(|| {
        CommandError::Message(format!(
            "Modwake {version} could not be verified, so it was not downloaded."
        ))
    })?;
    let pending = Pending {
        version: version.clone(),
        file: modwake_install::sanitize_name(&asset.name),
        sha256,
        notes: release.body.clone().unwrap_or_default(),
        page: release.html_url.clone(),
    };
    let update = AppUpdate {
        state: UpdateState::Downloading,
        ..ready(&pending)
    };
    set_status(state, Some(update.clone()));

    let app = GameId::new("modwake")?;
    let job = downloads::begin(
        state,
        &app,
        DownloadKind::App,
        &format!("Modwake {version}"),
        None,
    );
    let url = asset.browser_download_url.clone();
    downloads::spawn(state, job, move |state, job, dir| {
        let result = save(state, job, dir, &url, &pending);
        match &result {
            Ok(()) => set_status(state, Some(ready(&pending))),
            Err(_) => set_status(
                state,
                Some(AppUpdate {
                    state: UpdateState::Failed,
                    ..ready(&pending)
                }),
            ),
        }
        result
    });
    Ok(Some(update))
}

/// Downloads the installer, checks it and keeps it for later.
fn save(
    state: &AppState,
    job: &str,
    dir: &Path,
    url: &str,
    pending: &Pending,
) -> CommandResult<()> {
    let downloaded = downloads::fetch(state, job, url, dir, Some(pending.sha256.as_str()))?;
    let target_dir = updates_dir(state);
    let _ = fs::remove_dir_all(&target_dir);
    fs::create_dir_all(&target_dir)?;
    let target = target_dir.join(&pending.file);
    // The scratch folder is deleted afterwards: move the file out, or copy it
    // when it sits on another drive.
    if fs::rename(&downloaded, &target).is_err() {
        fs::copy(&downloaded, &target)?;
    }
    let json = serde_json::to_string_pretty(pending)
        .map_err(|err| CommandError::Internal(err.to_string()))?;
    fs::write(target_dir.join("pending.json"), json)?;
    Ok(())
}

/// Runs the downloaded installer and closes Modwake so it can replace it.
pub fn install(state: &AppState) -> CommandResult<()> {
    let (_, path) = read_pending(state).ok_or_else(|| {
        CommandError::Message(
            "The update is not downloaded yet, or it is damaged. Check again.".into(),
        )
    })?;
    run_installer(state, &path)
}

fn run_installer(state: &AppState, path: &Path) -> CommandResult<()> {
    state.log(&format!("installing update {}", path.display()));
    Command::new(path).args(INSTALLER_ARGS).spawn()?;
    if let Some(app) = state.app.get() {
        app.exit(0);
    }
    Ok(())
}
