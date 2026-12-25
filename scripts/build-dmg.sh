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
OUT_DIR="$(cd "$OUT_DIR" && pwd)"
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
  [[ -n "${APPLE_API_KEY_P8_PATH:-}" && -f "$APPLE_API_KEY_P8_PATH" ]] || { echo "Error: APPLE_API_KEY_P8_PATH missing or unreadable" >&2; exit 1; }
  [[ -n "${APPLE_API_KEY_ID:-}" ]] || { echo "Error: APPLE_API_KEY_ID not set" >&2; exit 1; }
  [[ -n "${APPLE_API_ISSUER:-}" ]] || { echo "Error: APPLE_API_ISSUER not set" >&2; exit 1; }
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
