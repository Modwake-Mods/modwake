//! Knows whether a game is running, so Play can turn into Stop.
//!
//! A game counts as running while a process whose program lives in the game
//! folder (or is one of its launchers' programs) is alive. Store launchers
//! start the game a few seconds later, so a launch is remembered for a while
//! and reported as starting.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use modwake_core::GameId;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, RefreshKind, System, UpdateKind};

use crate::state::lock;

/// How long a launch counts as starting when no process showed up yet.
const STARTING: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Processes {
    launched: Mutex<HashMap<GameId, Instant>>,
    system: Mutex<Option<System>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunState {
    Stopped,
    Starting,
    Running,
}

impl Processes {
    /// Remembers that the game was just started.
    pub fn launched(&self, game: &GameId) {
        lock(&self.launched).insert(game.clone(), Instant::now());
    }

    fn matching<T>(
        &self,
        programs: &Programs,
        mut each: impl FnMut(&sysinfo::Process) -> T,
    ) -> Vec<T> {
        let mut system = lock(&self.system);
        let system = match system.as_mut() {
            Some(system) => system,
            None => {
                let refresh = RefreshKind::nothing().with_processes(ProcessRefreshKind::nothing());
                match System::new_with_specifics(refresh) {
                    Ok(created) => system.insert(created),
                    Err(err) => {
                        eprintln!("cannot list processes: {err}");
                        return Vec::new();
                    }
                }
            }
        };
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet),
        );
        system
            .processes()
            .values()
            .filter(|process| programs.owns(process))
            .map(&mut each)
            .collect()
    }

    pub fn state(&self, game: &GameId, programs: &Programs) -> RunState {
        if !self.matching(programs, |_| ()).is_empty() {
            lock(&self.launched).remove(game);
            return RunState::Running;
        }
        let mut launched = lock(&self.launched);
        match launched.get(game) {
            Some(at) if at.elapsed() < STARTING => RunState::Starting,
            Some(_) => {
                launched.remove(game);
                RunState::Stopped
            }
            None => RunState::Stopped,
        }
    }

    /// Ends every process of the game. Returns how many were stopped.
    pub fn stop(&self, game: &GameId, programs: &Programs) -> usize {
        lock(&self.launched).remove(game);
        self.matching(programs, sysinfo::Process::kill)
            .into_iter()
            .filter(|killed| *killed)
            .count()
    }
}

/// The programs that belong to a game: anything inside its folder, plus
/// launcher programs installed elsewhere. `names` are the file names of the
/// game's programs, used when the system hides a process's full path (for
/// example a game that runs as administrator).
pub struct Programs {
    pub game_dir: PathBuf,
    pub extra: Vec<PathBuf>,
    pub names: Vec<String>,
}

impl Programs {
    fn owns(&self, process: &sysinfo::Process) -> bool {
        match process.exe() {
            Some(exe) if !exe.as_os_str().is_empty() => self.contains(exe),
            _ => {
                let name = process.name().to_string_lossy().to_lowercase();
                self.names.iter().any(|known| known.to_lowercase() == name)
            }
        }
    }

    fn contains(&self, exe: &Path) -> bool {
        let exe = normalize(exe);
        let inside = |root: &Path| {
            let root = normalize(root);
            let root = root.trim_end_matches('\\');
            exe.strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('\\'))
        };
        inside(&self.game_dir) || self.extra.iter().any(|program| normalize(program) == exe)
    }
}

/// Lower case, backslashes and no `\\?\` prefix, so paths written in
/// different ways compare equal.
fn normalize(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\").to_lowercase();
    if let Some(rest) = text.strip_prefix(r"\\?\unc\") {
        return format!(r"\\{rest}");
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) => rest.to_owned(),
        None => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_match_the_game_folder_only() {
        let programs = Programs {
            game_dir: PathBuf::from(r"C:\Games\Stardew Valley"),
            extra: vec![PathBuf::from(r"C:\Launchers\Minecraft.exe")],
            names: Vec::new(),
        };
        assert!(programs.contains(Path::new(r"C:\Games\Stardew Valley\StardewModdingAPI.exe")));
        assert!(programs.contains(Path::new(r"c:\games\stardew valley\sub\x.exe")));
        assert!(!programs.contains(Path::new(r"C:\Games\Stardew Valley 2\x.exe")));
        assert!(programs.contains(Path::new(r"C:\launchers\minecraft.exe")));
        assert!(programs.contains(Path::new(r"\\?\C:\Games\Stardew Valley\x.exe")));
        let slashes = Programs {
            game_dir: PathBuf::from("C:/Games/Stardew Valley/"),
            extra: Vec::new(),
            names: Vec::new(),
        };
        assert!(slashes.contains(Path::new(r"C:\Games\Stardew Valley\Stardew Valley.exe")));
    }
}
