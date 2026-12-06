#!/usr/bin/env bash
set -euo pipefail

# Blitz instant installer for macOS, Linux, and Windows (Git Bash/MSYS)
REPO="h3ma209/Blitz"
APP_NAME="Blitz"
VERSION="latest"
ASSUME_YES=0
LOG_FILE="${TMPDIR:-/tmp}/blitz-install.log"

for arg in "$@"; do
  case "$arg" in
    --yes|-y) ASSUME_YES=1 ;;
    --help|-h)
      cat <<'EOF'
Usage: install.sh [VERSION] [--yes]
  VERSION    Release tag (e.g. v0.2.35) or 'latest' (default)
  --yes, -y  Auto-confirm dependency installation prompts
EOF
      exit 0
      ;;
    *) VERSION="$arg" ;;
  esac
done

if [ "$VERSION" != "latest" ] && [[ "$VERSION" != v* ]]; then
  VERSION="v${VERSION}"
fi

: >"$LOG_FILE" 2>/dev/null || LOG_FILE="/dev/null"
log_msg() {
  echo "[$(date '+%Y-%m-%d %H:%M:%S' 2>/dev/null || echo 'now')] $*" >>"$LOG_FILE" 2>/dev/null || true
}

TMP_DIR=$(mktemp -d)
MOUNT_DIR=""

cleanup() {
  if [ -n "$MOUNT_DIR" ] && [ -d "$MOUNT_DIR" ]; then
    hdiutil detach "$MOUNT_DIR" -quiet 2>/dev/null || true
    rm -rf "$MOUNT_DIR" 2>/dev/null || true
  fi
  rm -rf "$TMP_DIR" 2>/dev/null || true
}
on_err() {
  local line="$1" cmd="$2" code="$3"
  echo "" >&2
  echo "error: Blitz installation failed (exit $code) at line $line: $cmd" >&2
  [ "$LOG_FILE" != "/dev/null" ] && echo "  Details logged to: $LOG_FILE" >&2
}
trap cleanup EXIT
trap 'on_err $LINENO "$BASH_COMMAND" $?' ERR

require_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "error: required tool '$1' is not installed. Please install '$1' and re-run." >&2
    exit 1
  fi
}

confirm_prompt() {
  local prompt="$1"
  if [ "$ASSUME_YES" -eq 1 ]; then
    return 0
  fi
  if [ -r /dev/tty ]; then
    printf "%s [y/N] " "$prompt"
    local reply=""
    read -r reply </dev/tty || true
    case "$reply" in
      [yY]|[yY][eE][sS]) return 0 ;;
      *) return 1 ;;
    esac
  fi
  return 1
}

require_cmd curl

if [ "$VERSION" = "latest" ]; then
  echo "⚡ Fetching latest release tag of Blitz..."
  LATEST_URL=$(curl -fsSLI -o /dev/null -w '%{url_effective}' -H "User-Agent: Blitz-Installer" "https://github.com/${REPO}/releases/latest" 2>>"$LOG_FILE" || true)
  TAG="${LATEST_URL##*/}"
  if [[ "$TAG" == v* ]]; then
    VERSION="$TAG"
    BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
  else
    BASE_URL="https://github.com/${REPO}/releases/latest/download"
  fi
else
  BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
fi

echo "⚡ Installing Blitz ${VERSION}..."
log_msg "Installing Blitz ${VERSION} on $(uname -s) $(uname -m)"

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Darwin)
    require_cmd hdiutil
    if [ "$ARCH" != "arm64" ]; then
      if ! pkgutil --pkg-info=com.apple.pkg.RosettaUpdateAuto >/dev/null 2>&1 && ! arch -arm64 /usr/bin/true 2>/dev/null; then
        echo "Warning: Rosetta 2 is not installed (needed on Intel Macs to run arm64 Blitz)."
        if confirm_prompt "Install Rosetta 2 now?"; then
          softwareupdate --install-rosetta --agree-to-license 2>&1 | tee -a "$LOG_FILE" || true
        else
          echo "  Run manually later: softwareupdate --install-rosetta --agree-to-license"
        fi
      fi
    fi

    if pgrep -x "Blitz" >/dev/null 2>&1; then
      echo "⚠ Blitz is currently running. Please quit Blitz before upgrading if replacement fails."
    fi

    APP_PARENT="/Applications"
    if [ ! -w "$APP_PARENT" ]; then
      APP_PARENT="${HOME}/Applications"
      mkdir -p "$APP_PARENT"
      echo "Note: /Applications is not writable; installing to ${APP_PARENT}/Blitz.app instead."
    fi
    APP_DEST="${APP_PARENT}/Blitz.app"

    DMG_URL="${BASE_URL}/Blitz-macos-arm64.dmg"
    echo "Downloading ${DMG_URL}..."
    curl -fSL --retry 3 --retry-delay 2 --progress-bar -o "${TMP_DIR}/Blitz.dmg" "$DMG_URL" 2>>"$LOG_FILE"

    echo "Mounting DMG..."
    MOUNT_DIR=$(mktemp -d)
    hdiutil attach "${TMP_DIR}/Blitz.dmg" -mountpoint "$MOUNT_DIR" -nobrowse -quiet

    echo "Installing to ${APP_DEST}..."
    rm -rf "$APP_DEST"
    cp -R "${MOUNT_DIR}/Blitz.app" "$APP_PARENT/"

    # Strip Gatekeeper quarantine automatically
    echo "Bypassing macOS Gatekeeper quarantine..."
    xattr -cr "$APP_DEST" 2>/dev/null || true
    xattr -rd com.apple.quarantine "$APP_DEST" 2>/dev/null || true

    # Link CLI into ~/.local/bin
    mkdir -p "${HOME}/.local/bin"
    ln -sf "${APP_DEST}/Contents/MacOS/Blitz" "${HOME}/.local/bin/blitz"

    hdiutil detach "$MOUNT_DIR" -quiet
    MOUNT_DIR=""

    echo ""
    echo "✓ Blitz successfully installed to ${APP_DEST}!"
    echo "  Gatekeeper quarantine removed: xattr -cr ${APP_DEST}"
    echo "  CLI linked to ~/.local/bin/blitz"
    echo "  You can open it from Spotlight, Launchpad, or by typing: open \"${APP_DEST}\""
    ;;

  Linux)
    require_cmd tar
    require_cmd gzip
    if [ "$ARCH" != "x86_64" ] && [ "$ARCH" != "amd64" ]; then
      echo "error: Prebuilt Linux releases are x86_64 only (detected: $ARCH)." >&2
      echo "  Build from source instead:" >&2
      echo "    git clone https://github.com/${REPO}.git && cd Blitz && make install-deps && make install" >&2
      exit 1
    fi

    TAR_URL="${BASE_URL}/blitz-linux-x86_64.tar.gz"
    INSTALL_DIR="${HOME}/.local/bin"
    mkdir -p "$INSTALL_DIR"
    echo "Downloading ${TAR_URL}..."
    curl -fSL --retry 3 --retry-delay 2 --progress-bar -o "${TMP_DIR}/blitz.tar.gz" "$TAR_URL" 2>>"$LOG_FILE"
    tar -xzf "${TMP_DIR}/blitz.tar.gz" -C "$INSTALL_DIR"

    echo "Configuring permissions..."
    chmod +x "${INSTALL_DIR}/blitz"

    # Mark as trusted in desktop environments (GNOME/KDE)
    gio set "${INSTALL_DIR}/blitz" metadata::trusted true 2>/dev/null || true

    # Create desktop shortcut for application menu
    DESKTOP_DIR="${HOME}/.local/share/applications"
    if [ -d "$DESKTOP_DIR" ] || mkdir -p "$DESKTOP_DIR" 2>/dev/null; then
      cat > "${DESKTOP_DIR}/blitz.desktop" <<EOF
[Desktop Entry]
Name=Blitz
Comment=High-performance API Client
Exec=${INSTALL_DIR}/blitz
Icon=utilities-terminal
Terminal=false
Type=Application
Categories=Development;
EOF
      chmod +x "${DESKTOP_DIR}/blitz.desktop" 2>/dev/null || true
      gio set "${DESKTOP_DIR}/blitz.desktop" metadata::trusted true 2>/dev/null || true
      update-desktop-database "$DESKTOP_DIR" 2>/dev/null || true
    fi

    echo ""
    echo "✓ Blitz successfully installed to ${INSTALL_DIR}/blitz!"
    echo "  Execution permissions set: chmod +x"
    echo "  Desktop entry created: ~/.local/share/applications/blitz.desktop"
    if [[ ":$PATH:" != *":${INSTALL_DIR}:"* ]]; then
      echo "  Note: Add ${INSTALL_DIR} to your PATH if not already present:"
      echo "        export PATH=\"\$HOME/.local/bin:\$PATH\""
    fi

    # Check Linux runtime shared libraries (WebKitGTK / GTK3 / AppIndicator / librsvg)
    MISSING_SO=""
    if command -v ldd >/dev/null 2>&1; then
      MISSING_SO="$(ldd "${INSTALL_DIR}/blitz" 2>/dev/null | awk '/not found/{print $1}' | sort -u | tr '\n' ' ')"
    fi
    if [ -n "$MISSING_SO" ]; then
      echo ""
      echo "⚠ Missing runtime shared libraries required by Blitz:"
      echo "  ${MISSING_SO}"
      PM=""
      PM_CMD=""
      if [ -f /etc/NIXOS ] || command -v nixos-rebuild >/dev/null 2>&1; then
        PM="nixos"
      elif command -v apt-get >/dev/null 2>&1; then
        PM="apt"
        PM_PKGS="libwebkit2gtk-4.1-0 libgtk-3-0 libayatana-appindicator3-1 librsvg2-2 xdg-utils"
        PM_CMD="sudo apt-get update && sudo apt-get install -y ${PM_PKGS}"
      elif command -v dnf >/dev/null 2>&1; then
        PM="dnf"
        PM_PKGS="webkit2gtk4.1 gtk3 libayatana-appindicator-gtk3 librsvg2 xdg-utils"
        PM_CMD="sudo dnf install -y ${PM_PKGS}"
      elif command -v yum >/dev/null 2>&1; then
        PM="yum"
        PM_PKGS="webkit2gtk4.1 gtk3 libayatana-appindicator-gtk3 librsvg2 xdg-utils"
        PM_CMD="sudo yum install -y ${PM_PKGS}"
      elif command -v pacman >/dev/null 2>&1; then
        PM="pacman"
        PM_PKGS="webkit2gtk-4.1 gtk3 libayatana-appindicator librsvg xdg-utils"
        PM_CMD="sudo pacman -S --needed --noconfirm ${PM_PKGS}"
      elif command -v zypper >/dev/null 2>&1; then
        PM="zypper"
        PM_PKGS="libwebkit2gtk-4_1-0 libgtk-3-0 libayatana-appindicator3-1 librsvg-2-2 xdg-utils"
        PM_CMD="sudo zypper install -y ${PM_PKGS}"
      elif command -v apk >/dev/null 2>&1; then
        PM="apk"
        PM_PKGS="webkit2gtk gtk+3.0 libayatana-appindicator librsvg xdg-utils"
        PM_CMD="sudo apk add ${PM_PKGS}"
      elif command -v xbps-install >/dev/null 2>&1; then
        PM="xbps"
        PM_PKGS="webkit2gtk gtk+3 libayatana-appindicator librsvg xdg-utils"
        PM_CMD="sudo xbps-install -Sy ${PM_PKGS}"
      fi

      if [ "$PM" = "nixos" ]; then
        echo "  NixOS detected. Run with: nix-shell -p webkitgtk_4_1 gtk3 libayatana-appindicator librsvg"
      elif [ -n "$PM_CMD" ]; then
        if confirm_prompt "Install missing Linux runtime dependencies now?"; then
          SUDO=""
          if [ "$(id -u)" -ne 0 ]; then
            if command -v sudo >/dev/null 2>&1; then
              SUDO="sudo"
            else
              echo "  error: sudo not found; run as root: ${PM_CMD}" >&2
              exit 1
            fi
          fi
          case "$PM" in
            apt)    $SUDO apt-get update 2>&1 | tee -a "$LOG_FILE" && $SUDO apt-get install -y $PM_PKGS 2>&1 | tee -a "$LOG_FILE" ;;
            dnf)    $SUDO dnf install -y $PM_PKGS 2>&1 | tee -a "$LOG_FILE" ;;
            yum)    $SUDO yum install -y $PM_PKGS 2>&1 | tee -a "$LOG_FILE" ;;
            pacman) $SUDO pacman -S --needed --noconfirm $PM_PKGS 2>&1 | tee -a "$LOG_FILE" ;;
            zypper) $SUDO zypper install -y $PM_PKGS 2>&1 | tee -a "$LOG_FILE" ;;
            apk)    $SUDO apk add $PM_PKGS 2>&1 | tee -a "$LOG_FILE" ;;
            xbps)   $SUDO xbps-install -Sy $PM_PKGS 2>&1 | tee -a "$LOG_FILE" ;;
          esac
        else
          echo "  Install them manually before launching Blitz:"
          echo "    ${PM_CMD}"
        fi
      else
        echo "  Please install WebKitGTK 4.1, GTK 3, libayatana-appindicator3, and librsvg using your distro's package manager."
      fi
    fi

    if [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
      echo "  Note: No DISPLAY or WAYLAND_DISPLAY detected (GUI needs X11/Wayland; headless CLI mode works without it)."
    fi
    ;;

  MINGW*|MSYS*|CYGWIN*)
    require_cmd unzip
    ZIP_URL="${BASE_URL}/blitz-windows-x86_64.zip"
    INSTALL_DIR="${LOCALAPPDATA:-$HOME/AppData/Local}/Blitz"
    mkdir -p "$INSTALL_DIR"
    TMP_ZIP="${TMP_DIR}/blitz.zip"
    echo "Downloading ${ZIP_URL}..."
    curl -fSL --retry 3 --retry-delay 2 --progress-bar -o "$TMP_ZIP" "$ZIP_URL" 2>>"$LOG_FILE"
    unzip -o -q "$TMP_ZIP" -d "$INSTALL_DIR"
    chmod +x "${INSTALL_DIR}/blitz.exe" 2>/dev/null || true

    # Strip Windows SmartScreen Mark-of-the-Web quarantine & check WebView2 / VC++ runtime
    echo "Bypassing Windows SmartScreen Mark-of-the-Web..."
    WIN_EXE_PATH=$(cygpath -w "${INSTALL_DIR}/blitz.exe" 2>/dev/null || echo "${INSTALL_DIR}\\blitz.exe")
    WIN_DIR_PATH=$(cygpath -w "${INSTALL_DIR}" 2>/dev/null || echo "${INSTALL_DIR}")
    powershell.exe -NoProfile -Command "
      Unblock-File -Path '${WIN_EXE_PATH}' -ErrorAction SilentlyContinue;
      \$up = [Environment]::GetEnvironmentVariable('Path', 'User');
      \$parts = @(); if (\$up) { \$parts = \$up -split ';' | Where-Object { \$_ -ne '' } };
      if (\$parts -notcontains '${WIN_DIR_PATH}') {
        [Environment]::SetEnvironmentVariable('Path', ((\$parts + '${WIN_DIR_PATH}') -join ';'), 'User')
      };
      \$wv2 = @('HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}','HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}','HKCU:\Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}') | Where-Object { Test-Path \$_ };
      if (-not \$wv2) { Write-Host '⚠ Microsoft Edge WebView2 Runtime not detected. Install: winget install Microsoft.EdgeWebView2Runtime' -ForegroundColor Yellow };
      if (-not (Test-Path \"\$env:SystemRoot\System32\vcruntime140.dll\")) { Write-Host '⚠ vcruntime140.dll not found. Install: winget install Microsoft.VCRedist.2015+.x64' -ForegroundColor Yellow }
    " 2>/dev/null || true

    echo ""
    echo "✓ Blitz successfully installed to ${INSTALL_DIR}/blitz.exe"
    echo "  Windows SmartScreen quarantine unblocked: Unblock-File"
    echo "  Launch it by typing: blitz (or ${INSTALL_DIR}/blitz.exe)"
    ;;

  *)
    echo "Unsupported OS: $OS" >&2
    exit 1
    ;;
esac
