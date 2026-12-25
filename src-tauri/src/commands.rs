use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Emitter, State, Window};
use tracing::{info, warn};

use lumen_core::ai::{check_ai_environment, extract_audio_for_whisper, AiEnvironmentStatus};
use lumen_core::cast_server::RemotePlaybackState;
use lumen_core::db::{
    unix_now, url_has_potential_secret, DeviceAudioProfile, LibraryItem, LumenDb,
    MediaServerConfig, ResumeRecord, UpsertHistoryInput, WatchHistoryRecord, WatchedFolder,
    WATCHED_RATIO,
};
use lumen_core::diagnostics::{
    AudioProbeSnapshot, DiagnosticReport, LibraryCountsSnapshot, PlaybackDiagnosticSnapshot,
    VideoToolboxSnapshot,
};
use lumen_core::discovery::{discover_lan_devices, CastProfile, DiscoveredCastDevice};
use lumen_core::hash::opensubtitles_hash;
use lumen_core::indexer::{
    find_adjacent_subtitles, find_sibling_episodes, is_dataless_cloud_stub, parse_media_filename,
    scan_folder,
};
use lumen_core::media_servers::{
    browse_server_items, fetch_jellyfin_segments, resolve_remote_item_url, test_server,
    MediaSegment, RemoteMediaItem, ServerHealth,
};
use lumen_core::opensubtitles::{download_subtitle, search_subtitles, SubtitleSearchResult};
use lumen_core::security::{redact_url_secrets, validate_local_path, validate_media_target};
use lumen_core::thumbnails::extract_preview_frame_jpeg;
use lumen_macos::{
    is_native_fullscreen, keychain_delete, keychain_get, keychain_set, run_vision_ocr,
    set_display_sleep_prevented, set_native_cursor_hidden, set_native_fullscreen,
    update_now_playing, HardwareCapabilities, MacOsSurfaceHost, SurfaceHost,
};
use lumen_mpv::{EqualizerConfig, MpvPlayer, PictureConfig, PlaybackTelemetry};

use crate::state::{ActiveMediaContext, AppState};

const KEYCHAIN_OSDB_ACCOUNT: &str = "opensubtitles_api_key";

fn server_keychain_account(id: &str) -> String {
    format!("media_server:{id}")
}

pub(crate) fn persist_active_playback(
    mpv: &MpvPlayer,
    db: &Arc<std::sync::Mutex<LumenDb>>,
    incognito: &AtomicBool,
    active_media: &Arc<std::sync::Mutex<Option<ActiveMediaContext>>>,
) {
    if incognito.load(Ordering::Relaxed) {
        return;
    }
    let snap = mpv.snapshot();
    if snap.duration <= 10.0 {
        return;
    }
    let ctx = active_media.lock().ok().and_then(|g| g.clone());
    let Some(ctx) = ctx else {
        // Fallback only for non-URL local paths if context wasn't populated yet.
        if let Some(ref path) = snap.path {
            if !path.contains("://") {
                if let Ok(db_guard) = db.lock() {
                    let _ = db_guard.save_resume(
                        path,
                        snap.position,
                        snap.duration,
                        snap.current_audio_id,
                        snap.current_sub_id,
                    );
                }
            }
        }
        return;
    };

    if let Ok(db_guard) = db.lock() {
        let _ = db_guard.update_history_progress(
            &ctx.target_key,
            snap.position,
            snap.duration,
            snap.video.width,
            snap.video.height,
            &snap.video.codec,
            &snap.audio.codec,
            snap.video.is_hdr,
        );
        let _ = db_guard.save_resume(
            &ctx.target_key,
            snap.position,
            snap.duration,
            snap.current_audio_id,
            snap.current_sub_id,
        );
    }
}

fn persist_resume_snapshot(state: &AppState) {
    persist_active_playback(&state.mpv, &state.db, &state.incognito, &state.active_media);
}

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

fn set_active_context(state: &AppState, ctx: ActiveMediaContext) {
    if let Ok(mut guard) = state.active_media.lock() {
        *guard = Some(ctx);
    }
}

fn build_local_history_input(state: &AppState, path: &str, resume_sec: f64) -> UpsertHistoryInput {
    let existing = state
        .db
        .lock()
        .ok()
        .and_then(|db| db.get_library_item_by_path(path).ok().flatten());
    if let Some(lib) = existing {
        return UpsertHistoryInput {
            target_key: path.to_string(),
            source_kind: "local".to_string(),
            display_target: path.to_string(),
            title: lib.title,
            series_name: None,
            season: lib.season,
            episode: lib.episode,
            year: lib.year,
            server_id: None,
            remote_item_id: None,
            position_sec: resume_sec,
            duration_sec: lib.duration_sec,
            width: lib.width,
            height: lib.height,
            video_codec: lib.video_codec,
            audio_codec: lib.audio_codec,
            is_hdr: lib.is_hdr,
            needs_reauth: false,
        };
    }
    let stem = Path::new(path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Untitled");
    let parsed = parse_media_filename(stem);
    UpsertHistoryInput {
        target_key: path.to_string(),
        source_kind: "local".to_string(),
        display_target: path.to_string(),
        title: parsed.title,
        series_name: None,
        season: parsed.season,
        episode: parsed.episode,
        year: parsed.year,
        server_id: None,
        remote_item_id: None,
        position_sec: resume_sec,
        duration_sec: 0.0,
        width: 0,
        height: 0,
        video_codec: String::new(),
        audio_codec: String::new(),
        is_hdr: false,
        needs_reauth: false,
    }
}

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

fn load_osdb_key(state: &AppState) -> String {
    if let Some(k) = keychain_get(KEYCHAIN_OSDB_ACCOUNT) {
        return k;
    }
    // One-time legacy fallback from SQLite kv_settings
    if let Ok(db) = state.db.lock() {
        if let Some(legacy) = db
            .get_setting("opensubtitles_api_key")
            .ok()
            .flatten()
            .and_then(|j| serde_json::from_str::<String>(&j).ok())
            .filter(|s| !s.trim().is_empty())
        {
            if keychain_set(KEYCHAIN_OSDB_ACCOUNT, &legacy).is_ok() {
                let _ = db.set_setting("opensubtitles_api_key", "\"\"");
            }
            return legacy;
        }
    }
    String::new()
}

fn hydrate_server_secret(
    state: &AppState,
    id: &str,
) -> Result<lumen_core::db::MediaServerSecret, String> {
    let mut secret = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_media_server_secret(id)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Server not found".to_string())?
    };
    if let Some(kc) = keychain_get(&server_keychain_account(id)) {
        secret.token = kc;
    } else if !secret.token.is_empty() && secret.token != "__KEYCHAIN__" {
        // Migrate legacy plaintext token into Keychain on first read
        if keychain_set(&server_keychain_account(id), &secret.token).is_ok() {
            if let Ok(db) = state.db.lock() {
                let _ = db.upsert_media_server(
                    &secret.id,
                    &secret.name,
                    &secret.server_type,
                    &secret.base_url,
                    &secret.username,
                    "__KEYCHAIN__",
                );
            }
        }
    } else if secret.token == "__KEYCHAIN__" {
        secret.token.clear();
    }
    Ok(secret)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OpenMediaResult {
    pub path: String,
    pub resume_sec: f64,
    pub siblings: Vec<String>,
    pub subtitles_loaded: usize,
    pub osdb_hash: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CastServerInfo {
    pub url: String,
    pub stream_url: String,
    pub lan_ip: String,
    pub port: u16,
    pub qr_svg: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BootstrapInfo {
    pub capabilities: HardwareCapabilities,
    pub incognito: bool,
    pub equalizer: EqualizerConfig,
    pub picture: PictureConfig,
    pub cast_profiles: Vec<CastProfile>,
    pub watched_folders: Vec<WatchedFolder>,
    pub recent_resume: Vec<ResumeRecord>,
    pub media_servers: Vec<MediaServerConfig>,
}

#[tauri::command]
pub fn bootstrap(state: State<'_, AppState>) -> Result<BootstrapInfo, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    let watched_folders = db.list_watched_folders().unwrap_or_default();
    let recent_resume = db.list_recent_resume(20).unwrap_or_default();
    let media_servers = db.list_media_servers().unwrap_or_default();
    let capabilities = state
        .capabilities
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    Ok(BootstrapInfo {
        capabilities,
        incognito: state.incognito.load(Ordering::Relaxed),
        equalizer: state.mpv.get_equalizer(),
        picture: state.mpv.get_picture(),
        cast_profiles: state.cast_profiles.clone(),
        watched_folders,
        recent_resume,
        media_servers,
    })
}

#[tauri::command]
pub fn subscribe_telemetry(
    state: State<'_, AppState>,
    channel: Channel<PlaybackTelemetry>,
) -> Result<(), String> {
    // Prevent duplicate 15 Hz polling loops across HMR / remounts.
    if state.telemetry_active.swap(true, Ordering::AcqRel) {
        return Ok(());
    }
    let mpv = Arc::clone(&state.mpv);
    let db = Arc::clone(&state.db);
    let incognito = Arc::clone(&state.incognito);
    let hud_visible = Arc::clone(&state.hud_visible);
    let telemetry_active = Arc::clone(&state.telemetry_active);
    let cast_server = Arc::clone(&state.cast_server);
    let active_media = Arc::clone(&state.active_media);

    tauri::async_runtime::spawn(async move {
        let mut last_resume_save = std::time::Instant::now();
        let mut sleep_held = false;
        let mut last_now_playing: (String, bool, i64, i64) = (String::new(), true, 0, 0);
        loop {
            let snap = mpv.snapshot();

            // SYS-01: Hold IOPMAssertion only while video is actively playing.
            let should_prevent_sleep = !snap.idle && !snap.paused && !snap.eof;
            if should_prevent_sleep != sleep_held {
                set_display_sleep_prevented(should_prevent_sleep);
                sleep_held = should_prevent_sleep;
            }

            // SYS-02: Update Now Playing on state change or >=2s position bucket.
            // Suppress metadata while Incognito is enabled so private titles are not
            // exposed in Control Center or on the Lock Screen.
            let is_incognito = incognito.load(Ordering::Relaxed);
            let np_key = if is_incognito
                || snap.idle
                || snap.eof
                || !snap.duration.is_finite()
                || snap.duration <= 0.0
                || snap.title.is_empty()
            {
                (String::new(), true, 0i64, 0i64)
            } else {
                let dur_sec = snap.duration.round() as i64;
                let pos_bucket = if snap.position.is_finite() {
                    (snap.position.max(0.0) / 2.0).floor() as i64
                } else {
                    0
                };
                (snap.title.clone(), snap.paused, dur_sec, pos_bucket)
            };
            if np_key != last_now_playing {
                if np_key.0.is_empty() {
                    update_now_playing("", 0.0, 0.0, 0.0, true);
                } else {
                    update_now_playing(
                        &snap.title,
                        snap.duration,
                        snap.position,
                        snap.speed,
                        snap.paused,
                    );
                }
                last_now_playing = np_key;
            }

            // Sync state to LAN remote server
            if let Ok(guard) = cast_server.lock() {
                if let Some(ref srv) = *guard {
                    srv.update_state(RemotePlaybackState {
                        title: snap.title.clone(),
                        position: snap.position,
                        duration: snap.duration,
                        paused: snap.paused,
                        volume: snap.volume,
                        active_file: snap.path.clone(),
                    });
                }
            }

            // Crash-safe SQLite resume + watch history persistence every 5 seconds when not in Incognito
            if !incognito.load(Ordering::Relaxed)
                && !snap.idle
                && snap.duration > 10.0
                && last_resume_save.elapsed() >= Duration::from_secs(5)
            {
                persist_active_playback(&mpv, &db, &incognito, &active_media);
                last_resume_save = std::time::Instant::now();
            }

            if channel.send(snap).is_err() {
                break;
            }

            // 15 Hz when HUD is visible, throttled to 1 Hz when hidden to preserve battery
            let interval_ms = if hud_visible.load(Ordering::Relaxed) {
                66
            } else {
                1000
            };
            tokio::time::sleep(Duration::from_millis(interval_ms)).await;
        }
        if sleep_held {
            set_display_sleep_prevented(false);
        }
        telemetry_active.store(false, Ordering::Release);
    });

    Ok(())
}

#[tauri::command]
pub fn set_hud_visible(state: State<'_, AppState>, visible: bool) {
    state.hud_visible.store(visible, Ordering::Relaxed);
}

#[tauri::command]
pub fn set_cursor_hidden(window: Window, hidden: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let ns_win = window.ns_window().map_err(|e| e.to_string())?;
        unsafe { set_native_cursor_hidden(ns_win, hidden) };
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    {
        window
            .set_cursor_visible(!hidden)
            .map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub async fn open_media(
    state: State<'_, AppState>,
    target: String,
    start_over: Option<bool>,
) -> Result<OpenMediaResult, String> {
    let validated = validate_media_target(&target).map_err(|e| e.to_string())?;
    let is_url = validated.contains("://");

    // Flush the outgoing video before replacing it in mpv.
    persist_resume_snapshot(&state);

    let mut resume_sec = 0.0;
    if !is_url && !start_over.unwrap_or(false) && !state.incognito.load(Ordering::Relaxed) {
        if let Ok(db) = state.db.lock() {
            if let Ok(Some(rec)) = db.get_resume(&validated) {
                if rec.duration_sec <= 0.0 || rec.position_sec < rec.duration_sec * WATCHED_RATIO {
                    resume_sec = rec.position_sec;
                }
            }
        }
    }

    state
        .mpv
        .load_file(
            &validated,
            if resume_sec > 2.0 {
                Some(resume_sec)
            } else {
                None
            },
        )
        .map_err(|e| e.to_string())?;

    if is_url {
        let redacted = redact_url_secrets(&validated);
        let needs_reauth = url_has_potential_secret(&validated);
        let title = redacted
            .rsplit('/')
            .next()
            .filter(|s| !s.is_empty())
            .unwrap_or("Stream")
            .to_string();
        set_active_context(
            &state,
            ActiveMediaContext {
                target_key: redacted.clone(),
            },
        );
        if !state.incognito.load(Ordering::Relaxed) {
            if let Ok(db) = state.db.lock() {
                let _ = db.record_history_open(&UpsertHistoryInput {
                    target_key: redacted.clone(),
                    source_kind: "stream".to_string(),
                    display_target: redacted,
                    title,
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
                    needs_reauth,
                });
            }
        }
    } else {
        let input = build_local_history_input(&state, &validated, resume_sec);
        set_active_context(
            &state,
            ActiveMediaContext {
                target_key: validated.clone(),
            },
        );
        if !state.incognito.load(Ordering::Relaxed) {
            if let Ok(db) = state.db.lock() {
                let _ = db.record_history_open(&input);
            }
        }
    }

    let mut siblings = Vec::new();
    let mut subtitles_loaded = 0;
    let mut osdb_hash = None;

    if !is_url {
        let path_owned = PathBuf::from(&validated);
        let (sib_list, sub_list, hash_opt) = tokio::task::spawn_blocking(move || {
            let sibs = find_sibling_episodes(&path_owned)
                .into_iter()
                .map(|pb| pb.to_string_lossy().into_owned())
                .collect::<Vec<_>>();
            let subs = find_adjacent_subtitles(&path_owned);
            let hash = opensubtitles_hash(&path_owned).ok().map(|(_, hex)| hex);
            (sibs, subs, hash)
        })
        .await
        .map_err(|e| e.to_string())?;

        siblings = sib_list;
        if let Ok(mut pl) = state.playlist.lock() {
            *pl = siblings.clone();
        }
        for sub in sub_list {
            if state.mpv.add_subtitle_file(&sub.to_string_lossy()).is_ok() {
                subtitles_loaded += 1;
            }
        }
        osdb_hash = hash_opt;
    }

    info!(
        target = %redact_url_secrets(&validated),
        resume_sec,
        siblings = siblings.len(),
        "Opened media"
    );
    Ok(OpenMediaResult {
        path: validated,
        resume_sec,
        siblings,
        subtitles_loaded,
        osdb_hash,
    })
}

#[tauri::command]
pub fn toggle_pause(state: State<'_, AppState>) -> Result<bool, String> {
    let next = state.mpv.toggle_pause().map_err(|e| e.to_string())?;
    if next {
        persist_resume_snapshot(&state);
    }
    Ok(next)
}

#[tauri::command]
pub fn stop_playback(state: State<'_, AppState>) -> Result<(), String> {
    persist_resume_snapshot(&state);
    state.mpv.stop().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn seek_absolute(
    state: State<'_, AppState>,
    seconds: f64,
    exact: Option<bool>,
) -> Result<(), String> {
    state
        .mpv
        .seek_absolute(seconds, exact.unwrap_or(false))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn seek_relative(state: State<'_, AppState>, delta: f64) -> Result<(), String> {
    state.mpv.seek_relative(delta).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn frame_step(state: State<'_, AppState>, forward: bool) -> Result<(), String> {
    state.mpv.frame_step(forward).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_speed(state: State<'_, AppState>, speed: f64) -> Result<(), String> {
    state.mpv.set_speed(speed).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_volume(state: State<'_, AppState>, volume: f64) -> Result<(), String> {
    state.mpv.set_volume(volume).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_muted(state: State<'_, AppState>, muted: bool) -> Result<(), String> {
    state.mpv.set_muted(muted).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_ab_loop(state: State<'_, AppState>, point: String) -> Result<Option<f64>, String> {
    match point.as_str() {
        "a" => state.mpv.set_ab_loop_a().map_err(|e| e.to_string()),
        "b" => state.mpv.set_ab_loop_b().map_err(|e| e.to_string()),
        _ => {
            state.mpv.clear_ab_loop().map_err(|e| e.to_string())?;
            Ok(None)
        }
    }
}

#[tauri::command]
pub fn set_audio_track(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.mpv.set_audio_track(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_sub_track(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state.mpv.set_sub_track(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_secondary_sub_track(state: State<'_, AppState>, id: i64) -> Result<(), String> {
    state
        .mpv
        .set_secondary_sub_track(id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn add_subtitle_file(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let valid = validate_local_path(&path).map_err(|e| e.to_string())?;
    state
        .mpv
        .add_subtitle_file(&valid.to_string_lossy())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_audio_delay(state: State<'_, AppState>, seconds: f64) -> Result<(), String> {
    state
        .mpv
        .set_audio_delay(seconds)
        .map_err(|e| e.to_string())?;
    let eq = state.mpv.get_equalizer();
    let caps = state
        .capabilities
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let profile = DeviceAudioProfile {
        device_uid: caps.audio_device_uid,
        device_name: caps.audio_device_name,
        av_delay_sec: seconds,
        eq_preset: eq.preset,
        eq_bands_json: serde_json::to_string(&eq.bands).unwrap_or_else(|_| "[]".to_string()),
    };
    if let Ok(db) = state.db.lock() {
        let _ = db.save_device_audio_profile(&profile);
    }
    Ok(())
}

#[tauri::command]
pub fn set_sub_delay(state: State<'_, AppState>, seconds: f64) -> Result<(), String> {
    state.mpv.set_sub_delay(seconds).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_sub_scale(state: State<'_, AppState>, scale: f64) -> Result<(), String> {
    state.mpv.set_sub_scale(scale).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_sub_pos(state: State<'_, AppState>, pos: f64) -> Result<(), String> {
    state.mpv.set_sub_pos(pos).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn apply_equalizer(state: State<'_, AppState>, config: EqualizerConfig) -> Result<(), String> {
    state
        .mpv
        .apply_equalizer(config.clone())
        .map_err(|e| e.to_string())?;
    if let Ok(db) = state.db.lock() {
        let _ = db.set_setting(
            "equalizer",
            &serde_json::to_string(&config).unwrap_or_default(),
        );
        let delay = state.mpv.get_double("audio-delay").unwrap_or(0.0);
        let caps = state
            .capabilities
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let _ = db.save_device_audio_profile(&DeviceAudioProfile {
            device_uid: caps.audio_device_uid,
            device_name: caps.audio_device_name,
            av_delay_sec: delay,
            eq_preset: config.preset,
            eq_bands_json: serde_json::to_string(&config.bands).unwrap_or_default(),
        });
    }
    Ok(())
}

#[tauri::command]
pub fn set_audio_output_mode(
    state: State<'_, AppState>,
    driver: String,
    passthrough: bool,
) -> Result<(), String> {
    state
        .mpv
        .set_audio_output_mode(&driver, passthrough)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn apply_picture(state: State<'_, AppState>, config: PictureConfig) -> Result<(), String> {
    state
        .mpv
        .apply_picture(config.clone())
        .map_err(|e| e.to_string())?;
    if let Ok(db) = state.db.lock() {
        let _ = db.set_setting(
            "picture",
            &serde_json::to_string(&config).unwrap_or_default(),
        );
    }
    Ok(())
}

#[tauri::command]
pub fn set_aspect_ratio(state: State<'_, AppState>, ratio: String) -> Result<(), String> {
    state
        .mpv
        .set_aspect_ratio(&ratio)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_fit_mode(state: State<'_, AppState>, mode: String) -> Result<(), String> {
    state.mpv.set_fit_mode(&mode).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_video_zoom(state: State<'_, AppState>, zoom: f64) -> Result<(), String> {
    state.mpv.set_video_zoom(zoom).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_video_pan(state: State<'_, AppState>, pan_x: f64, pan_y: f64) -> Result<(), String> {
    state
        .mpv
        .set_video_pan(pan_x, pan_y)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reset_video_geometry(state: State<'_, AppState>) -> Result<(), String> {
    state.mpv.reset_video_geometry().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_incognito(state: State<'_, AppState>, enabled: bool) -> bool {
    state.incognito.store(enabled, Ordering::Relaxed);
    enabled
}

#[tauri::command]
pub fn set_pip_mode(window: Window, enabled: bool) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        if let Ok(ns_win) = window.ns_window() {
            let host = MacOsSurfaceHost;
            unsafe { host.set_pip_mode(ns_win, enabled) };
        }
    }
    let _ = window;
    Ok(())
}

#[tauri::command]
pub fn set_fullscreen(window: Window, enabled: bool) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let ns_win = window.ns_window().map_err(|e| e.to_string())?;
        return Ok(unsafe { set_native_fullscreen(ns_win, enabled) });
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.set_fullscreen(enabled).map_err(|e| e.to_string())?;
        Ok(true)
    }
}

#[tauri::command]
pub fn is_fullscreen(window: Window) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        let ns_win = window.ns_window().map_err(|e| e.to_string())?;
        return Ok(unsafe { is_native_fullscreen(ns_win) });
    }
    #[cfg(not(target_os = "macos"))]
    {
        window.is_fullscreen().map_err(|e| e.to_string())
    }
}

#[tauri::command]
pub fn take_screenshot(
    state: State<'_, AppState>,
    include_subtitles: bool,
) -> Result<String, String> {
    let dir = dirs::picture_dir()
        .or_else(dirs::desktop_dir)
        .unwrap_or_else(|| state.app_data_dir.clone());
    let stamp = lumen_core::db::unix_now();
    let out = dir.join(format!("Lumen-Player-{stamp}.png"));
    state
        .mpv
        .screenshot_to_file(&out.to_string_lossy(), include_subtitles)
        .map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn ocr_current_frame(state: State<'_, AppState>) -> Result<String, String> {
    let tmp = std::env::temp_dir().join(format!("lumen-ocr-{}.png", uuid::Uuid::new_v4()));
    let tmp_str = tmp.to_string_lossy().into_owned();
    state
        .mpv
        .screenshot_to_file(&tmp_str, false)
        .map_err(|e| e.to_string())?;
    let text = tokio::task::spawn_blocking(move || {
        let result = run_vision_ocr(&tmp_str);
        let _ = std::fs::remove_file(&tmp);
        result
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(text)
}

#[tauri::command]
pub async fn get_preview_frame(
    state: State<'_, AppState>,
    seconds: f64,
) -> Result<Response, String> {
    let path = state
        .mpv
        .snapshot()
        .path
        .ok_or_else(|| "No active media".to_string())?;
    if path.contains("://") {
        return Err("Preview thumbnails disabled for remote streams".to_string());
    }
    let bytes =
        tokio::task::spawn_blocking(move || extract_preview_frame_jpeg(Path::new(&path), seconds))
            .await
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Could not extract preview frame".to_string())?;
    Ok(Response::new(bytes))
}

const MAX_LIBRARY_SCAN_ITEMS: usize = 5000;

struct SyncFlagGuard(Arc<AtomicBool>);

impl Drop for SyncFlagGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LibrarySyncResult {
    pub added: usize,
    pub updated: usize,
    pub removed: usize,
    pub total: usize,
    pub folders_scanned: usize,
    pub folders_skipped: usize,
    pub synced_at: i64,
    pub already_running: bool,
}

fn scan_folder_with_missing(
    root: &Path,
    existing_paths: &[String],
    max_items: usize,
) -> (Vec<LibraryItem>, Vec<String>) {
    let scanned = scan_folder(root, max_items);
    // Avoid pruning if the folder hit max_items, so items past the scan cap are kept.
    if scanned.len() >= max_items || existing_paths.is_empty() {
        return (scanned, Vec::new());
    }
    let seen: std::collections::HashSet<&str> = scanned.iter().map(|i| i.path.as_str()).collect();
    // Use symlink_metadata so macOS File Provider cloud-only stubs are never downloaded
    // and only genuinely missing files are removed from the library index.
    let missing = existing_paths
        .iter()
        .filter(|p| !seen.contains(p.as_str()))
        .filter(|p| std::fs::symlink_metadata(p.as_str()).is_err())
        .cloned()
        .collect();
    (scanned, missing)
}

#[tauri::command]
pub async fn add_library_folder(
    state: State<'_, AppState>,
    folder_path: String,
) -> Result<usize, String> {
    let valid = validate_local_path(&folder_path).map_err(|e| e.to_string())?;
    let label = valid
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("Folder")
        .to_string();
    let root_str = valid.to_string_lossy().into_owned();

    let existing_paths = state
        .db
        .lock()
        .ok()
        .and_then(|db| db.list_library_paths_in_folder(&root_str).ok())
        .unwrap_or_default();

    let (items, missing) = tokio::task::spawn_blocking(move || {
        scan_folder_with_missing(&valid, &existing_paths, MAX_LIBRARY_SCAN_ITEMS)
    })
    .await
    .map_err(|e| e.to_string())?;
    let count = items.len();

    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.add_watched_folder(&root_str, &label)
        .map_err(|e| e.to_string())?;
    db.sync_folder_items(&root_str, &items, &missing)
        .map_err(|e| e.to_string())?;
    Ok(count)
}

#[tauri::command]
pub async fn refresh_library(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<LibrarySyncResult, String> {
    if state
        .library_syncing
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        let total = state
            .db
            .lock()
            .ok()
            .and_then(|db| db.count_library_items().ok())
            .unwrap_or(0);
        return Ok(LibrarySyncResult {
            added: 0,
            updated: 0,
            removed: 0,
            total,
            folders_scanned: 0,
            folders_skipped: 0,
            synced_at: unix_now(),
            already_running: true,
        });
    }
    let _guard = SyncFlagGuard(Arc::clone(&state.library_syncing));

    let folder_inputs: Vec<(String, Vec<String>)> = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        let folders = db.list_watched_folders().map_err(|e| e.to_string())?;
        folders
            .into_iter()
            .map(|wf| {
                let paths = db
                    .list_library_paths_in_folder(&wf.path)
                    .unwrap_or_default();
                (wf.path, paths)
            })
            .collect()
    };

    let scan_results = tokio::task::spawn_blocking(move || {
        let mut out = Vec::with_capacity(folder_inputs.len());
        let mut skipped = 0usize;
        for (root_str, existing_paths) in folder_inputs {
            let root = PathBuf::from(&root_str);
            // Skip unmounted drives or offline NAS folders so indexed metadata is preserved.
            if !root.is_dir() {
                skipped += 1;
                continue;
            }
            let (scanned, missing) =
                scan_folder_with_missing(&root, &existing_paths, MAX_LIBRARY_SCAN_ITEMS);
            out.push((root_str, scanned, missing));
        }
        (out, skipped)
    })
    .await
    .map_err(|e| e.to_string())?;

    let (scanned_folders, folders_skipped) = scan_results;
    let folders_scanned = scanned_folders.len();
    let mut added = 0usize;
    let mut updated = 0usize;
    let mut removed = 0usize;
    let total = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        for (root_str, items, missing) in &scanned_folders {
            let stats = db
                .sync_folder_items(root_str, items, missing)
                .map_err(|e| e.to_string())?;
            added += stats.added;
            updated += stats.updated;
            removed += stats.removed;
        }
        db.count_library_items().map_err(|e| e.to_string())?
    };

    let result = LibrarySyncResult {
        added,
        updated,
        removed,
        total,
        folders_scanned,
        folders_skipped,
        synced_at: unix_now(),
        already_running: false,
    };

    if added > 0 || updated > 0 || removed > 0 {
        let _ = app.emit("lumen://library-updated", &result);
    }

    info!(
        added,
        updated, removed, total, folders_scanned, folders_skipped, "Library folders synced"
    );
    Ok(result)
}

#[tauri::command]
pub fn remove_library_folder(
    state: State<'_, AppState>,
    folder_path: String,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.remove_watched_folder(&folder_path)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn query_library(
    state: State<'_, AppState>,
    category: Option<String>,
    search: Option<String>,
) -> Result<Vec<LibraryItem>, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.query_library(category.as_deref(), search.as_deref(), 250)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn upsert_media_server(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    server_type: String,
    base_url: String,
    username: String,
    token: String,
) -> Result<Vec<MediaServerConfig>, String> {
    let sid = id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    let db_token_marker = if !token.trim().is_empty() {
        keychain_set(&server_keychain_account(&sid), token.trim())?;
        "__KEYCHAIN__"
    } else {
        ""
    };
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.upsert_media_server(
        &sid,
        &name,
        &server_type,
        &base_url,
        &username,
        db_token_marker,
    )
    .map_err(|e| e.to_string())?;
    db.list_media_servers().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn delete_media_server(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<MediaServerConfig>, String> {
    let _ = keychain_delete(&server_keychain_account(&id));
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.delete_media_server(&id).map_err(|e| e.to_string())?;
    db.list_media_servers().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn discover_cast_devices(
    state: State<'_, AppState>,
) -> Result<Vec<DiscoveredCastDevice>, String> {
    let profiles = state.cast_profiles.clone();
    Ok(discover_lan_devices(&profiles, 1200).await)
}

#[tauri::command]
pub fn get_cast_server_info(state: State<'_, AppState>) -> Result<CastServerInfo, String> {
    let guard = state.cast_server.lock().map_err(|e| e.to_string())?;
    let Some(ref srv) = *guard else {
        return Err("Cast server is starting".to_string());
    };
    Ok(CastServerInfo {
        url: srv.url.clone(),
        stream_url: srv.media_stream_url(),
        lan_ip: srv.lan_ip.clone(),
        port: srv.port,
        qr_svg: srv.qr_svg.clone(),
    })
}

#[tauri::command]
pub fn get_ai_status(state: State<'_, AppState>) -> Result<AiEnvironmentStatus, String> {
    let models_dir: PathBuf = state.app_data_dir.join("models");
    let _ = std::fs::create_dir_all(&models_dir);
    let unified_memory_gb = state
        .capabilities
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .unified_memory_gb;
    Ok(check_ai_environment(&models_dir, unified_memory_gb))
}

#[tauri::command]
pub async fn prepare_whisper_audio(state: State<'_, AppState>) -> Result<String, String> {
    let path = state
        .mpv
        .snapshot()
        .path
        .ok_or_else(|| "No active local media".to_string())?;
    let valid = validate_local_path(&path).map_err(|e| e.to_string())?;
    let out_wav = state
        .app_data_dir
        .join(format!("whisper-{}.wav", uuid::Uuid::new_v4()));
    let out_clone = out_wav.clone();
    tokio::task::spawn_blocking(move || extract_audio_for_whisper(&valid, &out_clone))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    Ok(out_wav.to_string_lossy().into_owned())
}

#[tauri::command]
pub fn get_hardware_capabilities(state: State<'_, AppState>) -> HardwareCapabilities {
    state
        .capabilities
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

pub(crate) fn play_next_episode_inner(
    state: &AppState,
    direction: i32,
) -> Result<Option<String>, String> {
    let current = state.mpv.snapshot().path;
    let list = state.playlist.lock().map_err(|e| e.to_string())?.clone();
    if list.len() <= 1 {
        return Ok(None);
    }
    let idx = current
        .as_deref()
        .and_then(|c| list.iter().position(|p| p == c))
        .unwrap_or(0) as i32;
    let next_idx = (idx + direction).clamp(0, list.len() as i32 - 1) as usize;
    let next_path = list[next_idx].clone();
    if Some(next_path.as_str()) == current.as_deref() {
        return Ok(None);
    }
    persist_resume_snapshot(state);
    state
        .mpv
        .load_file(&next_path, None)
        .map_err(|e| e.to_string())?;
    let input = build_local_history_input(state, &next_path, 0.0);
    set_active_context(
        state,
        ActiveMediaContext {
            target_key: next_path.clone(),
        },
    );
    if !state.incognito.load(Ordering::Relaxed) {
        if let Ok(db) = state.db.lock() {
            let _ = db.record_history_open(&input);
        }
    }
    for sub in find_adjacent_subtitles(Path::new(&next_path)) {
        let _ = state.mpv.add_subtitle_file(&sub.to_string_lossy());
    }
    Ok(Some(next_path))
}

#[tauri::command]
pub fn play_next_episode(
    state: State<'_, AppState>,
    direction: i32,
) -> Result<Option<String>, String> {
    play_next_episode_inner(&state, direction)
}

#[tauri::command]
pub fn shutdown_cleanly(app: AppHandle, state: State<'_, AppState>) {
    warn!("Clean shutdown requested by UI");
    set_display_sleep_prevented(false);
    update_now_playing("", 0.0, 0.0, 0.0, true);
    persist_resume_snapshot(&state);
    state.mpv.shutdown();
    app.exit(0);
}

#[tauri::command]
pub fn export_diagnostic_report(state: State<'_, AppState>) -> Result<String, String> {
    let snap = state.mpv.snapshot();
    let caps = state
        .capabilities
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let (watched_folders, media_servers, recent_resume_entries) = state
        .db
        .lock()
        .ok()
        .map(|db| {
            (
                db.list_watched_folders().map(|v| v.len()).unwrap_or(0),
                db.list_media_servers().map(|v| v.len()).unwrap_or(0),
                db.list_recent_resume(50).map(|v| v.len()).unwrap_or(0),
            )
        })
        .unwrap_or((0, 0, 0));

    let report = DiagnosticReport {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        generated_at_unix: unix_now(),
        os_version: caps.os_version.clone(),
        native_liquid_glass: caps.native_liquid_glass,
        display_refresh_hz: caps.display_refresh_hz,
        unified_memory_gb: caps.unified_memory_gb,
        video_toolbox: VideoToolboxSnapshot {
            h264: caps.vt_h264,
            hevc: caps.vt_hevc,
            av1: caps.vt_av1,
            vp9: caps.vt_vp9,
            prores: caps.vt_prores,
        },
        audio_probe: AudioProbeSnapshot {
            device_name: caps.audio_device_name.clone(),
            recommended_fourcc: caps.recommended_audio_fourcc.clone(),
            bitstream_cac3: caps.bitstream_cac3,
            bitstream_eac3_joc: caps.bitstream_eac3_joc,
            bitstream_truehd_mat: caps.bitstream_truehd_mat,
        },
        playback: PlaybackDiagnosticSnapshot {
            has_active_media: snap.path.is_some(),
            target_redacted: None,
            vo_backend: snap.vo_backend,
            gpu_context: snap.gpu_context,
            mpv_api_version: snap.mpv_api_version,
            video_codec: snap.video.codec,
            resolution: format!("{}x{}", snap.video.width, snap.video.height),
            fps: snap.video.fps,
            hwdec: snap.video.hwdec,
            is_hdr: snap.video.is_hdr,
            dv_profile: snap.video.dv_profile,
            dropped_frames: snap.video.dropped_frames,
            audio_codec: snap.audio.codec,
            audio_driver: snap.audio.output_driver,
            spdif_mode: snap.audio.spdif_mode,
            incognito: state.incognito.load(Ordering::Relaxed),
        },
        library_counts: LibraryCountsSnapshot {
            watched_folders,
            media_servers,
            recent_resume_entries,
        },
    }
    .with_redacted_target(snap.path.as_deref());

    let json = report.to_pretty_json().map_err(|e| e.to_string())?;
    let dir = dirs::desktop_dir().unwrap_or_else(|| state.app_data_dir.clone());
    let out = dir.join(format!(
        "Lumen-Player-Diagnostics-{}.json",
        report.generated_at_unix
    ));
    std::fs::write(&out, json).map_err(|e| e.to_string())?;
    Ok(out.to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn test_media_server(
    state: State<'_, AppState>,
    id: String,
) -> Result<ServerHealth, String> {
    let secret = hydrate_server_secret(&state, &id)?;
    test_server(&secret).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn browse_media_server(
    state: State<'_, AppState>,
    id: String,
    search: Option<String>,
) -> Result<Vec<RemoteMediaItem>, String> {
    let secret = hydrate_server_secret(&state, &id)?;
    browse_server_items(&secret, search.as_deref(), 80)
        .await
        .map_err(|e| e.to_string())
}

#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn play_remote_item(
    state: State<'_, AppState>,
    server_id: String,
    item_id: String,
    stream_url: String,
    resume_sec: Option<f64>,
    title: Option<String>,
    series_name: Option<String>,
    season: Option<i64>,
    episode: Option<i64>,
    year: Option<i64>,
    duration_sec: Option<f64>,
    width: Option<i64>,
    height: Option<i64>,
    video_codec: Option<String>,
    audio_codec: Option<String>,
) -> Result<Vec<MediaSegment>, String> {
    let validated = validate_media_target(&stream_url).map_err(|e| e.to_string())?;
    persist_resume_snapshot(&state);

    let target_key = format!("remote:{server_id}:{item_id}");
    let effective_resume = resume_sec.filter(|s| *s > 2.0).or_else(|| {
        if state.incognito.load(Ordering::Relaxed) {
            return None;
        }
        state
            .db
            .lock()
            .ok()
            .and_then(|db| db.get_resume(&target_key).ok().flatten())
            .filter(|r| r.duration_sec <= 0.0 || r.position_sec < r.duration_sec * WATCHED_RATIO)
            .map(|r| r.position_sec)
            .filter(|s| *s > 2.0)
    });

    state
        .mpv
        .load_file(&validated, effective_resume)
        .map_err(|e| e.to_string())?;

    let server_secret = hydrate_server_secret(&state, &server_id).ok();
    let display_server = server_secret
        .as_ref()
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "Media server".to_string());
    let resolved_title = title
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| item_id.clone());

    set_active_context(
        &state,
        ActiveMediaContext {
            target_key: target_key.clone(),
        },
    );

    if !state.incognito.load(Ordering::Relaxed) {
        if let Ok(db) = state.db.lock() {
            let _ = db.record_history_open(&UpsertHistoryInput {
                target_key,
                source_kind: "remote_server".to_string(),
                display_target: display_server,
                title: resolved_title,
                series_name,
                season,
                episode,
                year,
                server_id: Some(server_id),
                remote_item_id: Some(item_id.clone()),
                position_sec: effective_resume.unwrap_or(0.0),
                duration_sec: duration_sec.unwrap_or(0.0),
                width: width.unwrap_or(0),
                height: height.unwrap_or(0),
                video_codec: video_codec.unwrap_or_default(),
                audio_codec: audio_codec.unwrap_or_default(),
                is_hdr: false,
                needs_reauth: false,
            });
        }
    }

    if let Some(sec) = server_secret {
        return Ok(fetch_jellyfin_segments(&sec, &item_id)
            .await
            .unwrap_or_default());
    }
    Ok(Vec::new())
}

#[tauri::command]
pub async fn query_history(
    state: State<'_, AppState>,
    filter: Option<String>,
    search: Option<String>,
    limit: Option<i64>,
) -> Result<Vec<WatchHistoryEntry>, String> {
    let records = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.query_history(filter.as_deref(), search.as_deref(), limit.unwrap_or(200))
            .map_err(|e| e.to_string())?
    };
    tokio::task::spawn_blocking(move || {
        records
            .into_iter()
            .map(|record| {
                let availability = classify_availability(&record).to_string();
                WatchHistoryEntry {
                    record,
                    availability,
                }
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_history_entry(state: State<'_, AppState>, target_key: String) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.remove_history_entry(&target_key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn clear_history(
    state: State<'_, AppState>,
    clear_resume: Option<bool>,
) -> Result<usize, String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.clear_history(clear_resume.unwrap_or(true))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_history_watched(
    state: State<'_, AppState>,
    target_key: String,
    watched: bool,
) -> Result<(), String> {
    let db = state.db.lock().map_err(|e| e.to_string())?;
    db.set_history_watched(&target_key, watched)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn replay_history_entry(
    state: State<'_, AppState>,
    target_key: String,
    start_over: Option<bool>,
) -> Result<HistoryReplayResult, String> {
    let rec = {
        let db = state.db.lock().map_err(|e| e.to_string())?;
        db.get_history_entry(&target_key)
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "History entry not found".to_string())?
    };

    match rec.source_kind.as_str() {
        "local" => {
            if std::fs::symlink_metadata(&rec.target_key).is_err() {
                return Err("File not found — reconnect drive or remove from history".to_string());
            }
            let res = open_media(state, rec.target_key, start_over).await?;
            Ok(HistoryReplayResult::Local(res))
        }
        "stream" => {
            if rec.needs_reauth {
                return Err(
                    "This stream URL contained an expiring token — open it again with ⌘U"
                        .to_string(),
                );
            }
            let res = open_media(state, rec.target_key, start_over).await?;
            Ok(HistoryReplayResult::Stream(res))
        }
        "remote_server" => {
            let server_id = rec
                .server_id
                .ok_or_else(|| "Missing server reference for remote entry".to_string())?;
            let item_id = rec
                .remote_item_id
                .ok_or_else(|| "Missing item reference for remote entry".to_string())?;
            let secret = hydrate_server_secret(&state, &server_id)?;
            let fresh_url = resolve_remote_item_url(&secret, &item_id)
                .await
                .map_err(|e| e.to_string())?;
            let resume_sec = if start_over.unwrap_or(false) {
                Some(0.0)
            } else {
                None
            };
            let resolved_resume = if start_over.unwrap_or(false) {
                0.0
            } else {
                rec.position_sec
            };
            let segments = play_remote_item(
                state,
                server_id.clone(),
                item_id.clone(),
                fresh_url,
                resume_sec,
                Some(rec.title.clone()),
                rec.series_name,
                rec.season,
                rec.episode,
                rec.year,
                Some(rec.duration_sec),
                Some(rec.width),
                Some(rec.height),
                Some(rec.video_codec),
                Some(rec.audio_codec),
            )
            .await?;
            Ok(HistoryReplayResult::Remote {
                server_id,
                item_id,
                title: rec.title,
                resume_sec: resolved_resume,
                segments,
            })
        }
        other => Err(format!("Unsupported history source kind: {other}")),
    }
}

#[tauri::command]
pub fn save_opensubtitles_key(state: State<'_, AppState>, api_key: String) -> Result<bool, String> {
    let trimmed = api_key.trim();
    if trimmed.is_empty() {
        keychain_delete(KEYCHAIN_OSDB_ACCOUNT)?;
    } else {
        keychain_set(KEYCHAIN_OSDB_ACCOUNT, trimmed)?;
    }
    if let Ok(db) = state.db.lock() {
        let _ = db.set_setting("opensubtitles_api_key", "\"\"");
    }
    Ok(!trimmed.is_empty())
}

#[tauri::command]
pub fn has_opensubtitles_key(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(!load_osdb_key(&state).trim().is_empty())
}

#[tauri::command]
pub async fn search_opensubtitles(
    state: State<'_, AppState>,
    query: Option<String>,
    languages: Option<String>,
) -> Result<Vec<SubtitleSearchResult>, String> {
    let api_key = load_osdb_key(&state);

    // Hash-first lookup from the currently loaded local media file
    let snap = state.mpv.snapshot();
    let mut movie_hash: Option<String> = None;
    let mut fallback_query = query.filter(|s| !s.trim().is_empty());

    if let Some(ref p) = snap.path {
        if !p.contains("://") {
            let path_buf = PathBuf::from(p);
            if let Ok((_, hex)) = tokio::task::spawn_blocking(move || opensubtitles_hash(&path_buf))
                .await
                .map_err(|e| e.to_string())?
            {
                movie_hash = Some(hex);
            }
        }
        if fallback_query.is_none() && !snap.title.trim().is_empty() {
            fallback_query = Some(snap.title);
        }
    }

    search_subtitles(
        &api_key,
        movie_hash.as_deref(),
        fallback_query.as_deref(),
        languages.as_deref().unwrap_or("en"),
    )
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn download_and_load_subtitle(
    state: State<'_, AppState>,
    file_id: i64,
) -> Result<String, String> {
    let api_key = load_osdb_key(&state);
    let dest = state.app_data_dir.join("subtitles");
    let saved = download_subtitle(&api_key, file_id, &dest)
        .await
        .map_err(|e| e.to_string())?;
    let path_str = saved.to_string_lossy().into_owned();
    state
        .mpv
        .add_subtitle_file(&path_str)
        .map_err(|e| e.to_string())?;
    Ok(path_str)
}

#[tauri::command]
pub fn take_pending_open_files() -> Vec<String> {
    crate::take_pending_open_files_inner()
}
