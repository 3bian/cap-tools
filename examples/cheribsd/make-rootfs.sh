#!/usr/bin/env bash
# Build an uncompressed newc CPIO rootfs for CheriBSD RV64Y (examples/cheribsd).
# Optionally embeds the cap-tools-built BusyBox ELF at /bin/busybox.
#
# Usage:
#   examples/cheribsd/make-rootfs.sh <output.cpio> [path-to-busybox]
set -euo pipefail

if [[ $# -lt 1 ]]; then
  echo "Usage: $0 <output.cpio> [busybox-binary]" >&2
  exit 1
fi

OUT="$(realpath -m "$1")"
BUSYBOX="${2:-}"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOTFS_SRC="$SCRIPT_DIR/rootfs"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$STAGE"/{bin,etc,root,tmp}
cp -a "$ROOTFS_SRC"/. "$STAGE"/

if [[ -n "$BUSYBOX" && -f "$BUSYBOX" ]]; then
  cp "$BUSYBOX" "$STAGE/bin/busybox"
  chmod 755 "$STAGE/bin/busybox"
fi

(cd "$STAGE" && find . -print0 | LC_ALL=C sort -z | cpio --null -o -H newc --owner 0:0 > "$OUT")
echo "Created $OUT ($(du -h "$OUT" | cut -f1))"
