# Player Gestures, Aspect Ratios, Audio Language Selector & Context Menu Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add mouse/trackpad gesture controls, aspect ratio & fit/zoom controls, a quick audio language selector, and a video right-click context menu to Lumen without breaking native `libmpv` rendering, HUD auto-hide, or macOS `WKWebView` compositing.

**Architecture:** All video geometry (`video-aspect-override`, `panscan`, `keepaspect`, `video-zoom`, `video-pan-x`/`video-pan-y`) is owned by `lumen-mpv` with pure validated builders and reset automatically on `loadfile`. Because `LumenVideoView::hitTest:` returns `nil`, 100% of pointer, wheel, WebKit `gesture*`, and `contextmenu` events land directly on the transparent `WKWebView` overlay; new focused Svelte/TypeScript modules (`gestures.ts`, `audioTracks.ts`, `ContextMenu.svelte`, `GestureOverlay.svelte`) consume those events and dispatch existing/new Tauri IPC commands while sharing the same design tokens and track formatters across `FloatingOSC`, `InspectorSheet`, and `CommandPalette`.

**Tech Stack:** Rust (`lumen-mpv` wrapping `libmpv 0.42+`), Tauri v2, Objective-C (`lumen_macos_shim.m` for `WKWebView.allowsMagnification`), Svelte 5 (runes), TypeScript, Tailwind CSS v4, Lucide icons (`@lucide/svelte`).

## Global Constraints

- Do NOT modify `LumenVideoView::hitTest:` (must continue returning `nil` so `WKWebView` owns pointer/menu/gesture events).
- Use `video-aspect-override` (never deprecated `video-aspect`) and keep aspect/fit/zoom ephemeral per loaded file (reset on `load_file`) so overrides never poison the next movie.
- Preserve existing `SeekState` coalescing in `lumen-mpv` — do NOT add synchronous `mpv_command("seek")` calls for drag/scroll seeking.
- Disable native `WKWebView` full-page magnification (`allowsMagnification = NO`) AND listen to WebKit's `gesturestart`/`gesturechange`/`gestureend` events alongside Chromium `wheel` + `ctrlKey` so trackpad pinch zooms the video rather than warping the HUD DOM.
- Keep `chrome-solid` / `chrome` design tokens (`--color-accent: #f2603a`, `--color-ink`, Figtree + SF Mono) — floating glass strictly on HUD/menus/overlays, never on the video canvas.
- Guard all `App.svelte` click/drag handlers with `e.button === 0`, movement deadzone hysteresis, and HUD pin tracking so opening menus/popovers never triggers pause or auto-hide.
- Note: This workspace is currently not initialized as a git repository (`git log` failed). Commit steps are marked optional until `git init` is run.

## Research Findings (Verified Against Codebase & Platform Docs)

| Area | Current State in Repo | Key Finding / Trap Avoided |
|---|---|---|
| Input routing | `lumen_macos_shim.m:441` returns `nil` from `hitTest:` | All mouse, scroll, trackpad gesture, and right-click events already hit `WKWebView` cleanly. No AppKit global mouse monitor needed. |
| Click & fullscreen | `App.svelte` uses `onclick` (220ms pause debounce) and `ondblclick` (fullscreen) on a `fixed inset-0 z-0` div | Adding drag gestures requires pointer capture + movement threshold (`8px`) + `e.button === 0` guard so drags/right-clicks never pause video. |
| Aspect ratio (`mpv 0.42`) | `PictureConfig` only has `rotate` & `auto_crop`; no aspect/fit/zoom API | Use `video-aspect-override` (`no`, `16:9`, `4:3`, etc.), `panscan` (`0.0` fit / `1.0` fill), `keepaspect` (`yes`/`no` stretch), `video-zoom` (log2). Always reset `keepaspect=yes` and `panscan=0` when picking an explicit ratio preset. |
| Trackpad pinch on macOS `WKWebView` | No `gesture*` or `allowsMagnification` config anywhere | macOS `WKWebView` fires non-standard `gesturestart`/`gesturechange`/`gestureend` (`e.scale`), NOT `wheel` + `ctrlKey`. Without `preventDefault()` + `allowsMagnification = NO`, pinching zooms the whole DOM HUD. |
| Audio track metadata | `TrackInfo` lacks `default`, `forced`, `hearing-impaired`, `external-filename`; `FloatingOSC.svelte` has no quick audio track button | `mpv`'s `track-list` emits ISO 639-2/B codes (`fre`, `ger`, `chi`, `dut`, etc.) that JavaScriptCore `Intl.DisplayNames` does not always resolve. Normalize via a small 639-2/B -> 639-1 map before `Intl.DisplayNames`. |
| Resume audio track | `db.save_resume` already stores `current_audio_id` (`commands.rs:58`), but `open_media` only restores `resume_sec` | Bonus low-risk improvement: optionally restore saved `audio_track_id` after `FileLoaded` (kept out of blocking scope or added as a small follow-up). |
| Auto-HUD hiding | `App.svelte` hides HUD after `1800ms` unless `hudPinned \|\| oscPopoverOpen \|\| inspectorTab !== 'none'` | Pass `contextMenuOpen` into the same guard so the HUD never fades out while the user is choosing an option. |

## File Structure

- **Modify:** `src-tauri/crates/lumen-mpv/src/types.rs` — Enrich `TrackInfo` (`default`, `forced`, `hearing_impaired`, `external_filename`), add `FitMode` & geometry fields on `PlaybackTelemetry`.
- **Modify:** `src-tauri/crates/lumen-mpv/src/lib.rs` — Add validated geometry setters (`set_aspect_ratio`, `set_fit_mode`, `set_video_zoom`, `set_video_pan`, `reset_video_geometry`), auto-reset on `load_file`, expose geometry state in `snapshot()`, and add unit tests.
- **Modify:** `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m` — Disable `WKWebView.allowsMagnification` (with `respondsToSelector:` guard).
- **Modify:** `src-tauri/src/commands.rs` & `src-tauri/src/lib.rs` — Register Tauri commands: `set_aspect_ratio`, `set_fit_mode`, `set_video_zoom`, `set_video_pan`, `reset_video_geometry`.
- **Modify:** `src/lib/types.ts` — Mirror `TrackInfo`, `FitMode`, `AspectRatioPreset`, `GestureConfig`, `GestureHudState`, `ContextMenuState`, and `PlaybackTelemetry` fields.
- **Modify:** `src/lib/api.ts` — Add typed wrappers for the 5 new geometry IPC commands.
- **Create:** `src/lib/audioTracks.ts` — Pure ISO 639-2/B -> language name resolver + `formatAudioTrackLabel()` + `formatSubTrackLabel()`.
- **Create:** `src/lib/gestures.ts` — Pure gesture math/config helpers (defaults, `localStorage` load/save, axis lock, wheel-to-delta mapping, pinch scale-to-log2 zoom delta).
- **Create:** `src/components/GestureOverlay.svelte` — Centered, non-interactive `chrome-solid` feedback pill for active gesture adjustments (volume, brightness, seek delta, zoom, speed hold, aspect ratio).
- **Create:** `src/components/ContextMenu.svelte` — Liquid Glass (`chrome-solid`) right-click context menu with nested hover/click submenus, viewport clamping, and keyboard navigation.
- **Modify:** `src/components/Icon.svelte` — Register needed Lucide icons (`languages`, `ratio`, `crop`, `maximize`, `zoom-in`, `hand`, `fast-forward`, `repeat`, `chevron-right` already present).
- **Modify:** `src/components/FloatingOSC.svelte` — Add quick Audio Language selector button + popover using `formatAudioTrackLabel()`, and include popover in `onPopoverOpenChange`.
- **Modify:** `src/components/InspectorSheet.svelte` — Reuse `formatAudioTrackLabel()` for audio tracks list, and add an Aspect Ratio & Fit Mode control block in the `video` tab.
- **Modify:** `src/components/LibraryHub.svelte` — Add Mouse & Trackpad Gestures toggle controls under Settings (alongside Keyboard shortcuts).
- **Modify:** `src/App.svelte` — Wire gesture handlers (`wheel`, `gesturestart`/`gesturechange`/`gestureend`, pointer drag + hold-2x), `GestureOverlay`, `ContextMenu`, `oncontextmenu`, HUD pin guards, hotkey `G` (cycle audio language) & `R` (reset aspect/zoom), and Command Palette actions.

---

### Task 1: Backend Video Geometry (`aspect-ratio`, `fit_mode`, `video-zoom`, `pan`) & `TrackInfo` Enrichment

**Files:**
- Modify: `src-tauri/crates/lumen-mpv/src/types.rs`
- Modify: `src-tauri/crates/lumen-mpv/src/lib.rs`
- Modify: `src-tauri/src/commands.rs`
- Modify: `src-tauri/src/lib.rs`

**Interfaces:**
- Produces (Rust):
  - `MpvPlayer::set_aspect_ratio(&self, ratio: &str) -> Result<(), MpvError>`
  - `MpvPlayer::set_fit_mode(&self, mode: &str) -> Result<(), MpvError>` (`"fit" | "fill" | "stretch"`)
  - `MpvPlayer::set_video_zoom(&self, zoom: f64) -> Result<(), MpvError>` (clamped `-1.0..=2.0`)
  - `MpvPlayer::set_video_pan(&self, pan_x: f64, pan_y: f64) -> Result<(), MpvError>` (clamped `-1.0..=1.0`)
  - `MpvPlayer::reset_video_geometry(&self) -> Result<(), MpvError>`
- Produces (Tauri IPC): `set_aspect_ratio`, `set_fit_mode`, `set_video_zoom`, `set_video_pan`, `reset_video_geometry`
- Produces (Telemetry JSON): `aspect_ratio: string`, `fit_mode: "fit" | "fill" | "stretch"`, `video_zoom: number`, plus optional `default`, `forced`, `hearing-impaired`, `external-filename` on each `TrackInfo`.

- [ ] **Step 1: Add pure geometry normalization helper and failing unit tests in `src-tauri/crates/lumen-mpv/src/lib.rs`**

```rust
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

#[cfg(test)]
mod geometry_tests {
    use super::*;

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
```

- [ ] **Step 2: Run unit tests to confirm failure**

Run: `cargo test -p lumen-mpv geometry_tests`
Expected: FAIL (missing `aspect_ratio`, `fit_mode`, `video_zoom` fields and methods).

- [ ] **Step 3: Enrich `TrackInfo` and `PlaybackTelemetry` in `src-tauri/crates/lumen-mpv/src/types.rs`**

Add to `TrackInfo`:
```rust
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub forced: bool,
    #[serde(rename = "hearing-impaired", default)]
    pub hearing_impaired: bool,
    #[serde(rename = "external-filename", default)]
    pub external_filename: Option<String>,
```

Add to `PlaybackTelemetry` (and initialize in `Default`):
```rust
    pub aspect_ratio: String, // "no" when auto
    pub fit_mode: String,     // "fit" | "fill" | "stretch"
    pub video_zoom: f64,
```
Defaults: `aspect_ratio: "no".to_string()`, `fit_mode: "fit".to_string()`, `video_zoom: 0.0`.

- [ ] **Step 4: Implement `GeometryState` + setters + `load_file` reset in `src-tauri/crates/lumen-mpv/src/lib.rs`**

Add field on `MpvPlayer`:
```rust
    geometry_state: Mutex<GeometryState>,
```
Where:
```rust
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
```

Implement methods:
```rust
    pub fn set_aspect_ratio(&self, ratio: &str) -> Result<(), MpvError> {
        let norm = normalize_aspect_ratio(ratio);
        // Selecting an explicit aspect ratio exits stretch mode cleanly.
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
```
Call `let _ = self.reset_video_geometry();` at the start of `load_file(...)` so per-file overrides never leak to the next video. Populate `aspect_ratio`, `fit_mode`, and `video_zoom` inside `snapshot()` from `self.geometry_state`.

- [ ] **Step 5: Register Tauri IPC commands in `src-tauri/src/commands.rs` and `src-tauri/src/lib.rs`**

```rust
#[tauri::command]
pub fn set_aspect_ratio(state: State<'_, AppState>, ratio: String) -> Result<(), String> {
    state.mpv.set_aspect_ratio(&ratio).map_err(|e| e.to_string())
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
    state.mpv.set_video_pan(pan_x, pan_y).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn reset_video_geometry(state: State<'_, AppState>) -> Result<(), String> {
    state.mpv.reset_video_geometry().map_err(|e| e.to_string())
}
```
Register all five in `tauri::generate_handler![...]` in `src-tauri/src/lib.rs`.

- [ ] **Step 6: Run tests and verify compilation**

Run: `cargo test -p lumen-mpv && cargo check --manifest-path src-tauri/Cargo.toml`
Expected: All `lumen-mpv` unit tests PASS and `src-tauri` checks with zero errors.

---

### Task 2: Disable Native `WKWebView` Full-Page Magnification on macOS

**Files:**
- Modify: `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m`

**Context:** On macOS, `WKWebView.allowsMagnification` defaults to `YES` in some configurations and scales the entire DOM HUD during trackpad pinch. Setting it to `NO` lets JS `gesturestart`/`gesturechange`/`gestureend` cleanly drive `video-zoom` inside `libmpv` without distorting controls.

- [ ] **Step 1: Disable `allowsMagnification` when configuring the `WKWebView`**

Locate where `drawsBackground` is set to `NO` inside `lumen_macos_shim.m` (using `find_wkwebview(...)`), and add:
```objc
if ([webView respondsToSelector:@selector(setAllowsMagnification:)]) {
    [(id)webView setAllowsMagnification:NO];
}
```

- [ ] **Step 2: Verify native crate builds cleanly**

Run: `cargo check -p lumen-macos`
Expected: PASS with zero new warnings.

---

### Task 3: Frontend Types, IPC API, Audio Language Formatter & Gesture Helpers

**Files:**
- Modify: `src/lib/types.ts`
- Modify: `src/lib/api.ts`
- Create: `src/lib/audioTracks.ts`
- Create: `src/lib/gestures.ts`

**Interfaces:**
- Produces (`src/lib/types.ts`):
  - `FitMode = 'fit' | 'fill' | 'stretch'`
  - `AspectRatioPreset = 'no' | '16:9' | '16:10' | '4:3' | '21:9' | '2.35:1' | '2.39:1' | '1.85:1' | '1:1' | '9:16'`
  - `GestureConfig` (`scrollVolumeBrightness: boolean`, `scrollSeek: boolean`, `dragSeekAndLevels: boolean`, `pinchZoom: boolean`, `holdSpeedBoost: boolean`, `invertScrollSeek: boolean`)
  - `GestureHudState` (`{ icon: string; label: string; value: string; progress?: number } | null`)
- Produces (`src/lib/audioTracks.ts`):
  - `resolveLanguageName(code?: string | null): string | null`
  - `formatChannelLayout(channels?: number | null): string`
  - `formatAudioTrackLabel(track: TrackInfo): { primary: string; meta: string; badges: string[] }`
  - `formatSubTrackLabel(track: TrackInfo): { primary: string; meta: string; badges: string[] }`
- Produces (`src/lib/gestures.ts`):
  - `DEFAULT_GESTURE_CONFIG: GestureConfig`
  - `loadGestureConfig(): GestureConfig`
  - `saveGestureConfig(cfg: GestureConfig): void`
  - `ASPECT_RATIO_OPTIONS: { id: AspectRatioPreset; label: string }[]`
  - `FIT_MODE_OPTIONS: { id: FitMode; label: string }[]`
  - `clampZoom(zoom: number): number`
  - `pinchScaleToZoom(startZoom: number, scale: number): number`

- [ ] **Step 1: Update `src/lib/types.ts`**

Add to `TrackInfo`:
```ts
  default?: boolean;
  forced?: boolean;
  'hearing-impaired'?: boolean;
  'external-filename'?: string | null;
```
Add to `PlaybackTelemetry`:
```ts
  aspect_ratio: AspectRatioPreset;
  fit_mode: FitMode;
  video_zoom: number;
```
Add exported types:
```ts
export type FitMode = 'fit' | 'fill' | 'stretch';
export type AspectRatioPreset =
  | 'no'
  | '16:9'
  | '16:10'
  | '4:3'
  | '21:9'
  | '2.35:1'
  | '2.39:1'
  | '1.85:1'
  | '1:1'
  | '9:16';

export interface GestureConfig {
  scrollVolumeBrightness: boolean;
  scrollSeek: boolean;
  dragSeekAndLevels: boolean;
  pinchZoom: boolean;
  holdSpeedBoost: boolean;
  invertScrollSeek: boolean;
}

export interface GestureHudState {
  icon: string;
  label: string;
  value: string;
  progress?: number; // 0..100 for optional subtle bar
}
```

- [ ] **Step 2: Add geometry wrappers to `src/lib/api.ts`**

```ts
export async function setAspectRatio(ratio: AspectRatioPreset): Promise<void> {
  return invoke('set_aspect_ratio', { ratio });
}

export async function setFitMode(mode: FitMode): Promise<void> {
  return invoke('set_fit_mode', { mode });
}

export async function setVideoZoom(zoom: number): Promise<void> {
  return invoke('set_video_zoom', { zoom });
}

export async function setVideoPan(panX: number, panY: number): Promise<void> {
  return invoke('set_video_pan', { panX, panY });
}

export async function resetVideoGeometry(): Promise<void> {
  return invoke('reset_video_geometry');
}
```

- [ ] **Step 3: Create `src/lib/audioTracks.ts`**

Handle ISO 639-2/B bibliographic codes (which MKV files emit and macOS JavaScriptCore `Intl.DisplayNames` may leave raw):
```ts
import type { TrackInfo } from './types';

// MKV/mpv often uses ISO 639-2/B codes; normalize to ISO 639-1 for reliable Intl.DisplayNames output in WKWebView.
const ISO_639_2B_TO_1: Record<string, string> = {
  alb: 'sq', arm: 'hy', baq: 'eu', bur: 'my', chi: 'zh', zho: 'zh',
  cze: 'cs', ces: 'cs', dut: 'nl', nld: 'nl', eng: 'en', fre: 'fr',
  fra: 'fr', geo: 'ka', kat: 'ka', ger: 'de', deu: 'de', gre: 'el',
  ell: 'el', hin: 'hi', ice: 'is', isl: 'is', ita: 'it', jpn: 'ja',
  kor: 'ko', mac: 'mk', mkd: 'mk', mao: 'mi', mri: 'mi', may: 'ms',
  msa: 'ms', per: 'fa', fas: 'fa', pol: 'pl', por: 'pt', rum: 'ro',
  ron: 'ro', rus: 'ru', slo: 'sk', slk: 'sk', spa: 'es', swe: 'sv',
  tam: 'ta', tel: 'te', tha: 'th', tib: 'bo', bod: 'bo', tur: 'tr',
  ukr: 'uk', vie: 'vi', wel: 'cy', cym: 'cy', ara: 'ar', heb: 'he',
  ben: 'bn', pan: 'pa', mar: 'mr', guj: 'gu', mal: 'ml', kan: 'kn',
  urd: 'ur', fin: 'fi', nor: 'no', dan: 'da', hun: 'hu', ind: 'id',
};

const CODEC_LABELS: Record<string, string> = {
  truehd: 'TrueHD',
  eac3: 'DD+',
  ac3: 'DD',
  dts: 'DTS',
  'dts-hd': 'DTS-HD',
  flac: 'FLAC',
  opus: 'Opus',
  aac: 'AAC',
  mp3: 'MP3',
  pcm_s16le: 'PCM',
  pcm_s24le: 'PCM 24',
  subrip: 'SRT',
  ass: 'ASS',
  ssa: 'SSA',
  webvtt: 'VTT',
  hdmv_pgs_subtitle: 'PGS',
  dvd_subtitle: 'VobSub',
};

let displayNames: Intl.DisplayNames | null = null;
function getDisplayNames(): Intl.DisplayNames | null {
  if (displayNames) return displayNames;
  try {
    displayNames = new Intl.DisplayNames(['en'], { type: 'language', fallback: 'none' });
  } catch {
    displayNames = null;
  }
  return displayNames;
}

export function resolveLanguageName(code?: string | null): string | null {
  if (!code) return null;
  const raw = code.trim().toLowerCase();
  if (!raw || raw === 'und' || raw === 'unk') return null;
  const normalized = ISO_639_2B_TO_1[raw] ?? raw;
  const dn = getDisplayNames();
  if (dn) {
    try {
      const name = dn.of(normalized);
      if (name && name.toLowerCase() !== normalized) return name;
    } catch {
      // ignore invalid BCP-47 subtag
    }
  }
  return raw.toUpperCase();
}

export function formatChannelLayout(channels?: number | null): string {
  if (!channels || channels <= 0) return '';
  if (channels === 1) return 'Mono';
  if (channels === 2) return 'Stereo';
  if (channels === 6) return '5.1';
  if (channels === 8) return '7.1';
  return `${channels}ch`;
}

export function formatCodecLabel(codec?: string | null): string {
  if (!codec) return '';
  const key = codec.trim().toLowerCase();
  return CODEC_LABELS[key] ?? key.toUpperCase();
}

export function formatAudioTrackLabel(track: TrackInfo): {
  primary: string;
  meta: string;
  badges: string[];
} {
  const langName = resolveLanguageName(track.lang);
  const title = track.title?.trim() || '';
  const primary =
    langName && title && !title.toLowerCase().includes(langName.toLowerCase())
      ? `${langName} — ${title}`
      : langName || title || `Track ${track.id}`;

  const metaParts = [
    formatChannelLayout(track['demux-channel-count']),
    formatCodecLabel(track.codec),
  ].filter(Boolean);

  const badges: string[] = [];
  if (track.default) badges.push('Default');
  if (track.forced) badges.push('Forced');
  if (track['hearing-impaired']) badges.push('HI');
  if (track.external) badges.push('Ext');

  return { primary, meta: metaParts.join(' · '), badges };
}

export function formatSubTrackLabel(track: TrackInfo): {
  primary: string;
  meta: string;
  badges: string[];
} {
  const langName = resolveLanguageName(track.lang);
  const title = track.title?.trim() || '';
  const primary =
    langName && title && !title.toLowerCase().includes(langName.toLowerCase())
      ? `${langName} — ${title}`
      : langName || title || `Subtitle ${track.id}`;

  const meta = formatCodecLabel(track.codec);
  const badges: string[] = [];
  if (track.default) badges.push('Default');
  if (track.forced) badges.push('Forced');
  if (track['hearing-impaired']) badges.push('SDH');
  if (track.external) badges.push('Ext');

  return { primary, meta, badges };
}
```

- [ ] **Step 4: Create `src/lib/gestures.ts`**

```ts
import type { AspectRatioPreset, FitMode, GestureConfig } from './types';

const STORAGE_KEY = 'lumen.gestureConfig';

export const DEFAULT_GESTURE_CONFIG: GestureConfig = {
  scrollVolumeBrightness: true,
  scrollSeek: true,
  dragSeekAndLevels: true,
  pinchZoom: true,
  holdSpeedBoost: true,
  invertScrollSeek: false,
};

export function loadGestureConfig(): GestureConfig {
  if (typeof localStorage === 'undefined') return { ...DEFAULT_GESTURE_CONFIG };
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { ...DEFAULT_GESTURE_CONFIG };
    const parsed = JSON.parse(raw) as Partial<GestureConfig>;
    return { ...DEFAULT_GESTURE_CONFIG, ...parsed };
  } catch {
    return { ...DEFAULT_GESTURE_CONFIG };
  }
}

export function saveGestureConfig(cfg: GestureConfig): void {
  if (typeof localStorage === 'undefined') return;
  localStorage.setItem(STORAGE_KEY, JSON.stringify(cfg));
}

export const ASPECT_RATIO_OPTIONS: { id: AspectRatioPreset; label: string }[] = [
  { id: 'no', label: 'Auto (Source)' },
  { id: '16:9', label: '16:9' },
  { id: '16:10', label: '16:10' },
  { id: '4:3', label: '4:3' },
  { id: '21:9', label: '21:9' },
  { id: '2.35:1', label: '2.35:1' },
  { id: '2.39:1', label: '2.39:1' },
  { id: '1.85:1', label: '1.85:1' },
  { id: '1:1', label: '1:1' },
  { id: '9:16', label: '9:16' },
];

export const FIT_MODE_OPTIONS: { id: FitMode; label: string }[] = [
  { id: 'fit', label: 'Fit' },
  { id: 'fill', label: 'Fill (Crop)' },
  { id: 'stretch', label: 'Stretch' },
];

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) return 0;
  return Math.max(-1.0, Math.min(2.0, zoom));
}

export function pinchScaleToZoom(startZoom: number, scale: number): number {
  if (!Number.isFinite(scale) || scale <= 0) return clampZoom(startZoom);
  // libmpv video-zoom is logarithmic base-2: zoom + 1 doubles rendered size.
  return clampZoom(startZoom + Math.log2(scale));
}

export function zoomDisplayLabel(zoom: number): string {
  return `${Math.pow(2, zoom).toFixed(2)}×`;
}
```

- [ ] **Step 5: Run TypeScript check**

Run: `pnpm check`
Expected: PASS (once Task 4 updates `defaultTelemetry` in `App.svelte` or after Task 6).

---

### Task 4: Add Icons & Create `GestureOverlay.svelte` and `ContextMenu.svelte`

**Files:**
- Modify: `src/components/Icon.svelte`
- Create: `src/components/GestureOverlay.svelte`
- Create: `src/components/ContextMenu.svelte`

- [ ] **Step 1: Add missing Lucide icon mappings to `src/components/Icon.svelte`**

Import and register in `ICONS`: `languages` (`Languages`), `ratio` (`Ratio`), `crop` (`Crop`), `zoom-in` (`ZoomIn`), `fast-forward` (`FastForward`), `sun` (`Sun`), `folder-open` (`FolderOpen`), `repeat` (`Repeat`), `hand` (`Hand`).

- [ ] **Step 2: Create `src/components/GestureOverlay.svelte`**

Centered non-blocking pill with optional thin accent bar, rendered only while a gesture is active:
```svelte
<script lang="ts">
  import Icon from './Icon.svelte';
  import type { GestureHudState } from '../lib/types';

  interface Props {
    state: GestureHudState;
  }

  let { state }: Props = $props();
</script>

{#if state}
  <div class="pointer-events-none fixed left-1/2 top-1/2 z-[65] -translate-x-1/2 -translate-y-1/2">
    <div class="chrome-solid flex min-w-[144px] flex-col items-center gap-2 rounded-2xl px-5 py-3.5 text-center">
      <Icon name={state.icon} size={20} class="text-accent" />
      <div class="text-[11.5px] font-medium text-ink-3">{state.label}</div>
      <div class="font-mono-tech text-[16px] font-semibold text-ink">{state.value}</div>
      {#if typeof state.progress === 'number'}
        <div class="h-1 w-28 overflow-hidden rounded-full bg-white/15">
          <div
            class="h-full rounded-full bg-accent transition-[width] duration-75"
            style={`width: ${Math.max(0, Math.min(100, state.progress))}%`}
          ></div>
        </div>
      {/if}
    </div>
  </div>
{/if}
```

- [ ] **Step 3: Create `src/components/ContextMenu.svelte`**

Supports nested submenus (auto-flipping left when near the right viewport edge), live checkmarks, shortcut hints, keyboard navigation (`ArrowDown`/`ArrowUp`/`ArrowRight`/`ArrowLeft`/`Enter`/`Escape`), and safe clamping inside `window.innerWidth`/`window.innerHeight`. Each item has shape:
```ts
export interface ContextMenuItem {
  id: string;
  label?: string;
  meta?: string;
  icon?: string;
  shortcut?: string;
  checked?: boolean;
  disabled?: boolean;
  separator?: boolean;
  children?: ContextMenuItem[];
  action?: () => void;
}
```
Render root menu in `chrome-solid` (`z-[72]`, `min-w-[228px]`, `rounded-xl p-1`), measure with `bind:offsetWidth` / `bind:offsetHeight` to clamp `{x, y}` inside a `8px` viewport margin, open submenus on hover or click, close on outside `pointerdown`, `window` blur, resize, or `Escape`.

---

### Task 5: Quick Audio Language Selector in `FloatingOSC.svelte` & Aspect Ratio Block in `InspectorSheet.svelte`

**Files:**
- Modify: `src/components/FloatingOSC.svelte`
- Modify: `src/components/InspectorSheet.svelte`

- [ ] **Step 1: Add Audio Language button + popover to `FloatingOSC.svelte`**

- Add `let showAudioPopover = $state(false);`
- Include `showAudioPopover` in `popoverOpen = showSpeedPopover || showVolumePopover || showAudioPopover` and reset it inside the `!visible` and `closePopoversSignal` `$effect` blocks and `toggleTab(...)`.
- Derive `audioTracks = $derived(telemetry.tracks.filter((t) => t.type === 'audio'))`.
- Render a compact `languages` icon button next to the `subtitles` button (always visible when `!compact`, disabled if `audioTracks.length === 0`), with title `"Audio language (G)"`.
- Popover (`chrome-solid`, `w-64 max-h-72 overflow-y-auto rounded-xl p-1`): header label `"Audio language"`, then each track formatted via `formatAudioTrackLabel(tr)` showing primary language name, codec/channel `meta`, badges (`Default`/`Forced`/`HI`/`Ext`), and an accent checkmark when `tr.selected`. Clicking calls `api.setAudioTrack(tr.id)`, closes popover, and calls `onToast(...)`.

- [ ] **Step 2: Reuse `formatAudioTrackLabel` and add Aspect Ratio / Fit / Zoom controls in `InspectorSheet.svelte`**

- In `tab === 'audio'` tracks section, replace raw `tr.title || tr.lang` with `formatAudioTrackLabel(tr)` (displaying channel layout + codec + badges + checkmark).
- In `tab === 'subtitles'` tracks section, replace raw labels with `formatSubTrackLabel(tr)`.
- In `tab === 'video'`, add an **"Aspect ratio & fit"** section right above A–B loop:
  - Segmented control for `FIT_MODE_OPTIONS` (`Fit`, `Fill (Crop)`, `Stretch`) calling `api.setFitMode(...)`.
  - Compact wrap grid for `ASPECT_RATIO_OPTIONS` (`Auto`, `16:9`, `16:10`, `4:3`, `21:9`, `2.35:1`, `2.39:1`, `1.85:1`, `1:1`, `9:16`) calling `api.setAspectRatio(...)`.
  - Zoom slider (`-1.0` to `2.0`, step `0.05`) displaying `zoomDisplayLabel(telemetry.video_zoom)` + `Reset` button calling `api.resetVideoGeometry()`.

---

### Task 6: Wire Gestures, Context Menu, Shortcuts & Settings into `App.svelte` and `LibraryHub.svelte`

**Files:**
- Modify: `src/App.svelte`
- Modify: `src/components/LibraryHub.svelte`

- [ ] **Step 1: Add gesture & context menu state in `src/App.svelte`**

- Update `defaultTelemetry` with `aspect_ratio: 'no'`, `fit_mode: 'fit'`, `video_zoom: 0`.
- Add reactive state: `gestureConfig = $state<GestureConfig>(loadGestureConfig())`, `gestureHud = $state<GestureHudState>(null)`, `contextMenu = $state<{ x: number; y: number } | null>(null)`.
- Update `scheduleHudHide()` and the HUD `$effect` to treat `Boolean(contextMenu)` as pinned.
- Add `showGestureHud(next: GestureHudState, ttlMs = 750)` helper that clears/replaces the previous auto-hide timer.

- [ ] **Step 2: Implement mouse & trackpad gesture handlers on the video canvas (`fixed inset-0 z-0`)**

1. **Wheel / Two-finger trackpad scroll** (`onwheel` with `{ passive: false }` registered via `addEventListener` so `preventDefault()` works reliably in WebKit):
   - Ignore when `showHub`, `!hasActiveMedia`, `inspectorTab !== 'none'`, `paletteOpen`, `urlModalOpen`, or `contextMenu` is open.
   - If `e.ctrlKey && gestureConfig.pinchZoom`: zoom by `-e.deltaY * 0.004` via `api.setVideoZoom(...)`.
   - Else determine dominant axis (`Math.abs(e.deltaX) > Math.abs(e.deltaY) * 1.25`).
   - Horizontal axis (`gestureConfig.scrollSeek`): accumulate delta, seek relative (`±delta`, throttled every 120ms to cooperate with `SeekState`), respecting `invertScrollSeek`. Show `GestureOverlay` with `"Seek"` and signed offset.
   - Vertical axis (`gestureConfig.scrollVolumeBrightness`):
     - Left half (`e.clientX < window.innerWidth * 0.5`): adjust `picture.brightness` (`-50..+50`, throttled 50ms) and show `GestureOverlay` with `sun` icon.
     - Right half: adjust `volume` (`0..400`, throttled 50ms) and show `GestureOverlay` with `volume` icon.
2. **WebKit Pinch-to-Zoom** (`gesturestart`, `gesturechange`, `gestureend` with `{ passive: false }`):
   - On `gesturestart`: capture `pinchStartZoom = telemetry.video_zoom`, call `e.preventDefault()`.
   - On `gesturechange`: compute `next = pinchScaleToZoom(pinchStartZoom, e.scale)`, throttle IPC `api.setVideoZoom(next)` every 40ms, show `GestureOverlay` with `zoom-in` icon and `zoomDisplayLabel(next)`.
3. **Pointer click / double-click / drag / press-and-hold 2×**:
   - On `pointerdown`: ignore `e.button !== 0`. Record start `{x, y, time, vol, brightness}`. Start a `450ms` hold timer (if `gestureConfig.holdSpeedBoost`): if no drag occurred, store `savedSpeed = telemetry.speed`, call `api.setSpeed(2.0)`, show `GestureOverlay` (`fast-forward`, `"Speed"`, `"2.0×"`).
   - On `pointermove`: if movement exceeds `8px`, cancel hold timer and lock drag axis (`horizontal` -> seek, `vertical` left -> brightness, `vertical` right -> volume). Mark `didDrag = true` so `pointerup` suppresses click-to-pause.
   - On `pointerup` / `pointercancel`: cancel hold timer; if hold-boost was active, restore `savedSpeed`; if `!didDrag`, trigger the existing 220ms click-to-pause debounce.

- [ ] **Step 3: Wire right-click `ContextMenu.svelte` on the video canvas**

Add `oncontextmenu={(e) => { e.preventDefault(); closePopoversSignal++; contextMenu = { x: e.clientX, y: e.clientY }; bumpHud(); }}`.

Build `contextMenuItems` reactively with:
- Play / Pause (`Space`)
- Mute / Unmute (`M`)
- Seek `-10s`, Seek `+10s`, Step Back, Step Forward
- Separator
- **Audio Language ▸** (all audio tracks via `formatAudioTrackLabel`, live checkmark; disabled `"No audio tracks"` placeholder if empty)
- **Subtitles ▸** (Off + all sub tracks via `formatSubTrackLabel` + `"Load external file…"`)
- **Aspect Ratio ▸** (`ASPECT_RATIO_OPTIONS` + separator + `FIT_MODE_OPTIONS` + separator + `Reset Zoom & Ratio`)
- **Playback Speed ▸** (`0.5×`, `0.75×`, `1×`, `1.25×`, `1.5×`, `2×`, `3×`)
- **A–B Loop ▸** (`Set A`, `Set B`, `Clear`)
- Separator
- Save Frame (`S`), Mini-Player (`⌘⇧P`), Full Screen (`F`)
- Separator
- Open Inspector (`Signal path`, `Audio & EQ`, `Video & shaders`), Open File (`⌘O`), Open Stream URL (`⌘U`)

- [ ] **Step 4: Add hotkeys & Command Palette actions in `App.svelte`**

- `G` (no modifiers): cycle to the next audio track using `formatAudioTrackLabel` and toast `"Audio: <name>"`.
- `R` (no modifiers): reset aspect ratio, fit mode, and zoom via `api.resetVideoGeometry()`.
- Add Command Palette actions for common aspect ratios (`Auto`, `16:9`, `4:3`, `21:9`, `2.39:1`, `Fill`, `Stretch`, `Reset Geometry`) and `Cycle Audio Language`.

- [ ] **Step 5: Add Mouse & Trackpad Gestures section to `LibraryHub.svelte` Settings tab**

Pass `gestureConfig` and `onGestureConfigChange` props from `App.svelte` to `LibraryHub.svelte`, and render clean switch rows (matching existing `.switch` styling):
- Two-finger scroll volume & brightness (left brightness / right volume)
- Two-finger horizontal scroll seeking
- Click-and-drag gestures on video
- Trackpad pinch-to-zoom
- Press-and-hold video for temporary 2× speed
- Invert horizontal scroll seek direction

---

### Task 7: Verification & Manual QA Gate

- [ ] **Step 1: Automated checks**

Run:
```bash
cargo test -p lumen-mpv
cargo check --manifest-path src-tauri/Cargo.toml
pnpm check
pnpm build
```
Expected: All Rust tests pass, zero TypeScript/Svelte errors, clean Vite production build.

- [ ] **Step 2: Manual macOS verification checklist**

1. **Aspect Ratios & Fit:** Open a 16:9 video -> switch to `4:3`, `21:9`, `2.39:1`, `Fill (Crop)`, `Stretch`, `Auto`. Open a second file -> confirm geometry resets to `Auto` / `Fit` / `1.00×`.
2. **Audio Language Selector:** Open a multi-audio MKV (e.g., `eng`/`jpn`/`fre`/`hin`) -> confirm `FloatingOSC` audio popover and `InspectorSheet` display readable names (not raw `fre`/`ger`), channel layout, codec, and badges. Press `G` to cycle.
3. **Mouse & Trackpad Gestures:**
   - Scroll vertically on left half -> brightness adjusts + overlay pill updates.
   - Scroll vertically on right half -> volume adjusts (0–400%) + overlay pill updates.
   - Scroll horizontally -> smooth seek without stuttering or fighting `SeekState`.
   - Trackpad pinch -> video zooms smoothly (`video-zoom`) while HUD text/buttons stay crisp at 1× scale (no whole-page WebKit magnification).
   - Drag past `8px` -> adjusts level/seek and does NOT pause on release; short click still pauses; double-click still toggles fullscreen.
   - Press & hold left mouse button > `450ms` -> temporary `2.0×`, reverts to previous speed on release.
4. **Right-Click Context Menu:**
   - Right-click center, bottom-right corner, and top-right corner -> menu + submenus clamp/flip cleanly inside viewport.
   - Right-click never triggers pause/play or drag gestures.
   - HUD stays visible while context menu is open.
   - `Escape` closes context menu first (does NOT exit fullscreen).
