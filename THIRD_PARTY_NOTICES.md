# Lumen Player — Third-Party Notices & Open-Source Attribution

Lumen Player is licensed under the **GNU General Public License v3.0 (GPLv3)**.

## Core Upstream Dependencies

| Component | Role | License |
| --- | --- | --- |
| **mpv** (`>= 0.42.0`) | Playback engine, `gpu-next` renderer, disc navigation | GPL-2.0-or-later / LGPL-2.1-or-later |
| **FFmpeg** (`>= 6.1`) | Demuxing, software/VideoToolbox decoding, transmuxing | GPL-2.0-or-later / LGPL-2.1-or-later |
| **libplacebo** (`>= 7.387`) | Vulkan/Metal HDR tone mapping & Dolby Vision rendering | LGPL-2.1-or-later |
| **libdovi** | Dolby Vision RPU parsing and reshaping | MIT |
| **MoltenVK** | Vulkan-to-Metal translation layer on macOS | Apache-2.0 |
| **libass** | ASS/SSA styled subtitle rendering | ISC |
| **Tauri v2** | Desktop application shell & IPC bridge | Apache-2.0 / MIT |
| **Svelte 5** | Fine-grained reactive UI framework | MIT |
| **Tailwind CSS v4** | Utility-first styling engine | MIT |
| **SQLite / rusqlite** | Local WAL + FTS5 persistence | Public Domain / MIT |
| **axum / tokio** | Local RFC1918 casting & mobile remote HTTP server | MIT |
| **objc2 / objc2-app-kit** | Safe Rust bindings to macOS AppKit / Metal | MIT |
| **@lucide/svelte** | UI iconography | ISC |
| **Figtree** (`src/assets/fonts/OFL-Figtree.txt`) | Bundled UI typeface | SIL OFL 1.1 |

## Trademark & IP Governance

Lumen Player is a non-commercial open-source project. Technical stream descriptors (e.g., `DV P7`, `HEVC 10-bit`, `TrueHD JOC`) are used solely for factual signal reporting. No official Dolby or DTS trademarks or certification marks are used or implied. Hardware decoding and bitstream passthrough delegate first to Apple macOS system frameworks (VideoToolbox, CoreAudio).

## Reproducible Source & Patches

Build scripts and optional CoreAudio patches are included under `scripts/`. Exact dependency SHAs must be pinned for release builds.

## Spatial Audio BRIR Assets

Lumen Player's bundled 16-channel 48 kHz Binaural Room Impulse Response (BRIR) files under `assets/hrir/` (`lumen-studio-16ch-48k.wav`, `lumen-cinema-16ch-48k.wav`) are original synthetic acoustic assets generated reproducibly by `scripts/generate-brir-assets.py` (Python 3 stdlib, GPL-3.0-or-later). No proprietary commercial HRIR or HeSuVi impulse responses are bundled.
