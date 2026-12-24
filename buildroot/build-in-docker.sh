#!/usr/bin/env bash
# Runs INSIDE the Debian build container (invoked by ../build.sh).
# Buildroot must run on a case-sensitive fs and refuses to run as root, so the
# whole build happens under /build as an unprivileged 'builder' user; only the
# artifacts (uImage, rootfs.squashfs) are copied back to the /work mount.
#
#   /work            = the firmware repo (read-only use: config, dts, overlay)
#   /work/buildroot  = this BR2 external tree (BR2_EXTERNAL)
#   /work/output     = where artifacts land (gitignored)
#
# Arg: --config-only  -> stop after applying the defconfig (fast validation).
set -euo pipefail

BR_VERSION="${BR_VERSION:-2025.02}"
BR_TARBALL="buildroot-${BR_VERSION}.tar.gz"
BR_URL="https://buildroot.org/downloads/${BR_TARBALL}"

echo "=== install host build deps ==="
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq --no-install-recommends \
    build-essential wget ca-certificates cpio rsync bc file unzip \
    python3 git libssl-dev libncurses-dev u-boot-tools device-tree-compiler >/dev/null

echo "=== create unprivileged builder user ==="
id builder >/dev/null 2>&1 || useradd -m builder
mkdir -p /build && chown builder:builder /build

BR="/build/buildroot-${BR_VERSION}"
if [ -d "${BR}" ]; then
    echo "=== reusing existing Buildroot tree at ${BR} (incremental) ==="
else
    echo "=== fetch Buildroot ${BR_VERSION} ==="
    su builder -c "cd /build && wget -q '${BR_URL}' && tar xzf '${BR_TARBALL}' && rm -f '${BR_TARBALL}'"
fi

echo "=== apply trickybmc defconfig ==="
su builder -c "cd '${BR}' && make BR2_EXTERNAL=/work/buildroot O=/build/out trickybmc_ast2300_defconfig"

if [ "${1:-}" = "--config-only" ]; then
    echo "=== resolved kernel-headers symbols (must be 6.12, not 2.6) ==="
    grep -E 'BR2_KERNEL_HEADERS|BR2_DEFAULT_KERNEL_HEADERS|BR2_TOOLCHAIN_HEADERS_AT_LEAST=' \
        /build/out/.config || echo "(none found)"
    echo "CONFIG_OK"
    exit 0
fi

if [ "${1:-}" = "--kreconfig" ]; then
    # linux-reconfigure does NOT re-merge the config fragment; only a dirclean
    # re-extracts and re-applies defconfig+fragment from scratch.
    echo "=== linux-dirclean (re-apply kernel config fragment) ==="
    su builder -c "cd '${BR}' && make BR2_EXTERNAL=/work/buildroot O=/build/out linux-dirclean"
elif [ "${1:-}" = "--krebuild" ]; then
    # Lighter than dirclean: re-run the kernel build step (re-runs the DTS
    # install hook + rebuilds only the changed .dtb; zImage is unaffected by a
    # DTS change). Use for DTS/overlay edits, not config-fragment edits.
    echo "=== linux-rebuild (DTS/overlay change; keeps compiled objects) ==="
    su builder -c "cd '${BR}' && make BR2_EXTERNAL=/work/buildroot O=/build/out linux-rebuild"
fi

echo "=== full build (toolchain + kernel + rootfs) ==="
su builder -c "cd '${BR}' && make BR2_EXTERNAL=/work/buildroot O=/build/out -j\"\$(nproc)\""

echo "=== copy artifacts to /work/output ==="
mkdir -p /work/output/images
cp /build/out/images/uImage           /work/output/images/
cp /build/out/images/rootfs.squashfs  /work/output/images/
# hand ownership back to the host mount's uid/gid
OWN="$(stat -c '%u:%g' /work)"
chown -R "$OWN" /work/output || true
ls -l /work/output/images/
echo "BUILD_DONE"
