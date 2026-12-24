#!/usr/bin/env bash
# Buildroot post-image hook: assemble the appended-DTB uImage for the stock
# old u-boot 1.1.6 (ATAG-based, no FIT). Buildroot's own APPENDED_UIMAGE recipe
# mishandles a subdir-qualified INTREE_DTS_NAME (it writes zImage.<basename> but
# feeds mkimage uImage.<subdir>/<name>), so we wrap it ourselves as the
# boot-spike did. Buildroot installs zImage and the dtb (by basename) into the
# images dir; we cat them and mkimage the result.
#
# $1 = BINARIES_DIR (the images dir), per Buildroot's post-image contract.
set -euo pipefail

BINARIES_DIR="${1:?usage: post-image.sh <BINARIES_DIR>}"
ZIMAGE="$BINARIES_DIR/zImage"
DTB="$BINARIES_DIR/aspeed-ast2300-z9ped16.dtb"
OUT="$BINARIES_DIR/uImage"

[ -f "$ZIMAGE" ] || { echo "post-image: missing $ZIMAGE" >&2; exit 1; }
[ -f "$DTB" ]    || { echo "post-image: missing $DTB" >&2; exit 1; }

cat "$ZIMAGE" "$DTB" > "$BINARIES_DIR/zImage-dtb"
mkimage -A arm -O linux -T kernel -C none -a 0x40008000 -e 0x40008000 \
    -n trickybmc-ast2300 -d "$BINARIES_DIR/zImage-dtb" "$OUT"
echo "post-image: wrote $OUT ($(wc -c < "$OUT") B, zImage+dtb appended)"
