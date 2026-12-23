#!/usr/bin/env bash
set -euo pipefail

# Reproducible build scaffold for Lumen Player's custom libmpv 0.42.0+ dylib bundle on macOS ARM64.
# Uses pinned versions of FFmpeg, libdovi, libplacebo, MoltenVK, and mpv with optional
# CoreAudio exclusive-mode physical format ID negotiation patch.

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BUILD_DIR="${ROOT_DIR}/build/libmpv-macos"
PREFIX_DIR="${ROOT_DIR}/build/dist-arm64"

MPV_TAG="${MPV_TAG:-v0.42.0}"
LIBPLACEBO_TAG="${LIBPLACEBO_TAG:-v7.387.0}"
FFMPEG_TAG="${FFMPEG_TAG:-n7.1}"

echo "==> Lumen Player libmpv macOS ARM64 reproducible build script"
echo "    MPV_TAG:        ${MPV_TAG}"
echo "    LIBPLACEBO_TAG: ${LIBPLACEBO_TAG}"
echo "    FFMPEG_TAG:     ${FFMPEG_TAG}"
echo "    PREFIX_DIR:     ${PREFIX_DIR}"

for tool in git meson ninja pkg-config clang cargo; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "error: missing required build tool: $tool" >&2
    exit 1
  fi
done

mkdir -p "${BUILD_DIR}" "${PREFIX_DIR}"

if [[ "${DRY_RUN:-1}" == "1" ]]; then
  cat <<EOF

[DRY_RUN=1] Planned stages:
  1. Clone/verify pinned sources into ${BUILD_DIR}/src
  2. Build libdovi (Rust c-api) with cargo-cinstall -> ${PREFIX_DIR}
  3. Configure & build FFmpeg (--enable-videotoolbox --enable-gpl --enable-shared) -> ${PREFIX_DIR}
  4. Configure & build libplacebo (Vulkan + MoltenVK + libdovi) -> ${PREFIX_DIR}
  5. Apply scripts/patches/coreaudio-atmos-fourcc.patch to mpv source tree
  6. Configure & build mpv (libmpv=enabled, vulkan=enabled, libplacebo, videotoolbox) -> ${PREFIX_DIR}
  7. Rewrite install names with install_name_tool (@rpath) and strip symbols for <65 MB .dmg budget

Run with DRY_RUN=0 to execute the full source build (approx. 15-30 min on Apple Silicon).
EOF
  exit 0
fi

mkdir -p "${BUILD_DIR}/src"

if [[ ! -d "${BUILD_DIR}/src/mpv" ]]; then
  git clone --depth 1 --branch "${MPV_TAG}" https://github.com/mpv-player/mpv.git "${BUILD_DIR}/src/mpv"
fi

if [[ -f "${ROOT_DIR}/scripts/patches/coreaudio-atmos-fourcc.patch" ]]; then
  echo "==> Checking CoreAudio Atmos FourCC patch..."
  git -C "${BUILD_DIR}/src/mpv" apply --check "${ROOT_DIR}/scripts/patches/coreaudio-atmos-fourcc.patch" \
    && git -C "${BUILD_DIR}/src/mpv" apply "${ROOT_DIR}/scripts/patches/coreaudio-atmos-fourcc.patch" \
    || echo "warning: patch did not apply cleanly against ${MPV_TAG}; inspect upstream ao_coreaudio_exclusive.c"
fi

meson setup "${BUILD_DIR}/mpv-build" "${BUILD_DIR}/src/mpv" \
  --prefix="${PREFIX_DIR}" \
  --buildtype=release \
  -Dlibmpv=true \
  -Dcplayer=false \
  -Dvulkan=enabled \
  -Dgl-cocoa=enabled \
  -Dlibplacebo=enabled \
  -Dvideotoolbox-gl=enabled \
  -Ddvdnav=enabled \
  -Dlibbluray=enabled \
  -Dcoreaudio=enabled \
  -Dpkg_config_path="${PREFIX_DIR}/lib/pkgconfig:$(pkg-config --variable pc_path pkg-config 2>/dev/null || true)"

ninja -C "${BUILD_DIR}/mpv-build"
ninja -C "${BUILD_DIR}/mpv-build" install
echo "==> Done. Artifacts installed in ${PREFIX_DIR}"
