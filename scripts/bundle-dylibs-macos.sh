#!/usr/bin/env bash
set -euo pipefail

# Bundles Homebrew/prefix libmpv and its non-system dynamic library dependencies into
# Lumen Player.app/Contents/Frameworks (including transitive @rpath / @loader_path deps),
# rewrites load commands to @executable_path/../Frameworks or @loader_path, and
# ad-hoc re-signs the modified binaries so Lumen Player.app launches without Homebrew.

APP_PATH="${1:-}"
if [[ -z "${APP_PATH}" || ! -d "${APP_PATH}" ]]; then
  echo "Usage: $0 <path-to-Lumen Player.app>" >&2
  exit 1
fi

MACOS_DIR="${APP_PATH}/Contents/MacOS"
FRAMEWORKS_DIR="${APP_PATH}/Contents/Frameworks"
MAIN_BIN="${MACOS_DIR}/lumen"

if [[ ! -f "${MAIN_BIN}" ]]; then
  echo "error: executable not found at ${MAIN_BIN}" >&2
  exit 1
fi

mkdir -p "${FRAMEWORKS_DIR}"

seen_file="$(mktemp)"
origin_map="$(mktemp)"
trap 'rm -f "${seen_file}" "${origin_map}"' EXIT

resolve_rpath_dep() {
  local ref="$1"
  local source_orig_dir="$2"
  local base
  base="$(basename "${ref}")"

  # 1. Same dir as the library that referenced it
  if [[ -n "${source_orig_dir}" && -f "${source_orig_dir}/${base}" ]]; then
    echo "${source_orig_dir}/${base}"
    return 0
  fi
  # 2. Common sibling/opt Homebrew locations
  for dir in /opt/homebrew/lib /usr/local/lib /opt/homebrew/opt/*/lib /usr/local/opt/*/lib; do
    if [[ -f "${dir}/${base}" ]]; then
      echo "${dir}/${base}"
      return 0
    fi
  done
  return 1
}

queue=("${MAIN_BIN}")

while [[ ${#queue[@]} -gt 0 ]]; do
  current="${queue[0]}"
  queue=("${queue[@]:1}")

  cur_base="$(basename "${current}")"
  cur_orig_dir="$(awk -F'\t' -v k="${cur_base}" '$1==k {print $2; exit}' "${origin_map}")"

  while IFS= read -r dep; do
    [[ -z "${dep}" ]] && continue
    case "${dep}" in
      /System/*|/usr/lib/*|@executable_path/*)
        continue
        ;;
    esac

    resolved=""
    case "${dep}" in
      @rpath/*|@loader_path/*)
        base="$(basename "${dep}")"
        if [[ -f "${FRAMEWORKS_DIR}/${base}" ]]; then
          resolved="${FRAMEWORKS_DIR}/${base}"
        else
          resolved="$(resolve_rpath_dep "${dep}" "${cur_orig_dir}" || true)"
        fi
        ;;
      *)
        if [[ -f "${dep}" ]]; then
          resolved="${dep}"
        fi
        ;;
    esac

    if [[ -z "${resolved}" || ! -f "${resolved}" ]]; then
      echo "warning: dependency unresolved for ${cur_base}: ${dep}" >&2
      continue
    fi

    base="$(basename "${resolved}")"
    # Skip self-reference id lines
    if [[ "${current}" != "${MAIN_BIN}" && "${base}" == "${cur_base}" ]]; then
      continue
    fi
    dest="${FRAMEWORKS_DIR}/${base}"

    if ! grep -Fxq "${base}" "${seen_file}"; then
      echo "${base}" >> "${seen_file}"
      if [[ "${resolved}" != "${dest}" ]]; then
        printf '%s\t%s\n' "${base}" "$(dirname "${resolved}")" >> "${origin_map}"
        cp -fL "${resolved}" "${dest}"
        chmod 644 "${dest}"
        install_name_tool -id "@rpath/${base}" "${dest}"
      fi
      queue+=("${dest}")
    fi

    target_ref="@loader_path/${base}"
    if [[ "${current}" == "${MAIN_BIN}" ]]; then
      target_ref="@executable_path/../Frameworks/${base}"
    fi
    if [[ "${dep}" != "${target_ref}" ]]; then
      install_name_tool -change "${dep}" "${target_ref}" "${current}"
    fi
  done < <(otool -L "${current}" | tail -n +2 | awk '{print $1}')
done

# Ensure the main binary resolves @rpath inside Contents/Frameworks
if ! otool -l "${MAIN_BIN}" | grep -q "@executable_path/../Frameworks"; then
  install_name_tool -add_rpath "@executable_path/../Frameworks" "${MAIN_BIN}" || true
fi

# Ad-hoc re-sign modified dylibs and app bundle unless caller handles signing inside-out
if [[ "${NO_SIGN:-0}" != "1" ]]; then
  find "${FRAMEWORKS_DIR}" -type f -name "*.dylib" -exec codesign --force --sign - {} \;
  codesign --force --sign - "${APP_PATH}"
fi

echo "==> Bundled $(wc -l < "${seen_file}" | tr -d ' ') dylib(s) into ${FRAMEWORKS_DIR}"
