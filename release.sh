#!/usr/bin/env bash
set -euo pipefail

# Build all architectures and publish to GitHub Releases.
#
# Usage:
#   bash release.sh
#
# Prerequisites:
#   - Docker (for cross-compilation)
#   - gh CLI (authenticated)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "${SCRIPT_DIR}"

info()  { printf '\033[1;34m[info]\033[0m  %s\n' "$*"; }
error() { printf '\033[1;31m[error]\033[0m %s\n' "$*"; exit 1; }

command -v docker &>/dev/null || error "Docker is required for cross-compilation"
command -v gh &>/dev/null || error "gh CLI is required"

VERSION="$(grep '^version' Cargo.toml | head -1 | sed 's/.*"\(.*\)"/\1/')"
info "Version: ${VERSION}"

# ── Build all architectures ──────────────────────────────────────────────────

info "Building all architectures ..."
bash build-all.sh

# ── Rename binaries to standard names ────────────────────────────────────────

DIST="${SCRIPT_DIR}/dist"

declare -A TARGETS=(
  ["yantra-agent-x86_64-unknown-linux-musl"]="yantra-agent-linux-amd64"
  ["yantra-agent-aarch64-unknown-linux-musl"]="yantra-agent-linux-arm64"
  ["yantra-agent-armv7-unknown-linux-musleabihf"]="yantra-agent-linux-armv7"
)

for src in "${!TARGETS[@]}"; do
  dst="${TARGETS[$src]}"
  if [[ -f "${DIST}/${src}" ]]; then
    cp "${DIST}/${src}" "${DIST}/${dst}"
    chmod 755 "${DIST}/${dst}"
    info "  ${dst}"
  else
    error "Missing: ${DIST}/${src}"
  fi
done

# ── Package each architecture with install.sh ────────────────────────────────

RELEASE_DIR="$(mktemp -d)"
ASSETS=()

for arch in linux-amd64 linux-arm64 linux-armv7; do
  DIR="${RELEASE_DIR}/yantra-agent-${arch}"
  mkdir -p "${DIR}"
  cp "${DIST}/yantra-agent-${arch}" "${DIR}/yantra-agent"
  cp "${SCRIPT_DIR}/install.sh" "${DIR}/install.sh"

  ZIP="${RELEASE_DIR}/yantra-agent-${arch}.zip"
  (cd "${RELEASE_DIR}" && zip -qr "${ZIP}" "yantra-agent-${arch}")
  ASSETS+=("${ZIP}")

  SIZE="$(du -h "${ZIP}" | cut -f1)"
  info "  yantra-agent-${arch}.zip (${SIZE})"
done

# ── Publish to GitHub ────────────────────────────────────────────────────────

TAG="v${VERSION}"
info "Publishing release ${TAG} ..."

gh release delete "${TAG}" --yes 2>/dev/null || true
gh release create "${TAG}" "${ASSETS[@]}" \
  --title "${TAG}" \
  --notes "Yantra Agent ${TAG} - static musl binaries for Linux (amd64, arm64, armv7). Download, unzip, run install.sh."

rm -rf "${RELEASE_DIR}"

echo ""
info "Release published!"
echo ""
echo "  Install on a server:"
echo "    curl -fsSLO https://github.com/devaraj764/yantraform-agent/releases/download/${TAG}/yantra-agent-linux-amd64.zip"
echo "    unzip yantra-agent-linux-amd64.zip"
echo "    cd yantra-agent-linux-amd64 && sudo bash install.sh"
echo ""
