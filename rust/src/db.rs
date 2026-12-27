use std::path::PathBuf;

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use crate::models::{AppSettings, Folder, PinnedItem, Playlist, Track};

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
        let conn = Connection::open(path)?;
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
        Ok(Self { conn })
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

    pub fn get_folders(&self) -> Result<Vec<Folder>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, path, added_at, track_count FROM folders ORDER BY added_at ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Folder {
                id: r.get(0)?,
                name: r.get(1)?,
                path: r.get(2)?,
                added_at: r.get(3)?,
                track_count: r.get::<_, i64>(4)? as usize,
            })
        })?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn save_folder(&self, f: &Folder) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO folders (id, name, path, added_at, track_count) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![f.id, f.name, f.path, f.added_at, f.track_count as i64],
        )?;
        Ok(())
    }

    pub fn delete_folder(&self, id: &str) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM tracks WHERE folder_id = ?1", params![id])?;
        tx.execute("DELETE FROM covers WHERE folder_id = ?1", params![id])?;
        tx.execute("DELETE FROM folders WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(())
    }

    pub fn get_tracks_for_folder(&self, folder_id: &str) -> Result<Vec<Track>> {
        let mut stmt = self
            .conn
            .prepare("SELECT data FROM tracks WHERE folder_id = ?1")?;
        let rows = stmt.query_map(params![folder_id], |r| r.get::<_, String>(0))?;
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

    pub fn replace_tracks_for_folder(&self, folder_id: &str, tracks: &[Track]) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM tracks WHERE folder_id = ?1",
            params![folder_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO tracks (id, folder_id, relative_path, size, last_modified, data) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for t in tracks {
                let json = serde_json::to_string(t)?;
                stmt.execute(params![
                    t.id,
                    folder_id,
                    t.relative_path,
                    t.size as i64,
                    t.last_modified,
                    json
                ])?;
            }
        }
        tx.execute(
            "UPDATE folders SET track_count = ?2 WHERE id = ?1",
            params![folder_id, tracks.len() as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn put_cover(
        &self,
        track_id: &str,
        folder_id: &str,
        mime: &str,
        data: &[u8],
        thumb: Option<&[u8]>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO covers (track_id, folder_id, mime, data, thumb) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![track_id, folder_id, mime, data, thumb],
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

    pub fn get_cover(&self, track_id: &str, thumb: bool) -> Option<(String, Vec<u8>)> {
        let sql = if thumb {
            "SELECT mime, COALESCE(thumb, data) FROM covers WHERE track_id = ?1"
        } else {
            "SELECT mime, data FROM covers WHERE track_id = ?1"
        };
        self.conn
            .query_row(sql, params![track_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .ok()
            .flatten()
    }

    pub fn get_favorite_ids(&self, kind: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM favorites WHERE kind = ?1 ORDER BY added_at DESC")?;
        let rows = stmt.query_map(params![kind], |r| r.get(0))?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn toggle_favorite(&self, kind: &str, id: &str) -> Result<bool> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM favorites WHERE kind = ?1 AND id = ?2",
                params![kind, id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            self.conn.execute(
                "DELETE FROM favorites WHERE kind = ?1 AND id = ?2",
                params![kind, id],
            )?;
            Ok(false)
        } else {
            self.conn.execute(
                "INSERT INTO favorites (kind, id, added_at) VALUES (?1, ?2, ?3)",
                params![kind, id, now_ms()],
            )?;
            Ok(true)
        }
    }

    pub fn get_history_ids(&self, limit: usize) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT track_id FROM history ORDER BY played_at DESC LIMIT ?1")?;
        let rows = stmt.query_map(params![limit as i64], |r| r.get(0))?;
        Ok(rows.filter_map(Result::ok).collect())
    }

    pub fn add_history(&self, track_id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO history (track_id, played_at) VALUES (?1, ?2)",
            params![track_id, now_ms()],
        )?;
        self.conn.execute(
            "DELETE FROM history WHERE track_id NOT IN (SELECT track_id FROM history ORDER BY played_at DESC LIMIT 300)",
            [],
        )?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        self.conn.execute("DELETE FROM history", [])?;
        Ok(())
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
                is_file_playlist: false,
                folder_id: None,
                folder_name: None,
                file_path: None,
                relative_path: None,
                dir_path: None,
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

    pub fn toggle_pin(&self, item: &PinnedItem) -> Result<bool> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM pinned WHERE id = ?1",
                params![item.id],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_some() {
            self.conn
                .execute("DELETE FROM pinned WHERE id = ?1", params![item.id])?;
            Ok(false)
        } else {
            self.conn.execute(
                "INSERT INTO pinned (id, title, href, pinned_at) VALUES (?1, ?2, ?3, ?4)",
                params![item.id, item.title, item.href, now_ms()],
            )?;
            Ok(true)
        }
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
