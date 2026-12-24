#!/usr/bin/env bash
# TrickyBMC AST2300 base image — host-side build wrapper.
# Buildroot needs a Linux, case-sensitive fs, so it runs in a Debian container.
# Only artifacts land on the (case-insensitive) macOS mount, in output/images/.
#
#   ./build.sh                 full build -> output/images/{uImage,rootfs.squashfs}
#   ./build.sh --config-only   apply the defconfig only (fast config validation)
#
# Override Buildroot version with BR_VERSION=... ./build.sh
# The Buildroot tree + objects live in a persistent, case-sensitive Docker
# named volume (BUILD_VOL) so retries are incremental; remove it with
#   docker volume rm trickybmc-br
# when Task 2 is done. Only artifacts land on the macOS mount (output/images/).
set -euo pipefail

cd "$(dirname "$0")"
set -o pipefail   # so a piped (| tee) build failure is not masked by tee's exit
IMAGE="${BUILD_IMAGE:-debian:bookworm}"
BUILD_VOL="${BUILD_VOL:-trickybmc-br}"

# Build the base-image Rust tools (static armv5te) on the host and stage them
# into the rootfs overlay, so Buildroot bakes them into /usr/bin. Skipped for
# the fast config-only path. Set SKIP_TOOLS=1 to skip (e.g. no host cargo).
TOOLS_BIN="buildroot/board/trickybmc/rootfs-overlay/usr/bin"
if [ "${1:-}" != "--config-only" ] && [ "${SKIP_TOOLS:-0}" != "1" ]; then
    command -v cargo >/dev/null || { echo "build.sh: cargo not found; install Rust or set SKIP_TOOLS=1" >&2; exit 1; }
    mkdir -p "$TOOLS_BIN"
    for t in bmc-identify pkg provision; do
        ( cd "tools/$t" && cargo build --release --target armv5te-unknown-linux-musleabi )
        cp "tools/$t/target/armv5te-unknown-linux-musleabi/release/$t" "$TOOLS_BIN/$t"
        echo "build.sh: staged $t -> $TOOLS_BIN/$t"
    done
fi

exec docker run --rm \
    -e "BR_VERSION=${BR_VERSION:-2025.02}" \
    -v "$PWD":/work -w /work \
    -v "${BUILD_VOL}":/build \
    "$IMAGE" \
    bash /work/buildroot/build-in-docker.sh "$@"
