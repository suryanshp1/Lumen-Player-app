# Lumen Player Release Plan (macOS)

**App Repository:** `https://github.com/suryanshp1/Lumen-Player-app` *(existing, public, `HEAD 5e7eabc`, no tags/releases yet)*  
**Web & Docs Repository:** `https://github.com/suryanshp1/Lumen-Player-web` *(existing, public, currently empty — cloned at `../Lumen-Player-web`)*  
**Homebrew Tap:** `https://github.com/suryanshp1/homebrew-tap` *(existing, public — cloned at `../homebrew-tap`; hosts `Casks/slipstream.rb` and `Casks/diskforge.rb`)*  
**Website:** `https://lumen-player-web.pages.dev` *(Cloudflare Pages — or custom domain once assigned)*  
**Bundle ID:** `org.lumenplayer.desktop`  
**Product Name / Binary:** `Lumen Player.app` / `Contents/MacOS/lumen`  
**Cask Token:** `lumen` (`brew install --cask suryanshp1/tap/lumen`)  
**Target Platform:** macOS 14.0+ (Sonoma) on Apple Silicon (`aarch64-apple-darwin`) for `v1.0.0`  
**License:** `GPL-3.0-or-later`  
**First Release:** `v1.0.0`

This plan mirrors the proven three-repo release architecture used by **DiskForge** (`DiskForge-app` → GitHub Release → `homebrew-tap` → `DiskForge-web`) and **Slipstream**, adapted for Lumen Player's **native `libmpv` dylib bundling**, **Objective-C `lumen-macos` shim**, **LAN cast/QR server (`axum` + SSDP)**, **Tauri v2 updater plugin**, and **GPLv3 distribution requirements**.

> **Assumptions:**
> - First release `v1.0.0` ships **ad-hoc signed** (no paid Apple Developer ID yet), matching `DiskForge` and `Slipstream`, with a turnkey path to Developer ID + notarization via GitHub secrets.
> - `Lumen-Player-web` deploys to **Cloudflare Pages** (project name `lumen-player-web`), matching `DiskForge-web`.
> - Cask token is `lumen` (matching `packaging/homebrew/lumen.rb`).
> - `v1.0.0` distributes updates via **Homebrew + GitHub Releases** (Tauri in-app auto-updater stays gracefully disabled until `plugins.updater.pubkey` is configured in `v1.1.0`).
> - If any assumption changes (e.g., custom domain, Developer ID ready now, or cask token `lumen-player`), update §3–§6 and Decisions (§9) before executing Phase 1.

---

## 1. Release Topology

```mermaid
flowchart LR
    dev["Maintainer: bump version + push tag vX.Y.Z"] --> gha["Lumen-Player-app: release-macos.yml on macos-15"]
    gha --> check["Tag vs manifests + pnpm check + cargo test"]
    check --> build["build-dmg.sh: Tauri .app (--no-sign) -> bundle-dylibs-macos.sh -> otool leak check -> inside-out sign -> DMG + sha256 + SBOM"]
    build --> rel["GitHub Release vX.Y.Z: LumenPlayer_X.Y.Z_aarch64.dmg + .sha256 + DYLIB-SHA256SUMS.txt + cargo-sbom.json"]
    rel --> tap["homebrew-tap: Casks/lumen.rb (version + sha256)"]
    rel --> disp["repository_dispatch: release_published"]
    disp --> web["Lumen-Player-web: Astro 5 build + wrangler pages deploy"]
    web --> site["lumen-player-web.pages.dev shows vX.Y.Z"]
    tap --> users["brew install --cask suryanshp1/tap/lumen"]
```

| Repo | Local Path | Owns | Updated by |
| :--- | :--- | :--- | :--- |
| `suryanshp1/Lumen-Player-app` | `../video-player` | Source, `scripts/build-dmg.sh`, `scripts/bump-version.sh`, `scripts/bundle-dylibs-macos.sh`, `packaging/homebrew/lumen.rb` (template), `src-tauri/Entitlements.plist`, `src-tauri/Info.plist`, release workflow | Maintainer |
| `suryanshp1/homebrew-tap` | `../homebrew-tap` | `Casks/slipstream.rb`, `Casks/diskforge.rb`, **`Casks/lumen.rb`**, tap CI (`brew style` + `brew audit --cask --strict`) | `Lumen-Player-app` CI via `HOMEBREW_TAP_TOKEN` |
| `suryanshp1/Lumen-Player-web` | `../Lumen-Player-web` | Astro 5 static site, MDX docs, download page fetching latest GitHub Release at build time | `repository_dispatch` → Wrangler deploy (or `npm run deploy` locally) |

### Canonical Release Asset Naming

| Artifact | Filename | Why |
| :--- | :--- | :--- |
| Installer DMG | `LumenPlayer_<X.Y.Z>_aarch64.dmg` | **No spaces.** Tauri's default `Lumen Player_1.0.0_aarch64.dmg` gets rewritten to `Lumen.Player_1.0.0_aarch64.dmg` by GitHub Releases, breaking Homebrew URLs. |
| DMG checksum | `LumenPlayer_<X.Y.Z>_aarch64.dmg.sha256` | Standard `<hex>  <filename>` format consumed by `shasum -a 256 -c`, `homebrew-tap`, and `Lumen-Player-web/src/lib/github.ts`. |
| Dylib manifest | `DYLIB-SHA256SUMS.txt` | Reproducibility / audit trail for bundled Homebrew `libmpv` + transitive `.dylib` files. |
| Rust SBOM | `cargo-sbom.json` | `cargo metadata --format-version 1 --locked` snapshot for GPLv3 / dependency auditing. |

---

## 2. Gap Analysis: Current State vs DiskForge Release Setup

Audited directly against `Lumen-Player-app` (`HEAD 5e7eabc`), `homebrew-tap` (`HEAD b5f6fb9`), and `Lumen-Player-web`. **Blockers (B) must be resolved before tagging `v1.0.0`.**

| # | Sev | Finding | Evidence | Fix |
| :-- | :-- | :--- | :--- | :--- |
| G1 | **B** | Cask template has `<ORG>/lumen` placeholders, `sha256 :no_check` (fails `brew audit --cask --strict`), a space in the DMG URL, no `livecheck`, no `uninstall quit:`, incomplete `zap trash:`, and no Gatekeeper caveats | `packaging/homebrew/lumen.rb:3-18` | §4.5 |
| G2 | **B** | `release-macos.yml` never publishes a GitHub Release, never updates `homebrew-tap`, never dispatches to `Lumen-Player-web`, and never verifies the git tag against manifests — it only uploads a workflow artifact | `.github/workflows/release-macos.yml:1-85` | §4.7 |
| G3 | **B** | `release-macos.yml` invokes `pnpm tauri bundle --bundles dmg` **after** `scripts/bundle-dylibs-macos.sh`, which bypasses explicit inside-out signing/notarization control, risks Tauri overwriting signatures, and produces `Lumen Player_1.0.0_aarch64.dmg` (with a space) plus `SHA256SUMS.txt` instead of `<dmg>.sha256` | `.github/workflows/release-macos.yml:53-73` | §4.2, §4.7 |
| G4 | **B** | `src-tauri/Entitlements.plist` and `src-tauri/Info.plist` do not exist. `tauri.conf.json` has `"entitlements": null` and no `NSLocalNetworkUsageDescription` even though `lumen-core` binds `0.0.0.0:0` for the LAN cast/QR server and SSDP discovery (macOS 15+ Local Network Privacy) | `src-tauri/tauri.conf.json:53-55`, `src-tauri/crates/lumen-core/src/cast_server.rs:144`, `discovery.rs:62` | §4.1 |
| G5 | **B** | `scripts/bundle-dylibs-macos.sh` only ad-hoc signs with bare `codesign --force --sign -` (no `--entitlements`, no Developer ID / `--options runtime --timestamp`), never runs `otool -L` leak verification to guarantee zero `/opt/homebrew` references remain, and never checks `codesign --verify --strict` | `scripts/bundle-dylibs-macos.sh:119-127` | §4.2, §4.3 |
| G6 | **B** | Placeholders remain in public governance files: `SECURITY.md` (`<security-contact-email>`) and `CODE_OF_CONDUCT.md` (`<maintainer-contact-email>`) | `SECURITY.md:16`, `CODE_OF_CONDUCT.md:39` | §4.8 |
| G7 | **B** | `Lumen-Player-web` is completely empty (`size: 0` on GitHub, no files locally) | `../Lumen-Player-web`, GitHub API | §6 |
| G8 | **M** | Secret naming mismatch vs `DiskForge-app` / `SlipStream-app`: `release-macos.yml` expects `APPLE_CERTIFICATE` + `APPLE_ID`/`APPLE_PASSWORD` instead of `APPLE_CERTIFICATE_P12_BASE64` + App Store Connect API key (`APPLE_API_KEY_P8_BASE64`, `APPLE_API_KEY_ID`, `APPLE_API_ISSUER`) | `.github/workflows/release-macos.yml:44-51` | §4.7, §3.2 |
| G9 | **M** | No `scripts/bump-version.sh` or `scripts/build-dmg.sh`. Also 4 workspace crates carry their own `version = "1.0.0"`, and HTTP `User-Agent` strings hardcode `1.0.0` | `src-tauri/crates/*/Cargo.toml`, `opensubtitles.rs:46`, `media_servers.rs:63` | §4.4 |
| G10 | **M** | `package.json` omits `packageManager` (CI pins `version: 10` today, so it works now, but omitting it risks drift locally or if `version:` is removed) | `package.json` | §4.6 |
| G11 | **M** | `release-macos.yml` has no `concurrency` group, so concurrent tag pushes could race | `.github/workflows/release-macos.yml:1-12` | §4.7 |
| G12 | **M** | `tauri-plugin-updater` is bundled in `package.json`, `Cargo.toml`, and `capabilities/default.json` (`updater:default`), though `src-tauri/src/lib.rs:167-184` safely skips registration when `plugins.updater.pubkey` is absent. No `.sig` or `latest.json` is generated | `package.json:19`, `src-tauri/src/lib.rs:167-184` | §9 (decision D1) |
| G13 | **M** | `scripts/bundle-dylibs-macos.sh` pulls live Homebrew `mpv`/`FFmpeg` dylibs at build time (unpinned across releases). For GPLv3 compliance, record exact Homebrew formula versions (`brew list --versions mpv ffmpeg libplacebo ...`) in the release artifacts | `release-macos.yml:36-38`, `scripts/bundle-dylibs-macos.sh` | §4.2, §8 |
| G14 | **M** | `lumen-mpv-sys/build.rs:23,35` injects `-Wl,-rpath,/opt/homebrew/opt/mpv/lib` into the linker flags; bundled builds must strip non-bundle rpaths or verify zero external dylib loads on a clean Mac | `src-tauri/crates/lumen-mpv-sys/build.rs:23` | §4.2, §7.4 |
| G15 | **L** | Stale build artifacts exist locally from before the rename (`Lumen.app` and `Lumen_1.0.0_aarch64.dmg`, 31 MB) | `src-tauri/target/release/bundle/` | §7.1 |
| G16 | **L** | `scripts/patches/coreaudio-atmos-fourcc.patch` referenced in `build-libmpv-macos.sh` does not exist (only `README.md` exists) | `scripts/patches/` | §9 (decision D3) |

---

## 3. Phase 0 — Repository & Secrets Setup (~30 min)

### 3.1 Verify remotes & branch hygiene

All three repositories already exist under `suryanshp1`:

- `https://github.com/suryanshp1/Lumen-Player-app` (local: `/Users/surajpandey/Documents/personal/video-player`)
- `https://github.com/suryanshp1/homebrew-tap` (local: `/Users/surajpandey/Documents/personal/homebrew-tap`)
- `https://github.com/suryanshp1/Lumen-Player-web` (local: `/Users/surajpandey/Documents/personal/Lumen-Player-web`)

Recommended GitHub settings:
- Enable **Private vulnerability reporting** on `Lumen-Player-app` and `Lumen-Player-web` (Security tab).
- Enable **Discussions** on `Lumen-Player-app` (referenced by `SUPPORT.md`).
- Protect `main` on `Lumen-Player-app` (require CI checks `Frontend (check & build)` and `Rust workspace (macOS ARM64)`).
- Set repo homepage on `Lumen-Player-app` to `https://lumen-player-web.pages.dev` (once deployed).

### 3.2 GitHub Secrets Matrix

Matches `DiskForge-app` and `SlipStream-app` exactly so you reuse the same credentials across all apps:

| Repo | Secret | Required for `v1.0.0`? | Purpose |
| :--- | :--- | :--- | :--- |
| `Lumen-Player-app` | `HOMEBREW_TAP_TOKEN` | **Yes** (or manual tap push) | Fine-grained PAT with **Contents: Read & Write** scoped solely to `suryanshp1/homebrew-tap` |
| `Lumen-Player-app` | `WEB_DISPATCH_TOKEN` | Optional (fallback: `npm run deploy`) | Fine-grained PAT with **Contents: Read & Write** scoped solely to `suryanshp1/Lumen-Player-web` (for `repository_dispatch`) |
| `Lumen-Player-app` | `APPLE_CERTIFICATE_P12_BASE64` | Optional (Developer ID only) | Base64 Developer ID Application `.p12` |
| `Lumen-Player-app` | `APPLE_CERTIFICATE_PASSWORD` | Optional | Password for `.p12` |
| `Lumen-Player-app` | `APPLE_SIGNING_IDENTITY` | Optional | e.g. `Developer ID Application: Name (TEAMID)` |
| `Lumen-Player-app` | `APPLE_API_KEY_P8_BASE64` | Optional | Base64 App Store Connect API `.p8` key |
| `Lumen-Player-app` | `APPLE_API_KEY_ID` | Optional | Key ID |
| `Lumen-Player-app` | `APPLE_API_ISSUER` | Optional | Issuer UUID |
| `Lumen-Player-app` | `TAURI_SIGNING_PRIVATE_KEY` | Deferred (`v1.1.0`) | Only if enabling `tauri-plugin-updater` |
| `Lumen-Player-app` | `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Deferred (`v1.1.0`) | Password for updater key |
| `Lumen-Player-web` | `CLOUDFLARE_API_TOKEN` | Yes (for auto-deploy) | Cloudflare API token with Pages Edit |
| `Lumen-Player-web` | `CLOUDFLARE_ACCOUNT_ID` | Yes (for auto-deploy) | Cloudflare account ID |

---

## 4. Phase 1 — `Lumen-Player-app` Changes (~3–4 hours)

### 4.1 Add `src-tauri/Entitlements.plist` and `src-tauri/Info.plist` (G4)

**`src-tauri/Entitlements.plist`**:
```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <!-- Required if Hardened Runtime loads bundled dylibs signed ad-hoc or with different Team IDs -->
    <key>com.apple.security.cs.disable-library-validation</key>
    <true/>
</dict>
</plist>
```
> When Developer ID signing is active, re-signing every bundled `.dylib` in `Contents/Frameworks` with the **same** Developer ID identity lets you test removing `disable-library-validation` for stricter security.

**`src-tauri/Info.plist`** (merged by Tauri into the generated bundle):
```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>NSLocalNetworkUsageDescription</key>
    <string>Lumen Player uses your local network to discover casting devices (DLNA/SSDP) and serve the QR mobile remote control on your LAN.</string>
</dict>
</plist>
```

Wire `"entitlements": "Entitlements.plist"` inside `src-tauri/tauri.conf.json` → `bundle.macOS`.

> Note: `src-tauri/tauri.conf.json` has `"macOSPrivateApi": true` for transparent `WKWebView` over `CAMetalLayer`. Direct distribution (DMG + Homebrew Cask) supports this; Mac App Store sandbox does not. Keep it documented in `README.md` and `SECURITY.md`.

### 4.2 Add `scripts/build-dmg.sh` (G3, G5, G13, G14)

Model directly on `DiskForge-app/script/build-dmg.sh`, adding dylib bundling + rpath hygiene + `otool -L` leak check + GPLv3 dependency inventory:

```bash
#!/usr/bin/env bash
set -euo pipefail

# Build, bundle libmpv dylibs, sign inside-out, verify, and package LumenPlayer_<V>_aarch64.dmg
# Usage:
#   ./scripts/build-dmg.sh [--out-dir release] [--skip-tests] [--sign "Developer ID ..."] [--notarize]

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TAURI_DIR="$ROOT/src-tauri"
TAURI_TARGET="${TAURI_TARGET:-aarch64-apple-darwin}"
DMG_ARCH="aarch64"
OUT_DIR="$ROOT/release"
SKIP_TESTS=false
SIGN_IDENTITY=""
NOTARIZE=false

while [[ $# -gt 0 ]]; do
  case "$1" in
    --out-dir) OUT_DIR="$2"; shift 2 ;;
    --skip-tests) SKIP_TESTS=true; shift ;;
    --sign) SIGN_IDENTITY="$2"; shift 2 ;;
    --notarize) NOTARIZE=true; shift ;;
    *) echo "Unknown flag: $1" >&2; exit 2 ;;
  esac
done

VERSION="$(node -p "require('$TAURI_DIR/tauri.conf.json').version")"
PKG_VERSION="$(node -p "require('$ROOT/package.json').version")"
PRODUCT_NAME="$(node -p "require('$TAURI_DIR/tauri.conf.json').productName")"
[[ "$VERSION" == "$PKG_VERSION" ]] || { echo "Error: tauri.conf.json=$VERSION != package.json=$PKG_VERSION" >&2; exit 1; }

if [[ "$SKIP_TESTS" == "false" ]]; then
  pnpm --dir "$ROOT" check
  cargo test --manifest-path "$TAURI_DIR/Cargo.toml" --workspace --locked
fi

# Prevent Tauri from double-signing before dylib bundling & inside-out signing
(cd "$ROOT" && env -u APPLE_SIGNING_IDENTITY -u APPLE_CERTIFICATE -u APPLE_ID -u APPLE_PASSWORD -u APPLE_TEAM_ID \
  pnpm tauri build --target "$TAURI_TARGET" --bundles app --no-sign)

APP_PATH="$TAURI_DIR/target/$TAURI_TARGET/release/bundle/macos/${PRODUCT_NAME}.app"
[[ -d "$APP_PATH" ]] || { echo "Error: app bundle not found at $APP_PATH" >&2; exit 1; }

# 1. Bundle non-system dylibs (libmpv + transitive deps) into Contents/Frameworks
NO_SIGN=1 "$ROOT/scripts/bundle-dylibs-macos.sh" "$APP_PATH"

# 2. Remove stale Homebrew rpaths from main binary so clean Macs never probe /opt/homebrew
MAIN_BIN="$APP_PATH/Contents/MacOS/lumen"
for bad_rpath in /opt/homebrew/opt/mpv/lib /opt/homebrew/lib /usr/local/opt/mpv/lib /usr/local/lib; do
  if otool -l "$MAIN_BIN" | grep -q "path ${bad_rpath} "; then
    install_name_tool -delete_rpath "$bad_rpath" "$MAIN_BIN"
  fi
done

# 3. Leak check: zero /opt/homebrew or /usr/local load commands anywhere in the bundle
LEAKS="$(find "$APP_PATH/Contents/MacOS" "$APP_PATH/Contents/Frameworks" -type f \( -perm -111 -o -name '*.dylib' \) -print0 \
  | xargs -0 otool -L | grep -E '^\s+(/opt/homebrew|/usr/local)/' || true)"
if [[ -n "$LEAKS" ]]; then
  echo "Error: unbundled Homebrew/local dylib references remain:" >&2
  echo "$LEAKS" >&2
  exit 1
fi

# 4. Inside-out codesign (no --deep!)
ENTITLEMENTS="$TAURI_DIR/Entitlements.plist"
[[ -f "$ENTITLEMENTS" ]] || { echo "Error: missing $ENTITLEMENTS" >&2; exit 1; }

SIGN_IDENTITY="${SIGN_IDENTITY:-${APPLE_SIGNING_IDENTITY:-}}"
[[ -z "${SIGN_IDENTITY//[[:space:]]/}" ]] && SIGN_IDENTITY=""

sign_inside_out() {
  local id="$1"; shift
  # Step A: dylibs first
  find "$APP_PATH/Contents/Frameworks" -type f -name "*.dylib" -print0 | while IFS= read -r -d '' dylib; do
    codesign --force "$@" --sign "$id" "$dylib"
  done
  # Step B: main binary with entitlements
  codesign --force "$@" --entitlements "$ENTITLEMENTS" --sign "$id" "$MAIN_BIN"
  # Step C: seal .app bundle
  codesign --force "$@" --entitlements "$ENTITLEMENTS" --sign "$id" "$APP_PATH"
  codesign --verify --deep --strict --verbose=2 "$APP_PATH"
}

if [[ -n "$SIGN_IDENTITY" ]]; then
  echo "==> Signing $PRODUCT_NAME.app inside-out (Developer ID + Hardened Runtime)"
  sign_inside_out "$SIGN_IDENTITY" --options runtime --timestamp
else
  echo "::warning::No Developer ID; ad-hoc signing $PRODUCT_NAME.app"
  sign_inside_out "-"
fi

# 5. Stage & build compressed DMG (space-free canonical name!)
STAGE_DIR="$(mktemp -d "${TMPDIR:-/tmp}/lumen-dmg.XXXXXX")"
trap 'rm -rf "$STAGE_DIR"' EXIT
ditto "$APP_PATH" "$STAGE_DIR/${PRODUCT_NAME}.app"
ln -s /Applications "$STAGE_DIR/Applications"

mkdir -p "$OUT_DIR"
DMG_NAME="LumenPlayer_${VERSION}_${DMG_ARCH}.dmg"
DMG_PATH="$OUT_DIR/$DMG_NAME"
rm -f "$DMG_PATH" "$DMG_PATH.sha256"
hdiutil create -volname "$PRODUCT_NAME" -srcfolder "$STAGE_DIR" -ov \
  -format UDZO -imagekey zlib-level=9 "$DMG_PATH"

if [[ -n "$SIGN_IDENTITY" ]]; then
  codesign --force --timestamp --sign "$SIGN_IDENTITY" "$DMG_PATH"
fi

if [[ "$NOTARIZE" == "true" ]]; then
  [[ -n "$SIGN_IDENTITY" ]] || { echo "Error: --notarize requires --sign" >&2; exit 1; }
  xcrun notarytool submit "$DMG_PATH" \
    --key "$APPLE_API_KEY_P8_PATH" \
    --key-id "$APPLE_API_KEY_ID" \
    --issuer "$APPLE_API_ISSUER" --wait
  xcrun stapler staple "$DMG_PATH"
  spctl -a -t open --context context:primary-signature -vv "$DMG_PATH"
fi

# 6. Checksums, SBOM, and GPLv3 native media version manifest
(cd "$OUT_DIR" && shasum -a 256 "$DMG_NAME" > "${DMG_NAME}.sha256")
(cd "$APP_PATH/Contents/Frameworks" && find . -maxdepth 1 -type f -name "*.dylib" | sort | xargs shasum -a 256 > "$OUT_DIR/DYLIB-SHA256SUMS.txt")
cargo metadata --manifest-path "$TAURI_DIR/Cargo.toml" --format-version 1 --locked > "$OUT_DIR/cargo-sbom.json"
if command -v brew >/dev/null 2>&1; then
  brew list --versions mpv ffmpeg libplacebo libass libdovi molten-vk 2>/dev/null > "$OUT_DIR/NATIVE-DEPS.txt" || true
fi

echo "==> DMG:    $DMG_PATH ($(du -sh "$DMG_PATH" | awk '{print $1}'))"
echo "==> SHA256: $(cat "${DMG_PATH}.sha256")"
```

### 4.3 Minor update to `scripts/bundle-dylibs-macos.sh` (G5)

Wrap the final ad-hoc signing lines (`scripts/bundle-dylibs-macos.sh:122-124`) in `if [[ "${NO_SIGN:-0}" != "1" ]]; then ... fi` so `build-dmg.sh` handles all signing once, inside-out, with entitlements and optional Developer ID.

### 4.4 Add `scripts/bump-version.sh` & remove hardcoded HTTP `User-Agent` versions (G9)

1. Update `src-tauri/crates/lumen-core/src/opensubtitles.rs:46` to use `concat!("LumenPlayer v", env!("CARGO_PKG_VERSION"))`.
2. Update `src-tauri/crates/lumen-core/src/media_servers.rs:63` to use `concat!("LumenPlayer/", env!("CARGO_PKG_VERSION"))`.
3. Add `scripts/bump-version.sh` to keep `package.json`, `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, and all 4 workspace crates in `src-tauri/crates/*/Cargo.toml` in sync, then refresh `src-tauri/Cargo.lock`:

```bash
#!/usr/bin/env bash
set -euo pipefail
V="${1:?usage: scripts/bump-version.sh X.Y.Z}"
[[ "$V" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Error: '$V' is not semver X.Y.Z" >&2; exit 1; }
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

perl -0pi -e "s/\"version\":\s*\"[^\"]+\"/\"version\": \"$V\"/" \
  "$ROOT/package.json" "$ROOT/src-tauri/tauri.conf.json"

for toml in "$ROOT/src-tauri/Cargo.toml" "$ROOT"/src-tauri/crates/*/Cargo.toml; do
  perl -0pi -e "s/(\[package\][^\[]*?\nversion\s*=\s*\")[^\"]+/\${1}$V/" "$toml"
done

(cd "$ROOT/src-tauri" && cargo check --quiet)
echo "Bumped Lumen Player manifests + Cargo.lock to v$V"
```

### 4.5 Replace `packaging/homebrew/lumen.rb` template (G1)

Matches `homebrew-tap`'s `brew audit --cask --strict` and `brew style` rules, uses the space-free DMG URL, and documents Gatekeeper + the exact data paths verified in `src-tauri/src/lib.rs:189-194`:

```ruby
cask "lumen" do
  version "1.0.0"
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/suryanshp1/Lumen-Player-app/releases/download/v#{version}/LumenPlayer_#{version}_aarch64.dmg"
  name "Lumen Player"
  desc "GPLv3 HDR macOS video player built with Rust, Tauri v2, and libmpv"
  homepage "https://lumen-player-web.pages.dev/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on arch: :arm64
  depends_on macos: :sonoma

  app "Lumen Player.app"

  uninstall quit: "org.lumenplayer.desktop"

  zap trash: [
    "~/Library/Application Support/Lumen",
    "~/Library/Caches/org.lumenplayer.desktop",
    "~/Library/Preferences/org.lumenplayer.desktop.plist",
    "~/Library/Saved Application State/org.lumenplayer.desktop.savedState",
    "~/Library/WebKit/org.lumenplayer.desktop",
  ]

  caveats <<~EOS
    Lumen Player is ad-hoc signed (not notarized with an Apple Developer ID).
    If macOS Gatekeeper blocks #{token} on first launch, run:
      xattr -cr "#{appdir}/Lumen Player.app"

    On macOS 15+, allow Local Network access when prompted to use LAN casting,
    SSDP discovery, and the QR mobile remote.
  EOS
end
```

> Double-check `depends_on macos: :sonoma` vs `">= :sonoma"` against current `brew audit --cask --strict` in `homebrew-tap` CI (`Casks/diskforge.rb` already uses `:sonoma` and passes).

### 4.6 Add `packageManager` to `package.json` (G10)

Add `"packageManager": "pnpm@10.x.x"` (matching your installed pnpm 10 version) to `package.json`.

### 4.7 Rewrite `.github/workflows/release-macos.yml` (G2, G3, G8, G11)

```yaml
name: Lumen Player macOS Release

on:
  push:
    tags: ["v*"]
  workflow_dispatch:

permissions:
  contents: write

concurrency:
  group: release-${{ github.ref }}
  cancel-in-progress: false

jobs:
  build-sign-release:
    runs-on: macos-15 # Apple Silicon
    timeout-minutes: 60
    env:
      MACOSX_DEPLOYMENT_TARGET: "14.0"
    steps:
      - uses: actions/checkout@v4

      - name: Verify tag matches all manifests
        if: startsWith(github.ref, 'refs/tags/v')
        run: |
          set -euo pipefail
          TAG="${GITHUB_REF_NAME#v}"
          CONF=$(node -p "require('./src-tauri/tauri.conf.json').version")
          PKG=$(node -p "require('./package.json').version")
          CARGO=$(awk -F'"' '/^\[package\]/{p=1;next} /^\[/{p=0} p&&/^version *=/{print $2; exit}' src-tauri/Cargo.toml)
          if [[ "$TAG" != "$CONF" || "$TAG" != "$PKG" || "$TAG" != "$CARGO" ]]; then
            echo "::error::v$TAG mismatches tauri.conf.json=$CONF package.json=$PKG Cargo.toml=$CARGO"
            exit 1
          fi
          for toml in src-tauri/crates/*/Cargo.toml; do
            CV=$(awk -F'"' '/^\[package\]/{p=1;next} /^\[/{p=0} p&&/^version *=/{print $2; exit}' "$toml")
            if [[ "$TAG" != "$CV" ]]; then
              echo "::error::v$TAG mismatches $toml=$CV"
              exit 1
            fi
          done
          echo "VERSION=$TAG" >> "$GITHUB_ENV"

      - name: Resolve version (manual dry-run)
        if: "!startsWith(github.ref, 'refs/tags/v')"
        run: echo "VERSION=$(node -p "require('./src-tauri/tauri.conf.json').version")" >> "$GITHUB_ENV"

      - uses: pnpm/action-setup@v4
        with:
          version: 10
      - uses: actions/setup-node@v4
        with:
          node-version: "22"
          cache: pnpm
      - uses: dtolnay/rust-toolchain@stable
        with:
          targets: aarch64-apple-darwin
      - uses: Swatinem/rust-cache@v2
        with:
          workspaces: src-tauri

      - name: Install native media dependencies
        run: brew install pkgconf mpv

      - name: Install frontend dependencies
        run: pnpm install --frozen-lockfile

      - name: Test (Svelte/TS + Rust workspace)
        run: |
          pnpm check
          cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked

      - name: Import Developer ID certificate & API key (optional)
        env:
          APPLE_CERTIFICATE_P12_BASE64: ${{ secrets.APPLE_CERTIFICATE_P12_BASE64 }}
          APPLE_CERTIFICATE_PASSWORD: ${{ secrets.APPLE_CERTIFICATE_PASSWORD }}
          APPLE_API_KEY_P8_BASE64: ${{ secrets.APPLE_API_KEY_P8_BASE64 }}
        run: |
          set -euo pipefail
          if [[ -z "${APPLE_CERTIFICATE_P12_BASE64:-}" ]]; then
            echo "::notice::No Developer ID certificate; build will be ad-hoc signed."
            exit 0
          fi
          KEYCHAIN_PATH="$RUNNER_TEMP/build.keychain-db"
          KEYCHAIN_PASSWORD="$(openssl rand -hex 16)"
          echo "$APPLE_CERTIFICATE_P12_BASE64" | base64 --decode > "$RUNNER_TEMP/cert.p12"
          security create-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH"
          security set-keychain-settings -lut 21600 "$KEYCHAIN_PATH"
          security unlock-keychain -p "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH"
          security import "$RUNNER_TEMP/cert.p12" -P "$APPLE_CERTIFICATE_PASSWORD" -A -t cert -f pkcs12 -k "$KEYCHAIN_PATH"
          security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$KEYCHAIN_PASSWORD" "$KEYCHAIN_PATH"
          security list-keychains -d user -s "$KEYCHAIN_PATH" login.keychain-db
          rm -f "$RUNNER_TEMP/cert.p12"
          echo "KEYCHAIN_PATH=$KEYCHAIN_PATH" >> "$GITHUB_ENV"
          if [[ -n "${APPLE_API_KEY_P8_BASE64:-}" ]]; then
            echo "$APPLE_API_KEY_P8_BASE64" | base64 --decode > "$RUNNER_TEMP/AuthKey.p8"
            chmod 600 "$RUNNER_TEMP/AuthKey.p8"
            echo "APPLE_API_KEY_P8_PATH=$RUNNER_TEMP/AuthKey.p8" >> "$GITHUB_ENV"
          fi

      - name: Build, bundle dylibs, sign & package DMG
        env:
          APPLE_SIGNING_IDENTITY: ${{ secrets.APPLE_SIGNING_IDENTITY }}
          APPLE_API_KEY_ID: ${{ secrets.APPLE_API_KEY_ID }}
          APPLE_API_ISSUER: ${{ secrets.APPLE_API_ISSUER }}
        run: |
          set -euo pipefail
          for v in APPLE_SIGNING_IDENTITY APPLE_API_KEY_ID APPLE_API_ISSUER; do
            [[ -z "${!v//[[:space:]]/}" ]] && unset "$v"
          done
          ARGS=(--skip-tests --out-dir release)
          if [[ -n "${APPLE_SIGNING_IDENTITY:-}" ]]; then
            ARGS+=(--sign "$APPLE_SIGNING_IDENTITY")
            [[ -n "${APPLE_API_KEY_P8_PATH:-}" ]] && ARGS+=(--notarize)
          fi
          chmod +x scripts/build-dmg.sh scripts/bundle-dylibs-macos.sh
          ./scripts/build-dmg.sh "${ARGS[@]}"
          test -f "release/LumenPlayer_${VERSION}_aarch64.dmg"
          test -f "release/LumenPlayer_${VERSION}_aarch64.dmg.sha256"

      - name: Clean up keychain & API key
        if: always()
        run: |
          [[ -n "${KEYCHAIN_PATH:-}" && -f "$KEYCHAIN_PATH" ]] && security delete-keychain "$KEYCHAIN_PATH" || true
          rm -f "$RUNNER_TEMP/cert.p12" "$RUNNER_TEMP/AuthKey.p8"

      - name: Upload dry-run artifact
        if: "!startsWith(github.ref, 'refs/tags/v')"
        uses: actions/upload-artifact@v4
        with:
          name: LumenPlayer_${{ env.VERSION }}_aarch64
          path: release/*

      - name: Publish GitHub Release
        if: startsWith(github.ref, 'refs/tags/v')
        uses: softprops/action-gh-release@v2
        with:
          generate_release_notes: true
          files: |
            release/LumenPlayer_*.dmg
            release/LumenPlayer_*.dmg.sha256
            release/DYLIB-SHA256SUMS.txt
            release/NATIVE-DEPS.txt
            release/cargo-sbom.json

      - name: Update Homebrew tap (Casks/lumen.rb)
        if: startsWith(github.ref, 'refs/tags/v')
        env:
          HOMEBREW_TAP_TOKEN: ${{ secrets.HOMEBREW_TAP_TOKEN }}
        run: |
          set -euo pipefail
          if [[ -z "${HOMEBREW_TAP_TOKEN:-}" ]]; then
            echo "::notice::HOMEBREW_TAP_TOKEN not set; skipping tap update."; exit 0
          fi
          SHA256=$(awk '{print $1}' "release/LumenPlayer_${VERSION}_aarch64.dmg.sha256")
          [[ "$SHA256" =~ ^[0-9a-f]{64}$ ]] || { echo "::error::invalid sha256 '$SHA256'"; exit 1; }

          TAP_DIR="$RUNNER_TEMP/homebrew-tap"
          GIT_TERMINAL_PROMPT=0 git clone "https://x-access-token:${HOMEBREW_TAP_TOKEN}@github.com/suryanshp1/homebrew-tap.git" "$TAP_DIR"
          CASK="$TAP_DIR/Casks/lumen.rb"
          mkdir -p "$TAP_DIR/Casks"
          cp packaging/homebrew/lumen.rb "$CASK"
          sed -i '' -E "s/^([[:space:]]*version \")[^\"]+(\")/\1${VERSION}\2/" "$CASK"
          sed -i '' -E "s/^([[:space:]]*sha256 \")[^\"]+(\")/\1${SHA256}\2/" "$CASK"
          grep -qE "^[[:space:]]*version \"${VERSION}\"$" "$CASK"
          grep -qE "^[[:space:]]*sha256 \"${SHA256}\"$" "$CASK"
          ruby -c "$CASK"

          cd "$TAP_DIR"
          git config user.name "github-actions[bot]"
          git config user.email "41898282+github-actions[bot]@users.noreply.github.com"
          git add Casks/lumen.rb
          git diff --cached --quiet && { echo "Cask unchanged"; exit 0; }
          git commit -m "chore(cask): bump lumen to v${VERSION}"
          # Slipstream and DiskForge also push to this tap; rebase and retry on races
          for i in 1 2 3; do
            git push origin HEAD:main && exit 0
            git pull --rebase origin main
            sleep $((i * 5))
          done
          echo "::error::Failed to push tap after 3 attempts"; exit 1

      - name: Trigger Lumen-Player-web rebuild
        if: startsWith(github.ref, 'refs/tags/v')
        env:
          WEB_DISPATCH_TOKEN: ${{ secrets.WEB_DISPATCH_TOKEN }}
        run: |
          if [[ -z "${WEB_DISPATCH_TOKEN:-}" ]]; then
            echo "::notice::WEB_DISPATCH_TOKEN not set; run 'npm run deploy' in Lumen-Player-web manually."; exit 0
          fi
          curl -fsSL -X POST \
            -H "Accept: application/vnd.github+json" \
            -H "Authorization: Bearer ${WEB_DISPATCH_TOKEN}" \
            -H "X-GitHub-Api-Version: 2022-11-28" \
            "https://api.github.com/repos/suryanshp1/Lumen-Player-web/dispatches" \
            -d "{\"event_type\":\"release_published\",\"client_payload\":{\"version\":\"${VERSION}\"}}"
```

### 4.8 Resolve governance placeholders (G6)

- `SECURITY.md:16`: replace `<security-contact-email>` *(TODO: replace before publishing)* with a real security inbox (or direct users solely to GitHub Security Advisories).
- `CODE_OF_CONDUCT.md:39`: replace `<maintainer-contact-email>` *(TODO: replace before publishing)*.

---

## 5. Phase 2 — `homebrew-tap` Changes (~45 min)

Already cloned locally at `/Users/surajpandey/Documents/personal/homebrew-tap`.

1. **No CI workflow edits required.** `.github/workflows/ci.yml` already loops over `Casks/*.rb` and runs `brew style --display-cop-names` + `brew audit --cask --strict`.
2. **Bootstrap commit:** copy `packaging/homebrew/lumen.rb` → `Casks/lumen.rb` with the real `version` and `sha256` from the `v1.0.0` GitHub Release (or let `release-macos.yml` commit it automatically once `HOMEBREW_TAP_TOKEN` is set).
3. **Update `README.md`:**
   - Add `lumen` row to the Casks table (`macOS 14.0+ (Sonoma)`, `arm64`, `[Lumen-Player-app](https://github.com/suryanshp1/Lumen-Player-app)`).
   - Add a **Lumen Player** section covering:
     - Install: `brew install --cask suryanshp1/tap/lumen`
     - First-launch Gatekeeper: `xattr -cr "/Applications/Lumen Player.app"`
     - Local Network Privacy prompt (macOS 15+) for LAN casting / SSDP / QR remote
     - Upgrade & `--zap` uninstall (noting `~/Library/Application Support/Lumen/lumen.db` is removed by `--zap`)
   - Add `Casks/lumen.rb` to **Release Automation**.
4. **Update tap repo description** on GitHub to include Lumen Player.

---

## 6. Phase 3 — `Lumen-Player-web` (~1–2 days)

Currently an empty repo cloned at `/Users/surajpandey/Documents/personal/Lumen-Player-web`. Mirror `DiskForge-web`'s **Astro 5 static + MDX + Cloudflare Pages** stack, with **Lumen Player's own visual identity** (cinema reference aesthetic — deep obsidian ground, warm tungsten/amber accent matching the player brand, crisp Figtree typography, floating glass player previews; do not reuse DiskForge's forensic block-map styling).

### 6.1 Core scaffold files

| File | Value / Responsibility |
| :--- | :--- |
| `package.json` | `name: "lumen-player-web"`, Astro 5 + `@astrojs/mdx`, `"deploy": "npm run build && npx wrangler pages deploy dist --project-name lumen-player-web"` |
| `wrangler.toml` | `name = "lumen-player-web"`, `compatibility_date = "2025-12-01"`, `pages_build_output_dir = "dist"` |
| `astro.config.mjs` | `site: process.env.SITE_URL || 'https://lumen-player-web.pages.dev'`, `output: 'static'`, `integrations: [mdx()]` |
| `.nvmrc` | `22` |
| `public/_headers` | Security headers (`X-Content-Type-Options`, `X-Frame-Options`, `Referrer-Policy`, `Permissions-Policy`, CSP) + immutable cache for `/_astro/*` |
| `src/lib/github.ts` | Fetches `https://api.github.com/repos/suryanshp1/Lumen-Player-app/releases/latest` at build time with `FALLBACK_*` seeded from `v1.0.0` (exact pattern as `DiskForge-web/src/lib/github.ts`) |
| `src/pages/sitemap.xml.ts` | Static XML sitemap |

Key constants in `src/lib/github.ts`:

```ts
export const REPO_SLUG = 'suryanshp1/Lumen-Player-app';
export const TAP_REPO_SLUG = 'suryanshp1/homebrew-tap';
export const CASK_PATH = 'Casks/lumen.rb';
export const SITE_URL = 'https://lumen-player-web.pages.dev';
export const HOMEBREW_TAP_CMD = 'brew tap suryanshp1/tap';
export const HOMEBREW_ONELINE_CMD = 'brew install --cask suryanshp1/tap/lumen';
export const HOMEBREW_UPGRADE_CMD = 'brew update && brew upgrade --cask lumen';
export const GATEKEEPER_CMD = 'xattr -cr "/Applications/Lumen Player.app"';
// DMG filename: LumenPlayer_${version}_aarch64.dmg
```

### 6.2 Pages & MDX Docs

- `index.astro`: Hero with direct DMG download + copyable `brew install --cask suryanshp1/tap/lumen`; native `CAMetalLayer` + Liquid Glass story; HDR/tone-mapping pipeline (`gpu-next`, MoltenVK, `bt.2446a`, VideoToolbox); CoreAudio bitstream probe + 10-band EQ + BRIR spatial; local-first SQLite FTS5 library; LAN cast & QR mobile remote; GPLv3 / zero-telemetry pledge.
- `download.astro`: Live version, DMG size, SHA-256, `DYLIB-SHA256SUMS.txt` link, macOS 14+ / Apple Silicon requirement, Gatekeeper walkthrough, and `NATIVE-DEPS.txt` transparency link.
- `src/content/docs/`:
  1. `getting-started.mdx`
  2. `installation.mdx`
  3. `hdr-and-shaders.mdx`
  4. `audio-and-spatial.mdx`
  5. `subtitles-and-ocr.mdx`
  6. `library-and-servers.mdx`
  7. `casting-and-remote.mdx`
  8. `security-privacy.mdx` (including `macOSPrivateApi` trade-off & Keychain storage)
  9. `licensing-and-gpl.mdx` (GPLv3, `THIRD_PARTY_NOTICES.md`, bundled `libmpv`/`FFmpeg` source links)
  10. `release-guide.mdx` (copy of §7)
- `404.astro`, `public/robots.txt`, `public/favicon.png`, `public/icon.png` (from `src-tauri/icons/`), `public/og-image.png`.

### 6.3 Workflows in `Lumen-Player-web`

- `.github/workflows/ci.yml`: PR build check verifying `dist/index.html`, `dist/download/index.html`, `dist/docs/index.html`, `dist/sitemap.xml`, `dist/_headers`.
- `.github/workflows/deploy.yml`: identical to `DiskForge-web` — triggers on `repository_dispatch` (`release_published`), `push` to `main`, and `workflow_dispatch`; builds with `GITHUB_TOKEN` (raises API rate limit for `github.ts`); deploys via `npx wrangler pages deploy dist --project-name lumen-player-web --branch main`.

---

## 7. Recurring Release Runbook (each `vX.Y.Z`)

### 7.1 Pre-release verification (local, Apple Silicon)

```bash
git checkout main && git pull origin main
pnpm install --frozen-lockfile

# Remove stale pre-rename bundles if present (G15)
rm -rf "src-tauri/target/release/bundle/macos/Lumen.app" \
       "src-tauri/target/release/bundle/dmg/Lumen_1.0.0_aarch64.dmg"

pnpm check
pnpm build
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --workspace --all-targets
cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked

# Local dry-run (ad-hoc signed, outputs release/)
./scripts/build-dmg.sh --out-dir release
```

### 7.2 Bump version & update changelog

```bash
./scripts/bump-version.sh X.Y.Z
# Move [Unreleased] notes into [X.Y.Z] in CHANGELOG.md
# Update SECURITY.md supported versions when major/minor changes

git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock \
        src-tauri/crates/*/Cargo.toml CHANGELOG.md SECURITY.md
git commit -m "chore(release): bump version to vX.Y.Z"
git push origin main
```

### 7.3 Tag and trigger release pipeline

```bash
git tag -a "vX.Y.Z" -m "Release vX.Y.Z"
git push origin "vX.Y.Z"
```

### 7.4 Post-release smoke test (run on clean Mac or VM if possible)

```bash
V=X.Y.Z
gh release download "v$V" -R suryanshp1/Lumen-Player-app -p "LumenPlayer_${V}_aarch64.dmg*"
shasum -a 256 -c "LumenPlayer_${V}_aarch64.dmg.sha256"

hdiutil attach "LumenPlayer_${V}_aarch64.dmg" -nobrowse -readonly
APP="/Volumes/Lumen Player/Lumen Player.app"

# Signature & entitlements
codesign --verify --deep --strict --verbose=2 "$APP"
codesign -d --entitlements - "$APP"
plutil -extract CFBundleShortVersionString raw "$APP/Contents/Info.plist"
plutil -extract NSLocalNetworkUsageDescription raw "$APP/Contents/Info.plist"

# Zero unbundled Homebrew paths
find "$APP/Contents/MacOS" "$APP/Contents/Frameworks" -type f \( -perm -111 -o -name '*.dylib' \) -print0 \
  | xargs -0 otool -L | grep -E '/opt/homebrew|/usr/local' && echo "FAIL: leaked path!" || echo "OK: self-contained"

# Architecture check
lipo -archs "$APP/Contents/MacOS/lumen"

# Bundled resources present
ls "$APP/Contents/Resources/shaders" "$APP/Contents/Resources/hrir"

hdiutil detach "/Volumes/Lumen Player"
```

Also verify end-to-end:
- `brew update && brew install --cask suryanshp1/tap/lumen`
- `xattr -cr "/Applications/Lumen Player.app"` and launch: open a 4K HDR10 MKV, confirm VideoToolbox decode + audio + subtitles + LAN QR remote prompt.
- Confirm `https://lumen-player-web.pages.dev/download/` displays `vX.Y.Z` and the exact SHA-256.

### 7.5 Hotfix & Rollback

- **CI failed before GitHub Release published:** fix on `main`, delete the tag (`git tag -d vX.Y.Z && git push origin :refs/tags/vX.Y.Z`), re-tag, and push.
- **Broken release already public:** never reuse a published tag. Mark the release as **Pre-release** on GitHub, revert the `Casks/lumen.rb` bump in `homebrew-tap`, fix on `main`, and ship `vX.Y.(Z+1)`.
- **P0 security or unbundled-dylib crash:** mark release Pre-release / yank, revert `homebrew-tap`, publish a GitHub Security Advisory, and put a warning banner on `Lumen-Player-web`.

---

## 8. GPLv3 & Media Dependency Compliance Checklist

Because Lumen Player is `GPL-3.0-or-later` and bundles compiled `libmpv` / `FFmpeg` / `libplacebo` / `libdovi` binaries inside the `.dmg`:

- [ ] Include `LICENSE`, `THIRD_PARTY_NOTICES.md`, and `NATIVE-DEPS.txt` (exact Homebrew versions) in every GitHub Release.
- [ ] Verify whether the Homebrew `mpv` / `ffmpeg` bottles installed on `macos-15` link any `GPL-2.0-only` or non-redistributable components (e.g., `openssl` without GPL compatibility, `fdk-aac`). Prefer `scripts/build-libmpv-macos.sh` with pinned tags once custom builds are stabilized (§9 D3).
- [ ] Link corresponding source / build scripts (`scripts/build-libmpv-macos.sh` + Homebrew formula refs) on `Lumen-Player-web/docs/licensing-and-gpl/`.
- [ ] Keep `cargo-sbom.json` and `DYLIB-SHA256SUMS.txt` attached to each release.

---

## 9. Open Decisions (Resolve Before Tagging `v1.0.0`)

| ID | Question | Default Assumption | Alternative |
| :--- | :--- | :--- | :--- |
| **D1** | Enable `tauri-plugin-updater` for `v1.0.0`? | **No** — Homebrew + GitHub Releases only; keep `lib.rs` auto-skip behavior. | Generate Tauri minisign keypair, emit `.app.tar.gz.sig` + `latest.json`, host on GitHub Releases (`v1.1.0`). |
| **D2** | Custom domain for `Lumen-Player-web` (like `diskforge.owlutil.com`)? | `https://lumen-player-web.pages.dev` | Point a custom domain (e.g. `lumen.owlutil.com`) in Cloudflare Pages and update `astro.config.mjs`, `github.ts`, `Casks/lumen.rb`, and repo homepage. |
| **D3** | Ship Homebrew-sourced `mpv` dylibs or custom `build-libmpv-macos.sh` in `v1.0.0`? | **Homebrew `mpv`** on `macos-15` (fast, <10 min CI) with `NATIVE-DEPS.txt` + `otool` leak check. | Pre-build pinned `libmpv 0.42.0` + `libplacebo` + `FFmpeg` artifact once and cache it (adds 15–30 min cold build, enables custom CoreAudio patch). |
| **D4** | Sign with Apple Developer ID + notarize for `v1.0.0`? | **No** — ad-hoc signed with `xattr -cr` caveat (matches DiskForge/Slipstream). | Populate `APPLE_*` secrets; `build-dmg.sh` and `release-macos.yml` automatically switch to Developer ID + notarization (remove ad-hoc caveat from cask afterward). |
| **D5** | Cask token: `lumen` vs `lumen-player`? | `lumen` (matches existing `packaging/homebrew/lumen.rb`). | Rename to `lumen-player` if collision/branding preference exists. |

---

## 10. Risks Table

| Type | Risk | Mitigation |
| :--- | :--- | :--- |
| Packaging | Space in `Lumen Player_1.0.0_aarch64.dmg` gets turned into `.` by GitHub Releases, breaking Homebrew downloads | `scripts/build-dmg.sh` outputs `LumenPlayer_${VERSION}_aarch64.dmg` directly |
| Runtime | Missing transitive dylib or leftover `/opt/homebrew` rpath crashes on clean Macs without Homebrew | `build-dmg.sh` deletes Homebrew rpaths and runs a hard-fail `otool -L` leak check before packaging |
| OS Privacy | macOS 15+ silently blocks LAN casting / SSDP discovery without `NSLocalNetworkUsageDescription` | Add `src-tauri/Info.plist` (§4.1) and verify key via `plutil` in smoke test (§7.4) |
| Signing | Re-signing after `tauri bundle --bundles dmg` invalidates DMG/app seal or breaks Hardened Runtime | Pass `--no-sign` to `tauri build --bundles app`, bundle dylibs with `NO_SIGN=1`, sign inside-out, then create DMG |
| Legal (GPL) | Homebrew `mpv`/`ffmpeg` bottle updates silently introduce incompatible or undocumented libraries | Attach `NATIVE-DEPS.txt` + `DYLIB-SHA256SUMS.txt` + `cargo-sbom.json` to every release; audit formula licenses; move to pinned `build-libmpv-macos.sh` in `v1.1.0` |
| CI Race | `SlipStream-app`, `DiskForge-app`, and `Lumen-Player-app` all push to `homebrew-tap` `main` | Rebase + 3x retry loop in `Update Homebrew tap` step (matches `DiskForge-app`) |
| Supply Chain | `homebrew-tap` CI fails on `brew audit --cask --strict` after automated push | Validate template locally with `brew style` and `brew audit --cask --strict` before `v1.0.0` |
| Reproducibility | Unpinned Homebrew `mpv` version drifts across rebuilds | Record exact versions in `NATIVE-DEPS.txt`; consider cached source build for `v1.1.0` |

---

## 11. Implementation Order & Effort Estimate

| Order | Phase | Deliverable | Estimate |
| :---: | :--- | :--- | :---: |
| 1 | Phase 1 | `Entitlements.plist`, `Info.plist`, `tauri.conf.json`, `scripts/build-dmg.sh`, `scripts/bundle-dylibs-macos.sh` `NO_SIGN=1`, `scripts/bump-version.sh`, `User-Agent` fixes, `packageManager`, `SECURITY.md`/`CODE_OF_CONDUCT.md` emails, `packaging/homebrew/lumen.rb`, `release-macos.yml` | 3–4 hours |
| 2 | Phase 0 | Configure `HOMEBREW_TAP_TOKEN`, `WEB_DISPATCH_TOKEN`, Cloudflare secrets, repo settings (Private Vuln Reporting, Discussions) | 30 min |
| 3 | Dry-run | Run `./scripts/build-dmg.sh --out-dir release` locally + `workflow_dispatch` on `macos-15`; smoke-test DMG | 1 hour |
| 4 | Release `v1.0.0` | Tag `v1.0.0`, verify GitHub Release assets, run §7.4 smoke test | 30 min |
| 5 | Phase 2 | Verify `homebrew-tap/Casks/lumen.rb` + tap CI green, update `homebrew-tap/README.md` | 45 min |
| 6 | Phase 3 | Build & deploy `Lumen-Player-web` (Astro 5 + MDX + Cloudflare Pages + `deploy.yml`), update `Lumen-Player-app` repo homepage | 1–2 days |

**Total:** ~2–3 focused days (app + tap launchable on Day 1; web/docs live on Day 2–3).
