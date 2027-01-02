//! Libraries: each instance of a game has its own mods, links, profiles and
//! restore points. The rows of the instance in use are stored under the game
//! id, like those of any other game; the rest wait under `game@instance`.
//! Switching instances swaps the keys in one transaction.

use modwake_core::GameId;
use rusqlite::{params, OptionalExtension, Transaction};

use crate::{
    dirs::DEFAULT_LIBRARY,
    error::StorageError,
    history::{ModState, Snapshot},
    mods::ModStore,
};

pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS libraries (
        game_id  TEXT PRIMARY KEY,
        instance TEXT NOT NULL
    );
";

/// Tables whose rows belong to a library, by their `game_id` column.
const TABLES: [&str; 4] = ["mods", "deployed", "profiles", "restore_points"];

/// Key of the rows of an instance that is not in use.
pub fn parked_key(game: &GameId, instance: &str) -> String {
    format!("{game}@{instance}")
}

/// Whether a key belongs to an instance that is not in use. Game ids never
/// hold an `@`.
pub(crate) fn is_parked(key: &str) -> bool {
    key.contains('@')
}

fn move_rows(tx: &Transaction<'_>, from: &str, to: &str) -> Result<(), StorageError> {
    for table in TABLES {
        tx.execute(
            &format!("UPDATE OR REPLACE {table} SET game_id = ?2 WHERE game_id = ?1"),
            params![from, to],
        )?;
    }
    Ok(())
}

fn remember(tx: &Transaction<'_>, game: &GameId, instance: &str) -> Result<(), StorageError> {
    tx.execute(
        "INSERT INTO libraries (game_id, instance) VALUES (?1, ?2)
         ON CONFLICT (game_id) DO UPDATE SET instance = excluded.instance",
        params![game.as_str(), instance],
    )?;
    Ok(())
}

impl ModStore {
    /// The instance whose rows are in use. `None` until the game's instances
    /// have libraries of their own.
    pub fn library(&self, game: &GameId) -> Result<Option<String>, StorageError> {
        Ok(self
            .conn
            .query_row(
                "SELECT instance FROM libraries WHERE game_id = ?1",
                [game.as_str()],
                |row| row.get(0),
            )
            .optional()?)
    }

    /// Puts the rows in use aside and takes those of another instance.
    pub fn switch_library(&mut self, game: &GameId, to: &str) -> Result<(), StorageError> {
        let current = self
            .library(game)?
            .unwrap_or_else(|| DEFAULT_LIBRARY.to_owned());
        let tx = self.conn.transaction()?;
        if current != to {
            move_rows(&tx, game.as_str(), &parked_key(game, &current))?;
            move_rows(&tx, &parked_key(game, to), game.as_str())?;
        }
        remember(&tx, game, to)?;
        tx.commit()?;
        Ok(())
    }

    /// Copies mods from one key to another. With `states`, only the enabled
    /// ones in it, in its order.
    pub fn copy_mods(
        &mut self,
        from: &str,
        to: &str,
        states: Option<&[ModState]>,
    ) -> Result<(), StorageError> {
        const COLUMNS: &str = "folder, name, version, author, description, icon, size_bytes";
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM mods WHERE game_id = ?1", [to])?;
        match states {
            None => {
                tx.execute(
                    &format!(
                        "INSERT INTO mods (game_id, {COLUMNS}, enabled, priority)
                         SELECT ?2, {COLUMNS}, enabled, priority FROM mods WHERE game_id = ?1"
                    ),
                    params![from, to],
                )?;
            }
            Some(states) => {
                for state in states.iter().filter(|state| state.enabled) {
                    tx.execute(
                        &format!(
                            "INSERT OR IGNORE INTO mods (game_id, {COLUMNS}, enabled, priority)
                             SELECT ?2, {COLUMNS}, 1, ?4 FROM mods
                             WHERE game_id = ?1 AND folder = ?3"
                        ),
                        params![from, to, state.folder, state.priority],
                    )?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Copies every profile from one key to another.
    pub fn copy_profiles(&self, from: &str, to: &str) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO profiles (game_id, name, state)
             SELECT ?2, name, state FROM profiles WHERE game_id = ?1",
            params![from, to],
        )?;
        Ok(())
    }

    /// Saves a profile under any key, such as [`parked_key`].
    pub fn save_profile_key(
        &self,
        key: &str,
        name: &str,
        snapshot: &Snapshot,
    ) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT OR REPLACE INTO profiles (game_id, name, state) VALUES (?1, ?2, ?3)",
            params![key, name, snapshot.to_json()],
        )?;
        Ok(())
    }

    /// Forgets everything stored under a key.
    pub fn delete_library(&mut self, key: &str) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        for table in TABLES {
            tx.execute(&format!("DELETE FROM {table} WHERE game_id = ?1"), [key])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::ScannedMod;
    use modwake_core::ModMetadata;

    fn scanned(folder: &str) -> ScannedMod {
        ScannedMod {
            folder: folder.into(),
            size_bytes: 1,
            metadata: ModMetadata::default(),
        }
    }

    fn folders(store: &ModStore, game: &GameId) -> Vec<(String, bool)> {
        store
            .list(game)
            .unwrap()
            .into_iter()
            .map(|entry| (entry.folder, entry.enabled))
            .collect()
    }

    #[test]
    fn each_instance_keeps_its_own_rows() {
        let game = GameId::new("demo").unwrap();
        let mut store = ModStore::in_memory().unwrap();
        let mods = store.sync(&game, &[scanned("a")]).unwrap();
        store.set_enabled(mods[0].id, true).unwrap();
        store.save_profile(&game, "Main", &Snapshot::default()).unwrap();
        let point = store
            .add_restore_point(&game, "p", 1, &Snapshot::default())
            .unwrap();

        store.switch_library(&game, "i1").unwrap();
        assert!(folders(&store, &game).is_empty());
        assert!(store.profiles(&game).unwrap().is_empty());
        // Nothing of an instance not in use can be reached by its id.
        assert!(store.get(mods[0].id).unwrap().is_none());
        assert!(store.restore_point(point).unwrap().is_none());

        store.sync(&game, &[scanned("b")]).unwrap();
        store.switch_library(&game, DEFAULT_LIBRARY).unwrap();
        assert_eq!(folders(&store, &game), [("a".to_owned(), true)]);
        assert_eq!(store.profiles(&game).unwrap().len(), 1);
        store.switch_library(&game, "i1").unwrap();
        assert_eq!(folders(&store, &game), [("b".to_owned(), false)]);
        assert_eq!(store.library(&game).unwrap().as_deref(), Some("i1"));
    }

    #[test]
    fn copies_keep_what_is_enabled() {
        let game = GameId::new("demo").unwrap();
        let mut store = ModStore::in_memory().unwrap();
        let mods = store
            .sync(&game, &[scanned("a"), scanned("b"), scanned("c")])
            .unwrap();
        store.set_enabled(mods[1].id, true).unwrap();
        let states = [
            ModState { folder: "c".into(), enabled: true, priority: 1 },
            ModState { folder: "a".into(), enabled: true, priority: 2 },
            ModState { folder: "b".into(), enabled: false, priority: 3 },
            ModState { folder: "gone".into(), enabled: true, priority: 4 },
        ];
        store
            .copy_mods("demo", &parked_key(&game, "i1"), Some(&states))
            .unwrap();
        store.copy_mods("demo", &parked_key(&game, "i2"), None).unwrap();

        store.switch_library(&game, "i1").unwrap();
        assert_eq!(folders(&store, &game), [("c".to_owned(), true), ("a".to_owned(), true)]);
        store.switch_library(&game, "i2").unwrap();
        assert_eq!(
            folders(&store, &game),
            [("a".to_owned(), false), ("b".to_owned(), true), ("c".to_owned(), false)]
        );
        store.delete_library(&parked_key(&game, "i1")).unwrap();
        store.switch_library(&game, "i1").unwrap();
        assert!(folders(&store, &game).is_empty());
    }
}
