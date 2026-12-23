# Changelog

All notable changes to **Lumen Player** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Open-source repository governance files: `LICENSE` (GPL-3.0-or-later), `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `SUPPORT.md`, `.editorconfig`, `.gitattributes`, `.gitignore`.
- GitHub Actions CI workflow (`.github/workflows/ci.yml`), Dependabot configuration, issue forms, and pull request template.

## [1.0.0]

### Added

- Zero-copy `CAMetalLayer` video surface composited beneath a transparent `WKWebView` Liquid Glass UI overlay (macOS 26+ `NSGlassEffectView` runtime detection with macOS 14–15 blur fallback).
- `libmpv 0.42+` playback engine (`vo=gpu-next`, `gpu-context=macvk`, `hwdec=videotoolbox`, `--target-colorspace-hint=auto`, `bt.2446a` tone mapping, `display-resample` sync).
- Dynamic CoreAudio physical FourCC probe for compressed bitstream formats with safe multichannel LPCM fallback.
- Persistent 10-band parametric EQ (`Cinema`, `Voice`, `Music`, `Night`, `Flat`), Voice Boost, Night Mode DRC, up to 400% gain, per-device A/V sync offset memory, and synthetic 16-channel 48 kHz BRIR spatial audio assets (`scripts/generate-brir-assets.py`).
- Dual subtitles, HDR subtitle peak-brightness control, OpenSubtitles 64-bit file hashing, and native macOS Vision Live Text OCR (`VNRecognizeTextRequest`).
- Local-first SQLite WAL + FTS5 media library with in-place folder scanning, crash-safe resume persistence, Incognito Mode, history view, and Jellyfin/Plex/Emby/SMB/WebDAV/SFTP/NFS server support.
- Built-in RFC1918 `axum` casting & QR mobile remote server with SSDP discovery and TV firmware quirk profiles (`assets/cast_profiles.json`).
- Built-in GLSL shader hooks (`lumen-crisp`, `lumen-anime-crisp`, `lumen-film-grain`).
- On-device AI advisor catalog and `ffmpeg` 16 kHz mono WAV audio extraction helper.
- Reproducible `libmpv` build script, macOS dylib bundler, and `powermetrics` benchmark script under `scripts/`.
