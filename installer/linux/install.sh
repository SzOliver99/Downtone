#!/usr/bin/env bash
set -euo pipefail

# Downtone Linux Installer
# Default: per-user install (~/.local/bin + ~/.local/share/applications, no sudo required)
# Optional: --system installs into /usr/local/bin + /usr/share/applications (uses sudo)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

SYSTEM_INSTALL=0
SKIP_BUILD=0
CUSTOM_TITLEBAR="auto"

usage() {
    cat <<EOF
Usage: $(basename "$0") [OPTIONS]

Options:
  --user               Install for the current user (~/.local/bin) [default]
  --system             Install system-wide (/usr/local/bin, requires sudo)
  --custom-titlebar    Launch desktop entry with --custom-titlebar (default on WSL)
  --native-titlebar    Launch desktop entry without --custom-titlebar
  --skip-build         Install existing target/release/downtone without rebuilding
  -h, --help           Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --user) SYSTEM_INSTALL=0; shift ;;
        --system) SYSTEM_INSTALL=1; shift ;;
        --custom-titlebar) CUSTOM_TITLEBAR="yes"; shift ;;
        --native-titlebar) CUSTOM_TITLEBAR="no"; shift ;;
        --skip-build) SKIP_BUILD=1; shift ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $1" >&2; usage; exit 1 ;;
    esac
done

if [[ "$CUSTOM_TITLEBAR" == "auto" ]]; then
    if [[ -n "${WSL_DISTRO_NAME:-}" ]] || grep -qi microsoft /proc/version 2>/dev/null; then
        CUSTOM_TITLEBAR="yes"
    else
        CUSTOM_TITLEBAR="no"
    fi
fi

cd "$REPO_ROOT"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
    echo "==> Building Downtone (release)..."
    cargo build --release
fi

BIN_SRC="$REPO_ROOT/target/release/downtone"
if [[ ! -f "$BIN_SRC" ]]; then
    echo "Error: release binary not found at $BIN_SRC" >&2
    exit 1
fi

if [[ "$SYSTEM_INSTALL" -eq 1 ]]; then
    PREFIX="/usr/local"
    BIN_DIR="$PREFIX/bin"
    APP_DIR="/usr/share/applications"
    ICON_BASE="/usr/share/icons/hicolor"
    SUDO="sudo"
else
    BIN_DIR="${HOME}/.local/bin"
    APP_DIR="${XDG_DATA_HOME:-${HOME}/.local/share}/applications"
    ICON_BASE="${XDG_DATA_HOME:-${HOME}/.local/share}/icons/hicolor"
    SUDO=""
fi

EXEC_LINE="$BIN_DIR/downtone"
if [[ "$CUSTOM_TITLEBAR" == "yes" ]]; then
    EXEC_LINE="$BIN_DIR/downtone --custom-titlebar"
fi

echo "==> Installing binary to $BIN_DIR/downtone"
$SUDO install -d "$BIN_DIR" "$APP_DIR" "$ICON_BASE/scalable/apps" "$ICON_BASE/256x256/apps"
$SUDO install -m 755 "$BIN_SRC" "$BIN_DIR/downtone"

echo "==> Installing application icons"
$SUDO install -m 644 "$REPO_ROOT/assets/icons/downtone.svg" "$ICON_BASE/scalable/apps/downtone.svg"
$SUDO install -m 644 "$REPO_ROOT/assets/icons/downtone.png" "$ICON_BASE/256x256/apps/downtone.png"

TMP_DESKTOP="$(mktemp)"
cat > "$TMP_DESKTOP" <<EOF
[Desktop Entry]
Type=Application
Name=Downtone
GenericName=Audio & Video Downloader
Comment=Native GPUI desktop audio & video downloader built with Rust and yt-dlp
Exec=$EXEC_LINE
Icon=downtone
Terminal=false
Categories=AudioVideo;Audio;Video;Network;
StartupNotify=true
StartupWMClass=downtone
EOF

echo "==> Installing desktop entry to $APP_DIR/downtone.desktop"
$SUDO install -m 644 "$TMP_DESKTOP" "$APP_DIR/downtone.desktop"
rm -f "$TMP_DESKTOP"

if command -v update-desktop-database >/dev/null 2>&1; then
    $SUDO update-desktop-database "$APP_DIR" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
    $SUDO gtk-update-icon-cache -f -t "$ICON_BASE" >/dev/null 2>&1 || true
fi

echo ""
echo "Downtone installed successfully!"
echo "  Binary:   $BIN_DIR/downtone"
echo "  Launcher: $APP_DIR/downtone.desktop"

if [[ "$SYSTEM_INSTALL" -eq 0 && ":$PATH:" != *":$BIN_DIR:"* ]]; then
    echo ""
    echo "Note: $BIN_DIR is not currently in your PATH."
    echo "Add this line to your ~/.bashrc or ~/.zshrc:"
    echo "  export PATH=\"\$HOME/.local/bin:\$PATH\""
fi
