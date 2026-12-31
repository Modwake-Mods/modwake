//! The Downloads list: catalog mods, tools and game plugins downloaded in the
//! background. Progress reaches the window as `downloads` events.

use std::{
    collections::HashMap,
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
    thread,
    time::{Duration, Instant},
};

use modwake_core::{DownloadInfo, DownloadKind, DownloadState, GameId};
use sha2::{Digest, Sha256};

use crate::{
    catalog::{agent, USER_AGENT},
    error::{CommandError, CommandResult},
    state::{lock, AppState},
};

const MAX_DOWNLOAD: u64 = 2 * 1024 * 1024 * 1024;

/// What the user asked of a running download.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Control {
    Pause,
    Cancel,
}

/// Requests from the window, by download id. Read by the download loop.
static CONTROLS: LazyLock<Mutex<HashMap<String, Control>>> = LazyLock::new(Mutex::default);

fn control(job: &str) -> Option<Control> {
    CONTROLS
        .lock()
        .unwrap_or_else(|poison| poison.into_inner())
        .get(job)
        .copied()
}

fn set_control(job: &str, value: Option<Control>) {
    let mut controls = CONTROLS.lock().unwrap_or_else(|poison| poison.into_inner());
    match value {
        Some(value) => {
            controls.insert(job.to_owned(), value);
        }
        None => {
            controls.remove(job);
        }
    }
}

const CANCELLED: &str = "Download cancelled.";

fn cancelled() -> CommandError {
    CommandError::Message(CANCELLED.into())
}

/// Pauses a download that is receiving data. It keeps what it has and
/// goes on from there when resumed.
pub fn pause(state: &AppState, job: &str) {
    let pausable = lock(&state.downloads).iter().any(|item| {
        item.id == job
            && matches!(
                item.state,
                DownloadState::Queued | DownloadState::Downloading
            )
    });
    if pausable {
        set_control(job, Some(Control::Pause));
        update(state, job, |item| item.state = DownloadState::Paused);
    }
}

pub fn resume(state: &AppState, job: &str) {
    if control(job) == Some(Control::Pause) {
        set_control(job, None);
        update(state, job, |item| {
            if item.state == DownloadState::Paused {
                item.state = DownloadState::Downloading;
            }
        });
    }
}

/// Stops a download for good. One that is already installing finishes.
pub fn cancel(state: &AppState, job: &str) {
    let cancellable = lock(&state.downloads).iter().any(|item| {
        item.id == job
            && matches!(
                item.state,
                DownloadState::Queued | DownloadState::Downloading | DownloadState::Paused
            )
    });
    if cancellable {
        set_control(job, Some(Control::Cancel));
        update(state, job, |item| item.state = DownloadState::Cancelled);
    }
}

/// Waits while the download is paused. Errors when it is cancelled. Jobs
/// that fetch many files call it between files.
pub fn checkpoint(job: &str) -> CommandResult<bool> {
    let mut paused = false;
    loop {
        match control(job) {
            Some(Control::Cancel) => return Err(cancelled()),
            Some(Control::Pause) => {
                paused = true;
                thread::sleep(Duration::from_millis(200));
            }
            None => return Ok(paused),
        }
    }
}

fn emit(state: &AppState) {
    state.emit("downloads", lock(&state.downloads).clone());
}

/// Marks a queued entry as downloading. A paused or cancelled one stays so.
pub fn started(item: &mut DownloadInfo) {
    if item.state == DownloadState::Queued {
        item.state = DownloadState::Downloading;
    }
}

/// Changes one entry of the list and tells the window.
pub fn update(state: &AppState, id: &str, change: impl FnOnce(&mut DownloadInfo)) {
    if let Some(item) = lock(&state.downloads).iter_mut().find(|item| item.id == id) {
        change(item);
    }
    emit(state);
}

/// Adds a queued entry and returns its id.
pub fn begin(
    state: &AppState,
    game: &GameId,
    kind: DownloadKind,
    name: &str,
    icon: Option<String>,
) -> String {
    let id = state.unique_id();
    lock(&state.downloads).push(DownloadInfo {
        id: id.clone(),
        game_id: game.clone(),
        kind,
        name: name.to_owned(),
        icon,
        file_name: String::new(),
        state: DownloadState::Queued,
        received: 0,
        total: None,
        error: None,
    });
    emit(state);
    id
}

/// Takes an entry off the list, as if it had never started.
pub fn dismiss(state: &AppState, job: &str) {
    lock(&state.downloads).retain(|item| item.id != job);
    emit(state);
}

/// Whether an entry of this kind and name is still running for the game.
pub fn is_running(state: &AppState, game: &GameId, kind: DownloadKind, name: &str) -> bool {
    lock(&state.downloads).iter().any(|item| {
        &item.game_id == game && item.kind == kind && item.name == name && !item.state.finished()
    })
}

/// Runs `work` on its own thread with a scratch folder, and marks the entry
/// done or failed. The scratch folder is deleted afterwards.
pub fn spawn(
    state: &Arc<AppState>,
    job: String,
    work: impl FnOnce(&AppState, &str, &Path) -> CommandResult<()> + Send + 'static,
) {
    let state = Arc::clone(state);
    thread::spawn(move || {
        let dir = state.dirs.downloads().join(&job);
        let result = fs::create_dir_all(&dir)
            .map_err(CommandError::from)
            .and_then(|()| work(&state, &job, &dir));
        finish(&state, &job, result);
        let _ = fs::remove_dir_all(&dir);
    });
}

/// Marks an entry done, failed or, when the user stopped it, cancelled.
pub fn finish(state: &AppState, job: &str, result: CommandResult<()>) {
    let stopped = control(job) == Some(Control::Cancel);
    set_control(job, None);
    match result {
        _ if stopped => update(state, job, |item| {
            item.state = DownloadState::Cancelled;
            item.error = None;
        }),
        Ok(()) => update(state, job, |item| item.state = DownloadState::Done),
        Err(err) => {
            eprintln!("download failed: {err}");
            let message = err.user_message();
            update(state, job, |item| {
                item.state = DownloadState::Failed;
                item.error = Some(message);
            });
        }
    }
}

/// The file name a URL points at, made safe for the disk.
pub fn file_name(url: &str, fallback: &str) -> String {
    let path = url.split(['?', '#']).next().unwrap_or_default();
    let last = path.rsplit('/').next().unwrap_or_default();
    let decoded = last.replace("%20", " ");
    let name = modwake_install::sanitize_name(&decoded);
    if name.is_empty() {
        fallback.to_owned()
    } else {
        name
    }
}

/// Downloads `url` into `dir`, reporting progress on entry `job`. When
/// `sha256` is given, a file with another hash is refused.
pub fn fetch(
    state: &AppState,
    job: &str,
    url: &str,
    dir: &Path,
    sha256: Option<&str>,
) -> CommandResult<PathBuf> {
    let name = file_name(url, "download");
    let path = dir.join(&name);
    update(state, job, |item| {
        if item.state == DownloadState::Queued {
            item.state = DownloadState::Downloading;
        }
        item.file_name = name.clone();
    });
    download(state, job, url, &path)?;
    if let Some(expected) = sha256 {
        verify(&path, expected)?;
    }
    Ok(path)
}

pub fn verify(path: &Path, expected: &str) -> CommandResult<()> {
    let mut hasher = Sha256::new();
    let mut file = File::open(path)?;
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    let actual: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if actual.eq_ignore_ascii_case(expected.trim()) {
        Ok(())
    } else {
        Err(CommandError::Message(
            "The downloaded file is not the expected one, so it was not installed."
                .into(),
        ))
    }
}

/// Streams `url` to `path`, reporting progress on entry `job`.
/// Percent-encodes what an address may not hold as is. Sites such as the
/// Nexus Mods CDN hand out links with spaces or brackets in the file name.
pub(crate) fn encode_url(url: &str) -> String {
    let start = url.find("://").map_or(0, |at| at + 3);
    let path_at = url[start..].find('/').map_or(url.len(), |at| start + at);
    let mut out = String::with_capacity(url.len());
    out.push_str(&url[..path_at]);
    for c in url[path_at..].chars() {
        let keep = c.is_ascii_graphic()
            && !matches!(
                c,
                '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}' | '[' | ']'
            );
        if keep {
            out.push(c);
        } else {
            let mut bytes = [0u8; 4];
            for byte in c.encode_utf8(&mut bytes).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

pub fn download(state: &AppState, job: &str, url: &str, path: &Path) -> CommandResult<()> {
    let url = encode_url(url);
    let mut out = File::create(path)?;
    let mut received = 0u64;
    let mut total = None;
    // Each pass reads until the end, a pause or a cancel. After a pause the
    // next pass asks for the rest (a range); a site that ignores ranges
    // sends the whole file again, so it starts over.
    loop {
        checkpoint(job)?;
        let mut request = agent().get(&url).header("User-Agent", USER_AGENT);
        if received > 0 {
            request = request.header("Range", &format!("bytes={received}-"));
        }
        let mut response = request
            .config()
            .timeout_global(Some(Duration::from_secs(1800)))
            .build()
            .call()
            .map_err(|err| CommandError::Network(err.to_string()))?;
        if received > 0 && response.status().as_u16() != 206 {
            out = File::create(path)?;
            received = 0;
        } else if received > 0 {
            out = OpenOptions::new().append(true).open(path)?;
        }
        let length = response.body().content_length();
        if received == 0 {
            total = length;
        }
        if total.is_some_and(|size| size > MAX_DOWNLOAD) {
            return Err(CommandError::Message(
                "The file is too large to download.".into(),
            ));
        }
        update(state, job, |item| {
            item.total = total.or(item.total);
            if item.state != DownloadState::Paused && item.state != DownloadState::Cancelled {
                item.state = DownloadState::Downloading;
            }
        });
        let mut reader = response.body_mut().as_reader();
        let mut buffer = vec![0u8; 64 * 1024];
        let mut last = Instant::now();
        let mut interrupted = false;
        loop {
            if control(job).is_some() {
                interrupted = true;
                break;
            }
            let read = reader
                .read(&mut buffer)
                .map_err(|err| CommandError::Network(err.to_string()))?;
            if read == 0 {
                break;
            }
            out.write_all(&buffer[..read])?;
            received += read as u64;
            if received > MAX_DOWNLOAD {
                return Err(CommandError::Message(
                    "The file is too large to download.".into(),
                ));
            }
            if last.elapsed() > Duration::from_millis(150) {
                last = Instant::now();
                update(state, job, |item| {
                    item.received = received;
                    item.total = total.or(item.total);
                });
            }
        }
        out.flush()?;
        update(state, job, |item| item.received = received);
        if !interrupted {
            break;
        }
    }
    Ok(())
}

/// Forgets finished and failed downloads.
pub fn clear_finished(state: &AppState) -> Vec<DownloadInfo> {
    let list = {
        let mut downloads = lock(&state.downloads);
        downloads.retain(|item| !item.state.finished());
        downloads.clone()
    };
    state.emit("downloads", list.clone());
    list
}

#[cfg(test)]
mod tests {
    use super::encode_url;

    #[test]
    fn encodes_unsafe_characters() {
        assert_eq!(
            encode_url(
                "https://cf-files.nexusmods.com/a/Content Patcher [2.0].zip?md5=x&expires=1"
            ),
            "https://cf-files.nexusmods.com/a/Content%20Patcher%20%5B2.0%5D.zip?md5=x&expires=1"
        );
        assert_eq!(
            encode_url("https://cdn.modrinth.com/a%20b.jar"),
            "https://cdn.modrinth.com/a%20b.jar"
        );
    }
}
