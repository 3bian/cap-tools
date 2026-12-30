#!/bin/sh
# Build an uncompressed newc CPIO initramfs from examples/cheri-linux/rootfs
# plus either an installed BusyBox rootfs directory or a standalone BusyBox ELF.
#
# Usage:
#   examples/cheri-linux/make-rootfs.sh <rootfs-dir|busybox-binary> <output.cpio>
set -eu

if [ "$#" -lt 2 ]; then
  echo "Usage: $0 <rootfs-dir|busybox-binary> <output.cpio>" >&2
  exit 1
fi

INPUT="$1"
OUT=$(realpath -m "$2")
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
ROOTFS_SRC="$SCRIPT_DIR/rootfs"

if [ ! -e "$INPUT" ]; then
  echo "error: busybox binary or rootfs directory not found at '$INPUT' (run build-userspace.sh first)" >&2
  exit 1
fi

INPUT=$(realpath "$INPUT")
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT

mkdir -p \
  "$STAGE/bin" "$STAGE/sbin" "$STAGE/usr/bin" "$STAGE/usr/sbin" \
  "$STAGE/usr/share/udhcpc" "$STAGE/etc" "$STAGE/proc" "$STAGE/sys" \
  "$STAGE/dev" "$STAGE/tmp" "$STAGE/var/run" "$STAGE/root"

if [ -d "$INPUT" ]; then
  cp -a "$INPUT/." "$STAGE/"
  cp -a "$ROOTFS_SRC/." "$STAGE/"
  chmod +x "$STAGE/init" "$STAGE/usr/share/udhcpc/default.script"
else
  cp -a "$ROOTFS_SRC/." "$STAGE/"
  chmod +x "$STAGE/init" "$STAGE/usr/share/udhcpc/default.script"
  cp "$INPUT" "$STAGE/bin/busybox"
  chmod 755 "$STAGE/bin/busybox"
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
fi

mkdir -p "$(dirname -- "$OUT")"
(cd "$STAGE" && find . -print0 | LC_ALL=C sort -z | cpio --null -o -H newc --owner 0:0 > "$OUT")
echo "Created $OUT ($(du -h "$OUT" | cut -f1))"
