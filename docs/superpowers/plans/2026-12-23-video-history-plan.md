# Video History Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add privacy-safe, crash-resilient, unified Video History across Lumen's SQLite backend, Tauri IPC, Library Hub, and Command Palette — tracking local files (indexed and ad-hoc), secret-redacted stream URLs, and Jellyfin/Plex/Emby remote items without leaking credentials.

**Architecture:** Keep the existing `resume_state` table for fast resume lookups and add a dedicated `watch_history` table (plus `history_fts` FTS5 index) in `lumen-core/src/db.rs` storing denormalized display metadata, `play_count`, `source_kind`, and `watched` state. Track the active item via `ActiveMediaContext` on `AppState` and unify all 6 resume/history write sites behind a single `persist_active_playback()` helper. Redact all stream URLs via `security::redact_url_secrets()` before persistence, and re-hydrate Jellyfin/Plex/Emby URLs strictly from macOS Keychain on replay.

**Tech Stack:** Rust (`lumen-core` with `rusqlite` WAL + FTS5, `reqwest`), Tauri v2, Svelte 5 (runes), TypeScript, Tailwind CSS v4, Lucide icons (`@lucide/svelte`).

## Global Constraints

- **Zero secret persistence:** Never store raw Jellyfin/Emby `api_key`, Plex `X-Plex-Token`, or URL `user:pass@` credentials in `lumen.db` (`watch_history`, `resume_state`, or `history_fts`). Always run `security::redact_url_secrets()` on stream URLs and store only `remote:{server_id}:{item_id}` for media server items.
- **Incognito strictly enforced:** When `state.incognito` is `true`, do not insert, update, or increment `play_count` in `watch_history` or write to `resume_state`.
- **Cloud-stub safety (`LIB-06`):** Check local file availability with `std::fs::symlink_metadata()` (never `open`/`read`), which does not hydrate macOS `SF_DATALESS` iCloud/Dropbox/OneDrive stubs. Retain history rows for disconnected drives/NAS mounts with a `missing` badge rather than deleting them.
- **Consistent thresholds:** Define `pub const RESUME_MIN_SEC: f64 = 5.0;` and `pub const WATCHED_RATIO: f64 = 0.92;` once in `lumen-core/src/db.rs`. Record history on open (`play_count += 1` only on open, never on 5 s ticks); only save a resumable `position_sec` when `position_sec >= RESUME_MIN_SEC`; mark `watched = true` when `duration_sec > 10.0 && position_sec >= duration_sec * WATCHED_RATIO`.
- **Design tokens:** Use the flat graphite palette (`bg-ground`, `bg-surface`, `bg-raised`, `divide-line`, `border-line`, `text-accent: #f2603a`, Figtree + SF Mono) inside `LibraryHub.svelte` — glass (`.chrome`/`.chrome-solid`) is reserved strictly for floating chrome over video. Never use blocking `window.confirm()`; use inline two-step confirmation for clearing history.
- **Non-blocking IPC:** Local availability checks across history rows must run inside `tokio::task::spawn_blocking` so unmounted/slow network paths cannot stall the main thread.
- **Repo note:** This workspace is currently not initialized as a git repository. Commit steps are marked optional until `git init` is run.

## Research Findings (Verified Against Codebase & Platform Patterns)

| Area | Current State in Repo | Key Finding / Trap Avoided |
|---|---|---|
| Existing persistence | `lumen-core/src/db.rs` has `library_items` (watched folders only) and `resume_state` (`path`, `position_sec`, `duration_sec`, `audio_track_id`, `sub_track_id`, `updated_at`) | Ad-hoc Finder/drag-drop files, completed videos, stream URLs, and Jellyfin/Plex/Emby items have no history record. `bootstrap()` returns `recent_resume`, which `App.svelte` ignores. |
| **Critical security trap** | `media_servers.rs:291` & `:411` embed `?api_key={token}` and `?X-Plex-Token={token}` directly in `RemoteMediaItem.stream_url` | Storing `snap.path` directly in SQLite would leak plaintext API keys/tokens into `lumen.db`, defeating the macOS Keychain migration in `commands.rs`. Must store `remote:{server_id}:{item_id}` and resolve fresh URLs from Keychain on replay. |
| Fragmented write sites | `persist_resume_snapshot` is duplicated across `commands.rs` (`toggle_pause`, `stop_playback`, `play_next_episode`, `shutdown_cleanly`), `subscribe_telemetry` (5 s loop), and `lib.rs` (`CloseRequested`) | `open_media` and `play_remote_item` never flush the *previous* video before calling `load_file()`, losing up to 5 s of progress or entire short plays. Unify behind one `persist_active_playback()` helper. |
| URL & stream exclusion | All 6 write sites check `if !path.contains("://")` | Remote server items and HTTP streams are completely invisible to resume/history today. |
| FTS5 query safety | `db.rs` already sanitizes FTS5 tokens with `"token"*` quoting for `library_fts` | Reuse a shared `build_fts_prefix_query()` helper for `history_fts` so operators (`AND`, `OR`, `NOT`, `NEAR`) and single-char queries cannot cause SQLite syntax errors. |
| Track restore gap | `save_resume` records `audio_track_id` and `sub_track_id`, but `open_media` only restores `resume_sec` | Tracked explicitly as a separate optional enhancement — keep out of core history scope to avoid delaying history. |
| Cloud stubs & stale paths | `indexer.rs` defines `is_dataless_cloud_stub(&Metadata)` using `SF_DATALESS = 0x4000_0000` | Reuse `indexer::is_dataless_cloud_stub` with `symlink_metadata()` to classify entries as `available`, `cloud`, `missing`, or `remote` without triggering multi-GB cloud downloads. |
| Shortcut conflict check | `App.svelte` binds `⌘K`, `⌘O`, `⌘U`, `⌘L`, `⌘⇧P`, `⌘⇧I` | `⌘Y` is unbound and idiomatic for History on macOS. |

## File Structure

- **Modify:** `src-tauri/crates/lumen-core/src/db.rs` — Add `RESUME_MIN_SEC`, `WATCHED_RATIO`, `WatchHistoryRecord`, `UpsertHistoryInput`, `build_fts_prefix_query()`, `watch_history` + `history_fts` schema, one-time idempotent backfill from `resume_state`, CRUD methods (`record_history_open`, `update_history_progress`, `query_history`, `remove_history_entry`, `clear_history`, `set_history_watched`, `get_history_entry`), and unit tests.
- **Modify:** `src-tauri/crates/lumen-core/src/media_servers.rs` — Add `resolve_remote_item_url(&MediaServerSecret, item_id)` so History can replay Jellyfin/Emby/Plex items using fresh Keychain-hydrated URLs.
- **Modify:** `src-tauri/src/state.rs` — Add `ActiveMediaContext` and `active_media: Arc<Mutex<Option<ActiveMediaContext>>>` to `AppState`.
- **Modify:** `src-tauri/src/commands.rs` & `src-tauri/src/lib.rs` — Centralize `persist_active_playback()`, record history on open (`open_media`, `play_remote_item`, `play_next_episode`), classify local availability off-thread (`spawn_blocking` + `symlink_metadata` + `is_dataless_cloud_stub`), and register 5 new IPC commands: `query_history`, `remove_history_entry`, `clear_history`, `set_history_watched`, `replay_history_entry`. Also include `history_count` in `export_diagnostic_report`.
- **Modify:** `src/lib/types.ts` — Add `HistorySourceKind`, `HistoryAvailability`, `HistoryFilter`, `WatchHistoryEntry`, `HistoryReplayResult`, and add `'history'` to `HubSection`.
- **Modify:** `src/lib/api.ts` — Add typed IPC wrappers for the 5 history commands.
- **Modify:** `src/lib/format.ts` — Add pure `formatRelativeTime(unixSec)` and `historyDateGroup(unixSec)` helpers (`Today`, `Yesterday`, `This week`, `Earlier`).
- **Create:** `src/components/HistoryView.svelte` — Focused, flat-graphite date-grouped history view with search, filter pills, inline two-step `Clear history`, row actions (`Resume`/`Play`, `Start over`, `Mark watched`/`unwatched`, `Remove`), stale/cloud/reauth indicators, and empty state.
- **Modify:** `src/components/LibraryHub.svelte` — Add `History` sidebar nav item (`icon: 'clock'`, change `Continue` to `icon: 'play'`), render `<HistoryView />` when `section === 'history'`, and update `Settings` shortcuts table with `⌘Y`.
- **Modify:** `src/components/CommandPalette.svelte` & `src/App.svelte` — Add `⌘Y` shortcut, `Open watch history` palette action, recent history results in `⌘K`, and wire `replay_history_entry` / `activeSegments` handling cleanly.

---

### Task 1: SQLite `watch_history` Schema, FTS5 Index, Backfill & CRUD in `lumen-core`

**Files:**
- Modify: `src-tauri/crates/lumen-core/src/db.rs`

**Interfaces:**
- Produces (Rust, `lumen_core::db`):
  - `pub const RESUME_MIN_SEC: f64 = 5.0;`
  - `pub const WATCHED_RATIO: f64 = 0.92;`
  - `pub struct WatchHistoryRecord` (exact fields below)
  - `pub struct UpsertHistoryInput`
  - `pub fn build_fts_prefix_query(raw: &str) -> String`
  - `LumenDb::record_history_open(&self, input: &UpsertHistoryInput) -> Result<()>`
  - `LumenDb::update_history_progress(&self, target_key: &str, position_sec: f64, duration_sec: f64, width: i64, height: i64, video_codec: &str, audio_codec: &str, is_hdr: bool) -> Result<()>`
  - `LumenDb::query_history(&self, filter: Option<&str>, search: Option<&str>, limit: i64) -> Result<Vec<WatchHistoryRecord>>`
  - `LumenDb::get_history_entry(&self, target_key: &str) -> Result<Option<WatchHistoryRecord>>`
  - `LumenDb::remove_history_entry(&self, target_key: &str) -> Result<()>`
  - `LumenDb::clear_history(&self, clear_resume: bool) -> Result<usize>`
  - `LumenDb::set_history_watched(&self, target_key: &str, watched: bool) -> Result<()>`

- [ ] **Step 1: Add constants, structs, schema, and backfill in `src-tauri/crates/lumen-core/src/db.rs`**

Add near top of `db.rs`:
```rust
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
```

Add inside `LumenDb::open` `execute_batch(...)`:
```sql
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
```

Run an idempotent one-time backfill after creating the tables inside `LumenDb::open`:
```rust
conn.execute(
    "INSERT OR IGNORE INTO watch_history (
        target_key, source_kind, display_target, title, series_name, season, episode, year,
        position_sec, duration_sec, width, height, video_codec, audio_codec, is_hdr,
        watched, needs_reauth, play_count, first_played_at, last_played_at
     )
     SELECT
        rs.path,
        CASE WHEN instr(rs.path, '://') > 0 THEN 'stream' ELSE 'local' END,
        rs.path,
        COALESCE(li.title, rs.path),
        NULL,
        li.season,
        li.episode,
        li.year,
        rs.position_sec,
        MAX(rs.duration_sec, COALESCE(li.duration_sec, 0)),
        COALESCE(li.width, 0),
        COALESCE(li.height, 0),
        COALESCE(li.video_codec, ''),
        COALESCE(li.audio_codec, ''),
        COALESCE(li.is_hdr, 0),
        CASE WHEN rs.duration_sec > 10.0 AND rs.position_sec >= rs.duration_sec * ?1 THEN 1 ELSE 0 END,
        0,
        1,
        rs.updated_at,
        rs.updated_at
     FROM resume_state rs
     LEFT JOIN library_items li ON li.path = rs.path",
    params![WATCHED_RATIO],
)?;
```
Note: In Rust before persisting the backfilled `title`, if `li.title` is absent, extract the basename cleanly (`SELECT ...` fallback replaced or normalized via `std::path::Path::new(&path).file_stem()`). Perform backfill in a short Rust loop over `resume_state` left-joined with `library_items` when `watch_history` is empty (gated by `kv_settings` key `"history_backfill_v1"`) so URLs get passed through `crate::security::redact_url_secrets()` and local filenames get cleaned via `file_stem()`.

- [ ] **Step 2: Write `build_fts_prefix_query()` and reuse it in `query_library` and `query_history`**

```rust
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
```

- [ ] **Step 3: Implement CRUD methods on `LumenDb`**

```rust
pub fn record_history_open(&self, input: &UpsertHistoryInput) -> Result<()> {
    let now = unix_now();
    let watched = input.duration_sec > 10.0 && input.position_sec >= input.duration_sec * WATCHED_RATIO;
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
            if input.position_sec >= RESUME_MIN_SEC { input.position_sec } else { 0.0 },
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
    self.conn.execute("DELETE FROM watch_history WHERE target_key = ?1", params![target_key])?;
    self.conn.execute("DELETE FROM resume_state WHERE path = ?1", params![target_key])?;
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
        self.conn.execute("UPDATE library_items SET resume_sec = 0, watched = 0, last_played_at = NULL", [])?;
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
        self.conn.execute("DELETE FROM resume_state WHERE path = ?1", params![target_key])?;
    } else {
        self.conn.execute(
            "UPDATE resume_state SET position_sec = 0 WHERE path = ?1",
            params![target_key],
        )?;
    }
    Ok(())
}
```

- [ ] **Step 4: Add unit tests in `lumen-core/src/db.rs`**

Cover:
1. `record_history_open` increments `play_count` on reopen without resetting existing metadata.
2. `update_history_progress` keeps `position_sec = 0` under `RESUME_MIN_SEC` (5 s), persists mid-video position, and sets `watched = true` + `position_sec = 0` at `>= 92%`.
3. `query_history` filters (`all`, `in_progress`, `completed`, `local`, `remote`) and FTS5 operator tokens (`AND`, `OR`, `NOT`, `NEAR`, single character).
4. `set_history_watched`, `remove_history_entry`, and `clear_history(true)` sync `watch_history`, `resume_state`, and `library_items`.
5. One-time backfill from legacy `resume_state` redacts stream query params (`api_key=SECRET`).

- [ ] **Step 5: Run Rust unit tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml -p lumen-core db::tests`
Expected: PASS

---

### Task 2: Remote Server Single-Item URL Resolution in `lumen-core/src/media_servers.rs`

**Files:**
- Modify: `src-tauri/crates/lumen-core/src/media_servers.rs`

**Interfaces:**
- Consumes: `MediaServerSecret`, existing `http_client()` and `normalize_base_url()`.
- Produces: `pub async fn resolve_remote_item_url(server: &MediaServerSecret, item_id: &str) -> Result<String, MediaServerError>`

- [ ] **Step 1: Add `resolve_remote_item_url` for Jellyfin/Emby and Plex**

- For `"jellyfin"` / `"emby"`: construct `{base}/Videos/{item_id}/stream?static=true` (appending `&api_key={token}` if non-empty, matching line 291 of `media_servers.rs`) after validating `item_id` contains only safe path characters (`is_ascii_alphanumeric() || '-' || '_'`).
- For `"plex"`: fetch `{base}/library/metadata/{item_id}` with `X-Plex-Token` header, extract `Media[0].Part[0].key`, and return `{base}{part_key}{sep}X-Plex-Token={token}`.
- Return `MediaServerError::UnsupportedType` for other server types.

- [ ] **Step 2: Add unit test validating `item_id` rejection (traversal / query injection) and Jellyfin URL construction**

Run: `cargo test --manifest-path src-tauri/Cargo.toml -p lumen-core media_servers::tests`
Expected: PASS

---

### Task 3: Active Media Context, Unified Persistence & Tauri History Commands

**Files:**
- Modify: `src-tauri/src/state.rs`
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Consumes: `lumen_core::db::*`, `lumen_core::media_servers::resolve_remote_item_url`, `lumen_core::indexer::{is_dataless_cloud_stub, parse_media_filename}`, `lumen_core::security::redact_url_secrets`.
- Produces (Tauri IPC):
  - `query_history(filter?: string, search?: string, limit?: number) -> WatchHistoryEntry[]`
  - `remove_history_entry(targetKey: string) -> void`
  - `clear_history(clearResume?: boolean) -> number`
  - `set_history_watched(targetKey: string, watched: boolean) -> void`
  - `replay_history_entry(targetKey: string, startOver?: boolean) -> HistoryReplayResult`

- [ ] **Step 1: Add `ActiveMediaContext` to `src-tauri/src/state.rs`**

```rust
#[derive(Debug, Clone)]
pub struct ActiveMediaContext {
    pub target_key: String,
    pub source_kind: String, // "local" | "remote_server" | "stream"
    pub server_id: Option<String>,
    pub remote_item_id: Option<String>,
    pub title: String,
}
```
Add `pub active_media: Arc<Mutex<Option<ActiveMediaContext>>>` to `AppState` and initialize to `Arc::new(Mutex::new(None))` in `src-tauri/src/lib.rs`.

- [ ] **Step 2: Define `WatchHistoryEntry` and `HistoryReplayResult` in `src-tauri/src/commands.rs`**

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchHistoryEntry {
    #[serde(flatten)]
    pub record: WatchHistoryRecord,
    pub availability: String, // "available" | "missing" | "cloud" | "remote"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", content = "result", rename_all = "snake_case")]
pub enum HistoryReplayResult {
    Local(OpenMediaResult),
    Stream(OpenMediaResult),
    Remote {
        server_id: String,
        item_id: String,
        title: String,
        resume_sec: f64,
        segments: Vec<MediaSegment>,
    },
}
```

- [ ] **Step 3: Unify `persist_active_playback()` in `src-tauri/src/commands.rs` (and expose `pub(crate)` for `lib.rs` `CloseRequested`)**

Replace all 4 duplicated resume-saving blocks (`toggle_pause`, `stop_playback`, `subscribe_telemetry`, `on_window_event::CloseRequested`) with one shared function taking `(mpv, db, incognito, active_media)`:
- Immediately returns if `incognito.load(Ordering::Relaxed)`.
- Reads `snap = mpv.snapshot()` and `ctx = active_media.lock().ok().and_then(|g| g.clone())`.
- If `snap.duration <= 10.0` or `ctx` is `None`, returns.
- Updates `watch_history` via `db.update_history_progress(&ctx.target_key, snap.position, snap.duration, snap.video.width, snap.video.height, &snap.video.codec, &snap.audio.codec, snap.video.is_hdr)`.
- Updates `resume_state` (and `library_items` for local paths) via `db.save_resume(&ctx.target_key, snap.position, snap.duration, snap.current_audio_id, snap.current_sub_id)` — notice this now works safely for remote server items (`remote:{server_id}:{item_id}`) too, with zero leaked tokens!

- [ ] **Step 4: Flush previous playback & record open in `open_media`, `play_remote_item`, and `play_next_episode`**

- Call `persist_active_playback(...)` **before** calling `state.mpv.load_file(...)` so switching videos never drops the previous video's last 5 seconds.
- In `open_media`:
  - For local paths: look up existing `library_items` row for parsed metadata (fallback to `parse_media_filename(stem)`). Set `active_media` with `source_kind: "local"`. If `!incognito`, call `db.record_history_open(...)`.
  - For stream URLs: compute `redacted = redact_url_secrets(&validated)` and `needs_reauth = validated.contains('?') || validated.split_once("://").is_some_and(|(_, r)| r.split('/').next().unwrap_or("").contains('@'))`. Set `active_media` with `target_key: redacted`, `source_kind: "stream"`. If `!incognito`, call `db.record_history_open(...)`.
- In `play_remote_item`:
  - Accept optional metadata params (`title`, `series_name`, `season`, `episode`, `year`, `duration_sec`, `width`, `height`, `video_codec`, `audio_codec`).
  - Set `target_key = format!("remote:{server_id}:{item_id}")`, `source_kind = "remote_server"`, `display_target = server.name`. Look up local `resume_state` by `target_key` if `resume_sec` is `None`. If `!incognito`, call `db.record_history_open(...)`.
- In `play_next_episode`:
  - Update `active_media` and call `db.record_history_open(...)` for `next_path`.

- [ ] **Step 5: Implement the 5 IPC commands & register in `src-tauri/src/lib.rs`**

In `query_history`:
- Read `Vec<WatchHistoryRecord>` from `db.query_history(filter, search, limit.unwrap_or(200))`.
- Run availability classification in `tokio::task::spawn_blocking`:
  ```rust
  fn classify_availability(rec: &WatchHistoryRecord) -> &'static str {
      if rec.source_kind != "local" {
          return "remote";
      }
      match std::fs::symlink_metadata(&rec.target_key) {
          Ok(meta) if is_dataless_cloud_stub(&meta) => "cloud",
          Ok(_) => "available",
          Err(_) => "missing",
      }
  }
  ```
In `replay_history_entry`:
- Look up `WatchHistoryRecord` by `target_key`.
- If `source_kind == "local"`: if missing, return readable error `"File not found — reconnect drive or remove from history"`; otherwise delegate to `open_media(state, rec.target_key, start_over)`.
- If `source_kind == "stream"`: if `rec.needs_reauth`, return error `"This stream URL contained an expiring token — open it again with ⌘U"`; otherwise delegate to `open_media(state, rec.target_key, start_over)`.
- If `source_kind == "remote_server"`: hydrate secret via `hydrate_server_secret(&state, &server_id)`, resolve fresh URL with `resolve_remote_item_url(&secret, &item_id).await`, fetch `resume_sec` from `resume_state` (unless `start_over`), call `mpv.load_file`, fetch `fetch_jellyfin_segments`, update `active_media` & `record_history_open`.

Register all 5 commands in `tauri::generate_handler![...]` in `src-tauri/src/lib.rs`.

- [ ] **Step 6: Verify Rust workspace compiles and tests pass**

Run: `cargo test --manifest-path src-tauri/Cargo.toml -p lumen-core && cargo check --manifest-path src-tauri/Cargo.toml`
Expected: PASS, 0 errors

---

### Task 4: Frontend Types, API Wrappers & Date Formatting Helpers

**Files:**
- Modify: `src/lib/types.ts`
- Modify: `src/lib/api.ts`
- Modify: `src/lib/format.ts`

**Interfaces:**
- Produces (TS):
  - `HistorySourceKind = 'local' | 'remote_server' | 'stream'`
  - `HistoryAvailability = 'available' | 'missing' | 'cloud' | 'remote'`
  - `HistoryFilter = 'all' | 'in_progress' | 'completed' | 'local' | 'remote'`
  - `WatchHistoryEntry`, `HistoryReplayResult`
  - `HubSection` includes `'history'`
  - `api.queryHistory`, `api.removeHistoryEntry`, `api.clearHistory`, `api.setHistoryWatched`, `api.replayHistoryEntry`
  - `formatRelativeTime(unixSec: number): string`
  - `historyDateGroup(unixSec: number): 'Today' | 'Yesterday' | 'This week' | 'Earlier'`

- [ ] **Step 1: Update `src/lib/types.ts`** — Add history types and `'history'` to `HubSection`.
- [ ] **Step 2: Update `src/lib/api.ts`** — Add typed `invoke` wrappers matching the Rust command signatures exactly (`query_history`, `remove_history_entry`, `clear_history`, `set_history_watched`, `replay_history_entry`).
- [ ] **Step 3: Add `formatRelativeTime` and `historyDateGroup` to `src/lib/format.ts`**

```ts
export function formatRelativeTime(unixSec: number, nowSec = Math.floor(Date.now() / 1000)): string {
  const diff = Math.max(0, nowSec - unixSec);
  if (diff < 60) return 'Just now';
  if (diff < 3600) return `${Math.floor(diff / 60)}m ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)}h ago`;
  if (diff < 604800) return `${Math.floor(diff / 86400)}d ago`;
  return new Date(unixSec * 1000).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

export function historyDateGroup(
  unixSec: number,
  now = new Date()
): 'Today' | 'Yesterday' | 'This week' | 'Earlier' {
  const startOfToday = new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime() / 1000;
  if (unixSec >= startOfToday) return 'Today';
  if (unixSec >= startOfToday - 86400) return 'Yesterday';
  if (unixSec >= startOfToday - 86400 * 6) return 'This week';
  return 'Earlier';
}
```

---

### Task 5: `HistoryView.svelte`, `LibraryHub.svelte`, `CommandPalette.svelte` & `App.svelte` Integration

**Files:**
- Create: `src/components/HistoryView.svelte`
- Modify: `src/components/LibraryHub.svelte`
- Modify: `src/components/CommandPalette.svelte`
- Modify: `src/App.svelte`

**Interfaces:**
- Consumes: `WatchHistoryEntry`, `HistoryFilter`, `api.*`, `formatRelativeTime`, `historyDateGroup`, `formatTime`, `resolutionLabel`, `Icon`.
- Produces: Complete History UX inside `LibraryHub`, `⌘Y` shortcut, `⌘K` action + recent matches.

- [ ] **Step 1: Create `src/components/HistoryView.svelte`**

Key design & interaction details:
- Flat graphite layout matching `Folders` / `Servers` (`divide-y divide-line border-y border-line`, zero cards/glass):
  - Toolbar row: debounced search input (`120 ms`), segmented filter (`All`, `In progress`, `Watched`), inline two-step `Clear history` → `Confirm clear` / `Cancel`.
  - Grouped date headings (`Today`, `Yesterday`, `This week`, `Earlier`) using `.label`.
  - Row structure:
    - Compact thumbnail tile (`w-14 h-9 rounded bg-raised flex items-center justify-center relative overflow-hidden shrink-0`) with source icon (`film` / `server` / `link`) and 2 px bottom progress bar (`bg-accent`) when `!watched && position_sec >= 5 && duration_sec > 0`.
    - Title line (`text-[13.5px] font-medium text-ink truncate`), optional `S01E02` (`text-accent`), `Watched` subtle tag, and availability pill when `missing` (`File missing`), `cloud` (`Cloud only`), or `needs_reauth` (`Re-open URL`).
    - Meta line (`tabular text-[11.5px] text-ink-3`): resolution/HDR/codec, remaining time or `Watched` / `Played N×`, and `display_target` (truncated path or server name).
    - Right controls: relative timestamp (`tabular text-[11.5px] text-ink-3`) + hover/focus-visible buttons: `Start over` (when resumable), `Mark watched` / `Mark unwatched`, `Remove` (`trash`).
  - Clicking a row (when playable) calls `onReplay(entry, false)`. Clicking a `missing` or `needs_reauth` row surfaces a clear toast explaining why it can't play right now while keeping `Remove` accessible.
  - Empty state explains history recording + `⌘⇧I` pause toggle.

- [ ] **Step 2: Wire `HistoryView` into `src/components/LibraryHub.svelte`**

- Add `{ id: 'history' as HubSection, label: 'History', icon: 'clock' }` directly under `Continue` in `navGroups[0].items`, and change `Continue` icon to `'play'`.
- Add `history: 'History'` to `sectionTitles`.
- Accept `historyEntries: WatchHistoryEntry[]`, `onHistoryChanged: () => void`, `onReplayHistory: (entry: WatchHistoryEntry, startOver: boolean) => void`.
- Render `<HistoryView ... />` when `section === 'history'`.
- Add `['⌘Y', 'Watch history']` to Settings → Keyboard shortcuts table.
- Exclude `'history'` from `isPosterSection`.

- [ ] **Step 3: Wire `App.svelte` and `CommandPalette.svelte`**

- Add `historyEntries = $state<WatchHistoryEntry[]>([])` and `refreshHistory()` in `App.svelte`.
- Call `refreshHistory()` on mount, whenever `hubSection === 'history'` or `showHub` flips to `true`, and after `playMediaPath` / `playRemoteMedia`.
- Pass metadata (`title`, `series_name`, `season`, `episode`, `year`, `duration_sec`, `width`, `height`, `video_codec`, `audio_codec`) into `api.playRemoteItem(...)` so remote history rows are rich immediately.
- Handle `⌘Y` in `handleKeydown` (`showHub = true; hubSection = 'history'`).
- Add `Open watch history` (`View`, `⌘Y`) to `paletteActions` in `App.svelte`, and accept optional `historyEntries` in `CommandPalette.svelte` so recent non-library opens appear in `⌘K` search.
- Add `replayHistory(entry, startOver)` in `App.svelte` dispatching `api.replayHistoryEntry(entry.target_key, startOver)`, updating `activeSegments` on remote replay, switching `showHub = false`, and showing toast feedback.

- [ ] **Step 4: Run frontend type-check & production build**

Run: `pnpm check && pnpm build`
Expected: PASS, 0 errors, 0 Svelte/TS warnings introduced.

- [ ] **Step 5: Final end-to-end verification (manual checklist)**

1. Open a local video outside watched folders → appears in **History → Today** immediately with title, duration, and resolution.
2. Scrub to ~2 min, pause or close app, reopen Lumen → shows `Xm left` progress bar; clicking row resumes at ~2 min; clicking **Start over** starts at `00:00`.
3. Enable **Pause history (`⌘⇧I`)**, open another video → does NOT appear in History and does not increment `play_count`.
4. Open a stream URL with `?token=SECRET` → inspect `~/Library/Application Support/Lumen/lumen.db` (`sqlite3`) and verify `SECRET` does NOT appear anywhere in `watch_history`, `resume_state`, or `history_fts`.
5. Play a Jellyfin/Plex/Emby item (if configured) → appears with `Server` badge and no API key in `lumen.db`; replaying hydrates fresh credentials from Keychain.
6. Rename/move a played local file → History retains the row with `File missing` indicator and allows removal.
7. Mark watched / unwatched, search with `AND`/`OR`/single letter, delete single row, and use inline two-step `Clear history`.
