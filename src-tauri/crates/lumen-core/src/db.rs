use std::collections::{HashMap, HashSet};
use std::path::Path;

use rusqlite::{params, Connection, Result};
use serde::{Deserialize, Serialize};

use crate::security::redact_url_secrets;

pub const RESUME_MIN_SEC: f64 = 5.0;
pub const WATCHED_RATIO: f64 = 0.92;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchHistoryRecord {
    pub target_key: String,
    pub source_kind: String, // "local" | "remote_server" | "stream"
    pub display_target: String,
    pub title: String,
    pub series_name: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub year: Option<i64>,
    pub server_id: Option<String>,
    pub remote_item_id: Option<String>,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub width: i64,
    pub height: i64,
    pub video_codec: String,
    pub audio_codec: String,
    pub is_hdr: bool,
    pub watched: bool,
    pub needs_reauth: bool,
    pub play_count: i64,
    pub first_played_at: i64,
    pub last_played_at: i64,
}

#[derive(Debug, Clone)]
pub struct UpsertHistoryInput {
    pub target_key: String,
    pub source_kind: String,
    pub display_target: String,
    pub title: String,
    pub series_name: Option<String>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub year: Option<i64>,
    pub server_id: Option<String>,
    pub remote_item_id: Option<String>,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub width: i64,
    pub height: i64,
    pub video_codec: String,
    pub audio_codec: String,
    pub is_hdr: bool,
    pub needs_reauth: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibraryItem {
    pub id: String,
    pub path: String,
    pub title: String,
    pub category: String, // "movie" | "series" | "anime" | "home"
    pub year: Option<i64>,
    pub season: Option<i64>,
    pub episode: Option<i64>,
    pub duration_sec: f64,
    pub size_bytes: i64,
    pub width: i64,
    pub height: i64,
    pub video_codec: String,
    pub audio_codec: String,
    pub is_hdr: bool,
    pub resume_sec: f64,
    pub watched: bool,
    pub added_at: i64,
    pub last_played_at: Option<i64>,
    pub folder_root: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeRecord {
    pub path: String,
    pub position_sec: f64,
    pub duration_sec: f64,
    pub audio_track_id: i64,
    pub sub_track_id: i64,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceAudioProfile {
    pub device_uid: String,
    pub device_name: String,
    pub av_delay_sec: f64,
    pub eq_preset: String,
    pub eq_bands_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaServerConfig {
    pub id: String,
    pub name: String,
    pub server_type: String, // "jellyfin" | "plex" | "emby" | "smb" | "webdav" | "sftp" | "ftp" | "nfs"
    pub base_url: String,
    pub username: String,
    /// Note: Never returned raw to logs; stored locally only for user-configured servers.
    pub has_token: bool,
}

#[derive(Debug, Clone)]
pub struct MediaServerSecret {
    pub id: String,
    pub name: String,
    pub server_type: String,
    pub base_url: String,
    pub username: String,
    pub token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchedFolder {
    pub path: String,
    pub label: String,
    pub added_at: i64,
    pub item_count: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FolderSyncStats {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
}

struct ExistingLibraryMeta {
    title: String,
    category: String,
    year: Option<i64>,
    season: Option<i64>,
    episode: Option<i64>,
    size_bytes: i64,
    width: i64,
    height: i64,
    video_codec: String,
    audio_codec: String,
    is_hdr: bool,
    folder_root: String,
}

pub struct LumenDb {
    conn: Connection,
}

impl LumenDb {
    pub fn open(db_path: &Path) -> Result<Self> {
        if let Some(parent) = db_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let conn = Connection::open(db_path)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;
            PRAGMA busy_timeout = 5000;

            CREATE TABLE IF NOT EXISTS library_items (
                id TEXT PRIMARY KEY,
                path TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                category TEXT NOT NULL DEFAULT 'movie',
                year INTEGER,
                season INTEGER,
                episode INTEGER,
                duration_sec REAL NOT NULL DEFAULT 0,
                size_bytes INTEGER NOT NULL DEFAULT 0,
                width INTEGER NOT NULL DEFAULT 0,
                height INTEGER NOT NULL DEFAULT 0,
                video_codec TEXT NOT NULL DEFAULT '',
                audio_codec TEXT NOT NULL DEFAULT '',
                is_hdr INTEGER NOT NULL DEFAULT 0,
                resume_sec REAL NOT NULL DEFAULT 0,
                watched INTEGER NOT NULL DEFAULT 0,
                added_at INTEGER NOT NULL,
                last_played_at INTEGER,
                folder_root TEXT NOT NULL DEFAULT ''
            );

            CREATE VIRTUAL TABLE IF NOT EXISTS library_fts USING fts5(
                title, path, category, content='library_items', content_rowid='rowid'
            );

            CREATE TRIGGER IF NOT EXISTS library_items_ai AFTER INSERT ON library_items BEGIN
                INSERT INTO library_fts(rowid, title, path, category)
                VALUES (new.rowid, new.title, new.path, new.category);
            END;
            CREATE TRIGGER IF NOT EXISTS library_items_ad AFTER DELETE ON library_items BEGIN
                INSERT INTO library_fts(library_fts, rowid, title, path, category)
                VALUES('delete', old.rowid, old.title, old.path, old.category);
            END;
            DROP TRIGGER IF EXISTS library_items_au;
            CREATE TRIGGER library_items_au AFTER UPDATE OF title, path, category ON library_items BEGIN
                INSERT INTO library_fts(library_fts, rowid, title, path, category)
                VALUES('delete', old.rowid, old.title, old.path, old.category);
                INSERT INTO library_fts(rowid, title, path, category)
                VALUES (new.rowid, new.title, new.path, new.category);
            END;

            CREATE TABLE IF NOT EXISTS watched_folders (
                path TEXT PRIMARY KEY,
                label TEXT NOT NULL,
                added_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS resume_state (
                path TEXT PRIMARY KEY,
                position_sec REAL NOT NULL DEFAULT 0,
                duration_sec REAL NOT NULL DEFAULT 0,
                audio_track_id INTEGER NOT NULL DEFAULT 0,
                sub_track_id INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS device_audio_profiles (
                device_uid TEXT PRIMARY KEY,
                device_name TEXT NOT NULL,
                av_delay_sec REAL NOT NULL DEFAULT 0,
                eq_preset TEXT NOT NULL DEFAULT 'Flat',
                eq_bands_json TEXT NOT NULL DEFAULT '[0,0,0,0,0,0,0,0,0,0]'
            );

            CREATE TABLE IF NOT EXISTS media_servers (
                id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                server_type TEXT NOT NULL,
                base_url TEXT NOT NULL,
                username TEXT NOT NULL DEFAULT '',
                token TEXT NOT NULL DEFAULT ''
            );

            CREATE TABLE IF NOT EXISTS kv_settings (
                key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS watch_history (
                target_key TEXT PRIMARY KEY,
                source_kind TEXT NOT NULL DEFAULT 'local',
                display_target TEXT NOT NULL,
                title TEXT NOT NULL,
                series_name TEXT,
                season INTEGER,
                episode INTEGER,
                year INTEGER,
                server_id TEXT,
                remote_item_id TEXT,
                position_sec REAL NOT NULL DEFAULT 0,
                duration_sec REAL NOT NULL DEFAULT 0,
                width INTEGER NOT NULL DEFAULT 0,
                height INTEGER NOT NULL DEFAULT 0,
                video_codec TEXT NOT NULL DEFAULT '',
                audio_codec TEXT NOT NULL DEFAULT '',
                is_hdr INTEGER NOT NULL DEFAULT 0,
                watched INTEGER NOT NULL DEFAULT 0,
                needs_reauth INTEGER NOT NULL DEFAULT 0,
                play_count INTEGER NOT NULL DEFAULT 1,
                first_played_at INTEGER NOT NULL,
                last_played_at INTEGER NOT NULL
            );

            CREATE INDEX IF NOT EXISTS idx_watch_history_last_played
                ON watch_history(last_played_at DESC);

            CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
                title, series_name, display_target, content='watch_history', content_rowid='rowid'
            );

            CREATE TRIGGER IF NOT EXISTS watch_history_ai AFTER INSERT ON watch_history BEGIN
                INSERT INTO history_fts(rowid, title, series_name, display_target)
                VALUES (new.rowid, new.title, COALESCE(new.series_name, ''), new.display_target);
            END;
            CREATE TRIGGER IF NOT EXISTS watch_history_ad AFTER DELETE ON watch_history BEGIN
                INSERT INTO history_fts(history_fts, rowid, title, series_name, display_target)
                VALUES('delete', old.rowid, old.title, COALESCE(old.series_name, ''), old.display_target);
            END;
            DROP TRIGGER IF EXISTS watch_history_au;
            CREATE TRIGGER watch_history_au AFTER UPDATE OF title, series_name, display_target ON watch_history BEGIN
                INSERT INTO history_fts(history_fts, rowid, title, series_name, display_target)
                VALUES('delete', old.rowid, old.title, COALESCE(old.series_name, ''), old.display_target);
                INSERT INTO history_fts(rowid, title, series_name, display_target)
                VALUES (new.rowid, new.title, COALESCE(new.series_name, ''), new.display_target);
            END;
            ",
        )?;
        let db = Self { conn };
        db.backfill_history_from_resume_once()?;
        Ok(db)
    }

    fn backfill_history_from_resume_once(&self) -> Result<()> {
        if self.get_setting("history_backfill_v1")?.is_some() {
            return Ok(());
        }
        let rows: Vec<(
            String,
            f64,
            f64,
            i64,
            Option<String>,
            Option<i64>,
            Option<i64>,
            Option<i64>,
            f64,
            i64,
            i64,
            String,
            String,
            i64,
        )> = {
            let mut stmt = self.conn.prepare(
                "SELECT rs.path, rs.position_sec, rs.duration_sec, rs.updated_at,
                        li.title, li.season, li.episode, li.year,
                        COALESCE(li.duration_sec, 0),
                        COALESCE(li.width, 0), COALESCE(li.height, 0),
                        COALESCE(li.video_codec, ''), COALESCE(li.audio_codec, ''),
                        COALESCE(li.is_hdr, 0)
                 FROM resume_state rs
                 LEFT JOIN library_items li ON li.path = rs.path",
            )?;
            let mapped = stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                    r.get(11)?,
                    r.get(12)?,
                    r.get(13)?,
                ))
            })?;
            mapped.collect::<Result<Vec<_>>>()?
        };

        for (
            raw_path,
            pos_sec,
            rs_dur,
            updated_at,
            lib_title,
            season,
            episode,
            year,
            lib_dur,
            width,
            height,
            video_codec,
            audio_codec,
            is_hdr,
        ) in rows
        {
            let is_url = raw_path.contains("://");
            let is_remote = raw_path.starts_with("remote:");
            let (source_kind, target_key, display_target, needs_reauth) = if is_remote {
                ("remote_server", raw_path.clone(), raw_path.clone(), false)
            } else if is_url {
                let redacted = redact_url_secrets(&raw_path);
                let has_secret = url_has_potential_secret(&raw_path);
                ("stream", redacted.clone(), redacted, has_secret)
            } else {
                ("local", raw_path.clone(), raw_path.clone(), false)
            };

            let fallback_title = if is_url {
                display_target
                    .rsplit('/')
                    .next()
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Stream")
                    .to_string()
            } else {
                Path::new(&raw_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Untitled")
                    .to_string()
            };
            let title = lib_title
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(fallback_title);
            let duration_sec = rs_dur.max(lib_dur);
            let watched = duration_sec > 10.0 && pos_sec >= duration_sec * WATCHED_RATIO;
            let stored_pos = if watched || pos_sec < RESUME_MIN_SEC {
                0.0
            } else {
                pos_sec
            };

            self.conn.execute(
                "INSERT OR IGNORE INTO watch_history (
                    target_key, source_kind, display_target, title, series_name,
                    season, episode, year, server_id, remote_item_id,
                    position_sec, duration_sec, width, height, video_codec, audio_codec,
                    is_hdr, watched, needs_reauth, play_count, first_played_at, last_played_at
                ) VALUES (?1,?2,?3,?4,NULL,?5,?6,?7,NULL,NULL,?8,?9,?10,?11,?12,?13,?14,?15,?16,1,?17,?17)",
                params![
                    target_key,
                    source_kind,
                    display_target,
                    title,
                    season,
                    episode,
                    year,
                    stored_pos,
                    duration_sec,
                    width,
                    height,
                    video_codec,
                    audio_codec,
                    is_hdr,
                    if watched { 1 } else { 0 },
                    if needs_reauth { 1 } else { 0 },
                    updated_at,
                ],
            )?;
        }

        self.set_setting("history_backfill_v1", "true")?;
        Ok(())
    }

    pub fn add_watched_folder(&self, path: &str, label: &str) -> Result<()> {
        let now = unix_now();
        self.conn.execute(
            "INSERT INTO watched_folders (path, label, added_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(path) DO UPDATE SET label = excluded.label",
            params![path, label, now],
        )?;
        Ok(())
    }

    pub fn list_watched_folders(&self) -> Result<Vec<WatchedFolder>> {
        let mut stmt = self.conn.prepare(
            "SELECT wf.path, wf.label, wf.added_at,
                    (SELECT COUNT(*) FROM library_items li WHERE li.folder_root = wf.path) AS cnt
             FROM watched_folders wf
             ORDER BY wf.added_at DESC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(WatchedFolder {
                path: r.get(0)?,
                label: r.get(1)?,
                added_at: r.get(2)?,
                item_count: r.get(3)?,
            })
        })?;
        rows.collect()
    }

    pub fn remove_watched_folder(&self, path: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM library_items WHERE folder_root = ?1",
            params![path],
        )?;
        self.conn
            .execute("DELETE FROM watched_folders WHERE path = ?1", params![path])?;
        Ok(())
    }

    pub fn list_library_paths_in_folder(&self, folder_root: &str) -> Result<Vec<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT path FROM library_items WHERE folder_root = ?1")?;
        let rows = stmt.query_map(params![folder_root], |r| r.get(0))?;
        rows.collect()
    }

    pub fn count_library_items(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM library_items", [], |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    /// Synchronizes scanned files for a single watched folder inside one transaction:
    /// - Inserts new items
    /// - Updates existing items only when scanner-owned fields changed (avoiding FTS churn)
    /// - Preserves resume_sec, watched, last_played_at, and probed duration metadata
    /// - Removes only paths explicitly confirmed missing by the caller
    pub fn sync_folder_items(
        &self,
        folder_root: &str,
        scanned: &[LibraryItem],
        missing_paths: &[String],
    ) -> Result<FolderSyncStats> {
        let tx = self.conn.unchecked_transaction()?;
        let existing: HashMap<String, ExistingLibraryMeta> = {
            let mut stmt = tx.prepare(
                "SELECT path, title, category, year, season, episode, size_bytes,
                        width, height, video_codec, audio_codec, is_hdr, folder_root
                 FROM library_items
                 WHERE folder_root = ?1",
            )?;
            let rows = stmt.query_map(params![folder_root], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    ExistingLibraryMeta {
                        title: r.get(1)?,
                        category: r.get(2)?,
                        year: r.get(3)?,
                        season: r.get(4)?,
                        episode: r.get(5)?,
                        size_bytes: r.get(6)?,
                        width: r.get(7)?,
                        height: r.get(8)?,
                        video_codec: r.get(9)?,
                        audio_codec: r.get(10)?,
                        is_hdr: r.get::<_, i64>(11)? != 0,
                        folder_root: r.get(12)?,
                    },
                ))
            })?;
            let mut map = HashMap::new();
            for row in rows {
                let (p, m) = row?;
                map.insert(p, m);
            }
            map
        };

        let mut stats = FolderSyncStats::default();
        let mut seen_paths = HashSet::with_capacity(scanned.len());

        for item in scanned {
            seen_paths.insert(item.path.as_str());
            if let Some(prev) = existing.get(&item.path) {
                let changed = item.title != prev.title
                    || item.category != prev.category
                    || item.size_bytes != prev.size_bytes
                    || item.folder_root != prev.folder_root
                    || (item.year.is_some() && prev.year.is_none())
                    || (item.season.is_some() && prev.season.is_none())
                    || (item.episode.is_some() && prev.episode.is_none())
                    || (item.width > 0 && prev.width == 0)
                    || (item.height > 0 && prev.height == 0)
                    || (!item.video_codec.is_empty() && prev.video_codec.is_empty())
                    || (!item.audio_codec.is_empty() && prev.audio_codec.is_empty())
                    || (item.is_hdr && !prev.is_hdr);
                if changed {
                    tx.execute(
                        "UPDATE library_items
                         SET title = ?2,
                             category = ?3,
                             year = COALESCE(year, ?4),
                             season = COALESCE(season, ?5),
                             episode = COALESCE(episode, ?6),
                             size_bytes = ?7,
                             width = CASE WHEN width > 0 THEN width ELSE ?8 END,
                             height = CASE WHEN height > 0 THEN height ELSE ?9 END,
                             video_codec = CASE WHEN video_codec != '' THEN video_codec ELSE ?10 END,
                             audio_codec = CASE WHEN audio_codec != '' THEN audio_codec ELSE ?11 END,
                             is_hdr = CASE WHEN is_hdr = 1 THEN 1 ELSE ?12 END,
                             folder_root = ?13
                         WHERE path = ?1",
                        params![
                            item.path,
                            item.title,
                            item.category,
                            item.year,
                            item.season,
                            item.episode,
                            item.size_bytes,
                            item.width,
                            item.height,
                            item.video_codec,
                            item.audio_codec,
                            if item.is_hdr { 1 } else { 0 },
                            item.folder_root,
                        ],
                    )?;
                    stats.updated += 1;
                }
            } else {
                let exists_elsewhere: bool = tx
                    .query_row(
                        "SELECT 1 FROM library_items WHERE path = ?1",
                        params![item.path],
                        |_| Ok(true),
                    )
                    .unwrap_or(false);
                tx.execute(
                    "INSERT INTO library_items (
                        id, path, title, category, year, season, episode, duration_sec, size_bytes,
                        width, height, video_codec, audio_codec, is_hdr, resume_sec, watched,
                        added_at, last_played_at, folder_root
                    ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
                    ON CONFLICT(path) DO UPDATE SET
                        title = excluded.title,
                        category = excluded.category,
                        year = COALESCE(library_items.year, excluded.year),
                        season = COALESCE(library_items.season, excluded.season),
                        episode = COALESCE(library_items.episode, excluded.episode),
                        size_bytes = excluded.size_bytes,
                        width = CASE WHEN library_items.width > 0 THEN library_items.width ELSE excluded.width END,
                        height = CASE WHEN library_items.height > 0 THEN library_items.height ELSE excluded.height END,
                        video_codec = CASE WHEN library_items.video_codec != '' THEN library_items.video_codec ELSE excluded.video_codec END,
                        audio_codec = CASE WHEN library_items.audio_codec != '' THEN library_items.audio_codec ELSE excluded.audio_codec END,
                        is_hdr = CASE WHEN library_items.is_hdr = 1 THEN 1 ELSE excluded.is_hdr END,
                        folder_root = excluded.folder_root",
                    params![
                        item.id,
                        item.path,
                        item.title,
                        item.category,
                        item.year,
                        item.season,
                        item.episode,
                        item.duration_sec,
                        item.size_bytes,
                        item.width,
                        item.height,
                        item.video_codec,
                        item.audio_codec,
                        if item.is_hdr { 1 } else { 0 },
                        item.resume_sec,
                        if item.watched { 1 } else { 0 },
                        item.added_at,
                        item.last_played_at,
                        item.folder_root,
                    ],
                )?;
                if exists_elsewhere {
                    stats.updated += 1;
                } else {
                    stats.added += 1;
                }
            }
        }

        for missing in missing_paths {
            if seen_paths.contains(missing.as_str()) {
                continue;
            }
            let deleted = tx.execute(
                "DELETE FROM library_items WHERE path = ?1 AND folder_root = ?2",
                params![missing, folder_root],
            )?;
            stats.removed += deleted;
        }

        tx.commit()?;
        Ok(stats)
    }

    pub fn get_library_item_by_path(&self, path: &str) -> Result<Option<LibraryItem>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, path, title, category, year, season, episode, duration_sec, size_bytes,
                    width, height, video_codec, audio_codec, is_hdr, resume_sec, watched,
                    added_at, last_played_at, folder_root
             FROM library_items WHERE path = ?1",
        )?;
        let mut rows = stmt.query_map(params![path], map_library_row)?;
        rows.next().transpose()
    }

    pub fn upsert_library_item(&self, item: &LibraryItem) -> Result<()> {
        self.conn.execute(
            "INSERT INTO library_items (
                id, path, title, category, year, season, episode, duration_sec, size_bytes,
                width, height, video_codec, audio_codec, is_hdr, resume_sec, watched,
                added_at, last_played_at, folder_root
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19)
            ON CONFLICT(path) DO UPDATE SET
                title = excluded.title,
                category = excluded.category,
                year = COALESCE(excluded.year, library_items.year),
                season = COALESCE(excluded.season, library_items.season),
                episode = COALESCE(excluded.episode, library_items.episode),
                duration_sec = CASE WHEN excluded.duration_sec > 0 THEN excluded.duration_sec ELSE library_items.duration_sec END,
                size_bytes = excluded.size_bytes,
                width = CASE WHEN excluded.width > 0 THEN excluded.width ELSE library_items.width END,
                height = CASE WHEN excluded.height > 0 THEN excluded.height ELSE library_items.height END,
                video_codec = CASE WHEN excluded.video_codec != '' THEN excluded.video_codec ELSE library_items.video_codec END,
                audio_codec = CASE WHEN excluded.audio_codec != '' THEN excluded.audio_codec ELSE library_items.audio_codec END,
                is_hdr = CASE WHEN excluded.is_hdr = 1 THEN 1 ELSE library_items.is_hdr END,
                folder_root = excluded.folder_root",
            params![
                item.id,
                item.path,
                item.title,
                item.category,
                item.year,
                item.season,
                item.episode,
                item.duration_sec,
                item.size_bytes,
                item.width,
                item.height,
                item.video_codec,
                item.audio_codec,
                if item.is_hdr { 1 } else { 0 },
                item.resume_sec,
                if item.watched { 1 } else { 0 },
                item.added_at,
                item.last_played_at,
                item.folder_root,
            ],
        )?;
        Ok(())
    }

    pub fn query_library(
        &self,
        category: Option<&str>,
        search: Option<&str>,
        limit: i64,
    ) -> Result<Vec<LibraryItem>> {
        let q = search.unwrap_or("").trim();
        let cat = category.unwrap_or("all");

        let mut items = Vec::new();
        if !q.is_empty() {
            // Quote each sanitized token so FTS5 operators (AND, OR, NOT, NEAR) and
            // single-character queries execute safely as literal prefix matches.
            let fts_query = build_fts_prefix_query(q);

            if !fts_query.is_empty() {
                let mut stmt = self.conn.prepare(
                    "SELECT li.id, li.path, li.title, li.category, li.year, li.season, li.episode,
                            li.duration_sec, li.size_bytes, li.width, li.height, li.video_codec,
                            li.audio_codec, li.is_hdr, li.resume_sec, li.watched, li.added_at,
                            li.last_played_at, li.folder_root
                     FROM library_fts f
                     JOIN library_items li ON li.rowid = f.rowid
                     WHERE library_fts MATCH ?1
                       AND (?2 = 'all' OR li.category = ?2)
                     ORDER BY COALESCE(li.last_played_at, li.added_at) DESC
                     LIMIT ?3",
                )?;
                let rows = stmt.query_map(params![fts_query, cat, limit], map_library_row)?;
                for r in rows {
                    items.push(r?);
                }
                return Ok(items);
            }
        }

        let mut stmt = match cat {
            "all" => self.conn.prepare(
                "SELECT id, path, title, category, year, season, episode, duration_sec, size_bytes,
                        width, height, video_codec, audio_codec, is_hdr, resume_sec, watched,
                        added_at, last_played_at, folder_root
                 FROM library_items
                 ORDER BY COALESCE(last_played_at, added_at) DESC
                 LIMIT ?1",
            )?,
            _ => self.conn.prepare(
                "SELECT id, path, title, category, year, season, episode, duration_sec, size_bytes,
                        width, height, video_codec, audio_codec, is_hdr, resume_sec, watched,
                        added_at, last_played_at, folder_root
                 FROM library_items
                 WHERE category = ?1
                 ORDER BY COALESCE(last_played_at, added_at) DESC
                 LIMIT ?2",
            )?,
        };

        let rows = if cat == "all" {
            stmt.query_map(params![limit], map_library_row)?
        } else {
            stmt.query_map(params![cat, limit], map_library_row)?
        };
        for r in rows {
            items.push(r?);
        }
        Ok(items)
    }

    pub fn save_resume(
        &self,
        path: &str,
        position_sec: f64,
        duration_sec: f64,
        audio_track_id: i64,
        sub_track_id: i64,
    ) -> Result<()> {
        let now = unix_now();
        let watched = duration_sec > 10.0 && position_sec >= duration_sec * WATCHED_RATIO;
        self.conn.execute(
            "INSERT INTO resume_state (path, position_sec, duration_sec, audio_track_id, sub_track_id, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(path) DO UPDATE SET
                position_sec = excluded.position_sec,
                duration_sec = excluded.duration_sec,
                audio_track_id = excluded.audio_track_id,
                sub_track_id = excluded.sub_track_id,
                updated_at = excluded.updated_at",
            params![path, position_sec, duration_sec, audio_track_id, sub_track_id, now],
        )?;
        self.conn.execute(
            "UPDATE library_items
             SET resume_sec = ?2, duration_sec = CASE WHEN ?3 > 0 THEN ?3 ELSE duration_sec END,
                 watched = ?4, last_played_at = ?5
             WHERE path = ?1",
            params![
                path,
                if watched { 0.0 } else { position_sec },
                duration_sec,
                if watched { 1 } else { 0 },
                now
            ],
        )?;
        Ok(())
    }

    pub fn get_resume(&self, path: &str) -> Result<Option<ResumeRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT path, position_sec, duration_sec, audio_track_id, sub_track_id, updated_at
             FROM resume_state WHERE path = ?1",
        )?;
        let mut rows = stmt.query_map(params![path], |r| {
            Ok(ResumeRecord {
                path: r.get(0)?,
                position_sec: r.get(1)?,
                duration_sec: r.get(2)?,
                audio_track_id: r.get(3)?,
                sub_track_id: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        rows.next().transpose()
    }

    pub fn list_recent_resume(&self, limit: i64) -> Result<Vec<ResumeRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT path, position_sec, duration_sec, audio_track_id, sub_track_id, updated_at
             FROM resume_state ORDER BY updated_at DESC LIMIT ?1",
        )?;
        let rows = stmt.query_map(params![limit], |r| {
            Ok(ResumeRecord {
                path: r.get(0)?,
                position_sec: r.get(1)?,
                duration_sec: r.get(2)?,
                audio_track_id: r.get(3)?,
                sub_track_id: r.get(4)?,
                updated_at: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn record_history_open(&self, input: &UpsertHistoryInput) -> Result<()> {
        let now = unix_now();
        let watched =
            input.duration_sec > 10.0 && input.position_sec >= input.duration_sec * WATCHED_RATIO;
        let stored_pos = if watched || input.position_sec < RESUME_MIN_SEC {
            0.0
        } else {
            input.position_sec
        };
        self.conn.execute(
            "INSERT INTO watch_history (
                target_key, source_kind, display_target, title, series_name, season, episode, year,
                server_id, remote_item_id, position_sec, duration_sec, width, height, video_codec,
                audio_codec, is_hdr, watched, needs_reauth, play_count, first_played_at, last_played_at
            ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,1,?20,?20)
            ON CONFLICT(target_key) DO UPDATE SET
                display_target = excluded.display_target,
                title = CASE WHEN excluded.title != '' THEN excluded.title ELSE watch_history.title END,
                series_name = COALESCE(excluded.series_name, watch_history.series_name),
                season = COALESCE(excluded.season, watch_history.season),
                episode = COALESCE(excluded.episode, watch_history.episode),
                year = COALESCE(excluded.year, watch_history.year),
                server_id = COALESCE(excluded.server_id, watch_history.server_id),
                remote_item_id = COALESCE(excluded.remote_item_id, watch_history.remote_item_id),
                duration_sec = CASE WHEN excluded.duration_sec > 0 THEN excluded.duration_sec ELSE watch_history.duration_sec END,
                width = CASE WHEN excluded.width > 0 THEN excluded.width ELSE watch_history.width END,
                height = CASE WHEN excluded.height > 0 THEN excluded.height ELSE watch_history.height END,
                video_codec = CASE WHEN excluded.video_codec != '' THEN excluded.video_codec ELSE watch_history.video_codec END,
                audio_codec = CASE WHEN excluded.audio_codec != '' THEN excluded.audio_codec ELSE watch_history.audio_codec END,
                is_hdr = CASE WHEN excluded.is_hdr = 1 THEN 1 ELSE watch_history.is_hdr END,
                needs_reauth = excluded.needs_reauth,
                play_count = watch_history.play_count + 1,
                last_played_at = excluded.last_played_at",
            params![
                input.target_key,
                input.source_kind,
                input.display_target,
                input.title,
                input.series_name,
                input.season,
                input.episode,
                input.year,
                input.server_id,
                input.remote_item_id,
                stored_pos,
                input.duration_sec,
                input.width,
                input.height,
                input.video_codec,
                input.audio_codec,
                if input.is_hdr { 1 } else { 0 },
                if watched { 1 } else { 0 },
                if input.needs_reauth { 1 } else { 0 },
                now,
            ],
        )?;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_history_progress(
        &self,
        target_key: &str,
        position_sec: f64,
        duration_sec: f64,
        width: i64,
        height: i64,
        video_codec: &str,
        audio_codec: &str,
        is_hdr: bool,
    ) -> Result<()> {
        let now = unix_now();
        let watched = duration_sec > 10.0 && position_sec >= duration_sec * WATCHED_RATIO;
        let stored_pos = if watched || position_sec < RESUME_MIN_SEC {
            0.0
        } else {
            position_sec
        };
        self.conn.execute(
            "UPDATE watch_history
             SET position_sec = ?2,
                 duration_sec = CASE WHEN ?3 > 0 THEN ?3 ELSE duration_sec END,
                 width = CASE WHEN ?4 > 0 THEN ?4 ELSE width END,
                 height = CASE WHEN ?5 > 0 THEN ?5 ELSE height END,
                 video_codec = CASE WHEN ?6 != '' THEN ?6 ELSE video_codec END,
                 audio_codec = CASE WHEN ?7 != '' THEN ?7 ELSE audio_codec END,
                 is_hdr = CASE WHEN ?8 = 1 THEN 1 ELSE is_hdr END,
                 watched = ?9,
                 last_played_at = ?10
             WHERE target_key = ?1",
            params![
                target_key,
                stored_pos,
                duration_sec,
                width,
                height,
                video_codec,
                audio_codec,
                if is_hdr { 1 } else { 0 },
                if watched { 1 } else { 0 },
                now,
            ],
        )?;
        Ok(())
    }

    pub fn query_history(
        &self,
        filter: Option<&str>,
        search: Option<&str>,
        limit: i64,
    ) -> Result<Vec<WatchHistoryRecord>> {
        let flt = filter.unwrap_or("all");
        let fts_query = build_fts_prefix_query(search.unwrap_or(""));
        let lim = limit.clamp(1, 500);

        let where_filter = match flt {
            "in_progress" => "h.watched = 0 AND h.position_sec >= 5.0",
            "completed" => "h.watched = 1",
            "local" => "h.source_kind = 'local'",
            "remote" => "h.source_kind IN ('remote_server', 'stream')",
            _ => "1 = 1",
        };

        if !fts_query.is_empty() {
            let sql = format!(
                "SELECT h.target_key, h.source_kind, h.display_target, h.title, h.series_name,
                        h.season, h.episode, h.year, h.server_id, h.remote_item_id,
                        h.position_sec, h.duration_sec, h.width, h.height, h.video_codec,
                        h.audio_codec, h.is_hdr, h.watched, h.needs_reauth,
                        h.play_count, h.first_played_at, h.last_played_at
                 FROM history_fts f
                 JOIN watch_history h ON h.rowid = f.rowid
                 WHERE history_fts MATCH ?1 AND ({where_filter})
                 ORDER BY h.last_played_at DESC
                 LIMIT ?2"
            );
            let mut stmt = self.conn.prepare(&sql)?;
            let rows = stmt.query_map(params![fts_query, lim], map_history_row)?;
            return rows.collect();
        }

        let sql = format!(
            "SELECT h.target_key, h.source_kind, h.display_target, h.title, h.series_name,
                    h.season, h.episode, h.year, h.server_id, h.remote_item_id,
                    h.position_sec, h.duration_sec, h.width, h.height, h.video_codec,
                    h.audio_codec, h.is_hdr, h.watched, h.needs_reauth,
                    h.play_count, h.first_played_at, h.last_played_at
             FROM watch_history h
             WHERE {where_filter}
             ORDER BY h.last_played_at DESC
             LIMIT ?1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![lim], map_history_row)?;
        rows.collect()
    }

    pub fn get_history_entry(&self, target_key: &str) -> Result<Option<WatchHistoryRecord>> {
        let mut stmt = self.conn.prepare(
            "SELECT target_key, source_kind, display_target, title, series_name,
                    season, episode, year, server_id, remote_item_id,
                    position_sec, duration_sec, width, height, video_codec,
                    audio_codec, is_hdr, watched, needs_reauth,
                    play_count, first_played_at, last_played_at
             FROM watch_history WHERE target_key = ?1",
        )?;
        let mut rows = stmt.query_map(params![target_key], map_history_row)?;
        rows.next().transpose()
    }

    pub fn remove_history_entry(&self, target_key: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM watch_history WHERE target_key = ?1",
            params![target_key],
        )?;
        self.conn.execute(
            "DELETE FROM resume_state WHERE path = ?1",
            params![target_key],
        )?;
        self.conn.execute(
            "UPDATE library_items SET resume_sec = 0, watched = 0, last_played_at = NULL WHERE path = ?1",
            params![target_key],
        )?;
        Ok(())
    }

    pub fn clear_history(&self, clear_resume: bool) -> Result<usize> {
        let count = self.conn.execute("DELETE FROM watch_history", [])?;
        if clear_resume {
            self.conn.execute("DELETE FROM resume_state", [])?;
            self.conn.execute(
                "UPDATE library_items SET resume_sec = 0, watched = 0, last_played_at = NULL",
                [],
            )?;
        }
        Ok(count)
    }

    pub fn set_history_watched(&self, target_key: &str, watched: bool) -> Result<()> {
        let w = if watched { 1 } else { 0 };
        self.conn.execute(
            "UPDATE watch_history SET watched = ?2, position_sec = 0 WHERE target_key = ?1",
            params![target_key, w],
        )?;
        self.conn.execute(
            "UPDATE library_items SET watched = ?2, resume_sec = 0 WHERE path = ?1",
            params![target_key, w],
        )?;
        if watched {
            self.conn.execute(
                "DELETE FROM resume_state WHERE path = ?1",
                params![target_key],
            )?;
        } else {
            self.conn.execute(
                "UPDATE resume_state SET position_sec = 0 WHERE path = ?1",
                params![target_key],
            )?;
        }
        Ok(())
    }

    pub fn count_history(&self) -> Result<usize> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM watch_history", [], |r| r.get(0))?;
        Ok(n.max(0) as usize)
    }

    pub fn save_device_audio_profile(&self, profile: &DeviceAudioProfile) -> Result<()> {
        self.conn.execute(
            "INSERT INTO device_audio_profiles (device_uid, device_name, av_delay_sec, eq_preset, eq_bands_json)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(device_uid) DO UPDATE SET
                device_name = excluded.device_name,
                av_delay_sec = excluded.av_delay_sec,
                eq_preset = excluded.eq_preset,
                eq_bands_json = excluded.eq_bands_json",
            params![
                profile.device_uid,
                profile.device_name,
                profile.av_delay_sec,
                profile.eq_preset,
                profile.eq_bands_json
            ],
        )?;
        Ok(())
    }

    pub fn get_device_audio_profile(&self, device_uid: &str) -> Result<Option<DeviceAudioProfile>> {
        let mut stmt = self.conn.prepare(
            "SELECT device_uid, device_name, av_delay_sec, eq_preset, eq_bands_json
             FROM device_audio_profiles WHERE device_uid = ?1",
        )?;
        let mut rows = stmt.query_map(params![device_uid], |r| {
            Ok(DeviceAudioProfile {
                device_uid: r.get(0)?,
                device_name: r.get(1)?,
                av_delay_sec: r.get(2)?,
                eq_preset: r.get(3)?,
                eq_bands_json: r.get(4)?,
            })
        })?;
        rows.next().transpose()
    }

    pub fn upsert_media_server(
        &self,
        id: &str,
        name: &str,
        server_type: &str,
        base_url: &str,
        username: &str,
        token: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO media_servers (id, name, server_type, base_url, username, token)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                server_type = excluded.server_type,
                base_url = excluded.base_url,
                username = excluded.username,
                token = CASE WHEN excluded.token != '' THEN excluded.token ELSE media_servers.token END",
            params![id, name, server_type, base_url, username, token],
        )?;
        Ok(())
    }

    pub fn list_media_servers(&self) -> Result<Vec<MediaServerConfig>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, server_type, base_url, username, length(token) > 0
             FROM media_servers ORDER BY name ASC",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(MediaServerConfig {
                id: r.get(0)?,
                name: r.get(1)?,
                server_type: r.get(2)?,
                base_url: r.get(3)?,
                username: r.get(4)?,
                has_token: r.get::<_, i64>(5)? != 0,
            })
        })?;
        rows.collect()
    }

    pub fn delete_media_server(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM media_servers WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn get_media_server_secret(&self, id: &str) -> Result<Option<MediaServerSecret>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, name, server_type, base_url, username, token
             FROM media_servers WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map(params![id], |r| {
            Ok(MediaServerSecret {
                id: r.get(0)?,
                name: r.get(1)?,
                server_type: r.get(2)?,
                base_url: r.get(3)?,
                username: r.get(4)?,
                token: r.get(5)?,
            })
        })?;
        rows.next().transpose()
    }

    pub fn set_setting(&self, key: &str, value_json: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO kv_settings (key, value_json) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value_json = excluded.value_json",
            params![key, value_json],
        )?;
        Ok(())
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let mut stmt = self
            .conn
            .prepare("SELECT value_json FROM kv_settings WHERE key = ?1")?;
        let mut rows = stmt.query_map(params![key], |r| r.get(0))?;
        rows.next().transpose()
    }
}

pub fn build_fts_prefix_query(raw: &str) -> String {
    raw.trim()
        .split_whitespace()
        .filter_map(|tok| {
            let clean: String = tok.chars().filter(|c| c.is_alphanumeric()).collect();
            (!clean.is_empty()).then(|| format!("\"{clean}\"*"))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn url_has_potential_secret(raw: &str) -> bool {
    if raw.contains('?') {
        return true;
    }
    if let Some((_, rest)) = raw.split_once("://") {
        let authority = rest.split('/').next().unwrap_or(rest);
        if authority.contains('@') {
            return true;
        }
    }
    false
}

fn map_history_row(r: &rusqlite::Row<'_>) -> Result<WatchHistoryRecord> {
    Ok(WatchHistoryRecord {
        target_key: r.get(0)?,
        source_kind: r.get(1)?,
        display_target: r.get(2)?,
        title: r.get(3)?,
        series_name: r.get(4)?,
        season: r.get(5)?,
        episode: r.get(6)?,
        year: r.get(7)?,
        server_id: r.get(8)?,
        remote_item_id: r.get(9)?,
        position_sec: r.get(10)?,
        duration_sec: r.get(11)?,
        width: r.get(12)?,
        height: r.get(13)?,
        video_codec: r.get(14)?,
        audio_codec: r.get(15)?,
        is_hdr: r.get::<_, i64>(16)? != 0,
        watched: r.get::<_, i64>(17)? != 0,
        needs_reauth: r.get::<_, i64>(18)? != 0,
        play_count: r.get(19)?,
        first_played_at: r.get(20)?,
        last_played_at: r.get(21)?,
    })
}

fn map_library_row(r: &rusqlite::Row<'_>) -> Result<LibraryItem> {
    Ok(LibraryItem {
        id: r.get(0)?,
        path: r.get(1)?,
        title: r.get(2)?,
        category: r.get(3)?,
        year: r.get(4)?,
        season: r.get(5)?,
        episode: r.get(6)?,
        duration_sec: r.get(7)?,
        size_bytes: r.get(8)?,
        width: r.get(9)?,
        height: r.get(10)?,
        video_codec: r.get(11)?,
        audio_codec: r.get(12)?,
        is_hdr: r.get::<_, i64>(13)? != 0,
        resume_sec: r.get(14)?,
        watched: r.get::<_, i64>(15)? != 0,
        added_at: r.get(16)?,
        last_played_at: r.get(17)?,
        folder_root: r.get(18)?,
    })
}

pub fn unix_now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_fts_and_resume_roundtrip() {
        let p = std::env::temp_dir().join(format!("lumen_test_{}.db", uuid::Uuid::new_v4()));
        let db = LumenDb::open(&p).unwrap();
        let item = LibraryItem {
            id: uuid::Uuid::new_v4().to_string(),
            path: "/tmp/Blade.Runner.2049.4K.HDR.mkv".to_string(),
            title: "Blade Runner 2049".to_string(),
            category: "movie".to_string(),
            year: Some(2017),
            season: None,
            episode: None,
            duration_sec: 9800.0,
            size_bytes: 55_000_000_000,
            width: 3840,
            height: 2160,
            video_codec: "hevc".to_string(),
            audio_codec: "truehd".to_string(),
            is_hdr: true,
            resume_sec: 0.0,
            watched: false,
            added_at: unix_now(),
            last_played_at: None,
            folder_root: "/tmp".to_string(),
        };
        db.upsert_library_item(&item).unwrap();
        let found = db.query_library(Some("all"), Some("blade"), 20).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Blade Runner 2049");

        db.save_resume(&item.path, 1234.5, 9800.0, 1, 2).unwrap();
        let r = db.get_resume(&item.path).unwrap().unwrap();
        assert!((r.position_sec - 1234.5).abs() < 0.01);

        // Regression: FTS5 boolean operator tokens must not cause syntax errors
        for q in ["AND", "OR", "NOT", "NEAR", "blade AND", "b"] {
            let res = db.query_library(Some("all"), Some(q), 20);
            assert!(res.is_ok(), "FTS5 query failed for {q:?}: {:?}", res.err());
        }
        let single_char = db.query_library(Some("all"), Some("b"), 20).unwrap();
        assert_eq!(single_char.len(), 1);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn watch_history_crud_filters_fts_and_watched_rules() {
        let p = std::env::temp_dir().join(format!("lumen_hist_{}.db", uuid::Uuid::new_v4()));
        let db = LumenDb::open(&p).unwrap();

        db.record_history_open(&UpsertHistoryInput {
            target_key: "/tmp/Dune.Part.Two.mkv".to_string(),
            source_kind: "local".to_string(),
            display_target: "/tmp/Dune.Part.Two.mkv".to_string(),
            title: "Dune Part Two".to_string(),
            series_name: None,
            season: None,
            episode: None,
            year: Some(2024),
            server_id: None,
            remote_item_id: None,
            position_sec: 0.0,
            duration_sec: 9900.0,
            width: 0,
            height: 0,
            video_codec: String::new(),
            audio_codec: String::new(),
            is_hdr: false,
            needs_reauth: false,
        })
        .unwrap();

        // Reopen increments play_count without losing metadata
        db.record_history_open(&UpsertHistoryInput {
            target_key: "/tmp/Dune.Part.Two.mkv".to_string(),
            source_kind: "local".to_string(),
            display_target: "/tmp/Dune.Part.Two.mkv".to_string(),
            title: "Dune Part Two".to_string(),
            series_name: None,
            season: None,
            episode: None,
            year: None,
            server_id: None,
            remote_item_id: None,
            position_sec: 0.0,
            duration_sec: 0.0,
            width: 0,
            height: 0,
            video_codec: String::new(),
            audio_codec: String::new(),
            is_hdr: false,
            needs_reauth: false,
        })
        .unwrap();

        let rec = db
            .get_history_entry("/tmp/Dune.Part.Two.mkv")
            .unwrap()
            .unwrap();
        assert_eq!(rec.play_count, 2);
        assert_eq!(rec.year, Some(2024));

        // Under RESUME_MIN_SEC stores 0.0
        db.update_history_progress(
            "/tmp/Dune.Part.Two.mkv",
            2.5,
            9900.0,
            3840,
            2160,
            "hevc",
            "truehd",
            true,
        )
        .unwrap();
        let early = db
            .get_history_entry("/tmp/Dune.Part.Two.mkv")
            .unwrap()
            .unwrap();
        assert_eq!(early.position_sec, 0.0);
        assert!(!early.watched);
        assert!(early.is_hdr);

        // Mid-video persists position and shows in in_progress
        db.update_history_progress(
            "/tmp/Dune.Part.Two.mkv",
            1200.0,
            9900.0,
            3840,
            2160,
            "hevc",
            "truehd",
            true,
        )
        .unwrap();
        let in_prog = db.query_history(Some("in_progress"), None, 50).unwrap();
        assert_eq!(in_prog.len(), 1);
        assert!((in_prog[0].position_sec - 1200.0).abs() < 0.01);

        // Remote server entry without leaking secrets
        db.record_history_open(&UpsertHistoryInput {
            target_key: "remote:srv1:item9".to_string(),
            source_kind: "remote_server".to_string(),
            display_target: "Home Jellyfin".to_string(),
            title: "Severance".to_string(),
            series_name: Some("Severance".to_string()),
            season: Some(2),
            episode: Some(1),
            year: Some(2025),
            server_id: Some("srv1".to_string()),
            remote_item_id: Some("item9".to_string()),
            position_sec: 0.0,
            duration_sec: 3000.0,
            width: 1920,
            height: 1080,
            video_codec: "hevc".to_string(),
            audio_codec: "eac3".to_string(),
            is_hdr: false,
            needs_reauth: false,
        })
        .unwrap();

        assert_eq!(db.query_history(Some("remote"), None, 50).unwrap().len(), 1);
        assert_eq!(db.query_history(Some("local"), None, 50).unwrap().len(), 1);

        // FTS5 operator safety
        for q in ["AND", "OR", "NOT", "NEAR", "dune AND", "s"] {
            assert!(db.query_history(Some("all"), Some(q), 50).is_ok());
        }
        assert_eq!(
            db.query_history(Some("all"), Some("sev"), 50)
                .unwrap()
                .len(),
            1
        );

        // >= 92% marks watched and clears resumable position
        db.update_history_progress(
            "/tmp/Dune.Part.Two.mkv",
            9500.0,
            9900.0,
            3840,
            2160,
            "hevc",
            "truehd",
            true,
        )
        .unwrap();
        let done = db.query_history(Some("completed"), None, 50).unwrap();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].position_sec, 0.0);

        // Toggle unwatched and delete
        db.set_history_watched("/tmp/Dune.Part.Two.mkv", false)
            .unwrap();
        assert!(db
            .query_history(Some("completed"), None, 50)
            .unwrap()
            .is_empty());

        db.remove_history_entry("remote:srv1:item9").unwrap();
        assert_eq!(db.count_history().unwrap(), 1);

        assert_eq!(db.clear_history(true).unwrap(), 1);
        assert_eq!(db.count_history().unwrap(), 0);
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn legacy_resume_backfill_redacts_stream_secrets() {
        let p = std::env::temp_dir().join(format!("lumen_backfill_{}.db", uuid::Uuid::new_v4()));
        {
            let conn = Connection::open(&p).unwrap();
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS library_items (
                    id TEXT PRIMARY KEY, path TEXT NOT NULL UNIQUE, title TEXT NOT NULL,
                    category TEXT NOT NULL DEFAULT 'movie', year INTEGER, season INTEGER, episode INTEGER,
                    duration_sec REAL NOT NULL DEFAULT 0, size_bytes INTEGER NOT NULL DEFAULT 0,
                    width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0,
                    video_codec TEXT NOT NULL DEFAULT '', audio_codec TEXT NOT NULL DEFAULT '',
                    is_hdr INTEGER NOT NULL DEFAULT 0, resume_sec REAL NOT NULL DEFAULT 0,
                    watched INTEGER NOT NULL DEFAULT 0, added_at INTEGER NOT NULL,
                    last_played_at INTEGER, folder_root TEXT NOT NULL DEFAULT ''
                );
                CREATE TABLE IF NOT EXISTS resume_state (
                    path TEXT PRIMARY KEY, position_sec REAL NOT NULL DEFAULT 0,
                    duration_sec REAL NOT NULL DEFAULT 0, audio_track_id INTEGER NOT NULL DEFAULT 0,
                    sub_track_id INTEGER NOT NULL DEFAULT 0, updated_at INTEGER NOT NULL
                );
                INSERT INTO resume_state VALUES (
                    'http://nas:8096/Videos/1/stream?static=true&api_key=TOPSECRET', 120.0, 600.0, 1, 0, 1700000000
                );
                INSERT INTO resume_state VALUES (
                    '/Users/me/Movies/Blade.Runner.mkv', 300.0, 1200.0, 1, 0, 1700000010
                );",
            )
            .unwrap();
        }
        let db = LumenDb::open(&p).unwrap();
        let all = db.query_history(Some("all"), None, 20).unwrap();
        assert_eq!(all.len(), 2);
        let stream = all.iter().find(|r| r.source_kind == "stream").unwrap();
        assert!(!stream.target_key.contains("TOPSECRET"));
        assert!(!stream.display_target.contains("TOPSECRET"));
        assert!(stream.needs_reauth);
        let local = all.iter().find(|r| r.source_kind == "local").unwrap();
        assert_eq!(local.title, "Blade.Runner");
        let _ = std::fs::remove_file(p);
    }

    #[test]
    fn sync_folder_items_adds_updates_prunes_and_preserves_progress() {
        let p = std::env::temp_dir().join(format!("lumen_sync_{}.db", uuid::Uuid::new_v4()));
        let db = LumenDb::open(&p).unwrap();
        db.add_watched_folder("/media/movies", "movies").unwrap();

        let make_item = |path: &str, title: &str, size_bytes: i64| LibraryItem {
            id: uuid::Uuid::new_v4().to_string(),
            path: path.to_string(),
            title: title.to_string(),
            category: "movie".to_string(),
            year: Some(2024),
            season: None,
            episode: None,
            duration_sec: 0.0,
            size_bytes,
            width: 1920,
            height: 1080,
            video_codec: "hevc".to_string(),
            audio_codec: "eac3".to_string(),
            is_hdr: false,
            resume_sec: 0.0,
            watched: false,
            added_at: unix_now(),
            last_played_at: None,
            folder_root: "/media/movies".to_string(),
        };

        let a = make_item("/media/movies/Alpha.mkv", "Alpha", 100);
        let b = make_item("/media/movies/Beta.mkv", "Beta", 200);
        let s1 = db
            .sync_folder_items("/media/movies", &[a.clone(), b.clone()], &[])
            .unwrap();
        assert_eq!(
            s1,
            FolderSyncStats {
                added: 2,
                updated: 0,
                removed: 0
            }
        );

        // Save playback progress on Alpha and confirm unchanged rescan is a no-op
        db.save_resume(&a.path, 420.0, 5400.0, 1, 0).unwrap();
        let s2 = db
            .sync_folder_items("/media/movies", &[a.clone(), b.clone()], &[])
            .unwrap();
        assert_eq!(
            s2,
            FolderSyncStats {
                added: 0,
                updated: 0,
                removed: 0
            }
        );

        // Modify Alpha size, add Gamma, and mark Beta missing
        let a_changed = make_item("/media/movies/Alpha.mkv", "Alpha", 150);
        let c = make_item("/media/movies/Gamma.mkv", "Gamma", 300);
        let s3 = db
            .sync_folder_items(
                "/media/movies",
                &[a_changed, c],
                &["/media/movies/Beta.mkv".to_string()],
            )
            .unwrap();
        assert_eq!(
            s3,
            FolderSyncStats {
                added: 1,
                updated: 1,
                removed: 1
            }
        );

        let alpha = db.get_library_item_by_path(&a.path).unwrap().unwrap();
        assert_eq!(alpha.size_bytes, 150);
        assert!((alpha.resume_sec - 420.0).abs() < 0.01);
        assert!((alpha.duration_sec - 5400.0).abs() < 0.01);
        assert!(db.get_library_item_by_path(&b.path).unwrap().is_none());
        assert_eq!(db.count_library_items().unwrap(), 2);

        let _ = std::fs::remove_file(p);
    }
}
