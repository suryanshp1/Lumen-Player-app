use serde::{Deserialize, Serialize};
use std::ffi::{CStr, CString};
use std::os::raw::{c_char, c_int, c_void};

#[repr(C)]
#[derive(Copy, Clone)]
pub struct MpvRenderApi {
    pub create: *const c_void,
    pub set_update_callback: *const c_void,
    pub update: *const c_void,
    pub render: *const c_void,
    pub report_swap: *const c_void,
    pub free_ctx: *const c_void,
}

#[cfg(target_os = "macos")]
extern "C" {
    fn lumen_attach_metal_surface(
        ns_window_ptr: *mut c_void,
        use_child_overlay_fallback: c_int,
    ) -> i64;
    fn lumen_attach_mpv_renderer(
        video_view_ptr: i64,
        mpv_handle: *mut c_void,
        api: *const MpvRenderApi,
    ) -> c_int;
    fn lumen_detach_mpv_renderer(video_view_ptr: i64);
    fn lumen_set_pip_mode(ns_window_ptr: *mut c_void, enabled: c_int);
    fn lumen_set_fullscreen_callback(cb: Option<extern "C" fn(c_int)>);
    fn lumen_is_fullscreen(ns_window_ptr: *mut c_void) -> c_int;
    fn lumen_set_fullscreen(ns_window_ptr: *mut c_void, enabled: c_int) -> c_int;
    fn lumen_set_cursor_hidden(ns_window_ptr: *mut c_void, hidden: c_int);
    fn lumen_vt_hw_decode_supported(fourcc: u32) -> c_int;
    fn lumen_macos_version(major: *mut c_int, minor: *mut c_int, patch: *mut c_int);
    fn lumen_has_native_liquid_glass() -> c_int;
    fn lumen_display_refresh_rate() -> f64;
    fn lumen_probe_coreaudio_json(out_buf: *mut c_char, buf_len: c_int) -> c_int;
    fn lumen_vision_ocr_file(image_path: *const c_char) -> *mut c_char;
    fn lumen_keychain_set(account: *const c_char, secret: *const c_char) -> c_int;
    fn lumen_keychain_get(account: *const c_char) -> *mut c_char;
    fn lumen_keychain_delete(account: *const c_char) -> c_int;
    fn lumen_set_display_sleep_prevented(enabled: c_int) -> c_int;
    fn lumen_set_audio_route_changed_callback(cb: Option<extern "C" fn()>);
    fn lumen_set_media_command_callback(cb: Option<extern "C" fn(c_int, f64)>);
    fn lumen_update_now_playing(
        title: *const c_char,
        duration: f64,
        position: f64,
        rate: f64,
        paused: c_int,
    );
    fn lumen_free_string(ptr: *mut c_char);
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareCapabilities {
    pub os_version: String,
    pub native_liquid_glass: bool,
    pub display_refresh_hz: f64,
    pub vt_h264: bool,
    pub vt_hevc: bool,
    pub vt_av1: bool,
    pub vt_vp9: bool,
    pub vt_prores: bool,
    pub audio_device_name: String,
    pub audio_device_uid: String,
    pub bitstream_cac3: bool,
    pub bitstream_eac3_joc: bool,
    pub bitstream_truehd_mat: bool,
    pub recommended_audio_fourcc: String,
    pub unified_memory_gb: u64,
    pub max_recommended_ai_tier: String,
}

#[derive(Debug, Clone, Deserialize)]
struct RawAudioProbe {
    name: String,
    uid: String,
    cac3: bool,
    cc_plus_3: bool,
    cd_plus_3: bool,
    cec3: bool,
    mtc_plus: bool,
    mtct: bool,
}

/// Abstract surface host trait (per PRD §8.2 risk mitigation for future macOS changes).
///
/// # Safety
/// Callers must pass a valid live `NSWindow*` pointer obtained on the host platform.
pub trait SurfaceHost {
    /// # Safety
    /// `ns_window_ptr` must be a valid live `NSWindow*` (or null).
    unsafe fn attach(&self, ns_window_ptr: *mut c_void, fallback_mode: bool) -> Option<i64>;
    /// # Safety
    /// `ns_window_ptr` must be a valid live `NSWindow*` (or null).
    unsafe fn set_pip_mode(&self, ns_window_ptr: *mut c_void, enabled: bool);
}

pub struct MacOsSurfaceHost;

impl SurfaceHost for MacOsSurfaceHost {
    unsafe fn attach(&self, ns_window_ptr: *mut c_void, fallback_mode: bool) -> Option<i64> {
        #[cfg(target_os = "macos")]
        {
            let ptr = lumen_attach_metal_surface(ns_window_ptr, if fallback_mode { 1 } else { 0 });
            if ptr != 0 {
                return Some(ptr);
            }
        }
        let _ = (ns_window_ptr, fallback_mode);
        None
    }

    unsafe fn set_pip_mode(&self, ns_window_ptr: *mut c_void, enabled: bool) {
        #[cfg(target_os = "macos")]
        {
            lumen_set_pip_mode(ns_window_ptr, if enabled { 1 } else { 0 });
        }
        let _ = (ns_window_ptr, enabled);
    }
}

/// Registers a native macOS callback invoked whenever AppKit enters or exits fullscreen.
pub fn set_fullscreen_callback(cb: Option<extern "C" fn(c_int)>) {
    #[cfg(target_os = "macos")]
    unsafe {
        lumen_set_fullscreen_callback(cb);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cb;
    }
}

/// Queries whether the given `NSWindow*` is currently in native macOS fullscreen.
///
/// # Safety
/// `ns_window_ptr` must be a valid live `NSWindow*` (or null).
pub unsafe fn is_native_fullscreen(ns_window_ptr: *mut c_void) -> bool {
    #[cfg(target_os = "macos")]
    {
        lumen_is_fullscreen(ns_window_ptr) != 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = ns_window_ptr;
        false
    }
}

/// Sets native macOS fullscreen asynchronously on the main queue with transition guards.
///
/// # Safety
/// `ns_window_ptr` must be a valid live `NSWindow*` (or null).
pub unsafe fn set_native_fullscreen(ns_window_ptr: *mut c_void, enabled: bool) -> bool {
    #[cfg(target_os = "macos")]
    {
        lumen_set_fullscreen(ns_window_ptr, if enabled { 1 } else { 0 }) != 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (ns_window_ptr, enabled);
        false
    }
}

/// Hides or restores the mouse cursor using AppKit's reference-count-free
/// `[NSCursor setHiddenUntilMouseMoves:]` API.
///
/// # Safety
/// `ns_window_ptr` must be a valid live `NSWindow*` (or null).
pub unsafe fn set_native_cursor_hidden(ns_window_ptr: *mut c_void, hidden: bool) {
    #[cfg(target_os = "macos")]
    {
        lumen_set_cursor_hidden(ns_window_ptr, if hidden { 1 } else { 0 });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (ns_window_ptr, hidden);
    }
}

/// Attaches a native `CAOpenGLLayer` `mpv_render_context` to the `LumenVideoView`.
///
/// # Safety
/// `video_view_ptr` must be a live `LumenVideoView` pointer returned by `SurfaceHost::attach`,
/// and `mpv_handle` must be an initialized `mpv_handle*` configured with `vo=libmpv`.
pub unsafe fn attach_mpv_renderer(
    video_view_ptr: i64,
    mpv_handle: *mut c_void,
    api: MpvRenderApi,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let rc = lumen_attach_mpv_renderer(video_view_ptr, mpv_handle, &api);
        if rc >= 0 {
            Ok(())
        } else {
            Err(format!("mpv_render_context_create failed with code {rc}"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (video_view_ptr, mpv_handle, api);
        Err("macOS renderer unavailable".to_string())
    }
}

/// Detaches and frees the `mpv_render_context` attached to `video_view_ptr`.
/// Must be called before `mpv_terminate_destroy`.
pub fn detach_mpv_renderer(video_view_ptr: i64) {
    #[cfg(target_os = "macos")]
    unsafe {
        lumen_detach_mpv_renderer(video_view_ptr);
    }
    let _ = video_view_ptr;
}

pub fn detect_capabilities() -> HardwareCapabilities {
    let unified_memory_gb = query_memory_gb();
    let max_recommended_ai_tier = if unified_memory_gb >= 16 {
        "whisper-large-v3 + Qwen 2.5 3B".to_string()
    } else {
        "whisper-small (466 MB max on 8 GB Macs)".to_string()
    };

    #[cfg(target_os = "macos")]
    {
        let mut maj = 0;
        let mut min = 0;
        let mut patch = 0;
        unsafe { lumen_macos_version(&mut maj, &mut min, &mut patch) };
        let native_liquid_glass = unsafe { lumen_has_native_liquid_glass() } != 0;
        let display_refresh_hz = unsafe { lumen_display_refresh_rate() };

        // Standard CoreMedia VideoCodecType FourCCs
        let vt_h264 = unsafe { lumen_vt_hw_decode_supported(u32::from_be_bytes(*b"avc1")) } != 0;
        let vt_hevc = unsafe { lumen_vt_hw_decode_supported(u32::from_be_bytes(*b"hvc1")) } != 0;
        let vt_av1 = unsafe { lumen_vt_hw_decode_supported(u32::from_be_bytes(*b"av01")) } != 0;
        let vt_vp9 = unsafe { lumen_vt_hw_decode_supported(u32::from_be_bytes(*b"vp09")) } != 0;
        let vt_prores = unsafe { lumen_vt_hw_decode_supported(u32::from_be_bytes(*b"apcn")) } != 0;

        let mut buf = vec![0u8; 2048];
        let written = unsafe {
            lumen_probe_coreaudio_json(buf.as_mut_ptr() as *mut c_char, buf.len() as c_int)
        };
        let audio: RawAudioProbe = if written > 0 {
            let s = String::from_utf8_lossy(&buf[..(written as usize).min(buf.len())]);
            serde_json::from_str(&s).unwrap_or_else(|_| default_audio_probe())
        } else {
            default_audio_probe()
        };

        let bitstream_eac3_joc = audio.cc_plus_3 || audio.cd_plus_3;
        let bitstream_truehd_mat = audio.mtc_plus || audio.mtct;
        let recommended_audio_fourcc = if audio.mtc_plus {
            "mtc+ (768 kHz TrueHD MAT)".to_string()
        } else if audio.mtct {
            "mtct (768 kHz TrueHD MAT)".to_string()
        } else if audio.cc_plus_3 {
            "cc+3 (192 kHz E-AC-3 JOC)".to_string()
        } else if audio.cd_plus_3 {
            "cd+3 (192 kHz E-AC-3 JOC)".to_string()
        } else if audio.cec3 {
            "cec3 (DD+)".to_string()
        } else if audio.cac3 {
            "cac3 (48 kHz AC-3/DTS)".to_string()
        } else {
            "LPCM (Safe Fallback)".to_string()
        };

        HardwareCapabilities {
            os_version: format!("macOS {maj}.{min}.{patch}"),
            native_liquid_glass,
            display_refresh_hz,
            vt_h264,
            vt_hevc,
            vt_av1,
            vt_vp9,
            vt_prores,
            audio_device_name: audio.name,
            audio_device_uid: audio.uid,
            bitstream_cac3: audio.cac3,
            bitstream_eac3_joc,
            bitstream_truehd_mat,
            recommended_audio_fourcc,
            unified_memory_gb,
            max_recommended_ai_tier,
        }
    }

    #[cfg(not(target_os = "macos"))]
    {
        HardwareCapabilities {
            os_version: "Non-macOS".to_string(),
            native_liquid_glass: false,
            display_refresh_hz: 60.0,
            vt_h264: false,
            vt_hevc: false,
            vt_av1: false,
            vt_vp9: false,
            vt_prores: false,
            audio_device_name: "Default".to_string(),
            audio_device_uid: "default".to_string(),
            bitstream_cac3: false,
            bitstream_eac3_joc: false,
            bitstream_truehd_mat: false,
            recommended_audio_fourcc: "LPCM".to_string(),
            unified_memory_gb,
            max_recommended_ai_tier,
        }
    }
}

pub fn run_vision_ocr(image_path: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        let Ok(c_path) = CString::new(image_path) else {
            return String::new();
        };
        let ptr = unsafe { lumen_vision_ocr_file(c_path.as_ptr()) };
        if ptr.is_null() {
            return String::new();
        }
        let text = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { lumen_free_string(ptr) };
        text
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = image_path;
        String::new()
    }
}

pub fn keychain_set(account: &str, secret: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let c_acct = CString::new(account).map_err(|_| "invalid keychain account".to_string())?;
        let c_sec = CString::new(secret).map_err(|_| "invalid secret value".to_string())?;
        let rc = unsafe { lumen_keychain_set(c_acct.as_ptr(), c_sec.as_ptr()) };
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("macOS Keychain write failed (OSStatus {rc})"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (account, secret);
        Err("Keychain unavailable on non-macOS".to_string())
    }
}

pub fn keychain_get(account: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let c_acct = CString::new(account).ok()?;
        let ptr = unsafe { lumen_keychain_get(c_acct.as_ptr()) };
        if ptr.is_null() {
            return None;
        }
        let val = unsafe { CStr::from_ptr(ptr).to_string_lossy().into_owned() };
        unsafe { lumen_free_string(ptr) };
        Some(val)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = account;
        None
    }
}

pub fn keychain_delete(account: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let c_acct = CString::new(account).map_err(|_| "invalid keychain account".to_string())?;
        let rc = unsafe { lumen_keychain_delete(c_acct.as_ptr()) };
        if rc == 0 {
            Ok(())
        } else {
            Err(format!("macOS Keychain delete failed (OSStatus {rc})"))
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = account;
        Ok(())
    }
}

/// Acquires or releases macOS `kIOPMAssertionTypePreventUserIdleDisplaySleep`.
pub fn set_display_sleep_prevented(enabled: bool) {
    #[cfg(target_os = "macos")]
    unsafe {
        let _ = lumen_set_display_sleep_prevented(if enabled { 1 } else { 0 });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = enabled;
    }
}

/// Registers a callback invoked when the default CoreAudio output device changes
/// (e.g., headphones unplugged or HDMI AVR disconnected).
pub fn set_audio_route_changed_callback(cb: Option<extern "C" fn()>) {
    #[cfg(target_os = "macos")]
    unsafe {
        lumen_set_audio_route_changed_callback(cb);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cb;
    }
}

/// Registers a callback invoked for macOS hardware media keys and Control Center commands.
/// Action codes: 0 = togglePlayPause, 1 = play, 2 = pause, 3 = nextTrack,
/// 4 = previousTrack, 5 = changePlaybackPosition (`value` = target seconds).
pub fn set_media_command_callback(cb: Option<extern "C" fn(c_int, f64)>) {
    #[cfg(target_os = "macos")]
    unsafe {
        lumen_set_media_command_callback(cb);
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = cb;
    }
}

/// Updates macOS Control Center Now Playing metadata asynchronously on the main queue.
/// Passing an empty `title` or `duration <= 0.0` clears Now Playing and sets state to Stopped.
pub fn update_now_playing(title: &str, duration: f64, position: f64, rate: f64, paused: bool) {
    #[cfg(target_os = "macos")]
    {
        let c_title = CString::new(title).unwrap_or_default();
        unsafe {
            lumen_update_now_playing(
                c_title.as_ptr(),
                duration,
                position,
                rate,
                if paused { 1 } else { 0 },
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (title, duration, position, rate, paused);
    }
}

fn default_audio_probe() -> RawAudioProbe {
    RawAudioProbe {
        name: "Default Output".to_string(),
        uid: "default".to_string(),
        cac3: false,
        cc_plus_3: false,
        cd_plus_3: false,
        cec3: false,
        mtc_plus: false,
        mtct: false,
    }
}

fn query_memory_gb() -> u64 {
    #[cfg(target_os = "macos")]
    {
        let output = std::process::Command::new("sysctl")
            .args(["-n", "hw.memsize"])
            .output()
            .ok();
        if let Some(out) = output {
            if let Ok(bytes) = String::from_utf8_lossy(&out.stdout).trim().parse::<u64>() {
                return (bytes / (1024 * 1024 * 1024)).max(1);
            }
        }
    }
    8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probes_real_macos_capabilities() {
        let caps = detect_capabilities();
        assert!(caps.os_version.starts_with("macOS "));
        assert!(caps.unified_memory_gb >= 1);
        assert!(caps.display_refresh_hz >= 30.0);
        assert!(caps.vt_hevc);
    }
}
