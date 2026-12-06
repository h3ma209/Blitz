#!/usr/bin/env bash
set -euo pipefail

# Build macOS (arm64), Linux (x86_64 via Docker), and Windows (x86_64 via cargo-xwin)
# locally, generate SHA256SUMS, and upload to GitHub Releases via `gh`.
#
# Usage:
#   ./scripts/release-local.sh            # builds + uploads tag from Cargo.toml (vX.Y.Z)
#   ./scripts/release-local.sh --build-only  # builds dist/ without uploading

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

BUILD_ONLY=false
if [[ "${1:-}" == "--build-only" ]]; then
  BUILD_ONLY=true
fi

VERSION="$(awk -F'"' '/^version =/{print $2; exit}' Cargo.toml)"
TAG="v${VERSION}"
DIST_DIR="${ROOT_DIR}/dist"

echo "⚡ Blitz local 3-OS release build for ${TAG}"
rm -rf "$DIST_DIR"
mkdir -p "$DIST_DIR"

# 1. macOS (native arm64)
echo ""
echo "=== [1/4] Building macOS Apple Silicon (aarch64-apple-darwin) ==="
cargo build --release --locked
make dmg-only
cp target/Blitz.dmg "${DIST_DIR}/Blitz-macos-arm64.dmg"
cp target/release/blitz "${DIST_DIR}/blitz"
tar -czf "${DIST_DIR}/blitz-macos-arm64.tar.gz" -C "$DIST_DIR" blitz
rm -f "${DIST_DIR}/blitz"

# 1b. macOS Intel (x86_64-apple-darwin)
echo ""
echo "=== [2/4] Building macOS Intel (x86_64-apple-darwin) ==="
rustup target add x86_64-apple-darwin
cargo build --release --locked --target x86_64-apple-darwin
make dmg-only RELEASE_BIN="target/x86_64-apple-darwin/release/blitz"
cp target/Blitz.dmg "${DIST_DIR}/Blitz-macos-x86_64.dmg"
cp target/x86_64-apple-darwin/release/blitz "${DIST_DIR}/blitz"
tar -czf "${DIST_DIR}/blitz-macos-x86_64.tar.gz" -C "$DIST_DIR" blitz
rm -f "${DIST_DIR}/blitz"

# 2. Windows (x86_64-pc-windows-msvc via cargo-xwin + Homebrew LLVM)
echo ""
echo "=== [3/4] Building Windows (x86_64-pc-windows-msvc) ==="
if [[ -d /opt/homebrew/opt/llvm/bin ]]; then
  export PATH="/opt/homebrew/opt/llvm/bin:${PATH}"
elif [[ -d /usr/local/opt/llvm/bin ]]; then
  export PATH="/usr/local/opt/llvm/bin:${PATH}"
fi
cargo xwin build --release --locked --target x86_64-pc-windows-msvc
cp target/x86_64-pc-windows-msvc/release/blitz.exe "${DIST_DIR}/blitz.exe"
(cd "$DIST_DIR" && zip -q -9 blitz-windows-x86_64.zip blitz.exe)
rm -f "${DIST_DIR}/blitz.exe"

# 3. Linux (x86_64 via Ubuntu 24.04 Docker container)
echo ""
echo "=== [4/4] Building Linux (x86_64-unknown-linux-gnu via Docker) ==="
docker run --rm --platform linux/amd64 \
  -v "${ROOT_DIR}:/work" \
  -v blitz-linux-cargo-cache:/root/.cargo/registry \
  -v blitz-linux-target-cache:/work/target-linux \
  -w /work \
  ubuntu:24.04 bash -lc '
    set -euo pipefail
    export DEBIAN_FRONTEND=noninteractive
    apt-get update -qq
    apt-get install -y -qq \
      curl ca-certificates pkg-config build-essential libssl-dev \
      libwebkit2gtk-4.1-dev libgtk-3-dev \
      libayatana-appindicator3-dev librsvg2-dev patchelf
    if ! command -v cargo >/dev/null 2>&1; then
      curl -fsSL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
    fi
    export PATH="/root/.cargo/bin:${PATH}"
    CARGO_TARGET_DIR=/work/target-linux cargo build --release --locked
    if readelf -d /work/target-linux/release/blitz | grep -qi "libxdo"; then
      echo "ERROR: Linux blitz binary must not have a DT_NEEDED entry for libxdo" >&2
      exit 1
    fi
    cp /work/target-linux/release/blitz /work/dist/blitz
    tar -czf /work/dist/blitz-linux-x86_64.tar.gz -C /work/dist blitz
    rm -f /work/dist/blitz
  '

# 4. Checksums
echo ""
echo "=== Generating SHA256SUMS ==="
(
  cd "$DIST_DIR"
  shasum -a 256 Blitz-macos-arm64.dmg blitz-macos-arm64.tar.gz Blitz-macos-x86_64.dmg blitz-macos-x86_64.tar.gz blitz-linux-x86_64.tar.gz blitz-windows-x86_64.zip > SHA256SUMS
  cat SHA256SUMS
)

# Update packaging/homebrew/blitz.rb with new version and DMG sha256s
ARM_DMG_SHA256=$(shasum -a 256 "${DIST_DIR}/Blitz-macos-arm64.dmg" | awk '{print $1}')
INTEL_DMG_SHA256=$(shasum -a 256 "${DIST_DIR}/Blitz-macos-x86_64.dmg" | awk '{print $1}')
if [[ -f "${ROOT_DIR}/packaging/homebrew/blitz.rb" && -n "$ARM_DMG_SHA256" && -n "$INTEL_DMG_SHA256" ]]; then
  python3 - "${ROOT_DIR}/packaging/homebrew/blitz.rb" "$VERSION" "$ARM_DMG_SHA256" "$INTEL_DMG_SHA256" <<'PY'
import re, sys
path, ver, arm_sha, intel_sha = sys.argv[1:]
txt = open(path).read()
txt = re.sub(r'^  version ".*"', f'  version "{ver}"', txt, flags=re.M)
def repl_block(label, sha, s):
    return re.sub(rf'(on_{label} do\n\s+sha256 ")[^"]+(")', rf'\g<1>{sha}\g<2>', s)
txt = repl_block("arm", arm_sha, txt)
txt = repl_block("intel", intel_sha, txt)
open(path, "w").write(txt)
PY
  echo "Updated packaging/homebrew/blitz.rb -> v${VERSION} (arm64: ${ARM_DMG_SHA256}, x86_64: ${INTEL_DMG_SHA256})"
fi

if [[ "$BUILD_ONLY" == true ]]; then
  echo ""
  echo "✓ Build complete (--build-only). Artifacts in ${DIST_DIR}:"
  ls -lh "$DIST_DIR"
  exit 0
fi

# 5. Upload to GitHub Releases
echo ""
echo "=== Uploading ${TAG} to GitHub Releases ==="
if ! git rev-parse "$TAG" >/dev/null 2>&1; then
  git tag "$TAG"
fi
git push origin master
git push origin "$TAG"

if gh release view "$TAG" >/dev/null 2>&1; then
  gh release upload "$TAG" \
    "${DIST_DIR}/Blitz-macos-arm64.dmg" \
    "${DIST_DIR}/blitz-macos-arm64.tar.gz" \
    "${DIST_DIR}/Blitz-macos-x86_64.dmg" \
    "${DIST_DIR}/blitz-macos-x86_64.tar.gz" \
    "${DIST_DIR}/blitz-linux-x86_64.tar.gz" \
    "${DIST_DIR}/blitz-windows-x86_64.zip" \
    "${DIST_DIR}/SHA256SUMS" \
    --clobber
else
  gh release create "$TAG" \
    "${DIST_DIR}/Blitz-macos-arm64.dmg" \
    "${DIST_DIR}/blitz-macos-arm64.tar.gz" \
    "${DIST_DIR}/Blitz-macos-x86_64.dmg" \
    "${DIST_DIR}/blitz-macos-x86_64.tar.gz" \
    "${DIST_DIR}/blitz-linux-x86_64.tar.gz" \
    "${DIST_DIR}/blitz-windows-x86_64.zip" \
    "${DIST_DIR}/SHA256SUMS" \
    --title "Blitz ${TAG}" \
    --generate-notes
fi

echo ""
echo "✓ Released ${TAG} with all 3 OS builds!"
