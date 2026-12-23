<div align="center">

<img src="src-tauri/icons/icon.png" width="96" height="96" alt="Lumen Player icon" />

# Lumen Player

**Reference-grade, free, open-source macOS video player.**  
Zero-copy Metal compositing, HDR tone mapping, CoreAudio bitstream probing, and a local-first library — wrapped in a quiet Liquid Glass interface.

<p>
  <img src="https://img.shields.io/badge/macOS-14.0%2B-111111?style=flat-square&logo=apple&logoColor=white" alt="macOS 14.0+" />
  <img src="https://img.shields.io/badge/Apple%20Silicon-arm64-111111?style=flat-square" alt="Apple Silicon" />
  <img src="https://img.shields.io/badge/libmpv-0.42%2B-1f2328?style=flat-square" alt="libmpv 0.42+" />
  <img src="https://img.shields.io/badge/Tauri%20v2-Rust%20%2B%20Svelte%205-24292f?style=flat-square" alt="Tauri v2, Rust, Svelte 5" />
  <img src="https://img.shields.io/badge/License-GPL--3.0--or--later-e8592c?style=flat-square" alt="GPL-3.0-or-later" />
</p>

<p>
  <a href="#features">Features</a> ·
  <a href="#architecture">Architecture</a> ·
  <a href="#media-pipeline">Media Pipeline</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#contributing--community">Community</a> ·
  <a href="#license">License</a>
</p>

</div>

---

## Why Lumen Player

Most free macOS players force a compromise between color accuracy, audio routing, native UI polish, and library workflows. **Lumen Player** puts all of them in a single GPLv3 app — no subscriptions, no telemetry, and no locked codecs.

- **True native video surface:** A `CAMetalLayer`-backed `LumenVideoView` sits directly beneath a transparent `WKWebView` overlay (`drawsBackground = NO`), keeping playback smooth while floating controls stay crisp on macOS 26+ (`NSGlassEffectView`) and macOS 14–15 (blur fallback).
- **Local-first by design:** Watched folders are indexed in place with SQLite WAL + FTS5. Lumen Player never moves or copies your files.
- **Direct hardware & open decoders:** VideoToolbox hardware decoding first, paired with `libmpv` (`gpu-next` / MoltenVK), `FFmpeg`, `libplacebo`, and `libdovi`.

---

## Features

| Area | What's Included |
| :--- | :--- |
| **Rendering & HDR** | `vo=gpu-next` over MoltenVK (`gpu-context=macvk`), `--target-colorspace-hint=auto`, `bt.2446a` tone mapping, `display-resample` sync, built-in GLSL shaders (`Lumen Player crisp`, `Anime lines`, `Film grain`) |
| **Audio & Spatial** | Dynamic CoreAudio physical FourCC probe (`'cac3'`, `'cc+3'`, `'cd+3'`, `'cec3'`, `'mtc+'`, `'mtct'`) with safe LPCM fallback, 10-band parametric EQ (`Cinema`, `Voice`, `Music`, `Night`, `Flat`), Voice Boost, Night Mode DRC, up to 400% gain, per-device A/V sync offset memory, 16-ch 48 kHz BRIR spatial audio |
| **Subtitles & OCR** | Dual subtitles, HDR subtitle peak-brightness slider, OpenSubtitles 64-bit file hashing, and native macOS Vision Live Text OCR (`VNRecognizeTextRequest`) |
| **Library & Servers** | In-place folder indexing, SQLite WAL + FTS5 instant search, crash-safe resume every 5s, Watch History, Incognito Mode, natural-sort episode queueing, Keychain-backed credentials for Jellyfin, Plex, Emby, SMB, WebDAV, SFTP, and NFS |
| **Casting & Remote** | Live SSDP M-SEARCH discovery, TV firmware quirk profiles (`<2 GiB` Content-Length cap), and a built-in RFC1918 `axum` LAN server with a scannable SVG QR mobile remote |
| **Controls & AI** | Trackpad gestures, customizable shortcut presets (`Lumen Player`, `IINA`, `mpv`, `VLC`), fuzzy `Cmd+K` command palette, hover frame previews, A–B loop, and a unified-memory-aware local AI advisor with `ffmpeg` 16 kHz mono WAV extraction |

---

## Architecture

```mermaid
flowchart LR
    UI["Svelte 5 + Tailwind v4<br/>(Transparent WKWebView)"]
    HOST["Tauri v2 Host<br/>(IPC Commands · Telemetry)"]
    MAC["lumen-macos<br/>(ObjC/AppKit · CAMetalLayer<br/>CoreAudio · Vision · Keychain)"]
    MPV["lumen-mpv / lumen-mpv-sys<br/>(libmpv 0.42+ · gpu-next · MoltenVK)"]
    CORE["lumen-core<br/>(SQLite FTS5 · Indexer · SSDP<br/>axum Cast/QR · AI Advisor)"]

    UI <-->|Typed IPC| HOST
    HOST --> MAC
    HOST --> MPV
    HOST --> CORE
    MAC -.->|Zero-copy surface| UI
```

<details>
<summary><strong>Expand repository layout</strong></summary>

```text
.
├── src/                        # Svelte 5 + TypeScript + Tailwind v4 overlay UI
│   ├── App.svelte              # Dual-mode canvas / library orchestrator
│   ├── components/
│   │   ├── FloatingOSC.svelte  # Floating OSC, hover frame preview, A-B loop, gain
│   │   ├── InspectorSheet.svelte # Signal path, 10-band EQ, HDR/shaders, subs/OCR, cast/QR
│   │   ├── LibraryHub.svelte   # Poster wall (FTS5), folders, servers, cast, AI, settings
│   │   ├── HistoryView.svelte  # Playback history & resume management
│   │   ├── GestureOverlay.svelte # Trackpad / pointer gesture feedback
│   │   ├── CommandPalette.svelte # Fuzzy-search Cmd+K palette
│   │   ├── ContextMenu.svelte  # Native-style playback context menu
│   │   ├── Icon.svelte         # UI icon wrapper
│   │   └── Mark.svelte         # Minimal Lumen Player vector mark
│   ├── assets/fonts/           # Bundled Figtree font (SIL OFL 1.1)
│   └── lib/                    # Typed Tauri IPC, gestures, audio tracks, idle & formatters
├── src-tauri/
│   ├── src/                    # Tauri v2 host, Channel telemetry, commands, lifecycle
│   ├── capabilities/           # Least-privilege per-window Tauri v2 capability scopes
│   └── crates/
│       ├── lumen-mpv-sys/      # C-FFI bindings to libmpv 2.6.0 (mpv 0.42+)
│       ├── lumen-mpv/          # Safe async wrapper (gpu-next, VideoToolbox, EQ, HDR, shaders)
│       ├── lumen-macos/        # ObjC/AppKit shim: CAMetalLayer, CoreAudio, Vision OCR, Keychain
│       └── lumen-core/         # SQLite WAL+FTS5, indexer, OSDB hash, axum LAN/QR, SSDP, AI
├── assets/
│   ├── cast_profiles.json      # DLNA/Cast/AirPlay firmware quirk profile matrix
│   ├── hrir/                   # Synthetic 16-ch 48 kHz BRIR spatial audio WAV assets
│   └── shaders/                # Built-in GLSL hooks (crisp, anime-crisp, film-grain)
├── packaging/homebrew/         # Homebrew Cask template
└── scripts/
    ├── build-libmpv-macos.sh   # Reproducible Meson build script for libmpv 0.42+
    ├── bundle-dylibs-macos.sh  # Bundles non-system dylibs into Lumen Player.app/Contents/Frameworks
    ├── generate-brir-assets.py # Reproducible generator for assets/hrir/*.wav (Python stdlib)
    ├── patches/README.md       # CoreAudio exclusive-mode physical FourCC patch reference
    └── benchmark-power.sh      # Automated Apple Silicon powermetrics harness
```

</details>

---

## Media Pipeline

| Layer | Configuration |
| :--- | :--- |
| **Containers** | `mkv`, `mp4`, `m4v`, `mov`, `avi`, `webm`, `flv`, `wmv`, `ts`, `m2ts`, `rmvb`, `ogv`, `vob`, `iso` |
| **Hardware Decode** | VideoToolbox (`H.264`, `HEVC`, `AV1`, `VP9`, `ProRes`) |
| **Video Output** | `libmpv 0.42+` · `vo=gpu-next` · `gpu-context=macvk` (MoltenVK) |
| **Color & Sync** | `--target-colorspace-hint=auto` · `bt.2446a` tone mapping · `display-resample` |
| **Audio Routing** | CoreAudio · HDMI bitstream (probed FourCC with LPCM fallback) · 16-ch BRIR spatial |
| **Shaders** | `lumen-crisp.glsl` · `lumen-anime-crisp.glsl` · `lumen-film-grain.glsl` |

---

## Quick Start

### Prerequisites

- **macOS 14.0+ (Sonoma or later)** on Apple Silicon (`arm64` primary)
- **Xcode Command Line Tools** (`xcode-select --install`)
- **Homebrew packages:** `pkgconf`, `mpv`
- **Rust `1.90+`** (`src-tauri/Cargo.toml`)
- **Node.js `22+`** and **pnpm `10+`**

### Run Locally

```bash
# 1. Install native media dependencies
brew install pkgconf mpv

# 2. Install frontend dependencies
pnpm install

# 3. Launch Lumen Player in development mode
pnpm tauri dev
```

To use a custom `libmpv` build produced by `scripts/build-libmpv-macos.sh`:

```bash
LIBMPV_DIR="$(pwd)/build/dist-arm64" pnpm tauri dev
```

### Verify & Build

```bash
# Type-check and bundle the frontend
pnpm check
pnpm build

# Run Rust workspace tests
cargo test --manifest-path src-tauri/Cargo.toml --workspace

# Build native macOS .app / .dmg
pnpm tauri build
```

> [!NOTE]
> Direct-distributed macOS builds use `macOSPrivateApi: true` (`drawsBackground = NO` on `WKWebView`) solely to composite the transparent UI overlay over the native video layer. Release builds are targeted for Developer ID signing/notarization and Homebrew Cask distribution rather than the Mac App Store sandbox.

---

## Contributing & Community

| Document | Purpose |
| :--- | :--- |
| [CONTRIBUTING.md](./CONTRIBUTING.md) | Local setup, verification commands, PR conventions, and licensing |
| [CODE_OF_CONDUCT.md](./CODE_OF_CONDUCT.md) | Community expectations (Contributor Covenant v2.1) |
| [SECURITY.md](./SECURITY.md) | Private vulnerability reporting & security boundaries |
| [SUPPORT.md](./SUPPORT.md) | Bug reports, feature requests, and upstream media issues |
| [CHANGELOG.md](./CHANGELOG.md) | Release history (Keep a Changelog + SemVer) |
| [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md) | Open-source attributions & synthetic BRIR asset provenance |

---

## License

Licensed under the **GNU General Public License v3.0 or later (`GPL-3.0-or-later`)**. See [LICENSE](./LICENSE) and [THIRD_PARTY_NOTICES.md](./THIRD_PARTY_NOTICES.md).

Lumen Player is a non-commercial open-source project. Technical stream descriptors are used solely for factual signal reporting; no third-party trademarks or certification marks are claimed.
