mod commands;
mod state;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use tracing::{info, warn};

use lumen_core::cast_server::{start_cast_server, RemoteCommand};
use lumen_core::db::LumenDb;
use lumen_core::discovery::load_cast_profiles;
use lumen_macos::{
    attach_mpv_renderer, detach_mpv_renderer, detect_capabilities,
    set_audio_route_changed_callback, set_display_sleep_prevented, set_fullscreen_callback,
    set_media_command_callback, update_now_playing, MacOsSurfaceHost, MpvRenderApi, SurfaceHost,
};
use lumen_mpv::{EqualizerConfig, MpvConfig, MpvEventKind, MpvPlayer, PictureConfig};

use crate::state::AppState;

const EMBEDDED_CAST_PROFILES: &str = include_str!("../../assets/cast_profiles.json");
static GLOBAL_APP_HANDLE: OnceLock<AppHandle> = OnceLock::new();
static AUDIO_ROUTE_SEQ: AtomicU64 = AtomicU64::new(0);
static PENDING_OPEN_FILES: OnceLock<Mutex<PendingOpenFilesState>> = OnceLock::new();

#[derive(Default)]
struct PendingOpenFilesState {
    listener_ready: bool,
    paths: Vec<String>,
}

fn pending_open_files_mutex() -> &'static Mutex<PendingOpenFilesState> {
    PENDING_OPEN_FILES.get_or_init(|| Mutex::new(PendingOpenFilesState::default()))
}

pub(crate) fn take_pending_open_files_inner() -> Vec<String> {
    let mutex = pending_open_files_mutex();
    let mut guard = match mutex.lock() {
        Ok(g) => g,
        Err(e) => e.into_inner(),
    };
    guard.listener_ready = true;
    std::mem::take(&mut guard.paths)
}

extern "C" fn on_native_fullscreen_changed(is_fs: std::os::raw::c_int) {
    if let Some(handle) = GLOBAL_APP_HANDLE.get() {
        let _ = handle.emit("lumen://fullscreen-changed", is_fs != 0);
    }
}

extern "C" fn on_media_command(action: std::os::raw::c_int, value: f64) {
    let Some(handle) = GLOBAL_APP_HANDLE.get() else {
        return;
    };
    let app = handle.clone();
    tauri::async_runtime::spawn(async move {
        let Some(state) = app.try_state::<AppState>() else {
            return;
        };
        match action {
            0 => {
                let _ = state.mpv.toggle_pause();
            }
            1 => {
                let _ = state.mpv.set_paused(false);
            }
            2 => {
                let _ = state.mpv.set_paused(true);
            }
            3 => {
                let _ = commands::play_next_episode_inner(&state, 1);
            }
            4 => {
                let _ = commands::play_next_episode_inner(&state, -1);
            }
            5 => {
                if value.is_finite() && value >= 0.0 {
                    let _ = state.mpv.seek_absolute(value, false);
                }
            }
            _ => {}
        }
    });
}

fn is_builtin_speaker_device(name: &str, uid: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let u = uid.to_ascii_lowercase();
    u.contains("builtindev")
        || u.contains("builtinspeaker")
        || n.contains("macbook")
        || n.contains("imac speakers")
        || n.contains("mac mini speakers")
        || n.contains("mac studio speakers")
        || n.contains("built-in output")
}

extern "C" fn on_audio_route_changed() {
    if let Some(handle) = GLOBAL_APP_HANDLE.get() {
        let app = handle.clone();
        let seq = AUDIO_ROUTE_SEQ.fetch_add(1, Ordering::AcqRel) + 1;
        // Dispatch off the CoreAudio HAL thread to avoid deadlocks and let
        // Bluetooth HFP/A2DP handoff settle before probing and reloading the AO.
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(150)).await;
            if AUDIO_ROUTE_SEQ.load(Ordering::Acquire) != seq {
                return;
            }
            let new_caps = detect_capabilities();
            if let Some(state) = app.try_state::<AppState>() {
                if let Ok(mut caps) = state.capabilities.write() {
                    *caps = new_caps.clone();
                }
                let is_speakers = is_builtin_speaker_device(
                    &new_caps.audio_device_name,
                    &new_caps.audio_device_uid,
                );
                state.mpv.set_speaker_route_hint(is_speakers);

                let snap = state.mpv.snapshot();
                if !snap.idle && !snap.paused && !snap.eof {
                    let _ = state.mpv.set_paused(true);
                    set_display_sleep_prevented(false);
                    info!(device = %new_caps.audio_device_name, "Audio route changed — auto-paused playback");
                }
                if !snap.idle {
                    match state.mpv.reload_audio_output() {
                        Ok(()) => info!(
                            device = %new_caps.audio_device_name,
                            uid = %new_caps.audio_device_uid,
                            "Reloaded mpv audio output for new default device"
                        ),
                        Err(e) => warn!(
                            error = %e,
                            device = %new_caps.audio_device_name,
                            "Failed to reload mpv audio output after route change"
                        ),
                    }
                }
                if let Ok(db) = state.db.lock() {
                    if let Ok(Some(prof)) = db.get_device_audio_profile(&new_caps.audio_device_uid)
                    {
                        let _ = state.mpv.set_audio_delay(prof.av_delay_sec);
                    }
                }
            }
            let _ = app.emit("lumen://audio-route-changed", new_caps.audio_device_name);
        });
    }
}

pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "lumen=info,lumen_mpv=info,lumen_core=info".into()),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let _ = GLOBAL_APP_HANDLE.set(app.handle().clone());
            match app.config().plugins.0.get("updater") {
                Some(cfg)
                    if cfg
                        .get("pubkey")
                        .and_then(|v| v.as_str())
                        .is_some_and(|k| !k.trim().is_empty()) =>
                {
                    app.handle()
                        .plugin(tauri_plugin_updater::Builder::new().build())?;
                    info!("Auto-updater plugin registered");
                }
                Some(_) => {
                    warn!("Auto-updater plugin skipped: plugins.updater.pubkey is missing or empty");
                }
                None => {
                    info!("Auto-updater plugin skipped: plugins.updater not configured");
                }
            }
            set_fullscreen_callback(Some(on_native_fullscreen_changed));
            set_audio_route_changed_callback(Some(on_audio_route_changed));
            set_media_command_callback(Some(on_media_command));

            let app_data_dir = dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("Lumen");
            let _ = std::fs::create_dir_all(&app_data_dir);

            let db_path = app_data_dir.join("lumen.db");
            let db = Arc::new(Mutex::new(
                LumenDb::open(&db_path).expect("failed to initialize Lumen Player SQLite database"),
            ));

            let capabilities = detect_capabilities();
            info!(
                os = %capabilities.os_version,
                liquid_glass = capabilities.native_liquid_glass,
                hz = capabilities.display_refresh_hz,
                av1_hw = capabilities.vt_av1,
                audio = %capabilities.audio_device_name,
                fourcc = %capabilities.recommended_audio_fourcc,
                "Hardware capabilities probed"
            );

            // Locate built-in GLSL shaders & 3D Theater BRIR directories
            let shader_dir = find_shader_dir(app);
            let hrir_dir = find_hrir_dir(app);
            info!(hrir_dir = ?hrir_dir, "3D Theater BRIR asset directory resolved");

            // Inject native CAOpenGLLayer view directly beneath WKWebView on macOS
            let video_view_ptr: Option<i64> = app.get_webview_window("main").and_then(|win| {
                #[cfg(target_os = "macos")]
                {
                    match win.ns_window() {
                        Ok(ns_win) => {
                            let host = MacOsSurfaceHost;
                            let surface_fallback =
                                std::env::var("LUMEN_SURFACE_FALLBACK").ok().as_deref() == Some("1");
                            let ptr = unsafe { host.attach(ns_win, surface_fallback) };
                            info!(video_view = ?ptr, surface_fallback, "Attached native LumenVideoView");
                            ptr
                        }
                        Err(e) => {
                            warn!(error = %e, "Could not obtain NSWindow pointer");
                            None
                        }
                    }
                }
                #[cfg(not(target_os = "macos"))]
                {
                    let _ = win;
                    None
                }
            });

            let use_render_api = cfg!(target_os = "macos") && video_view_ptr.is_some();
            let app_handle_for_events = app.handle().clone();
            let mpv = Arc::new(
                MpvPlayer::new(
                    MpvConfig {
                        wid: if use_render_api { None } else { video_view_ptr },
                        shader_dir: shader_dir
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned()),
                        hrir_dir: hrir_dir
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned()),
                        vo: if use_render_api {
                            "libmpv".to_string()
                        } else {
                            "null".to_string()
                        },
                        gpu_context: if use_render_api {
                            "opengl-cgl".to_string()
                        } else {
                            "auto".to_string()
                        },
                        hwdec: "videotoolbox".to_string(),
                        audio_out: "coreaudio".to_string(),
                    },
                    move |ev: MpvEventKind| {
                        if matches!(ev, MpvEventKind::AudioReconfig | MpvEventKind::FileLoaded { .. }) {
                            let app_for_audio = app_handle_for_events.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Some(state) = app_for_audio.try_state::<AppState>() {
                                    let _ = state.mpv.reapply_equalizer();
                                }
                            });
                        }
                        let _ = app_handle_for_events.emit("lumen://mpv-event", ev);
                    },
                )
                .expect("failed to initialize libmpv 0.42+"),
            );

            // Attach mpv_render_context to LumenVideoView so video draws inside Lumen Player's window
            #[cfg(target_os = "macos")]
            if let Some(view_ptr) = video_view_ptr {
                let ptrs = MpvPlayer::render_api_ptrs();
                let api = MpvRenderApi {
                    create: ptrs.create,
                    set_update_callback: ptrs.set_update_callback,
                    update: ptrs.update,
                    render: ptrs.render,
                    report_swap: ptrs.report_swap,
                    free_ctx: ptrs.free_ctx,
                };
                match unsafe { attach_mpv_renderer(view_ptr, mpv.raw_handle(), api) } {
                    Ok(()) => {
                        mpv.set_on_shutdown(move || detach_mpv_renderer(view_ptr));
                        info!(view_ptr, "Attached OpenGL mpv_render_context to LumenVideoView");
                    }
                    Err(e) => warn!(error = %e, "Failed to attach mpv_render_context"),
                }
            }

            // Restore persisted EQ & Picture settings + per-device A/V sync offset
            mpv.set_speaker_route_hint(is_builtin_speaker_device(
                &capabilities.audio_device_name,
                &capabilities.audio_device_uid,
            ));
            if let Ok(db_guard) = db.lock() {
                if let Ok(Some(eq_json)) = db_guard.get_setting("equalizer") {
                    if let Ok(eq) = serde_json::from_str::<EqualizerConfig>(&eq_json) {
                        let _ = mpv.apply_equalizer(eq);
                    }
                }
                if let Ok(Some(pic_json)) = db_guard.get_setting("picture") {
                    if let Ok(pic) = serde_json::from_str::<PictureConfig>(&pic_json) {
                        let _ = mpv.apply_picture(pic);
                    }
                }
                if let Ok(Some(dev_prof)) =
                    db_guard.get_device_audio_profile(&capabilities.audio_device_uid)
                {
                    let _ = mpv.set_audio_delay(dev_prof.av_delay_sec);
                }
            }

            let cast_profiles = load_cast_profiles(EMBEDDED_CAST_PROFILES);
            let cast_server = Arc::new(Mutex::new(None));

            // Boot RFC1918 axum LAN casting & QR mobile web remote server asynchronously
            let cast_slot = Arc::clone(&cast_server);
            let mpv_for_remote = Arc::clone(&mpv);
            let playlist_arc: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
            let playlist_for_remote = Arc::clone(&playlist_arc);

            tauri::async_runtime::spawn(async move {
                let handler = Arc::new(move |cmd: RemoteCommand| match cmd.action.as_str() {
                    "toggle_pause" => {
                        let _ = mpv_for_remote.toggle_pause();
                    }
                    "seek_rel" => {
                        if let Some(d) = cmd.value {
                            let _ = mpv_for_remote.seek_relative(d);
                        }
                    }
                    "volume" => {
                        if let Some(v) = cmd.value {
                            let _ = mpv_for_remote.set_volume(v);
                        }
                    }
                    "next" | "prev" => {
                        let dir = if cmd.action == "next" { 1i32 } else { -1i32 };
                        let cur = mpv_for_remote.snapshot().path;
                        if let Ok(list) = playlist_for_remote.lock() {
                            if !list.is_empty() {
                                let idx = cur
                                    .as_deref()
                                    .and_then(|c| list.iter().position(|p| p == c))
                                    .unwrap_or(0) as i32;
                                let next = (idx + dir).clamp(0, list.len() as i32 - 1) as usize;
                                let _ = mpv_for_remote.load_file(&list[next], None);
                            }
                        }
                    }
                    _ => {}
                });
                match start_cast_server(handler).await {
                    Ok(srv) => {
                        if let Ok(mut guard) = cast_slot.lock() {
                            *guard = Some(srv);
                        }
                    }
                    Err(e) => warn!(error = %e, "Failed to start LAN casting server"),
                }
            });

            app.manage(AppState {
                mpv,
                db,
                capabilities: Arc::new(RwLock::new(capabilities)),
                cast_server,
                cast_profiles,
                incognito: Arc::new(AtomicBool::new(false)),
                hud_visible: Arc::new(AtomicBool::new(true)),
                telemetry_active: Arc::new(AtomicBool::new(false)),
                library_syncing: Arc::new(AtomicBool::new(false)),
                app_data_dir,
                playlist: playlist_arc,
                active_media: Arc::new(Mutex::new(None)),
            });

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                set_display_sleep_prevented(false);
                update_now_playing("", 0.0, 0.0, 0.0, true);
                let state = window.state::<AppState>();
                commands::persist_active_playback(
                    &state.mpv,
                    &state.db,
                    &state.incognito,
                    &state.active_media,
                );
                state.mpv.shutdown();
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::bootstrap,
            commands::subscribe_telemetry,
            commands::set_hud_visible,
            commands::set_cursor_hidden,
            commands::open_media,
            commands::toggle_pause,
            commands::stop_playback,
            commands::seek_absolute,
            commands::seek_relative,
            commands::frame_step,
            commands::set_speed,
            commands::set_volume,
            commands::set_muted,
            commands::set_ab_loop,
            commands::set_audio_track,
            commands::set_sub_track,
            commands::set_secondary_sub_track,
            commands::add_subtitle_file,
            commands::set_audio_delay,
            commands::set_sub_delay,
            commands::set_sub_scale,
            commands::set_sub_pos,
            commands::apply_equalizer,
            commands::set_audio_output_mode,
            commands::apply_picture,
            commands::set_aspect_ratio,
            commands::set_fit_mode,
            commands::set_video_zoom,
            commands::set_video_pan,
            commands::reset_video_geometry,
            commands::set_incognito,
            commands::set_pip_mode,
            commands::set_fullscreen,
            commands::is_fullscreen,
            commands::take_screenshot,
            commands::ocr_current_frame,
            commands::get_preview_frame,
            commands::add_library_folder,
            commands::refresh_library,
            commands::remove_library_folder,
            commands::query_library,
            commands::upsert_media_server,
            commands::delete_media_server,
            commands::discover_cast_devices,
            commands::get_cast_server_info,
            commands::get_ai_status,
            commands::prepare_whisper_audio,
            commands::get_hardware_capabilities,
            commands::play_next_episode,
            commands::shutdown_cleanly,
            commands::export_diagnostic_report,
            commands::test_media_server,
            commands::browse_media_server,
            commands::play_remote_item,
            commands::save_opensubtitles_key,
            commands::has_opensubtitles_key,
            commands::search_opensubtitles,
            commands::download_and_load_subtitle,
            commands::query_history,
            commands::remove_history_entry,
            commands::clear_history,
            commands::set_history_watched,
            commands::replay_history_entry,
            commands::take_pending_open_files,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Lumen Player")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = event {
                let paths: Vec<String> = urls
                    .into_iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                if !paths.is_empty() {
                    let should_emit = {
                        let mutex = pending_open_files_mutex();
                        let mut guard = match mutex.lock() {
                            Ok(g) => g,
                            Err(e) => e.into_inner(),
                        };
                        if guard.listener_ready {
                            true
                        } else {
                            guard.paths.extend(paths.clone());
                            false
                        }
                    };
                    if should_emit {
                        let _ = app_handle.emit("lumen://open-files", paths);
                    }
                }
            }
            #[cfg(not(target_os = "macos"))]
            let _ = (app_handle, event);
        });
}

fn find_shader_dir(app: &tauri::App) -> Option<PathBuf> {
    if let Ok(res) = app.path().resource_dir() {
        let bundled = res.join("shaders");
        if bundled.exists() {
            return Some(bundled);
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/shaders");
    if dev.exists() {
        return Some(dev);
    }
    None
}

fn find_hrir_dir(app: &tauri::App) -> Option<PathBuf> {
    if let Ok(res) = app.path().resource_dir() {
        let bundled = res.join("hrir");
        if bundled.exists() {
            return Some(bundled);
        }
    }
    let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../assets/hrir");
    if dev.exists() {
        return Some(dev);
    }
    None
}
