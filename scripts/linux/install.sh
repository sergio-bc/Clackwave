#!/usr/bin/env bash
# Clackwave Linux installer (portable bundle).
# Copies the Clackwave binary, desktop entry, icon and documentation from the extracted
# bundle into a prefix. Works per-user (default, no root needed) or system-wide (--system).
set -euo pipefail

APP_NAME="Clackwave"
# Must match the release tag; the version guard in .github/workflows/release.yml checks it.
APP_VERSION="1.2.1"
BIN_NAME="clackwave"

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
PREFIX="${HOME}/.local"
SYSTEM_INSTALL=0
DO_DESKTOP=1
DO_AUTOSTART=0
DO_UNINSTALL=0

usage() {
  cat <<EOF
Clackwave ${APP_VERSION} for Linux - installer

Usage: ./install.sh [OPTIONS]

Options:
  --prefix DIR     Installation prefix (default: \$HOME/.local)
  --system         System-wide install to /usr/local (run with sudo)
  --autostart      Also enable "Start at login" for this user
  --no-desktop     Do not install the application menu entry or icon
  --uninstall      Remove a previous installation (settings are kept)
  --help           Show this help

Layout (user install, default):
  \$prefix/bin/clackwave
  \$prefix/share/applications/clackwave.desktop
  \$prefix/share/icons/hicolor/256x256/apps/clackwave.png
  \$prefix/share/doc/clackwave/

Settings are stored in \$XDG_CONFIG_HOME/Clackwave or ~/.config/Clackwave.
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
    --autostart)
      DO_AUTOSTART=1
      shift
      ;;
    --no-desktop)
      DO_DESKTOP=0
      shift
      ;;
    --uninstall)
      DO_UNINSTALL=1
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
  echo "error: --system installs to /usr/local and must be run as root (e.g. sudo ./install.sh --system)" >&2
  exit 1
fi

ARCH="$(uname -m 2>/dev/null || echo unknown)"
if [ "${ARCH}" != "x86_64" ]; then
  echo "warning: this bundle contains an x86_64 binary, but this machine is ${ARCH}." >&2
fi

BIN_DIR="${PREFIX}/bin"
APP_DIR="${PREFIX}/share/applications"
ICON_DIR="${PREFIX}/share/icons/hicolor/256x256/apps"
DOC_DIR="${PREFIX}/share/doc/clackwave"
TARGET_BIN="${BIN_DIR}/${BIN_NAME}"

user_config_home() {
  if [ -n "${XDG_CONFIG_HOME:-}" ] && [ "${XDG_CONFIG_HOME#/}" != "${XDG_CONFIG_HOME}" ]; then
    printf '%s\n' "${XDG_CONFIG_HOME}"
  else
    printf '%s\n' "${HOME}/.config"
  fi
}
AUTOSTART_FILE="$(user_config_home)/autostart/${BIN_NAME}.desktop"

remove_autostart_entry() {
  if [ -f "${AUTOSTART_FILE}" ]; then
    # Only remove our own entry (it contains Exec=<binary> --background).
    if grep -q "Clackwave" "${AUTOSTART_FILE}" 2>/dev/null; then
      rm -f "${AUTOSTART_FILE}"
      echo "Removed autostart entry: ${AUTOSTART_FILE}"
    fi
  fi
}

if [ "${DO_UNINSTALL}" -eq 1 ]; then
  rm -f "${TARGET_BIN}"
  rm -f "${APP_DIR}/${BIN_NAME}.desktop"
  rm -f "${ICON_DIR}/${BIN_NAME}.png"
  rm -rf "${DOC_DIR}"
  remove_autostart_entry
  echo "Clackwave was removed from ${PREFIX}."
  echo "Your settings in $(user_config_home)/Clackwave were kept."
  exit 0
fi

if [ ! -f "${SCRIPT_DIR}/${BIN_NAME}" ]; then
  echo "error: ${BIN_NAME} binary not found next to install.sh (run install.sh from the extracted bundle)" >&2
  exit 1
fi

echo "Installing ${APP_NAME} ${APP_VERSION} into ${PREFIX} ..."
mkdir -p "${BIN_DIR}" "${DOC_DIR}/licenses"
install -m 0755 "${SCRIPT_DIR}/${BIN_NAME}" "${TARGET_BIN}"

# Documentation and licence files.
for f in README-linux.txt CREDITS.md LICENSE; do
  if [ -f "${SCRIPT_DIR}/${f}" ]; then
    install -m 0644 "${SCRIPT_DIR}/${f}" "${DOC_DIR}/${f}"
  fi
done
if [ -d "${SCRIPT_DIR}/licenses" ]; then
  for f in "${SCRIPT_DIR}/licenses/"*; do
    [ -f "$f" ] || continue
    install -m 0644 "$f" "${DOC_DIR}/licenses/$(basename "$f")"
  done
fi

# Desktop entry (Exec points at the installed absolute binary path) and icon.
if [ "${DO_DESKTOP}" -eq 1 ]; then
  mkdir -p "${APP_DIR}" "${ICON_DIR}"
  sed "s|@EXEC@|${TARGET_BIN}|g" "${SCRIPT_DIR}/clackwave.desktop.template" > "${APP_DIR}/${BIN_NAME}.desktop"
  chmod 0644 "${APP_DIR}/${BIN_NAME}.desktop"
  if [ -f "${SCRIPT_DIR}/clackwave.png" ]; then
    install -m 0644 "${SCRIPT_DIR}/clackwave.png" "${ICON_DIR}/${BIN_NAME}.png"
  fi
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "${APP_DIR}" >/dev/null 2>&1 || true
  fi
  if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    gtk-update-icon-cache -q -t "${PREFIX}/share/icons/hicolor" >/dev/null 2>&1 || true
  fi
fi

# Optional "Start at login" entry for the user running the installer.
if [ "${DO_AUTOSTART}" -eq 1 ]; then
  mkdir -p "$(dirname "${AUTOSTART_FILE}")"
  cat > "${AUTOSTART_FILE}" <<EOF
[Desktop Entry]
Type=Application
Name=Clackwave
Comment=Mechanical keyboard sounds while you type
Exec="${TARGET_BIN}" --background
Icon=clackwave
Terminal=false
Categories=Utility;AudioVideo;
X-GNOME-Autostart-enabled=true
StartupWMClass=clackwave
EOF
  echo "Enabled autostart: ${AUTOSTART_FILE}"
fi

if command -v "${TARGET_BIN}" >/dev/null 2>&1; then
  "${TARGET_BIN}" --version || true
fi

echo
echo "Done. Run '${TARGET_BIN}' or choose Clackwave in your application menu."
case ":${PATH}:" in
  *":${BIN_DIR}:"*) ;;
  *)
    echo "Note: ${BIN_DIR} is not in your PATH. Add it to run 'clackwave' directly, or use the full path."
    ;;
esac
if [ "${SYSTEM_INSTALL}" -eq 0 ]; then
  echo "Uninstall later with: ${SCRIPT_DIR}/uninstall.sh${PREFIX:+ --prefix \"${PREFIX}\"}"
fi
echo
echo "Keyboard input on Linux:"
echo "  Clackwave reads /dev/input/event* (evdev) so it works in every application."
echo "  If your user cannot open those devices, add yourself to the 'input' group:"
echo "      sudo usermod -aG input \"\$USER\"    (then log out and back in)"
echo "  On X11 desktops without evdev access, Clackwave falls back to XInput2 raw key events."
echo "  Audio uses PulseAudio/PipeWire (libpulse-simple.so.0) or ALSA (libasound.so.2)."
echo "  Settings live in $(user_config_home)/Clackwave (or 'data/' next to the binary when portable.flag exists)."
