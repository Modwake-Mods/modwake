//! Files that were already in the game folder where a mod goes: what the
//! user decided about each one, and the links of mods about to be replaced.

use std::{collections::BTreeMap, fs, path::Path};

use modwake_core::{ExistingChoice, ExistingFiles, GameId};
use modwake_install::{refresh_stamps, Existing, Plan};

use crate::{
    error::{CommandError, CommandResult},
    state::AppState,
};

/// Answers by lowercase path. Replaced and adopted files need theirs only
/// for the next deployment; ignored ones until no mod wants the path.
type Answers = BTreeMap<String, ExistingChoice>;

fn key(path: &Path) -> String {
    let text = path.to_string_lossy();
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text.into_owned()
    }
}

/// The answers for one deployment. A missing or damaged file means none.
pub struct Decisions {
    answers: Answers,
    policy: ExistingFiles,
}

impl Decisions {
    pub fn load(state: &AppState, game: &GameId) -> Self {
        let answers = fs::read_to_string(state.dirs.existing_file(game))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let policy = state.settings().existing_files;
        Self { answers, policy }
    }

    pub fn decide(&self, target: &Path) -> Existing {
        match self.answers.get(&key(target)) {
            Some(ExistingChoice::Overwrite) => Existing::Overwrite,
            Some(ExistingChoice::Adopt) => Existing::Adopt,
            // An older "ignore" gives way when the user now replaces them all.
            Some(ExistingChoice::Ignore) if self.policy != ExistingFiles::Overwrite => {
                Existing::Ignore
            }
            _ => match self.policy {
                ExistingFiles::Ask => Existing::Ask,
                ExistingFiles::Ignore => Existing::Skip,
                ExistingFiles::Overwrite => Existing::Overwrite,
            },
        }
    }

    /// Forgets the answers that were used or that no mod needs any more, so
    /// enabling a mod again asks again.
    pub fn after(mut self, state: &AppState, game: &GameId, plan: &Plan) -> CommandResult<()> {
        let before = self.answers.len();
        self.answers.retain(|path, choice| {
            *choice == ExistingChoice::Ignore && plan.contains(Path::new(path))
        });
        if self.answers.len() == before {
            return Ok(());
        }
        save(state, game, &self.answers)
    }
}

fn save(state: &AppState, game: &GameId, answers: &Answers) -> CommandResult<()> {
    let path = state.dirs.existing_file(game);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(answers)
        .map_err(|err| CommandError::Internal(err.to_string()))?;
    fs::write(path, text)?;
    Ok(())
}

/// Stores the user's answers. The caller deploys again afterwards.
pub fn answer(
    state: &AppState,
    game: &GameId,
    paths: &[String],
    choice: ExistingChoice,
) -> CommandResult<()> {
    let _guard = crate::state::lock(&state.deploy_lock);
    let mut answers = Decisions::load(state, game).answers;
    for path in paths {
        answers.insert(key(Path::new(path)), choice);
    }
    save(state, game, &answers)
}

/// Notes how the files of a mod look in the game folder, in every instance,
/// before its library folder is replaced or removed. Without this the links
/// of the old files could not be told from files of the user.
pub fn remember_links(state: &AppState, game: &GameId, mod_dir: &Path) -> CommandResult<()> {
    let _guard = crate::state::lock(&state.deploy_lock);
    let mut mods = state.mods();
    let mut keys = mods.deployed_keys(&format!("{game}@"))?;
    keys.push(game.as_str().to_owned());
    for key in keys {
        let mut records = mods.deployed_key(&key)?;
        if refresh_stamps(&mut records, mod_dir) {
            mods.set_deployed_key(&key, &records)?;
        }
    }
    Ok(())
}
