use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError, RwLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};

use modwake_core::{DeployJob, DeployState, DownloadInfo, GameId};
use modwake_install::FomodInstaller;
use modwake_plugin::{load_plugins, ModTypeMatch, Plugin};
use modwake_storage::{AppDirs, ModStore, Settings, SettingsStore};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::error::{CommandError, CommandResult};

/// A FOMOD installer waiting for the user's choices.
pub struct FomodSession {
    pub game: GameId,
    /// Extracted archive, deleted when the session ends.
    pub staged: PathBuf,
    pub installer: FomodInstaller,
    /// Folder name for the new mod.
    pub name: String,
    /// Set when the installer replaces an existing mod (reinstall).
    pub replace: Option<String>,
    /// Kept copy of the archive, recorded in the new mod.
    pub archive: Option<PathBuf>,
}

/// An install waiting for the user to pick which mod type gets the mod.
pub struct PendingInstall {
    pub game: GameId,
    pub staged: PathBuf,
    pub name: String,
    pub matches: Vec<ModTypeMatch>,
    pub archive: Option<PathBuf>,
    /// Library folder of the mod this install replaces.
    pub replace: Option<String>,
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct QueueInner {
    waiting: VecDeque<GameId>,
    running: Option<(GameId, u32, u32)>,
}

/// Deployments waiting to run, one game at a time.
#[derive(Default)]
pub struct DeployQueue {
    inner: Mutex<QueueInner>,
    wake: Condvar,
}

impl DeployQueue {
    /// Adds a game unless it is already waiting.
    pub fn push(&self, game: &GameId) {
        let mut inner = lock(&self.inner);
        if !inner.waiting.contains(game) {
            inner.waiting.push_back(game.clone());
        }
        self.wake.notify_all();
    }

    /// Blocks until a game is waiting, then marks it running.
    pub fn next(&self) -> GameId {
        let mut inner = lock(&self.inner);
        loop {
            if let Some(game) = inner.waiting.pop_front() {
                inner.running = Some((game.clone(), 0, 0));
                return game;
            }
            inner = self
                .wake
                .wait(inner)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    pub fn progress(&self, done: u32, total: u32) {
        if let Some(running) = lock(&self.inner).running.as_mut() {
            running.1 = done;
            running.2 = total;
        }
    }

    pub fn finish(&self) {
        lock(&self.inner).running = None;
        self.wake.notify_all();
    }

    pub fn is_busy(&self, game: &GameId) -> bool {
        let inner = lock(&self.inner);
        inner.waiting.contains(game) || inner.running.as_ref().is_some_and(|(id, ..)| id == game)
    }

    pub fn jobs(&self, name: impl Fn(&GameId) -> String) -> Vec<DeployJob> {
        let inner = lock(&self.inner);
        let running = inner.running.iter().map(|(game, done, total)| DeployJob {
            game_id: game.clone(),
            game_name: name(game),
            state: DeployState::Running,
            done: *done,
            total: *total,
        });
        let waiting = inner.waiting.iter().map(|game| DeployJob {
            game_id: game.clone(),
            game_name: name(game),
            state: DeployState::Queued,
            done: 0,
            total: 0,
        });
        running.chain(waiting).collect()
    }
}

pub struct AppState {
    pub dirs: AppDirs,
    plugins: RwLock<Vec<Arc<Plugin>>>,
    pub app: OnceLock<AppHandle>,
    pub deploys: DeployQueue,
    /// Held while files are linked into a game folder.
    pub deploy_lock: Mutex<()>,
    pub downloads: Mutex<Vec<DownloadInfo>>,
    /// Games whose required tools are being downloaded.
    preparing: Mutex<HashSet<GameId>>,
    settings_store: SettingsStore,
    settings: Mutex<Settings>,
    mods: Mutex<ModStore>,
    fomod: Mutex<HashMap<String, FomodSession>>,
    pending: Mutex<HashMap<String, PendingInstall>>,
    /// Catalog metadata of downloads waiting in a wizard, by session.
    pending_remote: Mutex<HashMap<String, (crate::catalog::PendingRemote, bool)>>,
    /// Running games, for the Stop button.
    pub processes: crate::processes::Processes,
    /// Newer versions found online, by game and mod folder.
    pub updates: Mutex<HashMap<GameId, HashMap<String, modwake_core::ModUpdate>>>,
    /// Files the system opened with Modwake, until the window takes them.
    pub opened: Mutex<Vec<crate::assoc::OpenedFile>>,
    counter: AtomicU64,
}

impl AppState {
    pub fn load(dirs: AppDirs) -> CommandResult<Self> {
        let settings_store = SettingsStore::new(dirs.settings_file());
        let settings = settings_store.load()?;
        let mods = ModStore::open(&dirs.database_file())?;

        std::fs::create_dir_all(dirs.plugins())?;
        std::fs::create_dir_all(dirs.tools())?;
        let plugins = read_plugins(&dirs);
        // Leftovers of installs and downloads interrupted by a crash.
        let _ = std::fs::remove_dir_all(dirs.staging());
        let _ = std::fs::remove_dir_all(dirs.downloads());

        Ok(Self {
            dirs,
            plugins: RwLock::new(plugins),
            app: OnceLock::new(),
            deploys: DeployQueue::default(),
            deploy_lock: Mutex::new(()),
            downloads: Mutex::new(Vec::new()),
            preparing: Mutex::new(HashSet::new()),
            settings_store,
            settings: Mutex::new(settings),
            mods: Mutex::new(mods),
            fomod: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            pending_remote: Mutex::new(HashMap::new()),
            processes: crate::processes::Processes::default(),
            updates: Mutex::new(HashMap::new()),
            opened: Mutex::new(Vec::new()),
            counter: AtomicU64::new(0),
        })
    }

    pub fn plugin(&self, id: &GameId) -> CommandResult<Arc<Plugin>> {
        self.plugins
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|plugin| &plugin.manifest.game.id == id)
            .cloned()
            .ok_or_else(|| CommandError::UnknownGame(id.to_string()))
    }

    /// Every loaded game plugin.
    pub fn plugins(&self) -> Vec<Arc<Plugin>> {
        self.plugins
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Loads the plugin folder again, after a game was added or removed.
    pub fn reload_plugins(&self) {
        let plugins = read_plugins(&self.dirs);
        *self.plugins.write().unwrap_or_else(PoisonError::into_inner) = plugins;
    }

    pub fn game_name(&self, id: &GameId) -> String {
        self.plugin(id)
            .map(|plugin| plugin.manifest.game.name.clone())
            .unwrap_or_else(|_| id.to_string())
    }

    pub fn settings(&self) -> MutexGuard<'_, Settings> {
        lock(&self.settings)
    }

    pub fn mods(&self) -> MutexGuard<'_, ModStore> {
        lock(&self.mods)
    }

    pub fn fomod(&self) -> MutexGuard<'_, HashMap<String, FomodSession>> {
        lock(&self.fomod)
    }

    pub fn pending(&self) -> MutexGuard<'_, HashMap<String, PendingInstall>> {
        lock(&self.pending)
    }

    pub fn pending_remote(
        &self,
    ) -> MutexGuard<'_, HashMap<String, (crate::catalog::PendingRemote, bool)>> {
        lock(&self.pending_remote)
    }

    pub fn persist_settings(&self, settings: &Settings) -> CommandResult<()> {
        self.settings_store.save(settings)?;
        Ok(())
    }

    /// Sends an event to the window. Does nothing before the app is running.
    pub fn emit<T: Serialize + Clone>(&self, event: &str, payload: T) {
        if let Some(app) = self.app.get() {
            let _ = app.emit(event, payload);
        }
    }

    /// Shows a message in the window, with a button to `page` when given.
    /// Adds a line to `modwake.log` in the data folder, for problems the
    /// user may want to look up later.
    pub fn log(&self, line: &str) {
        use std::io::Write;
        eprintln!("{line}");
        let path = self.dirs.root().join("modwake.log");
        // Keep the log small: start over past 1 MB.
        if std::fs::metadata(&path).is_ok_and(|meta| meta.len() > 1_000_000) {
            let _ = std::fs::remove_file(&path);
        }
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let secs = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let _ = writeln!(file, "[{secs}] {line}");
        }
    }

    pub fn notice(&self, level: &str, message: &str, page: Option<(&str, &str)>) {
        if level == "error" || level == "warning" {
            self.log(&format!("{level}: {message}"));
        }
        self.emit(
            "notice",
            serde_json::json!({
                "level": level,
                "message": message,
                "page": page.map(|(route, _)| route),
                "pageLabel": page.map(|(_, label)| label),
            }),
        );
    }

    pub fn emit_deploy_queue(&self) {
        self.emit("deploy-queue", self.deploys.jobs(|id| self.game_name(id)));
    }

    /// Fails while the game is being deployed, so nothing changes under it.
    /// Also fails while the game folder is missing: mods cannot be deployed there.
    pub fn ensure_idle(&self, game: &GameId) -> CommandResult<()> {
        // Automatic deployments usually take a moment: wait for a short one
        // instead of refusing the change.
        self.wait_deployed(game, std::time::Duration::from_secs(3));
        if self.deploys.is_busy(game) {
            return Err(CommandError::Deploying);
        }
        if self.is_preparing(game) {
            return Err(CommandError::Preparing);
        }
        let plugin = &self.plugin(game)?;
        let path = crate::library::install_path(plugin, &self.settings());
        if !matches!(
            crate::library::status(plugin, path.as_deref()),
            modwake_core::GameStatus::Ready
        ) {
            return Err(CommandError::GameNotInstalled);
        }
        Ok(())
    }

    /// Waits up to `limit` for the game's deployments to finish.
    pub fn wait_deployed(&self, game: &GameId, limit: std::time::Duration) {
        let started = std::time::Instant::now();
        while self.deploys.is_busy(game) && started.elapsed() < limit {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    pub fn is_preparing(&self, game: &GameId) -> bool {
        lock(&self.preparing).contains(game)
    }

    /// Marks a game as waiting for its tools, or ready again. Returns false
    /// when the game was already in that state.
    pub fn set_preparing(&self, game: &GameId, preparing: bool) -> bool {
        let changed = if preparing {
            lock(&self.preparing).insert(game.clone())
        } else {
            lock(&self.preparing).remove(game)
        };
        if changed {
            self.emit("games-changed", game.clone());
        }
        changed
    }

    /// A short id that is unique for the lifetime of the process.
    pub fn unique_id(&self) -> String {
        let count = self.counter.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or_default();
        format!("{nanos:x}-{count}")
    }
}

fn read_plugins(dirs: &AppDirs) -> Vec<Arc<Plugin>> {
    let (plugins, failed) = load_plugins(&dirs.plugins(), Some(&dirs.tools()));
    for (path, err) in failed {
        eprintln!("plugin {} skipped: {err}", path.display());
    }
    plugins.into_iter().map(Arc::new).collect()
}

/// Unix time in seconds.
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}
