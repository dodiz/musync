use std::path::PathBuf;

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use crate::models::{AppSettings, PinnedItem, Playlist, PlaylistOrigin, Source, SourceKind, Track};

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open_default() -> Result<Self> {
        let base = dirs::data_local_dir().unwrap_or_else(|| PathBuf::from("."));
        let dir = base.join("musync");
        std::fs::create_dir_all(&dir)?;
        Self::open(dir.join("musync.db"))
    }

    pub fn open(path: PathBuf) -> Result<Self> {
        let conn = Connection::open(&path)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        }

        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;

             CREATE TABLE IF NOT EXISTS folders (
               id TEXT PRIMARY KEY,
               name TEXT NOT NULL,
               path TEXT NOT NULL UNIQUE,
               added_at INTEGER NOT NULL,
               track_count INTEGER NOT NULL DEFAULT 0
             );

             CREATE TABLE IF NOT EXISTS sources (
               id TEXT PRIMARY KEY,
               name TEXT NOT NULL,
               kind TEXT NOT NULL,
               config_json TEXT NOT NULL,
               added_at INTEGER NOT NULL,
               track_count INTEGER NOT NULL DEFAULT 0,
               last_synced_at INTEGER
             );

             CREATE TABLE IF NOT EXISTS tracks (
               id TEXT PRIMARY KEY,
               folder_id TEXT NOT NULL,
               relative_path TEXT NOT NULL,
               size INTEGER NOT NULL,
               last_modified INTEGER NOT NULL,
               data TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_tracks_folder ON tracks(folder_id);

             CREATE TABLE IF NOT EXISTS covers (
               track_id TEXT PRIMARY KEY,
               folder_id TEXT NOT NULL,
               mime TEXT NOT NULL,
               data BLOB NOT NULL,
               thumb BLOB
             );
             CREATE INDEX IF NOT EXISTS idx_covers_folder ON covers(folder_id);

             CREATE TABLE IF NOT EXISTS favorites (
               kind TEXT NOT NULL,
               id TEXT NOT NULL,
               added_at INTEGER NOT NULL,
               PRIMARY KEY (kind, id)
             );

             CREATE TABLE IF NOT EXISTS history (
               track_id TEXT PRIMARY KEY,
               played_at INTEGER NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_history_time ON history(played_at DESC);

             CREATE TABLE IF NOT EXISTS playlists (
               id TEXT PRIMARY KEY,
               name TEXT NOT NULL,
               description TEXT NOT NULL,
               created_at INTEGER NOT NULL,
               updated_at INTEGER NOT NULL,
               tracks_json TEXT NOT NULL
             );

             CREATE TABLE IF NOT EXISTS remote_playlists (
               id TEXT PRIMARY KEY,
               source_id TEXT NOT NULL,
               source_name TEXT NOT NULL,
               remote_id TEXT NOT NULL,
               name TEXT NOT NULL,
               description TEXT NOT NULL,
               created_at INTEGER NOT NULL,
               updated_at INTEGER NOT NULL,
               tracks_json TEXT NOT NULL
             );
             CREATE INDEX IF NOT EXISTS idx_remote_playlists_source ON remote_playlists(source_id);

             CREATE TABLE IF NOT EXISTS pinned (
               id TEXT PRIMARY KEY,
               title TEXT NOT NULL,
               href TEXT NOT NULL,
               pinned_at INTEGER NOT NULL
             );

             CREATE TABLE IF NOT EXISTS settings (
               key TEXT PRIMARY KEY,
               value_json TEXT NOT NULL
             );",
        )?;

        let store = Self { conn };
        store.migrate_legacy_folders()?;
        Ok(store)
    }

    fn migrate_legacy_folders(&self) -> Result<()> {
        let migrated: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'migrated_folders_v1'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if migrated.is_some() {
            return Ok(());
        }

        let legacy: Vec<(String, String, String, i64, i64)> = {
            let mut stmt = self
                .conn
                .prepare("SELECT id, name, path, added_at, track_count FROM folders")?;
            let rows = stmt.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?;
            rows.filter_map(Result::ok).collect()
        };

        let tx = self.conn.unchecked_transaction()?;
        for (id, name, path, added_at, track_count) in legacy {
            let config_json = serde_json::to_string(&SourceKind::LocalFolder { path })?;
            tx.execute(
                "INSERT OR IGNORE INTO sources (id, name, kind, config_json, added_at, track_count, last_synced_at) VALUES (?1, ?2, 'local', ?3, ?4, ?5, NULL)",
                params![id, name, config_json, added_at, track_count],
            )?;
        }
        tx.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('migrated_folders_v1', 'true')",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn load_settings(&self) -> AppSettings {
        let raw: Option<String> = self
            .conn
            .query_row(
                "SELECT value_json FROM settings WHERE key = 'app'",
                [],
                |r| r.get(0),
            )
            .optional()
            .ok()
            .flatten();
        raw.and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<()> {
        let json = serde_json::to_string(settings)?;
        self.conn.execute(
            "INSERT OR REPLACE INTO settings (key, value_json) VALUES ('app', ?1)",
            params![json],
        )?;
        Ok(())
    }

    pub fn get_sources(&self) -> Result<Vec<Source>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, config_json, added_at, track_count, last_synced_at FROM sources ORDER BY added_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let cfg: String = r.get(2)?;
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                cfg,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)? as usize,
                r.get::<_, Option<i64>>(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows.flatten() {
            if let Ok(kind) = serde_json::from_str::<SourceKind>(&row.2) {
                out.push(Source {
                    id: row.0,
                    name: row.1,
                    kind,
                    added_at: row.3,
                    track_count: row.4,
                    last_synced_at: row.5,
                });
            }
        }
        Ok(out)
    }

    pub fn save_source(&self, s: &Source) -> Result<()> {
        let kind_tag = match s.kind {
            SourceKind::LocalFolder { .. } => "local",
            SourceKind::Subsonic { .. } => "subsonic",
        };
        let config_json = serde_json::to_string(&s.kind)?;
        self.conn.execute(
            "INSERT OR REPLACE INTO sources (id, name, kind, config_json, added_at, track_count, last_synced_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                s.id,
                s.name,
                kind_tag,
                config_json,
                s.added_at,
                s.track_count as i64,
                s.last_synced_at
            ],
        )?;
        Ok(())
    }

    pub fn delete_source(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM tracks WHERE folder_id = ?1", params![id])?;
        tx.execute("DELETE FROM covers WHERE folder_id = ?1", params![id])?;
        tx.execute(
            "DELETE FROM remote_playlists WHERE source_id = ?1",
            params![id],
        )?;
        tx.execute("DELETE FROM sources WHERE id = ?1", params![id])?;
        tx.execute("DELETE FROM folders WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_tracks_for_source(&self, source_id: &str) -> Result<Vec<Track>> {
        let mut stmt = self
            .conn
            .prepare("SELECT data FROM tracks WHERE folder_id = ?1")?;
        let rows = stmt.query_map(params![source_id], |r| r.get::<_, String>(0))?;
        Ok(rows
            .filter_map(Result::ok)
            .filter_map(|json| serde_json::from_str::<Track>(&json).ok())
            .collect())
    }

    pub fn get_all_tracks(&self) -> Result<Vec<Track>> {
        let mut stmt = self.conn.prepare("SELECT data FROM tracks")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows
            .filter_map(Result::ok)
            .filter_map(|json| serde_json::from_str::<Track>(&json).ok())
            .collect())
    }

    pub fn replace_tracks_for_source(&self, source_id: &str, tracks: &[Track]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM tracks WHERE folder_id = ?1",
            params![source_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO tracks (id, folder_id, relative_path, size, last_modified, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for t in tracks {
                let json = serde_json::to_string(t)?;
                stmt.execute(params![
                    t.id,
                    source_id,
                    t.relative_path,
                    t.size as i64,
                    t.last_modified,
                    json
                ])?;
            }
        }
        tx.execute(
            "UPDATE sources SET track_count = ?2, last_synced_at = ?3 WHERE id = ?1",
            params![source_id, tracks.len() as i64, now_ms()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn put_cover(
        &self,
        cover_key: &str,
        source_id: &str,
        mime: &str,
        data: &[u8],
        thumb: Option<&[u8]>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO covers (track_id, folder_id, mime, data, thumb) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![cover_key, source_id, mime, data, thumb],
        )?;
        Ok(())
    }

    pub fn delete_covers(&self, track_ids: &[String]) -> Result<()> {
        if track_ids.is_empty() {
            return Ok(());
        }
        let tx = self.conn.unchecked_transaction()?;
        {
            let mut stmt = tx.prepare("DELETE FROM covers WHERE track_id = ?1")?;
            for id in track_ids {
                stmt.execute(params![id])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn delete_covers_for_source(&self, source_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM covers WHERE folder_id = ?1",
            params![source_id],
        )?;
        Ok(())
    }

    pub fn get_cover(&self, cover_key: &str, thumb: bool) -> Option<(String, Vec<u8>)> {
        let sql = if thumb {
            "SELECT mime, COALESCE(thumb, data) FROM covers WHERE track_id = ?1"
        } else {
            "SELECT mime, data FROM covers WHERE track_id = ?1"
        };
        self.conn
            .query_row(sql, params![cover_key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()
            .flatten()
    }

    pub fn get_playlists(&self) -> Result<Vec<Playlist>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, description, created_at, updated_at, tracks_json FROM playlists ORDER BY created_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            let tracks_json: String = r.get(5)?;
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                created_at: r.get(3)?,
                updated_at: r.get(4)?,
                track_ids: serde_json::from_str(&tracks_json).unwrap_or_default(),
                origin: PlaylistOrigin::App,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn save_playlist(&self, p: &Playlist) -> Result<()> {
        let json = serde_json::to_string(&p.track_ids)?;
        self.conn.execute(
            "INSERT OR REPLACE INTO playlists (id, name, description, created_at, updated_at, tracks_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![p.id, p.name, p.description, p.created_at, p.updated_at, json],
        )?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM playlists WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_remote_playlists(&self) -> Result<Vec<Playlist>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, source_id, source_name, remote_id, name, description, created_at, updated_at, tracks_json FROM remote_playlists ORDER BY name COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            let tracks_json: String = r.get(8)?;
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(4)?,
                description: r.get(5)?,
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
                track_ids: serde_json::from_str(&tracks_json).unwrap_or_default(),
                origin: PlaylistOrigin::Subsonic {
                    source_id: r.get(1)?,
                    source_name: r.get(2)?,
                    remote_id: r.get(3)?,
                },
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn get_remote_playlists_for_source(&self, source_id: &str) -> Result<Vec<Playlist>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, source_id, source_name, remote_id, name, description, created_at, updated_at, tracks_json FROM remote_playlists WHERE source_id = ?1 ORDER BY name COLLATE NOCASE ASC",
        )?;
        let rows = stmt.query_map(params![source_id], |r| {
            let tracks_json: String = r.get(8)?;
            Ok(Playlist {
                id: r.get(0)?,
                name: r.get(4)?,
                description: r.get(5)?,
                created_at: r.get(6)?,
                updated_at: r.get(7)?,
                track_ids: serde_json::from_str(&tracks_json).unwrap_or_default(),
                origin: PlaylistOrigin::Subsonic {
                    source_id: r.get(1)?,
                    source_name: r.get(2)?,
                    remote_id: r.get(3)?,
                },
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn replace_remote_playlists_for_source(
        &self,
        source_id: &str,
        playlists: &[Playlist],
    ) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM remote_playlists WHERE source_id = ?1",
            params![source_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO remote_playlists (id, source_id, source_name, remote_id, name, description, created_at, updated_at, tracks_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            )?;
            for p in playlists {
                if let PlaylistOrigin::Subsonic {
                    source_id: sid,
                    source_name,
                    remote_id,
                } = &p.origin
                {
                    let json = serde_json::to_string(&p.track_ids)?;
                    stmt.execute(params![
                        p.id,
                        sid,
                        source_name,
                        remote_id,
                        p.name,
                        p.description,
                        p.created_at,
                        p.updated_at,
                        json
                    ])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn save_remote_playlist(&self, p: &Playlist) -> Result<()> {
        if let PlaylistOrigin::Subsonic {
            source_id,
            source_name,
            remote_id,
        } = &p.origin
        {
            let json = serde_json::to_string(&p.track_ids)?;
            self.conn.execute(
                "INSERT OR REPLACE INTO remote_playlists (id, source_id, source_name, remote_id, name, description, created_at, updated_at, tracks_json) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    p.id,
                    source_id,
                    source_name,
                    remote_id,
                    p.name,
                    p.description,
                    p.created_at,
                    p.updated_at,
                    json
                ],
            )?;
        }
        Ok(())
    }

    pub fn delete_remote_playlist(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM remote_playlists WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_pinned(&self) -> Result<Vec<PinnedItem>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, title, href, pinned_at FROM pinned ORDER BY pinned_at ASC")?;
        let rows = stmt.query_map([], |r| {
            Ok(PinnedItem {
                id: r.get(0)?,
                title: r.get(1)?,
                href: r.get(2)?,
                pinned_at: r.get(3)?,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn save_pin(&self, item: &PinnedItem) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO pinned (id, title, href, pinned_at) VALUES (?1, ?2, ?3, ?4)",
            params![item.id, item.title, item.href, item.pinned_at],
        )?;
        Ok(())
    }

    pub fn delete_pin(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM pinned WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn record_play(&self, track_id: &str, played_at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO history (track_id, played_at) VALUES (?1, ?2)",
            params![track_id, played_at],
        )?;
        Ok(())
    }

    pub fn get_recent_track_ids(&self, limit: usize) -> Result<Vec<(String, i64)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT track_id, played_at FROM history ORDER BY played_at DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit as i64], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db_path(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("musync_test_{tag}_{}.db", uuid::Uuid::new_v4()))
    }

    #[test]
    fn migrates_legacy_folders_once_and_preserves_deletion() {
        let path = temp_db_path("migrate");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                "CREATE TABLE folders (
                   id TEXT PRIMARY KEY,
                   name TEXT NOT NULL,
                   path TEXT NOT NULL UNIQUE,
                   added_at INTEGER NOT NULL,
                   track_count INTEGER NOT NULL DEFAULT 0
                 );
                 INSERT INTO folders (id, name, path, added_at, track_count)
                 VALUES ('folder-1', 'Music', '/tmp/music', 1000, 42);",
            )
            .unwrap();
        }

        let store = Store::open(path.clone()).unwrap();
        let sources = store.get_sources().unwrap();
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].id, "folder-1");
        assert_eq!(sources[0].local_path(), Some("/tmp/music"));
        assert_eq!(sources[0].track_count, 42);

        store.delete_source("folder-1").unwrap();
        drop(store);

        // Re-opening must not resurrect the deleted folder
        let store2 = Store::open(path.clone()).unwrap();
        assert!(store2.get_sources().unwrap().is_empty());

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{}-wal", path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", path.display()));
    }

    #[test]
    fn persists_remote_playlists_per_source() {
        let path = temp_db_path("remote_pl");
        let store = Store::open(path.clone()).unwrap();
        let pl = Playlist {
            id: "subsonic-pl:src-1:pl-9".into(),
            name: "Roadtrip".into(),
            description: "From Navidrome".into(),
            track_ids: vec!["subsonic:src-1:song-1".into()],
            origin: PlaylistOrigin::Subsonic {
                source_id: "src-1".into(),
                source_name: "Navidrome".into(),
                remote_id: "pl-9".into(),
            },
            created_at: 100,
            updated_at: 200,
        };
        store
            .replace_remote_playlists_for_source("src-1", &[pl])
            .unwrap();
        let loaded = store.get_remote_playlists().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Roadtrip");
        assert_eq!(loaded[0].track_ids, vec!["subsonic:src-1:song-1"]);

        store.delete_source("src-1").unwrap();
        assert!(store.get_remote_playlists().unwrap().is_empty());

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{}-wal", path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", path.display()));
    }

    #[test]
    fn saves_updates_and_deletes_pins() {
        let path = temp_db_path("pins");
        let store = Store::open(path.clone()).unwrap();
        let mut pin = PinnedItem {
            id: "pin:/playlist/pl-1".into(),
            title: "Focus".into(),
            href: "/playlist/pl-1".into(),
            pinned_at: 12345,
        };
        store.save_pin(&pin).unwrap();
        let loaded = store.get_pinned().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].title, "Focus");
        assert_eq!(loaded[0].pinned_at, 12345);

        pin.title = "Deep Focus".into();
        store.save_pin(&pin).unwrap();
        assert_eq!(store.get_pinned().unwrap()[0].title, "Deep Focus");

        store.delete_pin(&pin.id).unwrap();
        assert!(store.get_pinned().unwrap().is_empty());

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{}-wal", path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", path.display()));
    }

    #[test]
    fn history_records_and_returns_recent_order() {
        let path = temp_db_path("history");
        let store = Store::open(path.clone()).unwrap();
        store.record_play("t1", 100).unwrap();
        store.record_play("t2", 200).unwrap();
        store.record_play("t3", 300).unwrap();
        // Re-playing t1 moves it to the top instead of duplicating.
        store.record_play("t1", 400).unwrap();

        let recent = store.get_recent_track_ids(2).unwrap();
        assert_eq!(recent, vec![("t1".into(), 400), ("t3".into(), 300)]);

        let all = store.get_recent_track_ids(10).unwrap();
        assert_eq!(all.len(), 3);
        assert_eq!(all[2], ("t2".into(), 200));

        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{}-wal", path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", path.display()));
    }
}
