#!/usr/bin/env bash
set -euo pipefail

SYSTEM_UNINSTALL=0
PURGE_DATA=0

usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Options:
  --user         Uninstall per-user installation (~/.local/bin) [default]
  --system       Uninstall system-wide installation (/usr/local/bin, requires sudo)
  --purge        Also remove ~/.config/downtone and ~/.local/share/downtone
  -h, --help     Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --user) SYSTEM_UNINSTALL=0; shift ;;
        --system) SYSTEM_UNINSTALL=1; shift ;;
        --purge) PURGE_DATA=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
    esac
done

if [[ "$SYSTEM_UNINSTALL" -eq 1 ]]; then
    BIN_DIR="/usr/local/bin"
    APP_DIR="/usr/share/applications"
    ICON_BASE="/usr/share/icons/hicolor"
    SUDO="sudo"
else
    BIN_DIR="${HOME}/.local/bin"
    APP_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/applications"
    ICON_BASE="${XDG_DATA_HOME:-${HOME}/.local/share}/icons/hicolor"
    SUDO=""
fi

$SUDO rm -f \
    "$BIN_DIR/downtone" \
    "$APP_DIR/downtone.desktop" \
    "$ICON_BASE/scalable/apps/downtone.svg" \
    "$ICON_BASE/256x256/apps/downtone.png"

if command -v update-desktop-database >/dev/null 2>&1; then
    $SUDO update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi

if [[ "$PURGE_DATA" -eq 1 ]]; then
    rm -rf "${XDG_CONFIG_HOME:-${HOME}/.config}/downtone" "${XDG_DATA_HOME:-${HOME}/.local/share}/downtone"
    echo "Removed Downtone config and database."
fi

echo "Downtone uninstalled."
