#!/bin/sh
# Buildroot post-build ($1 = target dir). Release (default): lock root so the
# shipped squashfs carries NO usable root password (root:*). Dev build
# (TRICKYBMC_DEV=1): leave the configured password for bench use.
set -e
TARGET="$1"
if [ "${TRICKYBMC_DEV:-0}" = "1" ]; then
    echo "post-build: DEV build — leaving root password as configured"
    exit 0
fi
if [ -f "$TARGET/etc/shadow" ]; then
    sed -i 's,^root:[^:]*:,root:*:,' "$TARGET/etc/shadow"
    echo "post-build: RELEASE — root password locked (shadow 'root:*')"
fi
