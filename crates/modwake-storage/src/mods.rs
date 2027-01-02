use std::{collections::HashMap, path::{Path, PathBuf}};

use modwake_core::{FileStamp, GameId, LinkKind, LinkRecord, ModEntry, ModMetadata};
use rusqlite::{params, Connection};

use crate::{error::StorageError, libraries::is_parked};

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS mods (
        id          INTEGER PRIMARY KEY,
        game_id     TEXT NOT NULL,
        folder      TEXT NOT NULL,
        name        TEXT NOT NULL,
        version     TEXT,
        author      TEXT,
        description TEXT,
        icon        TEXT,
        enabled     INTEGER NOT NULL DEFAULT 0,
        priority    INTEGER NOT NULL,
        size_bytes  INTEGER NOT NULL DEFAULT 0,
        UNIQUE (game_id, folder)
    );
    CREATE TABLE IF NOT EXISTS deployed (
        game_id TEXT NOT NULL,
        target  TEXT NOT NULL,
        source  TEXT NOT NULL,
        kind    TEXT NOT NULL,
        PRIMARY KEY (game_id, target)
    );
";

/// Databases made before links had a fingerprint lack these columns.
fn add_deployed_columns(conn: &Connection) -> Result<(), StorageError> {
    let mut stmt = conn.prepare("SELECT name FROM pragma_table_info('deployed')")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    for (name, kind) in [("len", "INTEGER"), ("modified", "INTEGER"), ("backup", "TEXT")] {
        if !columns.iter().any(|column| column == name) {
            conn.execute_batch(&format!("ALTER TABLE deployed ADD COLUMN {name} {kind}"))?;
        }
    }
    Ok(())
}

/// What a scan of the mods directory found for one folder.
#[derive(Debug, Clone)]
pub struct ScannedMod {
    pub folder: String,
    pub size_bytes: u64,
    pub metadata: ModMetadata,
}

pub struct ModStore {
    pub(crate) conn: Connection,
}

impl ModStore {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| StorageError::io(parent, err))?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self, StorageError> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self, StorageError> {
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(crate::history::SCHEMA)?;
        conn.execute_batch(crate::libraries::SCHEMA)?;
        add_deployed_columns(&conn)?;
        Ok(Self { conn })
    }

    /// Brings the stored list in line with the folders found on disk. New
    /// folders are added disabled at the end, vanished ones are removed, and
    /// the user's `enabled` and `priority` choices are kept.
    pub fn sync(
        &mut self,
        game: &GameId,
        scanned: &[ScannedMod],
    ) -> Result<Vec<ModEntry>, StorageError> {
        let tx = self.conn.transaction()?;
        let known: HashMap<String, i64> = {
            let mut stmt = tx.prepare("SELECT folder, id FROM mods WHERE game_id = ?1")?;
            let rows = stmt.query_map([game.as_str()], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<_, _>>()?
        };

        for folder in known.keys() {
            if !scanned.iter().any(|m| &m.folder == folder) {
                tx.execute(
                    "DELETE FROM mods WHERE game_id = ?1 AND folder = ?2",
                    params![game.as_str(), folder],
                )?;
            }
        }

        let mut next_priority: i64 = tx.query_row(
            "SELECT COALESCE(MAX(priority), 0) FROM mods WHERE game_id = ?1",
            [game.as_str()],
            |row| row.get(0),
        )?;

        for item in scanned {
            let name = item.metadata.name.as_deref().unwrap_or(&item.folder);
            let size = i64::try_from(item.size_bytes).unwrap_or(i64::MAX);
            if known.contains_key(&item.folder) {
                tx.execute(
                    "UPDATE mods SET name = ?3, version = ?4, author = ?5, description = ?6,
                     icon = ?7, size_bytes = ?8 WHERE game_id = ?1 AND folder = ?2",
                    params![
                        game.as_str(),
                        item.folder,
                        name,
                        item.metadata.version,
                        item.metadata.author,
                        item.metadata.description,
                        item.metadata.icon,
                        size
                    ],
                )?;
            } else {
                next_priority += 1;
                tx.execute(
                    "INSERT INTO mods (game_id, folder, name, version, author, description,
                     icon, priority, size_bytes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                    params![
                        game.as_str(),
                        item.folder,
                        name,
                        item.metadata.version,
                        item.metadata.author,
                        item.metadata.description,
                        item.metadata.icon,
                        next_priority,
                        size
                    ],
                )?;
            }
        }
        tx.commit()?;
        self.list(game)
    }

    pub fn list(&self, game: &GameId) -> Result<Vec<ModEntry>, StorageError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, folder, name, version, author, description, icon, enabled, priority,
             size_bytes FROM mods WHERE game_id = ?1 ORDER BY priority",
        )?;
        let rows = stmt.query_map([game.as_str()], |row| {
            Ok(ModEntry {
                id: row.get(0)?,
                game_id: game.clone(),
                folder: row.get(1)?,
                name: row.get(2)?,
                version: row.get(3)?,
                author: row.get(4)?,
                description: row.get(5)?,
                icon: row.get(6)?,
                enabled: row.get(7)?,
                priority: row.get(8)?,
                size_bytes: row.get::<_, i64>(9)?.try_into().unwrap_or(0),
                label: None,
                reinstallable: false,
                origin: None,
                update: None,
                unknown: false,
                blocked: false,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn get(&self, id: i64) -> Result<Option<ModEntry>, StorageError> {
        let game: Option<String> = self
            .conn
            .query_row("SELECT game_id FROM mods WHERE id = ?1", [id], |row| row.get(0))
            .ok();
        // A mod of an instance not in use cannot be changed.
        let Some(game) = game.filter(|key| !is_parked(key)) else {
            return Ok(None);
        };
        let game = GameId::new(game)?;
        Ok(self.list(&game)?.into_iter().find(|entry| entry.id == id))
    }

    pub fn delete(&self, id: i64) -> Result<(), StorageError> {
        self.conn.execute("DELETE FROM mods WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Stores a new load order. Ids missing from `ids` keep their relative
    /// order after the listed ones.
    pub fn set_order(&mut self, game: &GameId, ids: &[i64]) -> Result<(), StorageError> {
        let current = self.list(game)?;
        let mut order: Vec<i64> = Vec::with_capacity(current.len());
        for id in ids {
            if current.iter().any(|m| m.id == *id) && !order.contains(id) {
                order.push(*id);
            }
        }
        let rest: Vec<i64> = current
            .iter()
            .map(|m| m.id)
            .filter(|id| !order.contains(id))
            .collect();
        order.extend(rest);

        let tx = self.conn.transaction()?;
        for (index, id) in order.iter().enumerate() {
            tx.execute(
                "UPDATE mods SET priority = ?2 WHERE id = ?1",
                params![id, index as i64 + 1],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn deployed(&self, game: &GameId) -> Result<Vec<LinkRecord>, StorageError> {
        self.deployed_key(game.as_str())
    }

    pub fn set_deployed(&mut self, game: &GameId, records: &[LinkRecord]) -> Result<(), StorageError> {
        self.set_deployed_key(game.as_str(), records)
    }

    /// Keys of deployments kept aside, such as those of instances not in
    /// use, that start with `prefix`.
    pub fn deployed_keys(&self, prefix: &str) -> Result<Vec<String>, StorageError> {
        let mut stmt = self.conn.prepare("SELECT DISTINCT game_id FROM deployed")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut keys = Vec::new();
        for row in rows {
            let key = row?;
            if key.starts_with(prefix) {
                keys.push(key);
            }
        }
        Ok(keys)
    }

    /// Links recorded under `key`: a game id, or a game id with a suffix for
    /// deployments kept aside.
    pub fn deployed_key(&self, key: &str) -> Result<Vec<LinkRecord>, StorageError> {
        let mut stmt = self
            .conn
            .prepare("SELECT target, source, kind, len, modified, backup FROM deployed WHERE game_id = ?1")?;
        let rows = stmt.query_map([key], |row| {
            let kind: String = row.get(2)?;
            let stamp = match (row.get::<_, Option<i64>>(3)?, row.get::<_, Option<i64>>(4)?) {
                (Some(len), Some(modified)) => u64::try_from(len)
                    .ok()
                    .map(|len| FileStamp { len, modified }),
                _ => None,
            };
            let backup = row.get::<_, Option<String>>(5)?;
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, kind, stamp, backup))
        })?;
        let mut records = Vec::new();
        for row in rows {
            let (target, source, kind, stamp, backup) = row?;
            if let Some(kind) = LinkKind::parse(&kind) {
                records.push(LinkRecord {
                    target: PathBuf::from(target),
                    source: PathBuf::from(source),
                    kind,
                    stamp,
                    backup: backup.map(PathBuf::from),
                });
            }
        }
        Ok(records)
    }

    pub fn set_deployed_key(&mut self, key: &str, records: &[LinkRecord]) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM deployed WHERE game_id = ?1", [key])?;
        for record in records {
            tx.execute(
                "INSERT OR REPLACE INTO deployed (game_id, target, source, kind, len, modified, backup)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    key,
                    record.target.to_string_lossy(),
                    record.source.to_string_lossy(),
                    record.kind.as_str(),
                    record.stamp.and_then(|stamp| i64::try_from(stamp.len).ok()),
                    record.stamp.map(|stamp| stamp.modified),
                    record.backup.as_ref().map(|path| path.to_string_lossy().into_owned())
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Sets the enabled flag of many mods in one transaction.
    pub fn set_enabled_many(&mut self, ids: &[i64], enabled: bool) -> Result<(), StorageError> {
        let tx = self.conn.transaction()?;
        for id in ids {
            tx.execute(
                "UPDATE mods SET enabled = ?2 WHERE id = ?1",
                params![id, enabled],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn set_enabled(&self, id: i64, enabled: bool) -> Result<bool, StorageError> {
        let changed = self.conn.execute(
            "UPDATE mods SET enabled = ?2 WHERE id = ?1",
            params![id, enabled],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scanned(folder: &str, name: Option<&str>) -> ScannedMod {
        ScannedMod {
            folder: folder.into(),
            size_bytes: 10,
            metadata: ModMetadata {
                name: name.map(Into::into),
                ..ModMetadata::default()
            },
        }
    }

    #[test]
    fn sync_adds_updates_and_removes_while_keeping_user_state() {
        let game = GameId::new("demo").unwrap();
        let mut store = ModStore::in_memory().unwrap();

        let first = store
            .sync(&game, &[scanned("a", Some("Alpha")), scanned("b", None)])
            .unwrap();
        assert_eq!(
            first.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            ["Alpha", "b"]
        );
        assert!(store.set_enabled(first[0].id, true).unwrap());

        let second = store
            .sync(&game, &[scanned("a", Some("Alpha 2")), scanned("c", None)])
            .unwrap();
        assert_eq!(second.len(), 2);
        assert_eq!(second[0].name, "Alpha 2");
        assert!(second[0].enabled);
        assert_eq!(second[1].folder, "c");
        assert!(second[1].priority > second[0].priority);
    }

    #[test]
    fn reordering_renumbers_and_keeps_unlisted_mods() {
        let game = GameId::new("demo").unwrap();
        let mut store = ModStore::in_memory().unwrap();
        let mods = store
            .sync(&game, &[scanned("a", None), scanned("b", None), scanned("c", None)])
            .unwrap();
        let (a, b, c) = (mods[0].id, mods[1].id, mods[2].id);

        store.set_order(&game, &[c, a, 9999]).unwrap();
        let order: Vec<i64> = store.list(&game).unwrap().iter().map(|m| m.id).collect();
        assert_eq!(order, [c, a, b]);
        let priorities: Vec<u32> = store.list(&game).unwrap().iter().map(|m| m.priority).collect();
        assert_eq!(priorities, [1, 2, 3]);
    }

    #[test]
    fn deployed_records_roundtrip_per_game() {
        let game = GameId::new("demo").unwrap();
        let mut store = ModStore::in_memory().unwrap();
        let record = LinkRecord {
            target: "C:/g/a.txt".into(),
            source: "C:/s/a.txt".into(),
            kind: LinkKind::Hardlink,
            stamp: Some(FileStamp { len: 3, modified: 1_700_000_000_123_456_700 }),
            backup: Some("C:/b/a.txt".into()),
        };
        store.set_deployed(&game, std::slice::from_ref(&record)).unwrap();
        assert_eq!(store.deployed(&game).unwrap(), [record]);
        store.set_deployed(&game, &[]).unwrap();
        assert!(store.deployed(&game).unwrap().is_empty());
    }

    #[test]
    fn old_databases_gain_the_new_columns() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE deployed (game_id TEXT NOT NULL, target TEXT NOT NULL,
             source TEXT NOT NULL, kind TEXT NOT NULL, PRIMARY KEY (game_id, target));
             INSERT INTO deployed VALUES ('demo', 'C:/g/a', 'C:/s/a', 'hardlink');",
        )
        .unwrap();
        let store = ModStore::init(conn).unwrap();
        let records = store.deployed(&GameId::new("demo").unwrap()).unwrap();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].stamp, None);
        assert_eq!(records[0].backup, None);
    }

    #[test]
    fn get_and_delete_work_by_id() {
        let game = GameId::new("demo").unwrap();
        let mut store = ModStore::in_memory().unwrap();
        let mods = store.sync(&game, &[scanned("a", None)]).unwrap();
        assert_eq!(store.get(mods[0].id).unwrap().unwrap().folder, "a");
        store.delete(mods[0].id).unwrap();
        assert!(store.get(mods[0].id).unwrap().is_none());
    }

    #[test]
    fn games_do_not_share_mods() {
        let a = GameId::new("a").unwrap();
        let b = GameId::new("b").unwrap();
        let mut store = ModStore::in_memory().unwrap();
        store.sync(&a, &[scanned("x", None)]).unwrap();
        assert!(store.list(&b).unwrap().is_empty());
    }
}
