pub mod types;

use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_double, c_int, c_void};
use std::path::Path;
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use lumen_mpv_sys as sys;
use thiserror::Error;
use tracing::{debug, info, warn};

pub use types::*;

#[derive(Debug, Error)]
pub enum MpvError {
    #[error("failed to create libmpv handle")]
    CreateFailed,
    #[error("libmpv error ({code}): {message}")]
    Api { code: c_int, message: String },
    #[error("invalid C string argument")]
    InvalidString,
    #[error("mpv engine is shutting down")]
    ShuttingDown,
}

fn check(code: c_int) -> Result<(), MpvError> {
    if code >= 0 {
        Ok(())
    } else {
        let message = unsafe {
            let ptr = sys::mpv_error_string(code);
            if ptr.is_null() {
                "unknown error".to_string()
            } else {
                CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        };
        Err(MpvError::Api { code, message })
    }
}

struct HandlePtr(*mut sys::mpv_handle);
unsafe impl Send for HandlePtr {}
unsafe impl Sync for HandlePtr {}

pub struct MpvConfig {
    /// Optional native macOS NSView pointer for `wid` embedding.
    pub wid: Option<i64>,
    /// Shader directory containing built-in GLSL hooks.
    pub shader_dir: Option<String>,
    /// Directory containing bundled 16-channel 48 kHz BRIR `.wav` files for 3D Theater audio.
    pub hrir_dir: Option<String>,
    /// Preferred video output backend (`gpu-next` or `gpu`).
    pub vo: String,
    /// Preferred GPU context (`macvk` for MoltenVK Metal).
    pub gpu_context: String,
    /// Enable VideoToolbox hardware decoding by default.
    pub hwdec: String,
    /// Preferred audio output driver (`coreaudio`, `coreaudio_exclusive`, `avfoundation`).
    pub audio_out: String,
}

impl Default for MpvConfig {
    fn default() -> Self {
        Self {
            wid: None,
            shader_dir: None,
            hrir_dir: None,
            vo: "gpu-next".to_string(),
            gpu_context: "macvk".to_string(),
            hwdec: "videotoolbox".to_string(),
            audio_out: "coreaudio".to_string(),
        }
    }
}

pub struct RenderApiPtrs {
    pub create: *const c_void,
    pub set_update_callback: *const c_void,
    pub update: *const c_void,
    pub render: *const c_void,
    pub report_swap: *const c_void,
    pub free_ctx: *const c_void,
}

type ShutdownHook = Box<dyn FnOnce() + Send + 'static>;

const EQ_FREQS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
const SEEK_REPLY_TAG: u64 = 0x5345_454B;
const SEEK_IN_FLIGHT_TIMEOUT: Duration = Duration::from_millis(1200);

#[derive(Debug, Clone, Copy, PartialEq)]
enum PendingSeek {
    Absolute { seconds: f64, exact: bool },
    Relative { delta: f64, exact: bool },
}

#[derive(Debug, Default)]
struct SeekState {
    in_flight: bool,
    started_at: Option<Instant>,
    pending: Option<PendingSeek>,
}

impl SeekState {
    fn queue(&mut self, next: PendingSeek) -> Option<PendingSeek> {
        let timed_out = self
            .started_at
            .map(|t| t.elapsed() >= SEEK_IN_FLIGHT_TIMEOUT)
            .unwrap_or(false);
        if !self.in_flight || timed_out {
            self.in_flight = true;
            self.started_at = Some(Instant::now());
            self.pending = None;
            return Some(next);
        }
        self.pending = match (self.pending, next) {
            (
                Some(PendingSeek::Relative {
                    delta: d1,
                    exact: e1,
                }),
                PendingSeek::Relative {
                    delta: d2,
                    exact: e2,
                },
            ) => Some(PendingSeek::Relative {
                delta: d1 + d2,
                exact: e1 || e2,
            }),
            (
                Some(PendingSeek::Absolute { seconds, exact: e1 }),
                PendingSeek::Relative { delta, exact: e2 },
            ) => Some(PendingSeek::Absolute {
                seconds: (seconds + delta).max(0.0),
                exact: e1 || e2,
            }),
            (_, other) => Some(other),
        };
        None
    }

    fn complete_and_take_next(&mut self) -> Option<PendingSeek> {
        if let Some(next) = self.pending.take() {
            self.in_flight = true;
            self.started_at = Some(Instant::now());
            Some(next)
        } else {
            self.in_flight = false;
            self.started_at = None;
            None
        }
    }

    fn reset(&mut self) {
        self.in_flight = false;
        self.started_at = None;
        self.pending = None;
    }
}

#[derive(Debug, Clone, Default)]
struct CachedMetadata {
    path: Option<String>,
    title: String,
    video_width: i64,
    video_height: i64,
    video_codec: String,
    pixel_format: String,
    primaries: String,
    gamma: String,
    sig_peak: f64,
    hwdec: String,
    is_hdr: bool,
    dv_profile: Option<i64>,
    rotate: i64,
    audio_codec: String,
    audio_channels: i64,
    channel_layout: String,
    sample_rate: i64,
    output_driver: String,
    spdif_mode: String,
    device: String,
    tracks: Vec<TrackInfo>,
    chapters: Vec<ChapterInfo>,
    fps: f64,
    bitrate_mbps: f64,
    dropped_frames: i64,
    last_stats_refresh: Option<Instant>,
    last_crop_check: Option<Instant>,
    last_crop_spec: String,
    high_res_scaler_active: bool,
}

fn system_memory_gb() -> u64 {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
        {
            if let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                return (bytes / (1024 * 1024 * 1024)).max(1);
            }
        }
    }
    8
}

fn dispatch_seek_raw(handle: *mut sys::mpv_handle, seek: PendingSeek) -> Result<(), MpvError> {
    let (target, mode) = match seek {
        PendingSeek::Absolute { seconds, exact } => (
            format!("{:.3}", seconds.max(0.0)),
            if exact {
                "absolute+exact"
            } else {
                "absolute+keyframes"
            },
        ),
        PendingSeek::Relative { delta, exact } => (
            format!("{delta:.3}"),
            if exact {
                "relative+exact"
            } else {
                "relative+keyframes"
            },
        ),
    };
    let c_cmd = CString::new("seek").map_err(|_| MpvError::InvalidString)?;
    let c_target = CString::new(target).map_err(|_| MpvError::InvalidString)?;
    let c_mode = CString::new(mode).map_err(|_| MpvError::InvalidString)?;
    let mut ptrs: [*const c_char; 4] = [
        c_cmd.as_ptr(),
        c_target.as_ptr(),
        c_mode.as_ptr(),
        ptr::null(),
    ];
    check(unsafe { sys::mpv_command_async(handle, SEEK_REPLY_TAG, ptrs.as_mut_ptr()) })
}

/// Escapes a filesystem path for FFmpeg's `lavfi` option parser (`amovie=<path>`).
fn escape_lavfi_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len() + 8);
    for ch in raw.chars() {
        if matches!(ch, '\\' | ':' | '\'' | '[' | ']' | ',' | ';' | ' ') {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

/// Pure builder for Lumen Player's `libmpv` `af` filtergraph combining optional 3D Theater
/// binaural BRIR convolution (`headphone` + optional `surround` upmix) with the 10-band
/// parametric EQ, Voice Boost, Night Mode, and clip-protection limiter.
pub fn build_audio_filter_chain(
    cfg: &EqualizerConfig,
    hrir_dir: Option<&Path>,
    input_channels: i64,
    passthrough_active: bool,
    bypass_binaural_for_speakers: bool,
) -> String {
    // Never mutate compressed HDMI bitstream passthrough frames (IEC 61937 / Atmos MAT).
    if passthrough_active {
        return String::new();
    }

    let mut post_filters: Vec<String> = Vec::new();
    if cfg.enabled {
        for (i, gain) in cfg.bands.iter().enumerate() {
            if gain.abs() > 0.05 {
                let freq = EQ_FREQS[i];
                post_filters.push(format!("equalizer=f={freq}:t=q:w=1.41:g={gain:.1}"));
            }
        }
        if cfg.voice_boost {
            // Midrange clarity boost + gentle dialogue leveling
            post_filters.push("equalizer=f=2200:t=q:w=1.2:g=3.5".to_string());
            post_filters.push(
                "acompressor=threshold=-20dB:ratio=3:attack=10:release=180:makeup=2".to_string(),
            );
        }
        if cfg.night_mode {
            post_filters.push("dynaudnorm=f=150:g=15:m=10.0".to_string());
        }
    }

    let mode = cfg.spatial_mode.as_str();
    match mode {
        "cinema" | "studio" if !bypass_binaural_for_speakers => {
            let file_name = if mode == "cinema" {
                "lumen-cinema-16ch-48k.wav"
            } else {
                "lumen-studio-16ch-48k.wav"
            };
            if let Some(p) = hrir_dir.map(|d| d.join(file_name)).filter(|p| p.exists()) {
                let escaped = escape_lavfi_path(&p);
                let mut head = String::from("aresample=48000");

                // Only upmix mono/stereo; preserve native 5.1/7.1 beds untouched.
                if input_channels <= 2 && cfg.spatial_upmix_stereo {
                    head.push_str(
                        ",aformat=channel_layouts=stereo,surround=chl_in=stereo:chl_out=7.1",
                    );
                }
                head.push_str(",aformat=channel_layouts=7.1[s]");

                let intensity = if cfg.spatial_intensity.is_finite() {
                    cfg.spatial_intensity.clamp(0.0, 1.0)
                } else {
                    0.65
                };
                // FFmpeg `headphone` attenuates internally by ~3 dB per IR channel (~-24 dB for 8ch).
                // Compensate so default 65% matches bypass loudness cleanly while 0–100% acts as trim.
                let base_makeup_db = if mode == "cinema" { 16.0 } else { 17.5 };
                let non_upmix_bonus = if input_channels <= 2 && !cfg.spatial_upmix_stereo {
                    1.5
                } else {
                    0.0
                };
                let trim_db = (intensity - 0.65) * 14.0;
                let gain_db = (base_makeup_db + non_upmix_bonus + trim_db).clamp(4.0, 26.0);
                let lfe_db = if cfg.spatial_bass_boost { 4.0 } else { 0.0 };

                let mut tail = post_filters;
                tail.push("alimiter=limit=0.95:attack=5:release=50:level=disabled".to_string());

                return format!(
                    "lavfi=[{head};amovie={escaped}[h];[s][h]headphone=map=FL|FR|FC|LFE|BL|BR|SL|SR:hrir=multich:type=freq:gain={gain_db:.1}:lfe={lfe_db:.1},{}]",
                    tail.join(",")
                );
            }
            warn!(mode = %mode, "HRIR asset missing; falling back to plain EQ");
        }
        "speakers_wide" => {
            let mut chain = vec![
                "aformat=channel_layouts=stereo".to_string(),
                "extrastereo=m=1.35".to_string(),
            ];
            if cfg.spatial_bass_boost {
                chain.push("virtualbass=cutoff=250:strength=1.5".to_string());
            }
            chain.extend(post_filters);
            chain.push("alimiter=limit=0.95:attack=5:release=50:level=disabled".to_string());
            return format!("lavfi=[{}]", chain.join(","));
        }
        _ => {}
    }

    if post_filters.is_empty() {
        String::new()
    } else {
        format!("lavfi=[{}]", post_filters.join(","))
    }
}

pub const ALLOWED_ASPECT_RATIOS: &[&str] = &[
    "no", "16:9", "16:10", "4:3", "21:9", "2.35:1", "2.39:1", "1.85:1", "1:1", "9:16",
];

pub fn normalize_aspect_ratio(input: &str) -> &'static str {
    match input.trim().to_ascii_lowercase().as_str() {
        "auto" | "default" | "no" | "" => "no",
        "16:9" => "16:9",
        "16:10" => "16:10",
        "4:3" => "4:3",
        "21:9" => "21:9",
        "2.35:1" => "2.35:1",
        "2.39:1" => "2.39:1",
        "1.85:1" => "1.85:1",
        "1:1" => "1:1",
        "9:16" => "9:16",
        _ => "no",
    }
}

pub fn normalize_fit_mode(input: &str) -> &'static str {
    match input.trim().to_ascii_lowercase().as_str() {
        "fill" | "crop" => "fill",
        "stretch" => "stretch",
        _ => "fit",
    }
}

#[derive(Debug, Clone)]
struct GeometryState {
    aspect_ratio: String,
    fit_mode: String,
    video_zoom: f64,
}

impl Default for GeometryState {
    fn default() -> Self {
        Self {
            aspect_ratio: "no".to_string(),
            fit_mode: "fit".to_string(),
            video_zoom: 0.0,
        }
    }
}

pub struct MpvPlayer {
    handle: Arc<HandlePtr>,
    /// Synchronizes all FFI calls against `mpv_terminate_destroy` in `shutdown()`.
    api_lock: RwLock<()>,
    shutdown: Arc<AtomicBool>,
    event_thread: Mutex<Option<JoinHandle<()>>>,
    on_shutdown: Mutex<Option<ShutdownHook>>,
    seek_state: Arc<Mutex<SeekState>>,
    metadata_dirty: Arc<AtomicBool>,
    cached_meta: RwLock<CachedMetadata>,
    vo_backend: String,
    gpu_context: String,
    shader_dir: Option<String>,
    hrir_dir: Option<String>,
    passthrough_active: AtomicBool,
    bypass_binaural_for_speakers: AtomicBool,
    last_applied_af: Mutex<String>,
    eq_state: Mutex<EqualizerConfig>,
    pic_state: Mutex<PictureConfig>,
    geometry_state: Mutex<GeometryState>,
}

impl MpvPlayer {
    pub fn new(
        config: MpvConfig,
        on_event: impl Fn(MpvEventKind) + Send + Sync + 'static,
    ) -> Result<Self, MpvError> {
        let raw = unsafe { sys::mpv_create() };
        if raw.is_null() {
            return Err(MpvError::CreateFailed);
        }

        let seek_state = Arc::new(Mutex::new(SeekState::default()));
        let metadata_dirty = Arc::new(AtomicBool::new(true));

        let player = Self {
            handle: Arc::new(HandlePtr(raw)),
            api_lock: RwLock::new(()),
            shutdown: Arc::new(AtomicBool::new(false)),
            event_thread: Mutex::new(None),
            on_shutdown: Mutex::new(None),
            seek_state: Arc::clone(&seek_state),
            metadata_dirty: Arc::clone(&metadata_dirty),
            cached_meta: RwLock::new(CachedMetadata::default()),
            vo_backend: config.vo.clone(),
            gpu_context: config.gpu_context.clone(),
            shader_dir: config.shader_dir.clone(),
            hrir_dir: config.hrir_dir.clone(),
            passthrough_active: AtomicBool::new(false),
            bypass_binaural_for_speakers: AtomicBool::new(false),
            last_applied_af: Mutex::new(String::new()),
            eq_state: Mutex::new(EqualizerConfig::default()),
            pic_state: Mutex::new(PictureConfig::default()),
            geometry_state: Mutex::new(GeometryState::default()),
        };

        // Reference-grade defaults (per PRD §2.1 & §3.2)
        let _ = player.set_option_string("terminal", "no");
        let _ = player.set_option_string("msg-level", "all=warn");
        let _ = player.set_option_string("osc", "no");
        let _ = player.set_option_string("osd-bar", "no");
        let _ = player.set_option_string("input-default-bindings", "no");
        let _ = player.set_option_string("input-vo-keyboard", "no");
        let _ = player.set_option_string("keep-open", "yes");
        let _ = player.set_option_string("idle", "yes");
        let _ = player.set_option_string("ytdl", "yes");
        let _ = player.set_option_string("tls-verify", "yes");
        let _ = player.set_option_string("sub-auto", "fuzzy");
        let _ = player.set_option_string("volume-max", "400");
        let _ = player.set_option_string("audio-pitch-correction", "yes");

        // Video pipeline: use mpv_render_context (vo=libmpv) on macOS so video embeds
        // cleanly inside LumenVideoView instead of spawning a separate mpv window via --wid.
        let use_render_api = config.vo == "libmpv";
        let _ = player.set_option_string("vo", &config.vo);
        if !use_render_api && !config.gpu_context.is_empty() && config.vo != "null" {
            let _ = player.set_option_string("gpu-context", &config.gpu_context);
        }
        // Hardware-accelerated zero-copy decode up to 8K via Apple Silicon VideoToolbox.
        let _ = player.set_option_string("hwdec", &config.hwdec);
        let _ = player.set_option_string("hwdec-codecs", "all");
        let _ = player.set_option_string("vd-lavc-dr", "yes");
        let _ = player.set_option_string("vd-lavc-threads", "0");
        // Fast keyframe seeking by default + framedrop guard so audio never outruns video.
        let _ = player.set_option_string("hr-seek", "no");
        let _ = player.set_option_string("hr-seek-framedrop", "yes");
        let _ = player.set_option_string("framedrop", "vo");
        // Fast GPU scalers compatible with macOS OpenGL 3.2 (avoids ewa_lanczossharp stalls on 4K/8K).
        let _ = player.set_option_string("scale", "spline36");
        let _ = player.set_option_string("cscale", "bilinear");
        let _ = player.set_option_string("dscale", "hermite");
        let _ = player.set_option_string("scaler-resizes-only", "yes");
        let _ = player.set_option_string("correct-downscaling", "no");
        let _ = player.set_option_string("target-colorspace-hint", "auto");
        let _ = player.set_option_string("tone-mapping", "bt.2446a");
        let _ = player.set_option_string("gamut-mapping-mode", "perceptual");
        let _ = player.set_option_string(
            "video-sync",
            if use_render_api {
                "audio"
            } else {
                "display-resample"
            },
        );
        if use_render_api {
            // CAOpenGLLayer handles display timing with BLOCK_FOR_TARGET_TIME=0.
            let _ = player.set_option_string("video-timing-offset", "0");
        }
        let _ = player.set_option_string("ao", &config.audio_out);
        let _ = player.set_option_string("audio-device", "auto");

        // Cache / streaming read-ahead sized dynamically for smooth 8K backward/forward seeking.
        let mem_gb = system_memory_gb();
        let (max_bytes, back_bytes) = if mem_gb >= 16 {
            ("512MiB", "256MiB")
        } else {
            ("256MiB", "128MiB")
        };
        let _ = player.set_option_string("cache", "yes");
        let _ = player.set_option_string("demuxer-seekable-cache", "yes");
        let _ = player.set_option_string("demuxer-readahead-secs", "20");
        let _ = player.set_option_string("demuxer-max-bytes", max_bytes);
        let _ = player.set_option_string("demuxer-max-back-bytes", back_bytes);

        // Only use --wid for non-render-API backends; headless mode forces null VO/AO.
        if !use_render_api {
            if let Some(wid) = config.wid {
                let wid_str = wid.to_string();
                let _ = player.set_option_string("wid", &wid_str);
                info!(wid, "Configured libmpv wid embedding");
            } else {
                let _ = player.set_option_string("vo", "null");
                let _ = player.set_option_string("ao", "null");
            }
        }

        // Request warnings/errors from mpv logs
        if let Ok(lvl) = CString::new("warn") {
            unsafe { sys::mpv_request_log_messages(raw, lvl.as_ptr()) };
        }

        check(unsafe { sys::mpv_initialize(raw) })?;

        let (maj, min) = sys::api_version_tuple();
        info!(mpv_api = format!("{maj}.{min}"), vo = %config.vo, ctx = %config.gpu_context, "libmpv initialized");

        // Observe key state changes
        for prop in [
            "pause",
            "time-pos",
            "duration",
            "eof-reached",
            "core-idle",
            "paused-for-cache",
            "track-list",
            "chapter-list",
        ] {
            let _ = player.observe_property(prop);
        }

        let handle_ref = Arc::clone(&player.handle);
        let shutdown_ref = Arc::clone(&player.shutdown);
        let seek_state_ref = Arc::clone(&seek_state);
        let meta_dirty_ref = Arc::clone(&metadata_dirty);
        let join = thread::Builder::new()
            .name("lumen-mpv-events".to_string())
            .spawn(move || {
                while !shutdown_ref.load(Ordering::Acquire) {
                    let ev_ptr = unsafe { sys::mpv_wait_event(handle_ref.0, 0.25) };
                    if ev_ptr.is_null() {
                        continue;
                    }
                    let ev = unsafe { &*ev_ptr };
                    match ev.event_id {
                        sys::MPV_EVENT_NONE => continue,
                        sys::MPV_EVENT_SHUTDOWN => {
                            on_event(MpvEventKind::Shutdown);
                            break;
                        }
                        sys::MPV_EVENT_FILE_LOADED => {
                            meta_dirty_ref.store(true, Ordering::Release);
                            let path = get_string_raw(handle_ref.0, "path").unwrap_or_default();
                            on_event(MpvEventKind::FileLoaded { path });
                        }
                        sys::MPV_EVENT_END_FILE => {
                            meta_dirty_ref.store(true, Ordering::Release);
                            if let Ok(mut ss) = seek_state_ref.lock() {
                                ss.reset();
                            }
                            if !ev.data.is_null() {
                                let ef = unsafe { &*(ev.data as *const sys::mpv_event_end_file) };
                                let reason = match ef.reason {
                                    sys::MPV_END_FILE_REASON_EOF => "eof",
                                    sys::MPV_END_FILE_REASON_STOP => "stop",
                                    sys::MPV_END_FILE_REASON_QUIT => "quit",
                                    sys::MPV_END_FILE_REASON_ERROR => "error",
                                    sys::MPV_END_FILE_REASON_REDIRECT => "redirect",
                                    _ => "unknown",
                                };
                                on_event(MpvEventKind::EndFile {
                                    reason: reason.to_string(),
                                    error: ef.error,
                                });
                            }
                        }
                        sys::MPV_EVENT_VIDEO_RECONFIG => {
                            meta_dirty_ref.store(true, Ordering::Release);
                            on_event(MpvEventKind::VideoReconfig);
                        }
                        sys::MPV_EVENT_AUDIO_RECONFIG => {
                            meta_dirty_ref.store(true, Ordering::Release);
                            on_event(MpvEventKind::AudioReconfig);
                        }
                        sys::MPV_EVENT_SEEK => on_event(MpvEventKind::Seek),
                        sys::MPV_EVENT_PLAYBACK_RESTART => {
                            meta_dirty_ref.store(true, Ordering::Release);
                            on_event(MpvEventKind::PlaybackRestart);
                        }
                        sys::MPV_EVENT_COMMAND_REPLY => {
                            if ev.reply_userdata == SEEK_REPLY_TAG && !shutdown_ref.load(Ordering::Acquire) {
                                let next = seek_state_ref
                                    .lock()
                                    .ok()
                                    .and_then(|mut ss| ss.complete_and_take_next());
                                if let Some(seek) = next {
                                    if let Err(e) = dispatch_seek_raw(handle_ref.0, seek) {
                                        warn!(error = %e, "Failed dispatching coalesced seek");
                                        if let Ok(mut ss) = seek_state_ref.lock() {
                                            ss.reset();
                                        }
                                    }
                                }
                            }
                        }
                        sys::MPV_EVENT_PROPERTY_CHANGE => {
                            if !ev.data.is_null() {
                                let prop = unsafe { &*(ev.data as *const sys::mpv_event_property) };
                                let name = cstr_lossy(prop.name);
                                if matches!(name.as_str(), "track-list" | "chapter-list") {
                                    meta_dirty_ref.store(true, Ordering::Release);
                                }
                            }
                        }
                        sys::MPV_EVENT_LOG_MESSAGE => {
                            if !ev.data.is_null() {
                                let log = unsafe { &*(ev.data as *const sys::mpv_event_log_message) };
                                let level = cstr_lossy(log.level);
                                let prefix = cstr_lossy(log.prefix);
                                let text = cstr_lossy(log.text).trim().to_string();
                                if !text.is_empty() {
                                    if matches!(level.as_str(), "error" | "fatal" | "warn") {
                                        warn!(target: "libmpv", level = %level, prefix = %prefix, "{text}");
                                    } else {
                                        debug!(target: "libmpv", level = %level, prefix = %prefix, "{text}");
                                    }
                                    on_event(MpvEventKind::Log { level, prefix, text });
                                }
                            }
                        }
                        _ => {}
                    }
                }
            })
            .expect("spawn lumen-mpv-events thread");

        *player.event_thread.lock().unwrap() = Some(join);
        Ok(player)
    }

    pub fn set_option_string(&self, name: &str, value: &str) -> Result<(), MpvError> {
        let c_name = CString::new(name).map_err(|_| MpvError::InvalidString)?;
        let c_val = CString::new(value).map_err(|_| MpvError::InvalidString)?;
        check(unsafe { sys::mpv_set_option_string(self.handle.0, c_name.as_ptr(), c_val.as_ptr()) })
    }

    pub fn observe_property(&self, name: &str) -> Result<(), MpvError> {
        let c_name = CString::new(name).map_err(|_| MpvError::InvalidString)?;
        check(unsafe {
            sys::mpv_observe_property(self.handle.0, 0, c_name.as_ptr(), sys::MPV_FORMAT_NONE)
        })
    }

    pub fn command(&self, args: &[&str]) -> Result<(), MpvError> {
        let _guard = self.api_lock.read().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) {
            return Err(MpvError::ShuttingDown);
        }
        let c_args: Vec<CString> = args
            .iter()
            .map(|s| CString::new(*s).map_err(|_| MpvError::InvalidString))
            .collect::<Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(ptr::null());
        check(unsafe { sys::mpv_command(self.handle.0, ptrs.as_mut_ptr()) })
    }

    pub fn command_async(&self, args: &[&str]) -> Result<(), MpvError> {
        let _guard = self.api_lock.read().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) {
            return Err(MpvError::ShuttingDown);
        }
        let c_args: Vec<CString> = args
            .iter()
            .map(|s| CString::new(*s).map_err(|_| MpvError::InvalidString))
            .collect::<Result<_, _>>()?;
        let mut ptrs: Vec<*const c_char> = c_args.iter().map(|s| s.as_ptr()).collect();
        ptrs.push(ptr::null());
        check(unsafe { sys::mpv_command_async(self.handle.0, 0, ptrs.as_mut_ptr()) })
    }

    pub fn set_property_string(&self, name: &str, value: &str) -> Result<(), MpvError> {
        let _guard = self.api_lock.read().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) {
            return Err(MpvError::ShuttingDown);
        }
        let c_name = CString::new(name).map_err(|_| MpvError::InvalidString)?;
        let c_val = CString::new(value).map_err(|_| MpvError::InvalidString)?;
        check(unsafe {
            sys::mpv_set_property_string(self.handle.0, c_name.as_ptr(), c_val.as_ptr())
        })
    }

    pub fn set_property_flag(&self, name: &str, value: bool) -> Result<(), MpvError> {
        let _guard = self.api_lock.read().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) {
            return Err(MpvError::ShuttingDown);
        }
        let c_name = CString::new(name).map_err(|_| MpvError::InvalidString)?;
        let mut flag: c_int = if value { 1 } else { 0 };
        check(unsafe {
            sys::mpv_set_property(
                self.handle.0,
                c_name.as_ptr(),
                sys::MPV_FORMAT_FLAG,
                &mut flag as *mut _ as *mut c_void,
            )
        })
    }

    pub fn set_property_double(&self, name: &str, value: f64) -> Result<(), MpvError> {
        let _guard = self.api_lock.read().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) {
            return Err(MpvError::ShuttingDown);
        }
        let c_name = CString::new(name).map_err(|_| MpvError::InvalidString)?;
        let mut val: c_double = value;
        check(unsafe {
            sys::mpv_set_property(
                self.handle.0,
                c_name.as_ptr(),
                sys::MPV_FORMAT_DOUBLE,
                &mut val as *mut _ as *mut c_void,
            )
        })
    }

    pub fn set_property_i64(&self, name: &str, value: i64) -> Result<(), MpvError> {
        let _guard = self.api_lock.read().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) {
            return Err(MpvError::ShuttingDown);
        }
        let c_name = CString::new(name).map_err(|_| MpvError::InvalidString)?;
        let mut val: i64 = value;
        check(unsafe {
            sys::mpv_set_property(
                self.handle.0,
                c_name.as_ptr(),
                sys::MPV_FORMAT_INT64,
                &mut val as *mut _ as *mut c_void,
            )
        })
    }

    pub fn get_string(&self, name: &str) -> Option<String> {
        let _guard = self.api_lock.read().ok()?;
        if self.shutdown.load(Ordering::Acquire) {
            return None;
        }
        get_string_raw(self.handle.0, name)
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let _guard = self.api_lock.read().ok()?;
        if self.shutdown.load(Ordering::Acquire) {
            return None;
        }
        let c_name = CString::new(name).ok()?;
        let mut flag: c_int = 0;
        let rc = unsafe {
            sys::mpv_get_property(
                self.handle.0,
                c_name.as_ptr(),
                sys::MPV_FORMAT_FLAG,
                &mut flag as *mut _ as *mut c_void,
            )
        };
        if rc >= 0 {
            Some(flag != 0)
        } else {
            None
        }
    }

    pub fn get_double(&self, name: &str) -> Option<f64> {
        let _guard = self.api_lock.read().ok()?;
        if self.shutdown.load(Ordering::Acquire) {
            return None;
        }
        let c_name = CString::new(name).ok()?;
        let mut val: c_double = 0.0;
        let rc = unsafe {
            sys::mpv_get_property(
                self.handle.0,
                c_name.as_ptr(),
                sys::MPV_FORMAT_DOUBLE,
                &mut val as *mut _ as *mut c_void,
            )
        };
        if rc >= 0 && val.is_finite() {
            Some(val)
        } else {
            None
        }
    }

    pub fn get_i64(&self, name: &str) -> Option<i64> {
        let _guard = self.api_lock.read().ok()?;
        if self.shutdown.load(Ordering::Acquire) {
            return None;
        }
        let c_name = CString::new(name).ok()?;
        let mut val: i64 = 0;
        let rc = unsafe {
            sys::mpv_get_property(
                self.handle.0,
                c_name.as_ptr(),
                sys::MPV_FORMAT_INT64,
                &mut val as *mut _ as *mut c_void,
            )
        };
        if rc >= 0 {
            Some(val)
        } else {
            None
        }
    }

    // ---- High-level playback controls ----

    pub fn load_file(&self, target: &str, start_seconds: Option<f64>) -> Result<(), MpvError> {
        if let Ok(mut ss) = self.seek_state.lock() {
            ss.reset();
        }
        // Reset per-file geometry overrides so aspect/stretch/zoom never leak across files.
        let _ = self.reset_video_geometry();
        self.metadata_dirty.store(true, Ordering::Release);
        if let Some(sec) = start_seconds.filter(|s| *s > 2.0) {
            let opt = format!("start={sec:.2}");
            self.command(&["loadfile", target, "replace", "-1", &opt])?;
        } else {
            self.command(&["loadfile", target, "replace"])?;
        }
        let _ = self.set_property_flag("pause", false);
        Ok(())
    }

    pub fn toggle_pause(&self) -> Result<bool, MpvError> {
        let paused = self.get_flag("pause").unwrap_or(false);
        let eof = self.get_flag("eof-reached").unwrap_or(false);
        // When parked at EOF under keep-open=yes, pressing Play restarts from 0:00.
        if paused && eof {
            let _ = self.seek_absolute(0.0, true);
            self.set_property_flag("pause", false)?;
            return Ok(false);
        }
        let next = !paused;
        self.set_property_flag("pause", next)?;
        Ok(next)
    }

    pub fn set_paused(&self, paused: bool) -> Result<(), MpvError> {
        self.set_property_flag("pause", paused)
    }

    pub fn stop(&self) -> Result<(), MpvError> {
        self.command(&["stop"])
    }

    fn submit_seek(&self, seek: PendingSeek) -> Result<(), MpvError> {
        let _guard = self.api_lock.read().unwrap_or_else(|e| e.into_inner());
        if self.shutdown.load(Ordering::Acquire) {
            return Err(MpvError::ShuttingDown);
        }
        let immediate = self
            .seek_state
            .lock()
            .ok()
            .and_then(|mut ss| ss.queue(seek));
        if let Some(cmd) = immediate {
            let res = dispatch_seek_raw(self.handle.0, cmd);
            if res.is_err() {
                if let Ok(mut ss) = self.seek_state.lock() {
                    ss.reset();
                }
            }
            res
        } else {
            Ok(())
        }
    }

    pub fn seek_absolute(&self, seconds: f64, exact: bool) -> Result<(), MpvError> {
        if !seconds.is_finite() {
            return Ok(());
        }
        self.submit_seek(PendingSeek::Absolute {
            seconds: seconds.max(0.0),
            exact,
        })
    }

    pub fn seek_relative(&self, delta_seconds: f64) -> Result<(), MpvError> {
        if !delta_seconds.is_finite() {
            return Ok(());
        }
        self.submit_seek(PendingSeek::Relative {
            delta: delta_seconds,
            exact: false,
        })
    }

    pub fn frame_step(&self, forward: bool) -> Result<(), MpvError> {
        let cmd = if forward {
            "frame-step"
        } else {
            "frame-back-step"
        };
        self.command(&[cmd])
    }

    pub fn set_speed(&self, speed: f64) -> Result<(), MpvError> {
        if !speed.is_finite() {
            return Ok(());
        }
        self.set_property_double("speed", speed.clamp(0.1, 8.0))
    }

    pub fn set_volume(&self, volume: f64) -> Result<(), MpvError> {
        if !volume.is_finite() {
            return Ok(());
        }
        self.set_property_double("volume", volume.clamp(0.0, 400.0))
    }

    pub fn set_muted(&self, muted: bool) -> Result<(), MpvError> {
        self.set_property_flag("mute", muted)
    }

    pub fn set_ab_loop_a(&self) -> Result<Option<f64>, MpvError> {
        let pos = self.get_double("time-pos");
        if let Some(p) = pos {
            self.set_property_double("ab-loop-a", p)?;
        }
        Ok(pos)
    }

    pub fn set_ab_loop_b(&self) -> Result<Option<f64>, MpvError> {
        let pos = self.get_double("time-pos");
        if let Some(p) = pos {
            self.set_property_double("ab-loop-b", p)?;
        }
        Ok(pos)
    }

    pub fn clear_ab_loop(&self) -> Result<(), MpvError> {
        self.set_property_string("ab-loop-a", "no")?;
        self.set_property_string("ab-loop-b", "no")
    }

    pub fn set_audio_track(&self, id: i64) -> Result<(), MpvError> {
        if id <= 0 {
            self.set_property_string("aid", "no")
        } else {
            self.set_property_i64("aid", id)
        }
    }

    pub fn set_sub_track(&self, id: i64) -> Result<(), MpvError> {
        if id <= 0 {
            self.set_property_string("sid", "no")
        } else {
            self.set_property_i64("sid", id)
        }
    }

    pub fn set_secondary_sub_track(&self, id: i64) -> Result<(), MpvError> {
        if id <= 0 {
            self.set_property_string("secondary-sid", "no")
        } else {
            self.set_property_i64("secondary-sid", id)
        }
    }

    pub fn add_subtitle_file(&self, path: &str) -> Result<(), MpvError> {
        self.command(&["sub-add", path, "select"])
    }

    pub fn set_audio_delay(&self, seconds: f64) -> Result<(), MpvError> {
        self.set_property_double("audio-delay", seconds.clamp(-10.0, 10.0))
    }

    pub fn set_sub_delay(&self, seconds: f64) -> Result<(), MpvError> {
        self.set_property_double("sub-delay", seconds.clamp(-60.0, 60.0))
    }

    pub fn set_sub_scale(&self, scale: f64) -> Result<(), MpvError> {
        self.set_property_double("sub-scale", scale.clamp(0.4, 3.0))
    }

    /// Adjusts primary subtitle vertical anchor (0 = top, 100 = default bottom).
    /// Used dynamically to lift subtitles above the floating controller when visible
    /// and restore them to the default position (100) when the controller hides.
    pub fn set_sub_pos(&self, pos: f64) -> Result<(), MpvError> {
        if !pos.is_finite() {
            return Ok(());
        }
        self.set_property_double("sub-pos", pos.clamp(0.0, 100.0))
    }

    pub fn set_audio_output_mode(&self, driver: &str, passthrough: bool) -> Result<(), MpvError> {
        let allowed = match driver {
            "coreaudio" | "coreaudio_exclusive" | "avfoundation" => driver,
            _ => "coreaudio",
        };
        self.set_property_string("ao", allowed)?;
        let _ = self.set_property_string("audio-device", "auto");
        if passthrough {
            self.set_property_string("audio-spdif", "ac3,eac3,dts-hd,truehd,dts")?;
        } else {
            self.set_property_string("audio-spdif", "")?;
        }
        self.passthrough_active
            .store(passthrough, Ordering::Release);
        let _ = self.reapply_equalizer();
        Ok(())
    }

    /// Forces libmpv to tear down its current audio output unit and rebind to the
    /// current system default output device (`audio-device=auto`).
    /// On macOS, CoreAudio can otherwise keep routing an already-open stream to
    /// the previous device (e.g. built-in speakers) after Bluetooth headphones connect.
    pub fn reload_audio_output(&self) -> Result<(), MpvError> {
        let _ = self.set_property_string("audio-device", "auto");
        self.command(&["ao-reload"])
    }

    pub fn set_speaker_route_hint(&self, is_builtin_speakers: bool) {
        let prev = self
            .bypass_binaural_for_speakers
            .swap(is_builtin_speakers, Ordering::AcqRel);
        if prev != is_builtin_speakers {
            let _ = self.reapply_equalizer();
        }
    }

    pub fn is_binaural_bypassed_for_speakers(&self) -> bool {
        self.bypass_binaural_for_speakers.load(Ordering::Acquire)
    }

    pub fn reapply_equalizer(&self) -> Result<(), MpvError> {
        let cfg = self.eq_state.lock().unwrap().clone();
        self.apply_equalizer_inner(&cfg)
    }

    fn apply_equalizer_inner(&self, cfg: &EqualizerConfig) -> Result<(), MpvError> {
        let input_channels = self
            .get_i64("audio-params/channel-count")
            .or_else(|| self.cached_meta.read().ok().map(|m| m.audio_channels))
            .filter(|c| *c > 0)
            .unwrap_or(2);
        let passthrough = self.passthrough_active.load(Ordering::Acquire)
            || !self
                .get_string("audio-spdif")
                .unwrap_or_default()
                .is_empty();
        let bypass = self.bypass_binaural_for_speakers.load(Ordering::Acquire);
        let chain = build_audio_filter_chain(
            cfg,
            self.hrir_dir.as_deref().map(Path::new),
            input_channels,
            passthrough,
            bypass,
        );
        {
            let prev = self
                .last_applied_af
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if *prev == chain {
                return Ok(());
            }
        }
        let res = self.set_property_string("af", &chain);
        if let Err(ref e) = res {
            warn!(error = %e, chain = %chain, "Failed applying audio filter chain");
        } else {
            *self
                .last_applied_af
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = chain;
        }
        res
    }

    pub fn apply_equalizer(&self, cfg: EqualizerConfig) -> Result<(), MpvError> {
        let res = self.apply_equalizer_inner(&cfg);
        *self.eq_state.lock().unwrap() = cfg;
        res
    }

    pub fn get_equalizer(&self) -> EqualizerConfig {
        self.eq_state.lock().unwrap().clone()
    }

    pub fn apply_picture(&self, cfg: PictureConfig) -> Result<(), MpvError> {
        let _ = self.set_property_double("brightness", cfg.brightness.clamp(-100.0, 100.0));
        let _ = self.set_property_double("contrast", cfg.contrast.clamp(-100.0, 100.0));
        let _ = self.set_property_double("saturation", cfg.saturation.clamp(-100.0, 100.0));
        let _ = self.set_property_double("gamma", cfg.gamma.clamp(-100.0, 100.0));
        let _ = self.set_property_double("hue", cfg.hue.clamp(-100.0, 100.0));
        let _ = self.set_property_double("sharpen", cfg.sharpen.clamp(-1.0, 3.0));
        let _ = self.set_property_flag("deinterlace", cfg.deinterlace);
        let _ = self.set_property_flag("deband", cfg.deband);
        let _ = self.set_property_i64("video-rotate", ((cfg.rotate % 360) + 360) % 360);

        // HDR subtitle peak brightness via libplacebo sub-hdr-peak (203 nits SDR reference)
        let peak_nits = (cfg.hdr_subtitle_peak.clamp(0.25, 1.5) * 203.0).clamp(50.0, 1000.0);
        let _ = self.set_property_double("sub-hdr-peak", peak_nits);
        let _ = self.set_property_string("sub-color", "#FFFFFF");

        // Reversible eco/performance scaling tuned for smooth 4K/8K on macOS OpenGL 3.2.
        let high_res = self
            .cached_meta
            .read()
            .map(|m| m.video_width >= 3840 || m.video_height >= 2160)
            .unwrap_or(false);
        if cfg.eco_mode || high_res {
            let _ = self.set_property_string("scale", "bilinear");
            let _ = self.set_property_string("dscale", "bilinear");
            let _ = self.set_property_flag("correct-downscaling", false);
        } else {
            let _ = self.set_property_string("scale", "spline36");
            let _ = self.set_property_string("dscale", "hermite");
            let _ = self.set_property_flag("correct-downscaling", false);
        }

        // Auto-crop: enable cropdetect metadata filter; snapshot() applies detected video-crop.
        if cfg.auto_crop {
            let _ =
                self.set_property_string("vf", "@lumencrop:cropdetect=limit=24:round=2:reset=0");
            if let Ok(mut m) = self.cached_meta.write() {
                m.last_crop_spec.clear();
                m.last_crop_check = None;
            }
        } else {
            let _ = self.set_property_string("vf", "");
            let _ = self.set_property_string("video-crop", "");
            if let Ok(mut m) = self.cached_meta.write() {
                m.last_crop_spec.clear();
                m.last_crop_check = None;
            }
        }

        // Inverse tone mapping expands SDR headroom on EDR/HDR displays without forcing PQ on SDR.
        let _ = self.set_property_flag("inverse-tone-mapping", cfg.sdr_to_hdr);
        let _ = self.set_property_string("target-trc", "auto");

        // Built-in GLSL shader preset wiring
        if let Some(ref dir) = self.shader_dir {
            let shader_file = match cfg.shader_preset.as_str() {
                "crisp" => Some("lumen-crisp.glsl"),
                "anime" => Some("lumen-anime-crisp.glsl"),
                "grain" => Some("lumen-film-grain.glsl"),
                _ => None,
            };
            if let Some(name) = shader_file {
                let p = Path::new(dir).join(name);
                if p.exists() {
                    let _ = self.set_property_string("glsl-shaders", &p.to_string_lossy());
                } else {
                    warn!(shader = %p.display(), "Shader preset file missing; clearing active shaders");
                    let _ = self.set_property_string("glsl-shaders", "");
                }
            } else {
                let _ = self.set_property_string("glsl-shaders", "");
            }
        }

        *self.pic_state.lock().unwrap() = cfg;
        Ok(())
    }

    pub fn get_picture(&self) -> PictureConfig {
        self.pic_state.lock().unwrap().clone()
    }

    pub fn set_aspect_ratio(&self, ratio: &str) -> Result<(), MpvError> {
        let norm = normalize_aspect_ratio(ratio);
        // Selecting an explicit aspect ratio exits stretch/fill cleanly.
        self.set_property_flag("keepaspect", true)?;
        self.set_property_double("panscan", 0.0)?;
        self.set_property_string("video-aspect-override", norm)?;
        if let Ok(mut g) = self.geometry_state.lock() {
            g.aspect_ratio = norm.to_string();
            g.fit_mode = "fit".to_string();
        }
        Ok(())
    }

    pub fn set_fit_mode(&self, mode: &str) -> Result<(), MpvError> {
        let norm = normalize_fit_mode(mode);
        match norm {
            "fill" => {
                self.set_property_flag("keepaspect", true)?;
                self.set_property_double("panscan", 1.0)?;
            }
            "stretch" => {
                self.set_property_double("panscan", 0.0)?;
                self.set_property_flag("keepaspect", false)?;
            }
            _ => {
                self.set_property_flag("keepaspect", true)?;
                self.set_property_double("panscan", 0.0)?;
            }
        }
        if let Ok(mut g) = self.geometry_state.lock() {
            g.fit_mode = norm.to_string();
        }
        Ok(())
    }

    pub fn set_video_zoom(&self, zoom: f64) -> Result<(), MpvError> {
        if !zoom.is_finite() {
            return Ok(());
        }
        let clamped = zoom.clamp(-1.0, 2.0);
        self.set_property_double("video-zoom", clamped)?;
        if clamped <= 0.001 {
            let _ = self.set_property_double("video-pan-x", 0.0);
            let _ = self.set_property_double("video-pan-y", 0.0);
        }
        if let Ok(mut g) = self.geometry_state.lock() {
            g.video_zoom = clamped;
        }
        Ok(())
    }

    pub fn set_video_pan(&self, pan_x: f64, pan_y: f64) -> Result<(), MpvError> {
        if pan_x.is_finite() {
            self.set_property_double("video-pan-x", pan_x.clamp(-1.0, 1.0))?;
        }
        if pan_y.is_finite() {
            self.set_property_double("video-pan-y", pan_y.clamp(-1.0, 1.0))?;
        }
        Ok(())
    }

    pub fn reset_video_geometry(&self) -> Result<(), MpvError> {
        self.set_property_string("video-aspect-override", "no")?;
        self.set_property_flag("keepaspect", true)?;
        self.set_property_double("panscan", 0.0)?;
        self.set_property_double("video-zoom", 0.0)?;
        self.set_property_double("video-pan-x", 0.0)?;
        self.set_property_double("video-pan-y", 0.0)?;
        if let Ok(mut g) = self.geometry_state.lock() {
            *g = GeometryState::default();
        }
        Ok(())
    }

    pub fn screenshot_to_file(
        &self,
        output_path: &str,
        include_subtitles: bool,
    ) -> Result<(), MpvError> {
        let mode = if include_subtitles {
            "subtitles"
        } else {
            "video"
        };
        self.command(&["screenshot-to-file", output_path, mode])
    }

    fn refresh_cached_metadata(&self) {
        let path = self.get_string("path");
        let title = self
            .get_string("media-title")
            .or_else(|| {
                path.as_deref().and_then(|p| {
                    Path::new(p)
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                })
            })
            .unwrap_or_default();

        let gamma = self.get_string("video-params/gamma").unwrap_or_default();
        let primaries = self
            .get_string("video-params/primaries")
            .unwrap_or_default();
        let sig_peak = self.get_double("video-params/sig-peak").unwrap_or(0.0);
        let is_hdr = matches!(gamma.as_str(), "pq" | "hlg") || sig_peak > 1.05;

        let tracks = self
            .get_string("track-list")
            .and_then(|s| serde_json::from_str::<Vec<TrackInfo>>(&s).ok())
            .unwrap_or_default();

        let dv_profile = tracks
            .iter()
            .find(|t| t.track_type == "video" && t.selected)
            .and_then(|t| t.dv_profile);

        let chapters = self
            .get_string("chapter-list")
            .and_then(|s| serde_json::from_str::<Vec<serde_json::Value>>(&s).ok())
            .map(|items| {
                items
                    .into_iter()
                    .enumerate()
                    .map(|(idx, v)| ChapterInfo {
                        index: idx,
                        title: v
                            .get("title")
                            .and_then(|t| t.as_str())
                            .filter(|s| !s.is_empty())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| format!("Chapter {}", idx + 1)),
                        time: v.get("time").and_then(|t| t.as_f64()).unwrap_or(0.0),
                    })
                    .collect()
            })
            .unwrap_or_default();

        let video_width = self.get_i64("video-params/w").unwrap_or(0);
        let video_height = self.get_i64("video-params/h").unwrap_or(0);
        let video_codec = self.get_string("video-codec").unwrap_or_default();
        let pixel_format = self
            .get_string("video-params/pixelformat")
            .unwrap_or_default();
        let hwdec = self
            .get_string("hwdec-current")
            .unwrap_or_else(|| "none".to_string());
        let rotate = self.get_i64("video-rotate").unwrap_or(0);
        let audio_codec = self.get_string("audio-codec-name").unwrap_or_default();
        let audio_channels = self.get_i64("audio-params/channel-count").unwrap_or(0);
        let channel_layout = self.get_string("audio-params/channels").unwrap_or_default();
        let sample_rate = self.get_i64("audio-params/samplerate").unwrap_or(0);
        let output_driver = self
            .get_string("current-ao")
            .unwrap_or_else(|| "coreaudio".to_string());
        let spdif_mode = self.get_string("audio-spdif").unwrap_or_default();
        let device = self
            .get_string("audio-device")
            .unwrap_or_else(|| "auto".to_string());
        let fps = self.get_double("estimated-vf-fps").unwrap_or(0.0);
        let bitrate_mbps = self.get_double("video-bitrate").unwrap_or(0.0) / 1_000_000.0;
        let dropped_frames = self.get_i64("frame-drop-count").unwrap_or(0);

        if let Ok(mut meta) = self.cached_meta.write() {
            meta.path = path;
            meta.title = title;
            meta.video_width = video_width;
            meta.video_height = video_height;
            meta.video_codec = video_codec;
            meta.pixel_format = pixel_format;
            meta.primaries = primaries;
            meta.gamma = gamma;
            meta.sig_peak = sig_peak;
            meta.hwdec = hwdec;
            meta.is_hdr = is_hdr;
            meta.dv_profile = dv_profile;
            meta.rotate = rotate;
            meta.audio_codec = audio_codec;
            meta.audio_channels = audio_channels;
            meta.channel_layout = channel_layout;
            meta.sample_rate = sample_rate;
            meta.output_driver = output_driver;
            meta.spdif_mode = spdif_mode;
            meta.device = device;
            meta.tracks = tracks;
            meta.chapters = chapters;
            meta.fps = fps;
            meta.bitrate_mbps = bitrate_mbps;
            meta.dropped_frames = dropped_frames;
            meta.last_stats_refresh = Some(Instant::now());
        }

        // Automatically downgrade GL scaler once when 4K/8K content is detected so playback stays fluid.
        let is_high_res = video_width >= 3840 || video_height >= 2160;
        let should_switch_scaler = self
            .cached_meta
            .read()
            .map(|m| m.high_res_scaler_active != is_high_res)
            .unwrap_or(false);
        if should_switch_scaler && self.pic_state.lock().map(|p| !p.eco_mode).unwrap_or(false) {
            if is_high_res {
                let _ = self.set_property_string("scale", "bilinear");
                let _ = self.set_property_string("dscale", "bilinear");
            } else {
                let _ = self.set_property_string("scale", "spline36");
                let _ = self.set_property_string("dscale", "hermite");
            }
            if let Ok(mut meta) = self.cached_meta.write() {
                meta.high_res_scaler_active = is_high_res;
            }
        }
    }

    pub fn snapshot(&self) -> PlaybackTelemetry {
        if self.shutdown.load(Ordering::Acquire) {
            return PlaybackTelemetry::default();
        }

        // Refresh heavy metadata (tracks, chapters, codec params) only when dirty via events.
        if self.metadata_dirty.swap(false, Ordering::AcqRel) {
            self.refresh_cached_metadata();
        } else {
            let needs_stats = self
                .cached_meta
                .read()
                .map(|m| {
                    m.last_stats_refresh
                        .map(|t| t.elapsed() >= Duration::from_secs(1))
                        .unwrap_or(true)
                })
                .unwrap_or(true);
            if needs_stats {
                let fps = self.get_double("estimated-vf-fps").unwrap_or(0.0);
                let bitrate_mbps = self.get_double("video-bitrate").unwrap_or(0.0) / 1_000_000.0;
                let dropped_frames = self.get_i64("frame-drop-count").unwrap_or(0);
                let hwdec = self
                    .get_string("hwdec-current")
                    .unwrap_or_else(|| "none".to_string());
                if let Ok(mut meta) = self.cached_meta.write() {
                    meta.fps = fps;
                    meta.bitrate_mbps = bitrate_mbps;
                    meta.dropped_frames = dropped_frames;
                    meta.hwdec = hwdec;
                    meta.last_stats_refresh = Some(Instant::now());
                }
            }
        }

        // Throttled auto-crop check (at most 2 Hz, and only writes video-crop when bounds change).
        if self.pic_state.lock().map(|p| p.auto_crop).unwrap_or(false) {
            let should_check = self
                .cached_meta
                .read()
                .map(|m| {
                    m.last_crop_check
                        .map(|t| t.elapsed() >= Duration::from_millis(500))
                        .unwrap_or(true)
                })
                .unwrap_or(false);
            if should_check {
                if let Some(meta_json) = self.get_string("vf-metadata/lumencrop") {
                    if let Ok(v) = serde_json::from_str::<serde_json::Value>(&meta_json) {
                        let w = v
                            .get("lavfi.crop.w")
                            .and_then(|x| x.as_str())
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        let h = v
                            .get("lavfi.crop.h")
                            .and_then(|x| x.as_str())
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        let x = v
                            .get("lavfi.crop.x")
                            .and_then(|x| x.as_str())
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        let y = v
                            .get("lavfi.crop.y")
                            .and_then(|x| x.as_str())
                            .and_then(|s| s.parse::<i64>().ok())
                            .unwrap_or(0);
                        let (src_w, src_h, prev_spec) = self
                            .cached_meta
                            .read()
                            .map(|m| (m.video_width, m.video_height, m.last_crop_spec.clone()))
                            .unwrap_or((0, 0, String::new()));
                        if w > 64 && h > 64 && src_w > 0 && src_h > 0 && (w < src_w || h < src_h) {
                            let crop_spec = format!("{w}x{h}+{x}+{y}");
                            if crop_spec != prev_spec {
                                let _ = self.set_property_string("video-crop", &crop_spec);
                                if let Ok(mut m) = self.cached_meta.write() {
                                    m.last_crop_spec = crop_spec;
                                }
                            }
                        }
                    }
                }
                if let Ok(mut m) = self.cached_meta.write() {
                    m.last_crop_check = Some(Instant::now());
                }
            }
        }

        let (maj, min) = sys::api_version_tuple();
        let meta = self
            .cached_meta
            .read()
            .map(|m| m.clone())
            .unwrap_or_default();
        let geom = self
            .geometry_state
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();

        PlaybackTelemetry {
            path: meta.path,
            title: meta.title,
            position: self.get_double("time-pos").unwrap_or(0.0),
            duration: self.get_double("duration").unwrap_or(0.0),
            paused: self.get_flag("pause").unwrap_or(true),
            idle: self.get_flag("core-idle").unwrap_or(true),
            buffering: self.get_flag("paused-for-cache").unwrap_or(false),
            eof: self.get_flag("eof-reached").unwrap_or(false),
            volume: self.get_double("volume").unwrap_or(100.0),
            muted: self.get_flag("mute").unwrap_or(false),
            speed: self.get_double("speed").unwrap_or(1.0),
            audio_delay: self.get_double("audio-delay").unwrap_or(0.0),
            sub_delay: self.get_double("sub-delay").unwrap_or(0.0),
            sub_scale: self.get_double("sub-scale").unwrap_or(1.0),
            cache_duration: self.get_double("demuxer-cache-duration").unwrap_or(0.0),
            ab_loop_a: self.get_double("ab-loop-a"),
            ab_loop_b: self.get_double("ab-loop-b"),
            video: VideoParams {
                width: meta.video_width,
                height: meta.video_height,
                fps: meta.fps,
                codec: meta.video_codec,
                pixel_format: meta.pixel_format,
                primaries: meta.primaries,
                gamma: meta.gamma,
                sig_peak: meta.sig_peak,
                hwdec: meta.hwdec,
                is_hdr: meta.is_hdr,
                dv_profile: meta.dv_profile,
                bitrate_mbps: meta.bitrate_mbps,
                dropped_frames: meta.dropped_frames,
                rotate: meta.rotate,
            },
            audio: AudioParams {
                codec: meta.audio_codec,
                channels: meta.audio_channels,
                channel_layout: meta.channel_layout,
                sample_rate: meta.sample_rate,
                output_driver: meta.output_driver,
                spdif_mode: meta.spdif_mode,
                device: meta.device,
            },
            tracks: meta.tracks,
            chapters: meta.chapters,
            current_sub_id: self.get_i64("sid").unwrap_or(0),
            secondary_sub_id: self.get_i64("secondary-sid").unwrap_or(0),
            current_audio_id: self.get_i64("aid").unwrap_or(0),
            aspect_ratio: geom.aspect_ratio,
            fit_mode: geom.fit_mode,
            video_zoom: geom.video_zoom,
            mpv_api_version: format!("{maj}.{min}"),
            vo_backend: self.vo_backend.clone(),
            gpu_context: self.gpu_context.clone(),
        }
    }

    pub fn raw_handle(&self) -> *mut c_void {
        self.handle.0 as *mut c_void
    }

    pub fn render_api_ptrs() -> RenderApiPtrs {
        RenderApiPtrs {
            create: sys::mpv_render_context_create as *const c_void,
            set_update_callback: sys::mpv_render_context_set_update_callback as *const c_void,
            update: sys::mpv_render_context_update as *const c_void,
            render: sys::mpv_render_context_render as *const c_void,
            report_swap: sys::mpv_render_context_report_swap as *const c_void,
            free_ctx: sys::mpv_render_context_free as *const c_void,
        }
    }

    pub fn set_on_shutdown(&self, hook: impl FnOnce() + Send + 'static) {
        if let Ok(mut slot) = self.on_shutdown.lock() {
            *slot = Some(Box::new(hook));
        }
    }

    pub fn shutdown(&self) {
        if !self.shutdown.swap(true, Ordering::AcqRel) {
            unsafe {
                sys::mpv_wakeup(self.handle.0);
            }
            if let Some(join) = self
                .event_thread
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                let _ = join.join();
            }
            // Free any attached mpv_render_context BEFORE mpv_terminate_destroy.
            if let Some(hook) = self
                .on_shutdown
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .take()
            {
                hook();
            }
            // Wait for any in-flight get/set/command FFI calls to finish before destroying handle.
            let _guard = self.api_lock.write().unwrap_or_else(|e| e.into_inner());
            unsafe {
                sys::mpv_terminate_destroy(self.handle.0);
            }
            info!("libmpv terminated cleanly");
        }
    }
}

impl Drop for MpvPlayer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn get_string_raw(handle: *mut sys::mpv_handle, name: &str) -> Option<String> {
    let c_name = CString::new(name).ok()?;
    let ptr = unsafe { sys::mpv_get_property_string(handle, c_name.as_ptr()) };
    if ptr.is_null() {
        return None;
    }
    let val = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
    unsafe { sys::mpv_free(ptr as *mut c_void) };
    Some(val)
}

fn cstr_lossy(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mpv_headless_init_and_snapshot() {
        let player = MpvPlayer::new(
            MpvConfig {
                wid: None,
                vo: "null".to_string(),
                gpu_context: "auto".to_string(),
                hwdec: "no".to_string(),
                audio_out: "null".to_string(),
                shader_dir: None,
                hrir_dir: None,
            },
            |_| {},
        )
        .expect("headless mpv should initialize");
        let snap = player.snapshot();
        assert!(snap.idle);
        assert!(snap.mpv_api_version.starts_with("2."));
        player.shutdown();
    }

    #[test]
    fn mpv_concurrent_snapshot_and_shutdown_does_not_crash() {
        let player = Arc::new(
            MpvPlayer::new(
                MpvConfig {
                    wid: None,
                    vo: "null".to_string(),
                    gpu_context: "auto".to_string(),
                    hwdec: "no".to_string(),
                    audio_out: "null".to_string(),
                    shader_dir: None,
                    hrir_dir: None,
                },
                |_| {},
            )
            .expect("headless mpv should initialize"),
        );
        let reader = Arc::clone(&player);
        let handle = thread::spawn(move || {
            for _ in 0..50 {
                let _ = reader.snapshot();
            }
        });
        thread::sleep(std::time::Duration::from_millis(5));
        player.shutdown();
        handle.join().expect("reader thread must not panic");
        // Calling snapshot after shutdown must safely return default state.
        assert!(player.snapshot().idle);
    }

    #[test]
    fn seek_state_coalesces_rapid_seeks() {
        let mut s = SeekState::default();
        assert_eq!(
            s.queue(PendingSeek::Relative {
                delta: 5.0,
                exact: false
            }),
            Some(PendingSeek::Relative {
                delta: 5.0,
                exact: false
            })
        );
        // Rapid taps while in-flight accumulate smoothly without flooding mpv.
        assert_eq!(
            s.queue(PendingSeek::Relative {
                delta: 5.0,
                exact: false
            }),
            None
        );
        assert_eq!(
            s.queue(PendingSeek::Relative {
                delta: 10.0,
                exact: false
            }),
            None
        );
        assert_eq!(
            s.complete_and_take_next(),
            Some(PendingSeek::Relative {
                delta: 15.0,
                exact: false
            })
        );
        // Latest absolute seek wins during scrubbing.
        assert_eq!(
            s.queue(PendingSeek::Absolute {
                seconds: 100.0,
                exact: false
            }),
            None
        );
        assert_eq!(
            s.queue(PendingSeek::Absolute {
                seconds: 240.0,
                exact: false
            }),
            None
        );
        assert_eq!(
            s.complete_and_take_next(),
            Some(PendingSeek::Absolute {
                seconds: 240.0,
                exact: false
            })
        );
        assert_eq!(s.complete_and_take_next(), None);
        assert!(!s.in_flight);
    }

    #[test]
    fn audio_filter_chain_handles_spatial_modes_and_passthrough() {
        let repo_hrir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/hrir");
        let mut cfg = EqualizerConfig {
            spatial_mode: "cinema".to_string(),
            spatial_intensity: 0.5,
            spatial_upmix_stereo: true,
            spatial_bass_boost: true,
            voice_boost: true,
            ..Default::default()
        };

        // Stereo input with cinema BRIR upmixes via surround -> headphone + alimiter
        let stereo = build_audio_filter_chain(&cfg, Some(&repo_hrir), 2, false, false);
        assert!(stereo.contains("surround=chl_in=stereo:chl_out=7.1"));
        assert!(stereo.contains("lumen-cinema-16ch-48k.wav"));
        assert!(!stereo.contains("loop=0"), "amovie must never pass loop=0");
        assert!(stereo.contains("headphone=map=FL|FR|FC|LFE|BL|BR|SL|SR"));
        assert!(stereo.contains("gain=13.9"));
        assert!(stereo.contains("lfe=4.0"));
        assert!(stereo.contains("alimiter=limit=0.95:attack=5:release=50:level=disabled"));

        // Default 65% intensity matches bypass loudness (~16 dB Cinema, ~17.5 dB Studio)
        cfg.spatial_intensity = 0.65;
        let cinema_def = build_audio_filter_chain(&cfg, Some(&repo_hrir), 2, false, false);
        assert!(cinema_def.contains("gain=16.0"));
        cfg.spatial_mode = "studio".to_string();
        let studio_def = build_audio_filter_chain(&cfg, Some(&repo_hrir), 2, false, false);
        assert!(studio_def.contains("gain=17.5"));
        cfg.spatial_upmix_stereo = false;
        let studio_direct = build_audio_filter_chain(&cfg, Some(&repo_hrir), 2, false, false);
        assert!(studio_direct.contains("gain=19.0"));
        cfg.spatial_upmix_stereo = true;
        cfg.spatial_mode = "cinema".to_string();
        cfg.spatial_intensity = 0.5;

        // Native 7.1 skips stereo upmix
        let surround = build_audio_filter_chain(&cfg, Some(&repo_hrir), 8, false, false);
        assert!(!surround.contains("surround="));
        assert!(surround.contains("aformat=channel_layouts=7.1[s]"));

        // HDMI bitstream passthrough clears filtergraph completely
        assert!(build_audio_filter_chain(&cfg, Some(&repo_hrir), 8, true, false).is_empty());

        // Built-in speaker bypass drops binaural headphone convolution while keeping EQ/Voice
        let bypassed = build_audio_filter_chain(&cfg, Some(&repo_hrir), 2, false, true);
        assert!(!bypassed.contains("headphone="));
        assert!(bypassed.contains("acompressor="));

        // Explicit speakers_wide mode uses stereo widener + virtualbass
        cfg.spatial_mode = "speakers_wide".to_string();
        let wide = build_audio_filter_chain(&cfg, Some(&repo_hrir), 6, false, true);
        assert!(wide.contains("extrastereo=m=1.35"));
        assert!(wide.contains("virtualbass=cutoff=250:strength=1.5"));

        // Legacy JSON without spatial fields deserializes safely
        let legacy = r#"{"bands":[0,0,0,0,0,0,0,0,0,0],"preset":"Flat","enabled":true,"voice_boost":false,"night_mode":false}"#;
        let parsed: EqualizerConfig = serde_json::from_str(legacy).expect("legacy EQ JSON");
        assert_eq!(parsed.spatial_mode, "off");
        assert!(parsed.spatial_upmix_stereo);
    }

    #[test]
    fn escape_lavfi_path_escapes_special_chars() {
        let p = Path::new("/Applications/My Lumen's App/hrir:v1/a,b.wav");
        let esc = escape_lavfi_path(p);
        assert_eq!(
            esc,
            "/Applications/My\\ Lumen\\'s\\ App/hrir\\:v1/a\\,b.wav"
        );
    }

    #[test]
    fn reload_audio_output_resets_device_to_auto() {
        let player = MpvPlayer::new(
            MpvConfig {
                wid: None,
                shader_dir: None,
                hrir_dir: None,
                vo: "null".to_string(),
                gpu_context: "auto".to_string(),
                hwdec: "no".to_string(),
                audio_out: "null".to_string(),
            },
            |_| {},
        )
        .expect("init headless mpv");
        let _ = player.set_property_string("audio-device", "coreaudio/BuiltInSpeakerDevice");
        player
            .reload_audio_output()
            .expect("ao-reload should succeed");
        assert_eq!(player.get_string("audio-device").as_deref(), Some("auto"));
        player.shutdown();
    }

    #[test]
    fn normalizes_aspect_and_fit_values() {
        assert_eq!(normalize_aspect_ratio("auto"), "no");
        assert_eq!(normalize_aspect_ratio("2.39:1"), "2.39:1");
        assert_eq!(normalize_aspect_ratio("invalid"), "no");
        assert_eq!(normalize_fit_mode("fill"), "fill");
        assert_eq!(normalize_fit_mode("STRETCH"), "stretch");
        assert_eq!(normalize_fit_mode("unknown"), "fit");
    }

    #[test]
    fn mpv_geometry_methods_apply_and_reset() {
        let player = MpvPlayer::new(
            MpvConfig {
                wid: None,
                shader_dir: None,
                hrir_dir: None,
                vo: "null".to_string(),
                gpu_context: "auto".to_string(),
                hwdec: "no".to_string(),
                audio_out: "null".to_string(),
            },
            |_| {},
        )
        .expect("init headless mpv");

        player.set_aspect_ratio("2.39:1").unwrap();
        assert_eq!(player.snapshot().aspect_ratio, "2.39:1");
        assert_eq!(player.snapshot().fit_mode, "fit");

        player.set_fit_mode("fill").unwrap();
        assert_eq!(player.snapshot().fit_mode, "fill");
        assert!((player.get_double("panscan").unwrap_or(0.0) - 1.0).abs() < 0.01);

        player.set_fit_mode("stretch").unwrap();
        assert_eq!(player.get_flag("keepaspect"), Some(false));

        player.set_video_zoom(0.5).unwrap();
        assert!((player.snapshot().video_zoom - 0.5).abs() < 0.01);

        player.reset_video_geometry().unwrap();
        let snap = player.snapshot();
        assert_eq!(snap.aspect_ratio, "no");
        assert_eq!(snap.fit_mode, "fit");
        assert_eq!(snap.video_zoom, 0.0);
        assert_eq!(player.get_flag("keepaspect"), Some(true));
        player.shutdown();
    }
}
