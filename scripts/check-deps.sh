#!/usr/bin/env bash
set -euo pipefail

# Blitz dependency checker & installer for macOS and Linux.
# Usage:
#   ./scripts/check-deps.sh              # check build + runtime deps, report missing
#   ./scripts/check-deps.sh --install    # check and install missing deps (prompts unless --yes)
#   ./scripts/check-deps.sh --runtime    # check runtime deps only
#   ./scripts/check-deps.sh --quiet      # only print output when something is missing

MODE="build"
AUTO_INSTALL=0
ASSUME_YES=0
QUIET=0
LOG_FILE="${TMPDIR:-/tmp}/blitz-deps.log"

for arg in "$@"; do
  case "$arg" in
    --install)  AUTO_INSTALL=1 ;;
    --yes|-y)   AUTO_INSTALL=1; ASSUME_YES=1 ;;
    --runtime)  MODE="runtime" ;;
    --build)    MODE="build" ;;
    --quiet|-q) QUIET=1 ;;
    --help|-h)
      cat <<'EOF'
Usage: scripts/check-deps.sh [OPTIONS]
  --build       Check build + runtime dependencies (default)
  --runtime     Check runtime dependencies only
  --install     Offer to install missing dependencies
  --yes, -y     Install missing dependencies without prompting
  --quiet, -q   Suppress output when all dependencies are present
EOF
      exit 0
      ;;
    *)
      echo "Unknown option: $arg" >&2
      exit 2
      ;;
  esac
done

: >"$LOG_FILE" 2>/dev/null || LOG_FILE="/dev/null"
on_err() {
  local line="$1" cmd="$2" code="$3"
  echo "[blitz-deps] ERROR (exit $code) at line $line: $cmd" | tee -a "$LOG_FILE" >&2
  [ "$LOG_FILE" != "/dev/null" ] && echo "[blitz-deps] Log saved to: $LOG_FILE" >&2
}
trap 'on_err $LINENO "$BASH_COMMAND" $?' ERR

OS="$(uname -s)"
ARCH="$(uname -m)"
MISSING_ITEMS=()
MISSING_PKGS=()

log() {
  if [ "$QUIET" -eq 0 ]; then
    echo "$@"
  fi
}

log_file_only() {
  echo "[$(date '+%Y-%m-%d %H:%M:%S' 2>/dev/null || echo 'now')] $*" >>"$LOG_FILE" 2>/dev/null || true
}

confirm_install() {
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

version_ge() {
  local a_maj a_min b_maj b_min
  a_maj="${1%%.*}"
  a_min="${1#*.}"; a_min="${a_min%%.*}"
  b_maj="${2%%.*}"
  b_min="${2#*.}"; b_min="${b_min%%.*}"
  [ "${a_maj:-0}" -gt "$b_maj" ] || { [ "${a_maj:-0}" -eq "$b_maj" ] && [ "${a_min:-0}" -ge "$b_min" ]; }
}

check_rust() {
  if ! command -v cargo >/dev/null 2>&1 || ! command -v rustc >/dev/null 2>&1; then
    MISSING_ITEMS+=("Rust toolchain (cargo / rustc >= 1.83) — https://rustup.rs")
    return 1
  fi
  local ver
  ver="$(rustc --version 2>/dev/null | awk '{print $2}')"
  if [ -z "$ver" ] || ! version_ge "$ver" "1.83"; then
    MISSING_ITEMS+=("Rust >= 1.83 (found ${ver:-unknown}) — run: rustup update stable")
    return 1
  fi
  return 0
}

install_rust() {
  log_file_only "Installing/updating Rust toolchain"
  if command -v rustup >/dev/null 2>&1; then
    rustup update stable 2>&1 | tee -a "$LOG_FILE"
  else
    command -v curl >/dev/null 2>&1 || { echo "error: 'curl' is required to install rustup." >&2; return 1; }
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y 2>&1 | tee -a "$LOG_FILE"
    # shellcheck disable=SC1091
    [ -f "${HOME}/.cargo/env" ] && . "${HOME}/.cargo/env"
  fi
}

check_macos() {
  MISSING_ITEMS=()

  if [ "$ARCH" != "arm64" ]; then
    if ! pkgutil --pkg-info=com.apple.pkg.RosettaUpdateAuto >/dev/null 2>&1 && ! arch -arm64 /usr/bin/true 2>/dev/null; then
      MISSING_ITEMS+=("Rosetta 2 (needed on Intel Macs for arm64 release binaries) — softwareupdate --install-rosetta")
    fi
  fi

  if [ "$MODE" = "build" ]; then
    if ! xcode-select -p >/dev/null 2>&1 || ! command -v cc >/dev/null 2>&1; then
      MISSING_ITEMS+=("Xcode Command Line Tools (cc/clang/linker) — xcode-select --install")
    elif ! xcrun --show-sdk-path >/dev/null 2>&1; then
      MISSING_ITEMS+=("Xcode CLT SDK / license not accepted — run: sudo xcodebuild -license accept (or xcode-select --install)")
    fi
    check_rust || true
  fi

  if [ "${#MISSING_ITEMS[@]}" -eq 0 ]; then
    log "✓ All macOS ${MODE} dependencies are installed."
    return 0
  fi

  echo "Missing macOS ${MODE} dependencies:" >&2
  for item in "${MISSING_ITEMS[@]}"; do
    echo "  - $item" >&2
  done

  if [ "$AUTO_INSTALL" -eq 1 ]; then
    if ! xcode-select -p >/dev/null 2>&1 || ! command -v cc >/dev/null 2>&1; then
      if confirm_install "Trigger Xcode Command Line Tools installer?"; then
        xcode-select --install || true
        echo "Finish the Xcode CLT GUI prompt, then re-run your build." >&2
      fi
    fi
    if ! check_rust >/dev/null 2>&1; then
      if confirm_install "Install/update Rust toolchain via rustup?"; then
        install_rust
      fi
    fi
    if [ "$ARCH" != "arm64" ] && ! arch -arm64 /usr/bin/true 2>/dev/null; then
      if confirm_install "Install Rosetta 2?"; then
        softwareupdate --install-rosetta --agree-to-license || true
      fi
    fi
    return 0
  fi

  echo "" >&2
  echo "Run './scripts/check-deps.sh --install' (or install manually above) to fix." >&2
  return 1
}

detect_linux_pm() {
  if [ -f /etc/NIXOS ] || command -v nixos-rebuild >/dev/null 2>&1; then echo "nixos"
  elif command -v apt-get >/dev/null 2>&1; then echo "apt"
  elif command -v dnf >/dev/null 2>&1; then echo "dnf"
  elif command -v yum >/dev/null 2>&1; then echo "yum"
  elif command -v pacman >/dev/null 2>&1; then echo "pacman"
  elif command -v zypper >/dev/null 2>&1; then echo "zypper"
  elif command -v apk >/dev/null 2>&1; then echo "apk"
  elif command -v xbps-install >/dev/null 2>&1; then echo "xbps"
  else echo "unknown"
  fi
}

linux_pkg_for() {
  local pm="$1" key="$2"
  case "$pm:$key" in
    apt:cc)            echo "build-essential" ;;
    apt:pkg-config)    echo "pkg-config" ;;
    apt:webkit-dev)    echo "libwebkit2gtk-4.1-dev" ;;
    apt:gtk-dev)       echo "libgtk-3-dev" ;;
    apt:indicator-dev) echo "libayatana-appindicator3-dev" ;;
    apt:rsvg-dev)      echo "librsvg2-dev" ;;
    apt:webkit-rt)     echo "libwebkit2gtk-4.1-0" ;;
    apt:gtk-rt)        echo "libgtk-3-0" ;;
    apt:indicator-rt)  echo "libayatana-appindicator3-1" ;;
    apt:rsvg-rt)       echo "librsvg2-2" ;;
    apt:xdg)           echo "xdg-utils" ;;

    dnf:cc|yum:cc)                   echo "gcc gcc-c++" ;;
    dnf:pkg-config|yum:pkg-config)   echo "pkgconf-pkg-config" ;;
    dnf:webkit-dev|yum:webkit-dev)   echo "webkit2gtk4.1-devel" ;;
    dnf:gtk-dev|yum:gtk-dev)         echo "gtk3-devel" ;;
    dnf:indicator-dev|yum:indicator-dev) echo "libayatana-appindicator-gtk3-devel" ;;
    dnf:rsvg-dev|yum:rsvg-dev)       echo "librsvg2-devel" ;;
    dnf:webkit-rt|yum:webkit-rt)     echo "webkit2gtk4.1" ;;
    dnf:gtk-rt|yum:gtk-rt)           echo "gtk3" ;;
    dnf:indicator-rt|yum:indicator-rt) echo "libayatana-appindicator-gtk3" ;;
    dnf:rsvg-rt|yum:rsvg-rt)         echo "librsvg2" ;;
    dnf:xdg|yum:xdg)                 echo "xdg-utils" ;;

    pacman:cc)            echo "base-devel" ;;
    pacman:pkg-config)    echo "pkgconf" ;;
    pacman:webkit-dev)    echo "webkit2gtk-4.1" ;;
    pacman:gtk-dev)       echo "gtk3" ;;
    pacman:indicator-dev) echo "libayatana-appindicator" ;;
    pacman:rsvg-dev)      echo "librsvg" ;;
    pacman:webkit-rt)     echo "webkit2gtk-4.1" ;;
    pacman:gtk-rt)        echo "gtk3" ;;
    pacman:indicator-rt)  echo "libayatana-appindicator" ;;
    pacman:rsvg-rt)       echo "librsvg" ;;
    pacman:xdg)           echo "xdg-utils" ;;

    zypper:cc)            echo "gcc gcc-c++" ;;
    zypper:pkg-config)    echo "pkg-config" ;;
    zypper:webkit-dev)    echo "webkit2gtk3-devel" ;;
    zypper:gtk-dev)       echo "gtk3-devel" ;;
    zypper:indicator-dev) echo "libayatana-appindicator3-devel" ;;
    zypper:rsvg-dev)      echo "librsvg-devel" ;;
    zypper:webkit-rt)     echo "libwebkit2gtk-4_1-0" ;;
    zypper:gtk-rt)        echo "libgtk-3-0" ;;
    zypper:indicator-rt)  echo "libayatana-appindicator3-1" ;;
    zypper:rsvg-rt)       echo "librsvg-2-2" ;;
    zypper:xdg)           echo "xdg-utils" ;;

    apk:cc)            echo "build-base" ;;
    apk:pkg-config)    echo "pkgconf" ;;
    apk:webkit-dev)    echo "webkit2gtk-dev" ;;
    apk:gtk-dev)       echo "gtk+3.0-dev" ;;
    apk:indicator-dev) echo "libayatana-appindicator-dev" ;;
    apk:rsvg-dev)      echo "librsvg-dev" ;;
    apk:webkit-rt)     echo "webkit2gtk" ;;
    apk:gtk-rt)        echo "gtk+3.0" ;;
    apk:indicator-rt)  echo "libayatana-appindicator" ;;
    apk:rsvg-rt)       echo "librsvg" ;;
    apk:xdg)           echo "xdg-utils" ;;

    xbps:cc)            echo "base-devel" ;;
    xbps:pkg-config)    echo "pkg-config" ;;
    xbps:webkit-dev)    echo "webkit2gtk-devel" ;;
    xbps:gtk-dev)       echo "gtk+3-devel" ;;
    xbps:indicator-dev) echo "libayatana-appindicator-devel" ;;
    xbps:rsvg-dev)      echo "librsvg-devel" ;;
    xbps:webkit-rt)     echo "webkit2gtk" ;;
    xbps:gtk-rt)        echo "gtk+3" ;;
    xbps:indicator-rt)  echo "libayatana-appindicator" ;;
    xbps:rsvg-rt)       echo "librsvg" ;;
    xbps:xdg)           echo "xdg-utils" ;;
    *) echo "" ;;
  esac
}

add_linux_pkg() {
  local pm="$1" key="$2"
  local pkg
  pkg="$(linux_pkg_for "$pm" "$key")"
  [ -n "$pkg" ] && MISSING_PKGS+=("$pkg")
}

has_shared_lib() {
  local pattern="$1"
  if command -v ldconfig >/dev/null 2>&1; then
    ldconfig -p 2>/dev/null | grep -q "$pattern" && return 0
  fi
  ls /usr/lib/"$pattern"* /usr/lib64/"$pattern"* /usr/lib/*/"$pattern"* /lib/"$pattern"* /lib/*/"$pattern"* >/dev/null 2>&1
}

linux_install_cmd() {
  local pm="$1"
  shift
  local pkgs="$*"
  case "$pm" in
    apt)    echo "sudo apt-get update && sudo apt-get install -y $pkgs" ;;
    dnf)    echo "sudo dnf install -y $pkgs" ;;
    yum)    echo "sudo yum install -y $pkgs" ;;
    pacman) echo "sudo pacman -S --needed --noconfirm $pkgs" ;;
    zypper) echo "sudo zypper install -y $pkgs" ;;
    apk)    echo "sudo apk add $pkgs" ;;
    xbps)   echo "sudo xbps-install -Sy $pkgs" ;;
    *)      echo "" ;;
  esac
}

run_linux_install() {
  local pm="$1"
  shift
  local sudo_cmd=""
  if [ "$(id -u)" -ne 0 ]; then
    if command -v sudo >/dev/null 2>&1; then
      sudo_cmd="sudo"
    else
      echo "error: root privileges required to install system packages (sudo not found)." >&2
      return 1
    fi
  fi
  log_file_only "Installing packages via $pm: $*"
  case "$pm" in
    apt)
      $sudo_cmd apt-get update 2>&1 | tee -a "$LOG_FILE"
      # shellcheck disable=SC2068
      $sudo_cmd apt-get install -y $@ 2>&1 | tee -a "$LOG_FILE"
      ;;
    dnf)
      # shellcheck disable=SC2068
      $sudo_cmd dnf install -y $@ 2>&1 | tee -a "$LOG_FILE"
      ;;
    yum)
      # shellcheck disable=SC2068
      $sudo_cmd yum install -y $@ 2>&1 | tee -a "$LOG_FILE"
      ;;
    pacman)
      # shellcheck disable=SC2068
      $sudo_cmd pacman -S --needed --noconfirm $@ 2>&1 | tee -a "$LOG_FILE"
      ;;
    zypper)
      # shellcheck disable=SC2068
      $sudo_cmd zypper install -y $@ 2>&1 | tee -a "$LOG_FILE"
      ;;
    apk)
      # shellcheck disable=SC2068
      $sudo_cmd apk add $@ 2>&1 | tee -a "$LOG_FILE"
      ;;
    xbps)
      # shellcheck disable=SC2068
      $sudo_cmd xbps-install -Sy $@ 2>&1 | tee -a "$LOG_FILE"
      ;;
    *)
      echo "Unsupported package manager ($pm). Please install the listed packages manually." >&2
      return 1
      ;;
  esac
}

collect_linux_missing() {
  local pm="$1"
  MISSING_ITEMS=()
  MISSING_PKGS=()
  NEED_RUST=0

  if [ "$MODE" = "build" ]; then
    if ! command -v cc >/dev/null 2>&1 && ! command -v gcc >/dev/null 2>&1 && ! command -v clang >/dev/null 2>&1; then
      MISSING_ITEMS+=("C/C++ compiler (cc/gcc/clang)")
      add_linux_pkg "$pm" "cc"
    fi
    if ! command -v pkg-config >/dev/null 2>&1; then
      MISSING_ITEMS+=("pkg-config")
      add_linux_pkg "$pm" "pkg-config"
    fi
    if command -v pkg-config >/dev/null 2>&1; then
      pkg-config --exists webkit2gtk-4.1 || { MISSING_ITEMS+=("webkit2gtk-4.1 dev headers"); add_linux_pkg "$pm" "webkit-dev"; }
      pkg-config --exists gtk+-3.0      || { MISSING_ITEMS+=("gtk+-3.0 dev headers");      add_linux_pkg "$pm" "gtk-dev"; }
      pkg-config --exists ayatana-appindicator3-0.1 || pkg-config --exists appindicator3-0.1 || {
        MISSING_ITEMS+=("ayatana-appindicator3-0.1 dev headers")
        add_linux_pkg "$pm" "indicator-dev"
      }
      pkg-config --exists librsvg-2.0   || { MISSING_ITEMS+=("librsvg-2.0 dev headers");   add_linux_pkg "$pm" "rsvg-dev"; }
    else
      MISSING_ITEMS+=("webkit2gtk-4.1, gtk+-3.0, ayatana-appindicator3-0.1, librsvg-2.0 dev headers")
      add_linux_pkg "$pm" "webkit-dev"
      add_linux_pkg "$pm" "gtk-dev"
      add_linux_pkg "$pm" "indicator-dev"
      add_linux_pkg "$pm" "rsvg-dev"
    fi
    check_rust || NEED_RUST=1
  else
    has_shared_lib "libwebkit2gtk-4.1.so" || { MISSING_ITEMS+=("libwebkit2gtk-4.1 runtime"); add_linux_pkg "$pm" "webkit-rt"; }
    has_shared_lib "libgtk-3.so"          || { MISSING_ITEMS+=("libgtk-3 runtime");          add_linux_pkg "$pm" "gtk-rt"; }
    if ! has_shared_lib "libayatana-appindicator3.so" && ! has_shared_lib "libappindicator3.so"; then
      MISSING_ITEMS+=("libayatana-appindicator3 runtime")
      add_linux_pkg "$pm" "indicator-rt"
    fi
    has_shared_lib "librsvg-2.so"         || { MISSING_ITEMS+=("librsvg-2 runtime");         add_linux_pkg "$pm" "rsvg-rt"; }
    command -v xdg-open >/dev/null 2>&1   || { MISSING_ITEMS+=("xdg-open (needed for OAuth2 browser login)"); add_linux_pkg "$pm" "xdg"; }
  fi
}

check_linux() {
  local pm
  pm="$(detect_linux_pm)"
  collect_linux_missing "$pm"

  if [ "${#MISSING_ITEMS[@]}" -eq 0 ]; then
    log "✓ All Linux ${MODE} dependencies are installed."
    if [ "$MODE" = "runtime" ] && [ -z "${DISPLAY:-}" ] && [ -z "${WAYLAND_DISPLAY:-}" ]; then
      log "  Note: No DISPLAY or WAYLAND_DISPLAY detected (GUI requires X11/Wayland; headless CLI mode works without it)."
    fi
    return 0
  fi

  echo "Missing Linux ${MODE} dependencies:" >&2
  for item in "${MISSING_ITEMS[@]}"; do
    echo "  - $item" >&2
  done

  if [ "$pm" = "nixos" ]; then
    echo "" >&2
    echo "NixOS detected. Enter a dev shell with:" >&2
    echo "  nix-shell -p pkg-config webkitgtk_4_1 gtk3 libayatana-appindicator librsvg rustc cargo gcc" >&2
    return 1
  fi

  local unique_pkgs=""
  if [ "${#MISSING_PKGS[@]}" -gt 0 ]; then
    unique_pkgs="$(printf '%s\n' ${MISSING_PKGS[*]} | awk '!seen[$0]++' | tr '\n' ' ')"
  fi

  local install_cmd=""
  if [ -n "$unique_pkgs" ]; then
    install_cmd="$(linux_install_cmd "$pm" "$unique_pkgs")"
  fi

  if [ "$AUTO_INSTALL" -eq 1 ]; then
    if [ -n "$unique_pkgs" ]; then
      if [ "$pm" = "unknown" ]; then
        echo "Could not detect package manager (apt/dnf/pacman/zypper/apk/xbps). Install missing packages manually." >&2
        return 1
      fi
      if confirm_install "Install missing system packages ($unique_pkgs)?"; then
        # shellcheck disable=SC2086
        run_linux_install "$pm" $unique_pkgs
      else
        return 1
      fi
    fi
    if [ "$NEED_RUST" -eq 1 ]; then
      if confirm_install "Install/update Rust toolchain via rustup?"; then
        install_rust
      else
        return 1
      fi
    fi
    # Re-verify after installation
    collect_linux_missing "$pm"
    if [ "${#MISSING_ITEMS[@]}" -eq 0 ]; then
      echo "✓ All Linux ${MODE} dependencies are now installed."
      return 0
    fi
    echo "⚠ Some dependencies are still missing after install:" >&2
    for item in "${MISSING_ITEMS[@]}"; do
      echo "  - $item" >&2
    done
    [ "$LOG_FILE" != "/dev/null" ] && echo "See log: $LOG_FILE" >&2
    return 1
  fi

  echo "" >&2
  if [ -n "$install_cmd" ]; then
    echo "Install system packages with:" >&2
    echo "  $install_cmd" >&2
  fi
  if [ "$NEED_RUST" -eq 1 ]; then
    echo "Install/update Rust with:" >&2
    echo "  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh" >&2
  fi
  echo "Or run: ./scripts/check-deps.sh --install" >&2
  return 1
}

case "$OS" in
  Darwin) check_macos ;;
  Linux)  check_linux ;;
  *)
    echo "Use scripts/check-deps.ps1 on Windows (detected OS: $OS)." >&2
    exit 1
    ;;
esac
