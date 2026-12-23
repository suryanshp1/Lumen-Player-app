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
