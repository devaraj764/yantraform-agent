#!/bin/bash
set -euo pipefail

# Build yantra-agent for all supported targets using Docker
# Produces fully static musl binaries with zero runtime dependencies

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
OUTPUT_DIR="${SCRIPT_DIR}/dist"
mkdir -p "$OUTPUT_DIR"

echo "============================================"
echo "  yantra-agent cross-compile build"
echo "============================================"
echo ""

build_target() {
    local TARGET="$1"
    local DOCKER_IMAGE="$2"
    local OUT_NAME="yantra-agent-${TARGET}"

    echo "==> Building ${TARGET}..."

    docker run --rm \
        -u "$(id -u):$(id -g)" \
        -v "${SCRIPT_DIR}:/src" \
        -w /src \
        "${DOCKER_IMAGE}" \
        sh -c "cargo build --release --target ${TARGET} && cp target/${TARGET}/release/yantra-agent /src/dist/${OUT_NAME}"

    if [ -f "${OUTPUT_DIR}/${OUT_NAME}" ]; then
        chmod 755 "${OUTPUT_DIR}/${OUT_NAME}" 2>/dev/null || true
        SIZE=$(du -h "${OUTPUT_DIR}/${OUT_NAME}" | cut -f1)
        echo "    OK: ${OUT_NAME} (${SIZE})"
    else
        echo "    FAILED: ${TARGET}"
        return 1
    fi
}

# Linux x86_64 (amd64) — static musl binary
build_target "x86_64-unknown-linux-musl" "messense/rust-musl-cross:x86_64-musl"
echo ""

# Linux aarch64 (arm64) — static musl binary (Raspberry Pi 4, AWS Graviton, etc.)
build_target "aarch64-unknown-linux-musl" "messense/rust-musl-cross:aarch64-musl"
echo ""

# Linux armv7 (32-bit ARM) — static musl binary (Raspberry Pi 2/3, older ARM devices)
build_target "armv7-unknown-linux-musleabihf" "messense/rust-musl-cross:armv7-musleabihf"
echo ""

echo "============================================"
echo "  Build complete"
echo "============================================"
echo ""
echo "Binaries:"
ls -lh "${OUTPUT_DIR}"/yantra-agent-* 2>/dev/null || echo "No binaries found"
echo ""
echo "Test a binary:"
echo "  YANTRA_KEY=test ./dist/yantra-agent-x86_64-unknown-linux-musl"
