#!/usr/bin/env bash
set -euo pipefail

# Automated powermetrics regression check for Lumen Player on Apple Silicon.
# Requires sudo for macOS powermetrics sampling.

MEDIA_FILE="${1:-}"
DURATION_S="${2:-30}"

if [[ -z "$MEDIA_FILE" || ! -f "$MEDIA_FILE" ]]; then
  echo "Usage: $0 <path-to-4k-hevc-sample> [duration-seconds=30]" >&2
  exit 1
fi

OUT_FILE="powermetrics-lumen-$(date +%Y%m%d-%H%M%S).txt"
echo "==> Sampling CPU/GPU/ANE power for ${DURATION_S}s -> ${OUT_FILE}"
echo "==> Launch Lumen Player with '${MEDIA_FILE}' before continuing."

sudo powermetrics \
  --samplers cpu_power,gpu_power,ane_power \
  -i 1000 \
  -n "${DURATION_S}" \
  -o "${OUT_FILE}"

echo "==> Saved power telemetry to ${OUT_FILE}"
