//! Profiles and restore points. Both store a [`Snapshot`] of the mod state.

use modwake_core::{GameId, RestorePoint};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{error::StorageError, libraries::is_parked, mods::ModStore};

pub(crate) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS profiles (
        game_id TEXT NOT NULL,
        name    TEXT NOT NULL,
        state   TEXT NOT NULL,
        PRIMARY KEY (game_id, name)
    );
    CREATE TABLE IF NOT EXISTS restore_points (
        id         INTEGER PRIMARY KEY,
        game_id    TEXT NOT NULL,
        label      TEXT NOT NULL,
        created_at INTEGER NOT NULL,
        state      TEXT NOT NULL
    );
";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModState {
    pub folder: String,
    pub enabled: bool,
    pub priority: u32,
}

/// A mod folder moved out of the library, with the place it was moved to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashEntry {
    pub folder: String,
    pub path: String,
}

/// Which mods are enabled, their order, and the plugin list at one moment.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot {
    pub mods: Vec<ModState>,
    /// Contents of the plugin list file, for games that have one.
    #[serde(default)]
    pub plugins: Option<String>,
    /// Mods removed or replaced after this snapshot was taken.
    #[serde(default)]
    pub trash: Vec<TrashEntry>,
}

impl Snapshot {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".to_owned())
    }

    pub fn from_json(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_default()
    }

    pub fn enabled_count(&self) -> u32 {
        u32::try_from(self.mods.iter().filter(|m| m.enabled).count()).unwrap_or(u32::MAX)
    }
}

impl ModStore {
    /// The current enabled state and order of every mod of a game.
    pub fn snapshot(&self, game: &GameId) -> Result<Snapshot, StorageError> {
        Ok(Snapshot {
            mods: self
                .list(game)?
                .into_iter()
                .map(|entry| ModState {
                    folder: entry.folder,
                    enabled: entry.enabled,
                    priority: entry.priority,
                })
                .collect(),
            plugins: None,
            trash: Vec::new(),
        })
    }

    /// Applies the enabled flags and order of `mods`. Library mods missing
    /// from the snapshot are disabled and keep their order after the others.
    pub fn apply_state(&mut self, game: &GameId, mods: &[ModState]) -> Result<(), StorageError> {
        let current = self.list(game)?;
        let mut ordered: Vec<(i64, bool, u32)> = current
            .iter()
            .map(|entry| {
                match mods.iter().find(|state| state.folder == entry.folder) {
                    Some(state) => (entry.id, state.enabled, state.priority),
                    None => (entry.id, false, u32::MAX),
                }
            })
            .collect();
        ordered.sort_by_key(|(_, _, priority)| *priority);

        let tx = self.conn.transaction()?;
        for (index, (id, enabled, _)) in ordered.iter().enumerate() {
            tx.execute(
                "UPDATE mods SET enabled = ?2, priority = ?3 WHERE id = ?1",
                params![id, enabled, index as i64 + 1],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn profiles(&self, game: &GameId) -> Result<Vec<(String, Snapshot)>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT name, state FROM profiles WHERE game_id = ?1 ORDER BY name COLLATE NOCASE")?;
        let rows = stmt.query_map([game.as_str()], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (name, state) = row?;
            out.push((name, Snapshot::from_json(&state)));
        }
        Ok(out)
    }

    pub fn profile(&self, game: &GameId, name: &str) -> Result<Option<Snapshot>, StorageError> {
        let state: Option<String> = self
            .conn
            .query_row(
                "SELECT state FROM profiles WHERE game_id = ?1 AND name = ?2",
                params![game.as_str(), name],
                |row| row.get(0),
            )
            .optional()?;
        Ok(state.map(|text| Snapshot::from_json(&text)))
    }

    pub fn save_profile(
        &self,
        game: &GameId,
        name: &str,
        snapshot: &Snapshot,
    ) -> Result<(), StorageError> {
        self.conn.execute(
            "INSERT INTO profiles (game_id, name, state) VALUES (?1, ?2, ?3)
             ON CONFLICT (game_id, name) DO UPDATE SET state = excluded.state",
            params![game.as_str(), name, snapshot.to_json()],
        )?;
        Ok(())
    }

    pub fn rename_profile(&self, game: &GameId, from: &str, to: &str) -> Result<bool, StorageError> {
        let changed = self.conn.execute(
            "UPDATE profiles SET name = ?3 WHERE game_id = ?1 AND name = ?2",
            params![game.as_str(), from, to],
        )?;
        Ok(changed > 0)
    }

    pub fn delete_profile(&self, game: &GameId, name: &str) -> Result<(), StorageError> {
        self.conn.execute(
            "DELETE FROM profiles WHERE game_id = ?1 AND name = ?2",
            params![game.as_str(), name],
        )?;
        Ok(())
    }

    pub fn add_restore_point(
        &self,
        game: &GameId,
        label: &str,
        created_at: i64,
        snapshot: &Snapshot,
    ) -> Result<i64, StorageError> {
        self.conn.execute(
            "INSERT INTO restore_points (game_id, label, created_at, state) VALUES (?1, ?2, ?3, ?4)",
            params![game.as_str(), label, created_at, snapshot.to_json()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn update_restore_point(&self, id: i64, snapshot: &Snapshot) -> Result<(), StorageError> {
        self.conn.execute(
            "UPDATE restore_points SET state = ?2 WHERE id = ?1",
            params![id, snapshot.to_json()],
        )?;
        Ok(())
    }

    /// Newest first.
    pub fn restore_points(&self, game: &GameId, limit: u32) -> Result<Vec<RestorePoint>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, label, created_at FROM restore_points WHERE game_id = ?1
             ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![game.as_str(), limit], |row| {
            Ok(RestorePoint {
                id: row.get(0)?,
                label: row.get(1)?,
                created_at: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn restore_point(&self, id: i64) -> Result<Option<(GameId, Snapshot)>, StorageError> {
        let row: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT game_id, state FROM restore_points WHERE id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;
        match row.filter(|(key, _)| !is_parked(key)) {
            Some((game, state)) => Ok(Some((GameId::new(game)?, Snapshot::from_json(&state)))),
            None => Ok(None),
        }
    }

    /// Removes restore point `id` and every newer one of the same game, and
    /// returns their snapshots newest first. Undoing to a point uses them to
    /// walk back one change at a time.
    pub fn take_restore_points_from(&self, id: i64) -> Result<Option<(GameId, Vec<Snapshot>)>, StorageError> {
        let Some((game, _)) = self.restore_point(id)? else {
            return Ok(None);
        };
        let mut stmt = self.conn.prepare(
            "SELECT id, state FROM restore_points WHERE game_id = ?1 AND id >= ?2 ORDER BY id DESC",
        )?;
        let rows = stmt.query_map(params![game.as_str(), id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let taken: Vec<(i64, String)> = rows.collect::<Result<_, _>>()?;
        self.conn.execute(
            "DELETE FROM restore_points WHERE game_id = ?1 AND id >= ?2",
            params![game.as_str(), id],
        )?;
        Ok(Some((
            game,
            taken.into_iter().map(|(_, state)| Snapshot::from_json(&state)).collect(),
        )))
    }

    /// Keeps the newest `keep` restore points of a game and returns the
    /// snapshots of the deleted ones, so their trash can be cleaned up.
    pub fn prune_restore_points(&self, game: &GameId, keep: u32) -> Result<Vec<Snapshot>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, state FROM restore_points WHERE game_id = ?1 ORDER BY id DESC LIMIT -1 OFFSET ?2",
        )?;
        let rows = stmt.query_map(params![game.as_str(), keep], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?;
        let old: Vec<(i64, String)> = rows.collect::<Result<_, _>>()?;
        for (id, _) in &old {
            self.conn.execute("DELETE FROM restore_points WHERE id = ?1", [id])?;
        }
        Ok(old.into_iter().map(|(_, state)| Snapshot::from_json(&state)).collect())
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

    #[test]
    fn snapshots_roundtrip_and_unknown_mods_are_disabled() {
        let game = GameId::new("demo").unwrap();
        let mut store = ModStore::in_memory().unwrap();
        let mods = store.sync(&game, &[scanned("a"), scanned("b"), scanned("c")]).unwrap();
        store.set_enabled(mods[0].id, true).unwrap();
        let saved = store.snapshot(&game).unwrap();

        store.set_enabled(mods[0].id, false).unwrap();
        store.set_enabled(mods[2].id, true).unwrap();
        store.set_order(&game, &[mods[2].id, mods[1].id, mods[0].id]).unwrap();

        let partial: Vec<ModState> = saved.mods.iter().filter(|m| m.folder != "c").cloned().collect();
        store.apply_state(&game, &partial).unwrap();
        let after = store.list(&game).unwrap();
        assert_eq!(after.iter().map(|m| m.folder.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        assert!(after[0].enabled);
        assert!(!after[2].enabled, "c was not in the snapshot");
    }

    #[test]
    fn profiles_and_restore_points_are_stored_per_game() {
        let game = GameId::new("demo").unwrap();
        let store = ModStore::in_memory().unwrap();
        let snapshot = Snapshot {
            plugins: Some("*A.esp".into()),
            ..Snapshot::default()
        };
        store.save_profile(&game, "Default", &snapshot).unwrap();
        store.save_profile(&game, "Default", &snapshot).unwrap();
        assert_eq!(store.profiles(&game).unwrap().len(), 1);
        assert!(store.rename_profile(&game, "Default", "Main").unwrap());
        assert_eq!(store.profile(&game, "Main").unwrap(), Some(snapshot.clone()));

        for n in 0..5 {
            store.add_restore_point(&game, &format!("p{n}"), n, &snapshot).unwrap();
        }
        let removed = store.prune_restore_points(&game, 3).unwrap();
        assert_eq!(removed.len(), 2);
        let points = store.restore_points(&game, 10).unwrap();
        assert_eq!(points.iter().map(|p| p.label.as_str()).collect::<Vec<_>>(), ["p4", "p3", "p2"]);
        let (owner, state) = store.restore_point(points[0].id).unwrap().unwrap();
        assert_eq!(owner, game);
        assert_eq!(state, snapshot);
    }
}
