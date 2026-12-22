#!/usr/bin/env bash
# Clackwave Linux uninstaller for installations made with install.sh.
# Settings in ~/.config/Clackwave are kept.
set -euo pipefail

# Must match the release tag; the version guard in .github/workflows/release.yml checks it.
APP_VERSION="1.2.1"
BIN_NAME="clackwave"
PREFIX="${HOME}/.local"
SYSTEM_INSTALL=0

usage() {
  cat <<EOF
Clackwave ${APP_VERSION} for Linux - uninstaller

Usage: ./uninstall.sh [--prefix DIR | --system]

Options:
  --prefix DIR   Prefix that was used for the installation (default: \$HOME/.local)
  --system       Uninstall from /usr/local (run with sudo)
  --help         Show this help

Settings in \$XDG_CONFIG_HOME/Clackwave or ~/.config/Clackwave are not touched.
EOF
}

while [ $# -gt 0 ]; do
  case "$1" in
    --prefix)
      [ $# -ge 2 ] || { echo "error: --prefix needs a directory" >&2; exit 2; }
      PREFIX="$2"
      shift 2
      ;;
    --prefix=*)
      PREFIX="${1#--prefix=}"
      shift
      ;;
    --system)
      SYSTEM_INSTALL=1
      PREFIX="/usr/local"
      shift
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown option: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [ "${SYSTEM_INSTALL}" -eq 1 ] && [ "${EUID}" -ne 0 ]; then
  echo "error: --system uninstalls from /usr/local and must be run as root (e.g. sudo ./uninstall.sh --system)" >&2
  exit 1
fi

if [ -n "${XDG_CONFIG_HOME:-}" ] && [ "${XDG_CONFIG_HOME#/}" != "${XDG_CONFIG_HOME}" ]; then
  CONFIG_HOME="${XDG_CONFIG_HOME}"
else
  CONFIG_HOME="${HOME}/.config"
fi
AUTOSTART_FILE="${CONFIG_HOME}/autostart/${BIN_NAME}.desktop"

rm -f "${PREFIX}/bin/${BIN_NAME}"
rm -f "${PREFIX}/share/applications/${BIN_NAME}.desktop"
rm -f "${PREFIX}/share/icons/hicolor/256x256/apps/${BIN_NAME}.png"
rm -rf "${PREFIX}/share/doc/clackwave"
if [ -f "${AUTOSTART_FILE}" ] && grep -q "Clackwave" "${AUTOSTART_FILE}" 2>/dev/null; then
  rm -f "${AUTOSTART_FILE}"
  echo "Removed autostart entry: ${AUTOSTART_FILE}"
fi
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "${PREFIX}/share/applications" >/dev/null 2>&1 || true
fi

echo "Clackwave was removed from ${PREFIX}."
echo "Your settings in ${CONFIG_HOME}/Clackwave were kept."
