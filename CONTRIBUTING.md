# Contributing to Lumen Player

Thank you for helping improve **Lumen Player**. This guide covers local setup, checks, conventions, and licensing.

## Prerequisites (macOS Apple Silicon)

Lumen Player targets **macOS 14.0+** (Apple Silicon primary) and links against native macOS frameworks (`AppKit`, `QuartzCore`, `CoreAudio`, `VideoToolbox`, `Vision`, `Security`, `IOKit`) and `libmpv 2.0+` (`mpv 0.42+`).

- Xcode Command Line Tools (`xcode-select --install`)
- Homebrew packages: `brew install pkgconf mpv`
- Rust toolchain `1.82+` (see `src-tauri/Cargo.toml`)
- Node.js `22+` and `pnpm 10+`

## Local Setup

```bash
pnpm install
pnpm tauri dev
```

If you are building against a custom `libmpv` prefix (for example, produced by `scripts/build-libmpv-macos.sh`), pass `LIBMPV_DIR`:

```bash
LIBMPV_DIR="$(pwd)/build/dist-arm64" pnpm tauri dev
```

## Workspace Layout

- `src/` — Svelte 5 + TypeScript + Tailwind CSS v4 overlay UI
- `src-tauri/src/` — Tauri v2 host, IPC commands, telemetry channel, and lifecycle
- `src-tauri/crates/lumen-mpv-sys/` — C-FFI bindings to `libmpv` (client API `2.6.0`)
- `src-tauri/crates/lumen-mpv/` — Safe async Rust wrapper around `libmpv`
- `src-tauri/crates/lumen-macos/` — Objective-C/AppKit shim (`CAMetalLayer`, CoreAudio FourCC probe, Vision OCR, Keychain)
- `src-tauri/crates/lumen-core/` — SQLite WAL+FTS5 library, indexer, security helpers, casting/QR `axum` server, SSDP discovery, OpenSubtitles hash, AI advisor
- `assets/` — Built-in GLSL shaders, synthetic BRIR `.wav` files, and TV cast quirk profiles
- `scripts/` — Reproducible `libmpv` build, dylib bundler, BRIR generator, and power benchmark scripts

## Verification Commands

Run the checks relevant to your change before opening a pull request:

```bash
# Frontend type-check & production bundle
pnpm check
pnpm build

# Rust formatting, lints, and tests (macOS with libmpv installed)
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --workspace --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --workspace
```

If you touch `assets/hrir/` or `scripts/generate-brir-assets.py`, regenerate assets reproducibly with Python 3 stdlib instead of committing third-party HRIR files.

## Pull Request Guidelines

- Keep PRs focused on a single concern; include before/after screenshots or short clips for UI changes.
- Follow existing code style (`rustfmt` defaults for Rust; 2-space indentation for TS/Svelte/JSON/YAML).
- Add or update unit tests in `lumen-core` or `lumen-mpv` when changing parsing, security validation, database migrations, or playback logic.
- Never commit secrets, personal filesystem paths, signing certificates, or copyrighted media samples.
- Use Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`, `test:`, `chore:`, `ci:`) for commit messages.

## Reporting Bugs vs. Upstream Issues

If an issue reproduces identically in standalone `mpv` (for example, a codec crash inside FFmpeg or a `libplacebo` tone-mapping bug), please note that in the issue report and cross-link the upstream report when applicable.

## Security & Privacy

- Preserve least-privilege window permissions in `src-tauri/capabilities/default.json`.
- Validate all local paths and remote URLs through `lumen-core::security`.
- Keep the LAN casting/QR server restricted to RFC1918/loopback clients (`is_lan_ip`).
- Redact credentials and query parameters in logs via `redact_url_secrets`.

## Licensing & Trademark Governance

By submitting a contribution, you agree to license it under **GPL-3.0-or-later**, matching this repository's [`LICENSE`](./LICENSE).

- Lumen Player is a non-commercial open-source project. Do **not** add official Dolby, DTS, or other third-party trademarks, logos, or certification claims.
- Do **not** commit proprietary HRIR/BRIR impulse responses, closed-source binaries, or unlicensed assets.
- All third-party dependencies and attributions belong in [`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).
