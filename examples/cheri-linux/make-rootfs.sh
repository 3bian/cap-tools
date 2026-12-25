#!/usr/bin/env bash
# Build an uncompressed newc CPIO initramfs from examples/cheri-linux/rootfs
# plus a cap-tools-built static RV64 BusyBox binary.
#
# Usage:
#   examples/cheri-linux/make-rootfs.sh <path-to-busybox> <output.cpio>
set -euo pipefail

if [[ $# -lt 2 ]]; then
  echo "Usage: $0 <busybox-binary> <output.cpio>" >&2
  exit 1
fi

if [[ ! -f "$1" ]]; then
  echo "error: busybox binary not found at '$1' (run build-busybox.sh first)" >&2
  exit 1
fi

BUSYBOX="$(realpath "$1")"
OUT="$(realpath -m "$2")"
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
ROOTFS_SRC="$SCRIPT_DIR/rootfs"

STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p "$STAGE"/{bin,sbin,usr/bin,usr/sbin,usr/share/udhcpc,etc,proc,sys,dev,tmp,var/run,root}
cp -a "$ROOTFS_SRC"/. "$STAGE"/
chmod +x "$STAGE/init" "$STAGE/usr/share/udhcpc/default.script"

cp "$BUSYBOX" "$STAGE/bin/busybox"
chmod 755 "$STAGE/bin/busybox"

# Create applet symlinks in /bin, /sbin, /usr/bin, /usr/sbin
for app in sh ash ls cat echo mkdir rmdir rm cp mv ln chmod chown pwd uname dmesg \
           mount umount grep sed head tail cut tr wc sleep sync ps kill ping true false \
           hostname date dd df stat printenv env id clear vi hexdump; do
  ln -sf /bin/busybox "$STAGE/bin/$app"
done
for app in init ifconfig route ip udhcpc arp halt poweroff reboot mknod; do
  ln -sf /bin/busybox "$STAGE/sbin/$app"
done
for app in wget nc nslookup free uptime basename dirname expr xargs find sort uniq wc test '[' '[['; do
  ln -sf /bin/busybox "$STAGE/usr/bin/$app"
done

(cd "$STAGE" && find . -print0 | LC_ALL=C sort -z | cpio --null -o -H newc --owner 0:0 > "$OUT")
echo "Created $OUT ($(du -h "$OUT" | cut -f1))"
