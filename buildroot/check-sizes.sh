#!/usr/bin/env bash
# Task 2 Step 1 (test): upper-flash budget gate.
# The empty upper 16 MB of NOR must hold uImage + rootfs.squashfs + the UBI
# overlay volume. Flash map (Task 3 DT): uImage <= 7 MB @0x1000000,
# rootfs.squashfs <= 4 MB @0x1700000, leaving ~5 MB for the UBI overlay @0x1B00000.
# (uImage widened from the 3 MB plan estimate: aspeed_g4 + our driver fragment
# is a 16 MB uncompressed / ~5.7 MB gzip kernel; slimming is a later optimization.)
# Fails (non-zero) if an artifact is missing or over budget.
set -u

OUT="${1:-output/images}"
UIMAGE="$OUT/uImage"
SQUASH="$OUT/rootfs.squashfs"

UIMAGE_MAX=$((7 * 1024 * 1024))
SQUASH_MAX=$((4 * 1024 * 1024))

fail=0
check() { # name path max
  local name="$1" path="$2" max="$3"
  if [ ! -f "$path" ]; then
    echo "FAIL: $name missing ($path)"
    fail=1
    return
  fi
  local sz
  sz=$(wc -c < "$path")
  if [ "$sz" -gt "$max" ]; then
    echo "FAIL: $name $sz B > budget $max B"
    fail=1
  else
    echo "ok:   $name $sz B (<= $max B)"
  fi
}

check "uImage"          "$UIMAGE" "$UIMAGE_MAX"
check "rootfs.squashfs" "$SQUASH" "$SQUASH_MAX"

[ "$fail" -eq 0 ] && echo "check-sizes: PASS" || echo "check-sizes: FAIL"
exit "$fail"
