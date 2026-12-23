# Lumen Remaining PRD Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close every remaining gap between the current Lumen codebase and [PRD.md](../../../PRD.md) across five independently shippable tracks: (1) v0.9 Beta Release Blockers & Compliance, (2) Metal/HDR/CoreAudio & Liquid Glass Rendering Pipeline, (3) Multi-Protocol Casting & NAS Browsing, (4) Library Metadata, Sync, Playlists & Disc UX, and (5) v1.5 On-Device AI, Pro Tools & Extensibility.

**Architecture:** Keep the existing Rust workspace (`lumen-mpv-sys`, `lumen-mpv`, `lumen-macos`, `lumen-core`, and Tauri shell `src-tauri`) and Svelte 5 + Tailwind CSS v4 frontend intact. Because the remaining PRD items span five decoupled subsystems, **Track 1** contains bite-sized TDD tasks ready to execute immediately, and **Tracks 2–5** lock in exact file boundaries, crates, interfaces, hardware prerequisites, and exit gates so each track ships as its own focused PR/plan without risking regressions to working local playback.

**Tech Stack:** Rust 1.82+ (bump to `1.90+` when adopting crates that require it), Tauri v2, `objc2` / Objective-C AppKit shim (`lumen_macos_shim.m`), `libmpv` 0.42+ (`gpu-next` + `libplacebo` + `libdovi` + MoltenVK), `axum`, `rusqlite` (WAL + FTS5), Svelte 5 (runes), TypeScript, Tailwind CSS v4.

## Global Constraints

- **License:** Strict GPLv3 (`GPL-3.0-or-later`). Include source build scripts, pinned commit SHAs, and patches (including CoreAudio bitstream patch) in the repository and About view.
- **Zero Unauthorized Trademarks (PRD §7.2):** Never display `"Dolby Vision"`, `"Dolby Atmos"`, `"Atmos"`, `"DTS"`, or `"DTS-HD"` in UI copy/badges. Use factual technical descriptors (`DV P5`, `DV P7`, `DV P8`, `TrueHD JOC`, `E-AC-3 JOC`, `DCA`, `DCA-HD`).
- **Zero Secrets in SQLite (SEC-01):** All server tokens, API keys, and Trakt OAuth tokens stay strictly in macOS Keychain (`Security.framework`, `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly`).
- **Tokenized LAN-Only Casting (SEC-02):** All `axum` routes reject non-RFC1918/loopback IPs, require session/stream tokens, omit `Access-Control-Allow-Origin: *` on media routes, and cap HTTP 200 `Content-Length < 2³¹` when `?legacy=1` is requested.
- **OS Target & Distribution:** macOS `14.0+` (ARM64 primary, Intel x86_64 secondary). Direct notarized `.dmg` + Homebrew Cask + Ed25519 `tauri-plugin-updater`. Mac App Store explicitly excluded.
- **Least-Privilege Capabilities:** Keep `src-tauri/capabilities/*.json` scoped per window label; forbid `fs:allow-all` and unrestricted `shell:allow-execute`.
- **Design Tokens:** Restrict glass (`.chrome` / `NSGlassEffectView`) strictly to floating controls over video. Keep Library, History, and content surfaces flat graphite (`bg-ground`, `bg-surface`, `bg-raised`, `text-accent`).
- **Cloud-Stub Safety (LIB-06):** Any file-existence/metadata check in indexers or watchers must inspect `SF_DATALESS` (`0x4000_0000`) via `symlink_metadata()` before opening files.
- **Repo note:** Check `git status` before running commit steps; initialize git (`git init`) if this workspace is still untracked.

## Scope & Dependency Overview

| Track | Target Milestone | PRD IDs Covered | Independent Deliverable | External / Hardware Prerequisites |
| --- | --- | --- | --- | --- |
| **Track 1** | v0.9 Beta Blockers | `§7.2`, `SYS-05`, `SYS-02`, `SEC-03`, `VID-02` (UI), `AUD-01` (copy) | Trademark-clean UI, Finder Open-With/double-click, macOS Now Playing + media keys, real child-window fallback, updater + SBOM/SHA256 CI | Optional Ed25519 keypair + Apple Developer ID cert for signed release |
| **Track 2** | Phase 0→1 Exit Gate | `§3.1`, `§3.2`, `§3.3`, `§4.1`, `VID-02`, `AUD-01`, `VID-06` | `CAMetalLayer` + `vo=gpu-next`/MoltenVK/EDR, CoreAudio Atmos `.patch`, native `NSGlassEffectView`, Metal Ambient Mode, shader presets, `CADisplayLink` 120 Hz | MacBook Pro XDR + HDMI 2.1 eARC AVR for live verification; pinned `mpv`/`libplacebo`/`libdovi`/`FFmpeg` build |
| **Track 3** | v1.0 Networking & Cast | `CAST-01`, `CAST-02`, `CAST-03`, `CAST-04` (browse), `LIB-02` | DLNA AVTransport (`rupnp`), Chromecast (`mdns-sd` + CastV2), AirPlay 2 HLS transmux, SMB/WebDAV/SFTP/FTP browser, phone-remote library browse | Physical Apple TV, Chromecast, and Samsung/LG DLNA TVs on LAN |
| **Track 4** | v1.0 Library & UX | `LIB-01` (watch/TMDB), `LIB-04` (IntroDB/Trakt), `EXT-01`, `EXT-02`, `EXT-05`, `VID-05` | Live folder watcher, NFO + TMDB posters, TheIntroDB + Trakt sync, M3U/STRM + shuffle/repeat/up-next, disc menu UI, config import, browser ext | TMDB API key & Trakt OAuth app client ID (user-supplied) |
| **Track 5** | v1.5 AI & Cinema Pro | `SUB-04`, `SUB-05`, `SUB-06`, `VID-07`, `AUD-05`, `EXT-04` | `whisper-rs` offline SRT + model manager, `llama-cpp-2` translation, MKV font check + Anki/dict export, GIF/WebP/JXL/contact sheet, `AVSampleBufferAudioRenderer`, Lua/WASM plugins | 16 GB+ Apple Silicon Mac for large Whisper/LLM benchmarks |

---

## File Structure

### Track 1 (Immediate Execution)
- Modify: `src/components/InspectorSheet.svelte` — Remove trademarked terms (`Dolby Vision`, `Atmos`), clarify `Spatial` output mode copy so it does not misstate AirPods head tracking while `AVSampleBufferAudioRenderer` is unbuilt.
- Modify: `src/lib/audioTracks.ts` — Replace `DTS` / `DTS-HD` codec display labels with factual `DCA` / `DCA-HD`.
- Modify: `src-tauri/tauri.conf.json` — Add `bundle.fileAssociations` (`CFBundleDocumentTypes` for MKV, MP4, M4V, MOV, AVI, WebM, FLV, WMV, TS, M2TS, RMVB, OGV, VOB, ISO) and updater endpoint/pubkey config.
- Modify: `src-tauri/crates/lumen-macos/build.rs` — Link `MediaPlayer` framework.
- Modify: `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m` — Implement `MPNowPlayingInfoCenter` + `MPRemoteCommandCenter` (`SYS-02`) and true child overlay `NSWindow` fallback (`§8.2`).
- Modify: `src-tauri/crates/lumen-macos/src/lib.rs` — Expose `update_now_playing(...)` and `set_media_command_callback(...)`.
- Modify: `src-tauri/src/lib.rs` & `src-tauri/src/commands.rs` — Wire Now Playing updates, hardware media keys, `tauri::RunEvent::Opened` file-open forwarding to frontend, and `tauri-plugin-updater` initialization.
- Modify: `src-tauri/Cargo.toml` & `src-tauri/capabilities/default.json` & `package.json` — Add `tauri-plugin-updater` dependency and capability (`updater:default`).
- Modify: `.github/workflows/release-macos.yml` — Add SHA256 checksum manifest + SPDX/Cargo SBOM generation for `Lumen.app` dylibs and `.dmg`.
- Create: `packaging/homebrew/lumen.rb` — Homebrew Cask template (`brew install --cask lumen`).
- Test: `src-tauri/crates/lumen-macos/src/lib.rs` (unit test) + `pnpm check` + `pnpm build` + `cargo test --workspace`.

### Tracks 2–5 (Dedicated Follow-Up Plans)
- Track 2: `scripts/build-libmpv-macos.sh`, `scripts/patches/coreaudio-atmos-fourcc.patch`, `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m`, `src-tauri/crates/lumen-macos/src/renderer_metal.m` (new), `src-tauri/crates/lumen-mpv/src/lib.rs`, `src/app.css`, `assets/shaders/*`.
- Track 3: `src-tauri/crates/lumen-core/src/dlna.rs` (new), `src-tauri/crates/lumen-core/src/chromecast.rs` (new), `src-tauri/crates/lumen-core/src/hls_transmux.rs` (new), `src-tauri/crates/lumen-core/src/nas.rs` (new), `src-tauri/crates/lumen-core/src/cast_server.rs`, `src/components/InspectorSheet.svelte`, `src/components/LibraryHub.svelte`.
- Track 4: `src-tauri/crates/lumen-core/src/watcher.rs` (new), `src-tauri/crates/lumen-core/src/metadata.rs` (new), `src-tauri/crates/lumen-core/src/trakt.rs` (new), `src-tauri/crates/lumen-core/src/playlists.rs` (new), `src-tauri/crates/lumen-core/src/config_import.rs` (new), `extensions/browser/` (new).
- Track 5: `src-tauri/crates/lumen-ai/` (new crate), `src-tauri/crates/lumen-core/src/export.rs` (new), `src-tauri/crates/lumen-macos/src/spatial_audio.m` (new), `src-tauri/crates/lumen-plugins/` (new crate).

---

## Track 1: Release Blockers, Compliance & macOS System Integration

### Task 1: Trademark Policy Cleanup & Honest Audio Mode Copy (`§7.2`)

**Files:**
- Modify: `src/components/InspectorSheet.svelte:374-382`, `src/components/InspectorSheet.svelte:585-589`, `src/components/InspectorSheet.svelte:694-696`
- Modify: `src/lib/audioTracks.ts:19-25`

**Interfaces:**
- Consumes: `telemetry.video.dv_profile`, `telemetry.audio.codec`
- Produces: Factual codec/stream descriptors compliant with PRD §7.2 (`DV P5/7/8`, `TrueHD JOC`, `DCA`, `DCA-HD`).

- [ ] **Step 1: Verify existing trademark occurrences**

Run: `grep -rnE "Dolby|Atmos|\bDTS\b|DTS-HD" src/`
Expected: Matches only in `src/components/InspectorSheet.svelte` (lines 377, 587, 695) and `src/lib/audioTracks.ts` (lines 22–23).

- [ ] **Step 2: Update `src/components/InspectorSheet.svelte` labels**

Replace the three strings in `src/components/InspectorSheet.svelte`:

```svelte
              {telemetry.video.dv_profile
                ? `DV P${telemetry.video.dv_profile}`
                : telemetry.video.is_hdr
                  ? `HDR (${telemetry.video.gamma.toUpperCase()})`
                  : 'SDR BT.709'}
```

```svelte
          {#if passthrough}
            <p class="text-[11.5px] text-ink-3">
              Paused while Bitstream passthrough is active so compressed audio reaches your receiver untouched.
            </p>
```

```svelte
          <p class="text-[11px] text-ink-3">
            Use AVFoundation for native macOS output, Bitstream for HDMI eARC receivers.
          </p>
```

- [ ] **Step 3: Update `src/lib/audioTracks.ts` codec labels**

Replace lines 22–23:

```ts
  dts: 'DCA',
  'dts-hd': 'DCA-HD',
```

- [ ] **Step 4: Verify zero remaining trademark strings and type-check**

Run: `grep -rnE "Dolby|Atmos|\bDTS\b|DTS-HD" src/ || echo "CLEAN" && pnpm check`
Expected: `CLEAN` and `svelte-check` exits `0` with 0 errors.

- [ ] **Step 5: Commit**

```bash
git add src/components/InspectorSheet.svelte src/lib/audioTracks.ts
git commit -m "chore(compliance): replace branded codec trademarks with factual descriptors"
```

---

### Task 2: Finder File Associations & Open-File Launch Handling (`SYS-05`)

**Files:**
- Modify: `src-tauri/tauri.conf.json:37-61`
- Modify: `src-tauri/src/lib.rs:315-340`
- Modify: `src/App.svelte` (listen to `lumen://open-files`)

**Interfaces:**
- Produces: Tauri event `lumen://open-files` with payload `string[]` (validated local paths passed from Finder double-click or "Open With").

- [ ] **Step 1: Add `fileAssociations` to `src-tauri/tauri.conf.json`**

Inside `"bundle"`, add:

```json
    "fileAssociations": [
      {
        "ext": ["mkv", "mp4", "m4v", "mov", "avi", "webm", "flv", "wmv", "ts", "m2ts", "rmvb", "ogv", "vob", "iso"],
        "name": "Lumen Video File",
        "role": "Viewer",
        "mimeType": "video/x-matroska"
      }
    ],
```

- [ ] **Step 2: Forward macOS `RunEvent::Opened` URLs in `src-tauri/src/lib.rs`**

Replace `.run(tauri::generate_context!())` with `.build(tauri::generate_context!()).expect(...).run(...)`:

```rust
        .build(tauri::generate_context!())
        .expect("error while building Lumen")
        .run(|app_handle, event| {
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = event {
                let paths: Vec<String> = urls
                    .into_iter()
                    .filter_map(|u| u.to_file_path().ok())
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                if !paths.is_empty() {
                    let _ = app_handle.emit("lumen://open-files", paths);
                }
            }
            let _ = (&app_handle, &event);
        });
```

- [ ] **Step 3: Handle `lumen://open-files` in `src/App.svelte`**

Inside the existing Tauri listener setup in `onMount` in `src/App.svelte`:

```ts
      listen<string[]>('lumen://open-files', async (event) => {
        const incoming = event.payload ?? [];
        const subFiles = incoming.filter(isSubtitlePath);
        const mediaFile = incoming.find((p) => !isSubtitlePath(p));
        if (mediaFile) {
          await openMedia(mediaFile);
          for (const sub of subFiles) {
            await api.addSubtitleFile(sub).catch(() => {});
          }
        } else if (subFiles.length > 0 && hasActiveMedia) {
          for (const sub of subFiles) {
            await api.addSubtitleFile(sub).catch(() => {});
          }
          showToast(`Loaded ${subFiles.length} subtitle${subFiles.length > 1 ? 's' : ''}`);
        }
      }).then((fn) => unlisteners.push(fn));
```

- [ ] **Step 4: Build & verify schema + `Info.plist` generation**

Run: `cargo check --manifest-path src-tauri/Cargo.toml && pnpm check`
Expected: Both exit `0`. After `pnpm tauri build --bundles app`, confirm `plutil -p src-tauri/target/release/bundle/macos/Lumen.app/Contents/Info.plist | grep -A 5 CFBundleDocumentTypes` shows all 14 extensions.

- [ ] **Step 5: Commit**

```bash
git add src-tauri/tauri.conf.json src-tauri/src/lib.rs src/App.svelte
git commit -m "feat(macos): register video file associations and Finder open-with handler"
```

---

### Task 3: Now Playing Metadata & Hardware Media Keys (`SYS-02`)

**Files:**
- Modify: `src-tauri/crates/lumen-macos/build.rs`
- Modify: `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m`
- Modify: `src-tauri/crates/lumen-macos/src/lib.rs`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/src/commands.rs`

**Interfaces:**
- Produces (`lumen_macos`):
  - `pub fn set_media_command_callback(cb: Option<extern "C" fn(c_int, f64)>)` (`0=toggle`, `1=play`, `2=pause`, `3=next`, `4=prev`, `5=seek_abs`)
  - `pub fn update_now_playing(title: &str, duration: f64, position: f64, rate: f64, paused: bool)`

- [ ] **Step 1: Link `MediaPlayer` in `src-tauri/crates/lumen-macos/build.rs`**

Add `"MediaPlayer"` to the framework list in `build.rs`.

- [ ] **Step 2: Add `MPNowPlayingInfoCenter` and `MPRemoteCommandCenter` in `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m`**

```objc
#import <MediaPlayer/MediaPlayer.h>

typedef void (*lumen_media_cmd_cb)(int action, double value);
static lumen_media_cmd_cb g_media_cmd_cb = NULL;
static BOOL g_remote_cmds_installed = NO;

void lumen_set_media_command_callback(lumen_media_cmd_cb cb) {
    g_media_cmd_cb = cb;
    if (!cb || g_remote_cmds_installed) return;
    g_remote_cmds_installed = YES;

    dispatch_async(dispatch_get_main_queue(), ^{
        MPRemoteCommandCenter *cc = [MPRemoteCommandCenter sharedCommandCenter];
        [cc.togglePlayPauseCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
            (void)e;
            if (g_media_cmd_cb) g_media_cmd_cb(0, 0.0);
            return MPRemoteCommandHandlerStatusSuccess;
        }];
        [cc.playCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
            (void)e;
            if (g_media_cmd_cb) g_media_cmd_cb(1, 0.0);
            return MPRemoteCommandHandlerStatusSuccess;
        }];
        [cc.pauseCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
            (void)e;
            if (g_media_cmd_cb) g_media_cmd_cb(2, 0.0);
            return MPRemoteCommandHandlerStatusSuccess;
        }];
        [cc.nextTrackCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
            (void)e;
            if (g_media_cmd_cb) g_media_cmd_cb(3, 0.0);
            return MPRemoteCommandHandlerStatusSuccess;
        }];
        [cc.previousTrackCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
            (void)e;
            if (g_media_cmd_cb) g_media_cmd_cb(4, 0.0);
            return MPRemoteCommandHandlerStatusSuccess;
        }];
        [cc.changePlaybackPositionCommand addTargetWithHandler:^MPRemoteCommandHandlerStatus(MPRemoteCommandEvent *e) {
            MPChangePlaybackPositionCommandEvent *pe = (MPChangePlaybackPositionCommandEvent *)e;
            if (g_media_cmd_cb) g_media_cmd_cb(5, pe.positionTime);
            return MPRemoteCommandHandlerStatusSuccess;
        }];
    });
}

void lumen_update_now_playing(const char *title, double duration, double position, double rate, int paused) {
    NSString *nsTitle = title ? [NSString stringWithUTF8String:title] : @"";
    dispatch_async(dispatch_get_main_queue(), ^{
        MPNowPlayingInfoCenter *center = [MPNowPlayingInfoCenter defaultCenter];
        if (!nsTitle || nsTitle.length == 0 || duration <= 0.0) {
            center.nowPlayingInfo = nil;
            center.playbackState = MPNowPlayingPlaybackStateStopped;
            return;
        }
        center.nowPlayingInfo = @{
            MPMediaItemPropertyTitle: nsTitle,
            MPMediaItemPropertyPlaybackDuration: @(duration),
            MPNowPlayingInfoPropertyElapsedPlaybackTime: @(position),
            MPNowPlayingInfoPropertyPlaybackRate: @(paused ? 0.0 : rate),
        };
        center.playbackState = paused ? MPNowPlayingPlaybackStatePaused : MPNowPlayingPlaybackStatePlaying;
    });
}
```

- [ ] **Step 3: Wrap functions in `src-tauri/crates/lumen-macos/src/lib.rs`**

Add `extern "C"` declarations for `lumen_set_media_command_callback` and `lumen_update_now_playing`, plus safe wrappers `set_media_command_callback` and `update_now_playing` (with `#[cfg(not(target_os = "macos"))]` no-op branches).

- [ ] **Step 4: Register callback in `src-tauri/src/lib.rs` and push updates in `subscribe_telemetry` (`src-tauri/src/commands.rs`)**

In `src-tauri/src/lib.rs`, register `on_media_command(action: c_int, value: f64)` dispatching off the main thread to `state.mpv` (`toggle_pause`, `set_paused`, `seek_absolute`) and playlist next/prev. In `subscribe_telemetry` (in `src-tauri/src/commands.rs`), call `update_now_playing` only when `(title, paused, duration.round(), (position / 2.0).round())` changes so it never spams AppKit at 15 Hz. Clear it on `CloseRequested` and `shutdown_cleanly`.

- [ ] **Step 5: Verify compilation and tests**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --workspace`
Expected: All existing + compilation checks pass on macOS.

- [ ] **Step 6: Manual verification**

Launch Lumen, play a local video, press Mac keyboard Play/Pause/Next/Prev and check macOS Control Center Now Playing card updates title, duration, elapsed time, and scrubber.

- [ ] **Step 7: Commit**

```bash
git add src-tauri/crates/lumen-macos/ src-tauri/src/lib.rs src-tauri/src/commands.rs
git commit -m "feat(macos): integrate MPNowPlayingInfoCenter and hardware media keys"
```

---

### Task 4: Real Child-`NSWindow` Overlay Fallback (`§8.2`)

**Files:**
- Modify: `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m` (`lumen_attach_metal_surface`)

**Context:** Currently `use_child_overlay_fallback != 0` only calls `[contentView addSubview:videoView positioned:NSWindowBelow relativeTo:nil]` inside the *same* `NSWindow`, which does not avoid WebKit's private `drawsBackground` KVC key if a future macOS update removes it.

- [ ] **Step 1: Add synchronized overlay child window when `use_child_overlay_fallback != 0`**

In `lumen_attach_metal_surface`:
  - Keep the existing `drawsBackground = NO` sibling-view path as default when `use_child_overlay_fallback == 0`.
  - When `use_child_overlay_fallback != 0`, host `LumenVideoView` inside a borderless, non-activating opaque child `NSWindow` positioned directly *below* the transparent UI window via `[parent addChildWindow:videoWin ordered:NSWindowBelow]`, keeping its frame synced to `contentView.window.convertRectToScreen:contentView.bounds` inside `LumenWindowObserver` (`NSWindowDidResizeNotification`, `NSWindowDidMoveNotification`, `NSWindowDidEnterFullScreenNotification`, `NSWindowDidExitFullScreenNotification`).
  - Expose runtime toggle env var `LUMEN_SURFACE_FALLBACK=1` in `src-tauri/src/lib.rs` so QA can verify both paths without rebuilding.

- [ ] **Step 2: Smoke-test both surface modes**

Run: `LUMEN_SURFACE_FALLBACK=0 cargo run --manifest-path src-tauri/Cargo.toml` and `LUMEN_SURFACE_FALLBACK=1 cargo run --manifest-path src-tauri/Cargo.toml`
Expected: Video renders cleanly behind transparent HUD with intact pointer hit-testing and resize sync in both modes.

- [ ] **Step 3: Commit**

```bash
git add src-tauri/crates/lumen-macos/src/lumen_macos_shim.m src-tauri/src/lib.rs
git commit -m "feat(macos): implement child-NSWindow surface fallback for future macOS safety"
```

---

### Task 5: Auto-Updater, SBOM, SHA256 Manifest & Homebrew Cask (`SEC-03`)

**Files:**
- Modify: `src-tauri/Cargo.toml`
- Modify: `src-tauri/src/lib.rs`
- Modify: `src-tauri/tauri.conf.json`
- Modify: `src-tauri/capabilities/default.json`
- Modify: `package.json`
- Modify: `.github/workflows/release-macos.yml`
- Create: `packaging/homebrew/lumen.rb`

**Prerequisites:** Generate offline Ed25519 signing keys via `pnpm tauri signer generate -w ~/.tauri/lumen.key` (commit only the **public** key in `tauri.conf.json`; store private key in GitHub Secrets `TAURI_SIGNING_PRIVATE_KEY`).

- [ ] **Step 1: Add `tauri-plugin-updater`**

Run: `pnpm add @tauri-apps/plugin-updater && cargo add --manifest-path src-tauri/Cargo.toml tauri-plugin-updater@2`
Register `.plugin(tauri_plugin_updater::Builder::new().build())` in `src-tauri/src/lib.rs` and add `"updater:default"` to `src-tauri/capabilities/default.json`.

- [ ] **Step 2: Configure `plugins.updater` in `src-tauri/tauri.conf.json`**

Add `"plugins": { "updater": { "pubkey": "<ED25519_PUBKEY>", "endpoints": ["https://github.com/<ORG>/lumen/releases/latest/download/latest.json"] } }` (replace `<ORG>` and `<ED25519_PUBKEY>` before tagging release).

- [ ] **Step 3: Emit SHA256 manifest and Cargo/dylib SBOM in `.github/workflows/release-macos.yml`**

Append step after DMG build:

```yaml
      - name: Generate SHA256 manifest and SBOM
        run: |
          OUT_DIR="src-tauri/target/aarch64-apple-darwin/release/bundle"
          DMG=$(find "$OUT_DIR/dmg" -name "*.dmg" | head -n 1)
          shasum -a 256 "$DMG" > "$OUT_DIR/dmg/SHA256SUMS.txt"
          find "$OUT_DIR/macos/Lumen.app/Contents/Frameworks" -name "*.dylib" -exec shasum -a 256 {} + > "$OUT_DIR/dmg/DYLIB-SHA256SUMS.txt"
          cargo metadata --manifest-path src-tauri/Cargo.toml --format-version 1 --locked > "$OUT_DIR/dmg/cargo-sbom.json"
```

Upload `SHA256SUMS.txt`, `DYLIB-SHA256SUMS.txt`, and `cargo-sbom.json` alongside the DMG artifact.

- [ ] **Step 4: Add `packaging/homebrew/lumen.rb` cask template**

```ruby
cask "lumen" do
  version "1.0.0"
  sha256 :no_check # Replace with release SHA256SUMS.txt digest on tag publish

  url "https://github.com/<ORG>/lumen/releases/download/v#{version}/Lumen_#{version}_aarch64.dmg"
  name "Lumen"
  desc "Free GPLv3 HDR video player for macOS powered by libmpv and Rust"
  homepage "https://github.com/<ORG>/lumen"

  depends_on macos: ">= :sonoma"
  depends_on arch: :arm64

  app "Lumen.app"

  zap trash: [
    "~/Library/Application Support/Lumen",
    "~/Library/Caches/org.lumenplayer.desktop",
  ]
end
```

- [ ] **Step 5: Verify build & CI**

Run: `cargo test --manifest-path src-tauri/Cargo.toml --workspace && pnpm check && pnpm build`
Expected: All pass.

- [ ] **Step 6: Commit**

```bash
git add src-tauri/ package.json pnpm-lock.yaml .github/workflows/release-macos.yml packaging/
git commit -m "build(release): wire tauri-plugin-updater, SBOM/checksums, and Homebrew cask"
```

---

## Track 2: Rendering Pipeline, CoreAudio Atmos Patch & Native Liquid Glass (Phase 0→1 Gate)

Execute as a dedicated follow-up plan (`docs/superpowers/plans/2026-12-XX-metal-gpu-next-pipeline.md`).

### Task 6: Reproducible Pinned `libmpv` 0.42+ Build Pipeline (`§3.2`, `§8.2`)
- **Files:** `scripts/build-libmpv-macos.sh`, `scripts/patches/coreaudio-atmos-fourcc.patch` (new)
- **Deliverables:**
  - Pin exact SHAs for `FFmpeg`, `libdovi`, `libplacebo` (`>= 7.387.0`), `MoltenVK`, and `mpv` (`>= v0.42.0` + upstream `gpu-next` `vo_libmpv` commits).
  - Script stages 1–4 in `scripts/build-libmpv-macos.sh` (currently only echoed under `DRY_RUN=1`) so `DRY_RUN=0` builds a full relocatable prefix under `build/dist-arm64`.
  - Add `scripts/patches/coreaudio-atmos-fourcc.patch` implementing runtime `kAudioStreamPropertyAvailablePhysicalFormats` cascade (`'cc+3' -> 'cd+3' -> 'cec3'`, `'mtc+' -> 'mtct'`, fallback to LPCM) in `ao_coreaudio_exclusive.c`, plus expose `--audio-spdif=dsd` DoP option for external DACs (`AUD-01`).
- **Exit Gate:** `DRY_RUN=0 ./scripts/build-libmpv-macos.sh` exits `0`; `otool -L` confirms `libplacebo`, `libdovi`, `libbluray`, `libdvdnav`, and `MoltenVK`; AVR lights up `TrueHD` / `E-AC-3 JOC` over HDMI 2.1 eARC (or degrades cleanly to LPCM).

### Task 7: `CAMetalLayer` + `vo=gpu-next` / MoltenVK + `CADisplayLink` (`§3.1`, `§9.1`, `VID-02`)
- **Files:** `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m`, `src-tauri/crates/lumen-macos/src/renderer_metal.m` (new), `src-tauri/crates/lumen-mpv/src/lib.rs`, `src-tauri/Cargo.toml`
- **Deliverables:**
  - Put renderer selection behind a `SurfaceBackend` enum (`MetalGpuNext` | `OpenGLLegacy`) so `CAOpenGLLayer` remains an instant fallback via `LUMEN_RENDERER=gl`.
  - Host `CAMetalLayer` driven by `NSView.displayLink(target:selector:)` (24/48/60/120 Hz ProMotion cadence) with `video-sync=display-resample` and `gpu-context=macvk`.
  - Evaluate and integrate `tauri-plugin-macos-fps` to unlock 120 Hz `WKWebView` HUD transitions only while controls are visible.
- **Exit Gate:** Color-bar / PQ ramp confirms macOS EDR luminance signaling on XDR display; DV P5, P7 (EL), and P8 render without green/purple tint; 0 dropped frames over 30 min 4K60 10-bit HEVC; `powermetrics` within +15% of QuickTime; 2× Retina resize/hit-testing passes.

### Task 8: Native macOS 26/27 Liquid Glass & GPU Ambient Mode (`§4.1`, `VID-06`)
- **Files:** `src-tauri/crates/lumen-macos/src/lumen_macos_shim.m`, `src/app.css`, `assets/shaders/`, `src-tauri/crates/lumen-mpv/src/lib.rs`
- **Deliverables:**
  - Replace CSS-only `.chrome` blur on macOS 26+ with `NSGlassEffectView` / WebKit `-apple-visual-effect` (falling back to `NSVisualEffectView` on macOS 14–15) while preserving `prefers-reduced-transparency` and `prefers-reduced-motion`.
  - Replace static `.ambient-halo` CSS `box-shadow` with a lightweight Metal compute shader sampling video frame borders (luminance + chroma) at ~15–30 Hz with auto-disable on battery.
  - Bundle GPL-compatible upscaler shader presets (`Anime4K`, `FSRCNNX`, `SSimSuperRes`, `KrigBilateral`) alongside existing `lumen-crisp`/`lumen-anime-crisp`/`lumen-film-grain`.
- **Exit Gate:** Visual check confirms dynamic border-color ambient glow and crisp WCAG AA contrast on glass controls across dark/bright scenes.

---

## Track 3: Multi-Protocol Casting & Direct NAS Browsing (v1.0 Parity)

Execute as a dedicated follow-up plan (`docs/superpowers/plans/2026-12-XX-casting-and-nas.md`).

### Task 9: DLNA / UPnP AVTransport Playback Control (`CAST-03`)
- **Files:** `src-tauri/crates/lumen-core/Cargo.toml` (add `rupnp`), `src-tauri/crates/lumen-core/src/dlna.rs` (new), `src-tauri/src/commands.rs`, `src/components/InspectorSheet.svelte`, `src/components/LibraryHub.svelte`
- **Deliverables:** Add `cast_to_dlna(device_location, profile_id)` and `dlna_control(action)` IPC commands invoking UPnP `AVTransport` (`SetAVTransportURI`, `Play`, `Pause`, `Seek`, `Stop`) pointing to `CastServerHandle::media_stream_url()` or `legacy_media_stream_url()` based on `cast_profiles.json`.
- **Exit Gate:** Clicking a discovered Samsung/LG/generic DLNA TV starts playback, seeks, and stops reliably; `legacy=1` enforces `Content-Length < 2³¹`.

### Task 10: Chromecast (`mdns-sd` + CastV2) & AirPlay 2 HLS Transmux (`CAST-01`, `CAST-02`)
- **Files:** `src-tauri/crates/lumen-core/src/chromecast.rs` (new), `src-tauri/crates/lumen-core/src/hls_transmux.rs` (new), `src-tauri/crates/lumen-core/src/discovery.rs`, `src-tauri/crates/lumen-core/src/cast_server.rs`
- **Deliverables:**
  - Add `mdns-sd` discovery for `_googlecast._tcp.local.` and `_airplay._tcp.local.` merged into `discover_cast_devices`.
  - Implement CastV2 TLS sender with WebVTT sidecar route (`/sub/{token}.vtt`).
  - Implement on-the-fly VideoToolbox HLS/fMP4 transmux worker (`ffmpeg -c:v copy` when H.264/HEVC compatible, `-c:v h264_videotoolbox` fallback) served from `axum` under `/hls/{token}/playlist.m3u8` with subtitle burn-in fallback.
- **Exit Gate:** One-click MKV+SRT cast verified on Chromecast and Apple TV.

### Task 11: Phone-Remote Library Browsing (`CAST-04`)
- **Files:** `src-tauri/crates/lumen-core/src/cast_server.rs`
- **Deliverables:** Add token-gated `/api/library` and `/api/open` endpoints (reusing `LumenDb::query_library`) and library tab inside `MOBILE_REMOTE_HTML`.

### Task 12: Direct NAS & Network Share Browsing (`LIB-02`)
- **Files:** `src-tauri/crates/lumen-core/Cargo.toml` (add `pavao` optional feature for `libsmbclient` or pure-Rust SMB2/3, plus `reqwest` WebDAV `PROPFIND`, `russh-sftp` / `suppaftp`), `src-tauri/crates/lumen-core/src/nas.rs` (new), `src-tauri/src/commands.rs`, `src/components/LibraryHub.svelte`
- **Deliverables:** Replace save-only stub behavior for `smb`/`webdav`/`sftp`/`ftp`/`nfs` with directory listing, thumbnail/metadata preview, and direct streaming URL construction backed by Keychain credentials. Hide or clearly badge unsupported schemes if `libsmbclient` is absent at compile time.
- **Exit Gate:** Browse and play MKV directly from a local SMB3 share and WebDAV server without mounting in Finder.

---

## Track 4: Library Metadata, Sync, Playlists, Disc UX & Web Extensibility

Execute as a dedicated follow-up plan (`docs/superpowers/plans/2026-12-XX-library-and-productivity.md`).

### Task 13: Live Folder Watcher, NFO Parser & TMDB Artwork (`LIB-01`)
- **Files:** `src-tauri/crates/lumen-core/src/watcher.rs` (new, `notify` crate), `src-tauri/crates/lumen-core/src/metadata.rs` (new), `src-tauri/crates/lumen-core/src/db.rs`, `src/components/LibraryHub.svelte`
- **Deliverables:** Watch configured folders incrementally (respecting `SF_DATALESS`), parse Kodi/Jellyfin `.nfo` sidecars, add optional user-supplied TMDB API key (Keychain) for poster caching to `app_data_dir/posters/`.

### Task 14: TheIntroDB.org & Trakt.tv Scrobbling (`LIB-04`)
- **Files:** `src-tauri/crates/lumen-core/src/trakt.rs` (new), `src-tauri/crates/lumen-core/src/media_servers.rs`, `src-tauri/src/commands.rs`
- **Deliverables:** Add TheIntroDB segment fallback when Jellyfin `MediaSegments` is unavailable; add Trakt OAuth device-code flow (tokens in Keychain) and start/pause/stop scrobble + watched-state sync (disabled when Incognito is on).

### Task 15: Playlists, Up-Next Overlay & Disc Menu Controls (`EXT-02`, `VID-05`)
- **Files:** `src-tauri/crates/lumen-core/src/playlists.rs` (new), `src-tauri/crates/lumen-mpv/src/lib.rs`, `src/components/FloatingOSC.svelte`, `src/App.svelte`
- **Deliverables:** Parse `.m3u`/`.m3u8`/`.strm` playlists; add shuffle, repeat-one, and 10 s up-next countdown overlay; expose `discnav` menu commands (`up`/`down`/`left`/`right`/`select`/`menu`) in HUD/Command Palette when playing DVD/BD/ISO.

### Task 16: Config Migration Wizard & Companion Browser Extension (`EXT-01`, `EXT-05`)
- **Files:** `src-tauri/crates/lumen-core/src/config_import.rs` (new), `extensions/browser/` (new Manifest V3 + Safari wrapper), `src/components/LibraryHub.svelte`
- **Deliverables:** Wizard importing safe subset of `mpv.conf`, `input.conf`, and `.glsl` shaders; optional browser extension sending current video URL to Lumen via custom URL scheme (`lumen://open?url=...`).

---

## Track 5: v1.5 On-Device AI, Pro Media Exports, Spatial Audio & Plugins

Execute as a dedicated follow-up plan (`docs/superpowers/plans/2026-12-XX-ai-and-cinema-pro.md`).

### Task 17: Modular On-Device Whisper ASR & Local LLM Translation (`SUB-04`, `SUB-05`)
- **Files:** `src-tauri/crates/lumen-ai/` (new crate), `src-tauri/src/commands.rs`, `src/components/InspectorSheet.svelte`
- **Deliverables:**
  - Integrate `whisper-rs` (Metal + CoreML ANE feature flags) behind optional Cargo feature so core build stays lean.
  - On-demand resumable model downloader with SHA256 verification and unified-memory RAM guard (block `>3.1 GB` LLMs on `<16 GB` Macs).
  - Stream generated timestamped cues via `tauri::ipc::Channel` and write sidecar `.srt`.
  - Integrate optional `llama-cpp-2` GGUF 5-line sliding-window subtitle translator.
- **Exit Gate:** 10-min audio track produces synced `.srt` in `<45 s` offline on Apple Silicon; installer stays `<65 MB` without models.

### Task 18: Font Attachments, Vocabulary/Anki Export & Rich Media Exports (`SUB-06`, `VID-07`)
- **Files:** `src-tauri/crates/lumen-core/src/export.rs` (new), `src-tauri/src/commands.rs`, `src/components/InspectorSheet.svelte`
- **Deliverables:** Verify/expose embedded MKV font attachments status; add dictionary lookup + `.apkg`/TSV Anki flashcard export from OCR/active subtitle cue; add lossless JXL/WebP frame export, ≤60 s GIF/WebP clip export, and storyboard contact-sheet generator via `ffmpeg`.

### Task 19: Native AirPods Spatial Audio & Sandboxed Plugin Host (`AUD-05`, `EXT-04`)
- **Files:** `src-tauri/crates/lumen-macos/src/spatial_audio.m` (new), `src-tauri/crates/lumen-plugins/` (new crate), `src-tauri/capabilities/` (split aux windows if added)
- **Deliverables:**
  - Optional `AVSampleBufferAudioRenderer` output route with `allowedAudioSpatializationFormats` for head-tracked Spatial Audio on compatible headsets (keep current BRIR convolution as default for all headphones).
  - Controlled mpv Lua/JS script loader + declarative plugin manifest for community subtitle providers/scrobblers with explicit user opt-in.

---

## Self-Review Against PRD.md

- **Coverage check:** Every Partial and Not-Started item from the audit is mapped to a task:
  - `§3.1` / `§9.1` (`CAMetalLayer`, `vo=gpu-next`, `CADisplayLink`, `tauri-plugin-macos-fps`, child-`NSWindow` fallback) → Tasks 4, 7
  - `§3.3` / `AUD-01` (CoreAudio `.patch`, DoP DSD, build script) → Task 6
  - `§4.1` (`NSGlassEffectView`, `-apple-visual-effect`) → Task 8
  - `§7.2` (trademark cleanup) → Task 1
  - `VID-02` → Tasks 1, 7 | `VID-05` → Task 15 | `VID-06` → Task 8 | `VID-07` → Task 18
  - `AUD-05` → Task 19
  - `SUB-04` / `SUB-05` → Task 17 | `SUB-06` → Task 18
  - `LIB-01` (watcher/NFO/TMDB) → Task 13 | `LIB-02` → Task 12 | `LIB-04` (IntroDB/Trakt) → Task 14
  - `CAST-01` / `CAST-02` → Task 10 | `CAST-03` → Task 9 | `CAST-04` (library browse) → Task 11
  - `EXT-01` → Task 16 | `EXT-02` → Task 15 | `EXT-04` → Task 19 | `EXT-05` → Task 16
  - `SEC-03` → Task 5 | `SYS-02` → Task 3 | `SYS-05` → Task 2
- **Note on `§3.2` Eco-Mode (`AVSampleBufferDisplayLayer` video):** Explicitly deferred per PRD CTO decision (single-engine `libmpv` until post-v1.0 UX maturity). Add as Track 6 only if `powermetrics` fails the +15% QuickTime target after Task 7.
- **Note on `Cargo.toml` MSRV:** Bump `rust-version` from `1.82` to `1.90` only when a crate in Tracks 2–5 requires it.
- **Note on `capabilities/*.json`:** Only `main` window exists today; split capabilities per window label when adding auxiliary Settings/Mini-Player windows.
