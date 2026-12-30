#!/bin/sh
# Download (if absent), verify SHA-256 checksums, unpack, and idempotently patch
# Alpine v3.25 musl 1.2.6 and Alpine v3.24 BusyBox 1.37.0 for purecap RV64Y.
#
# Usage:
#   examples/cheri-linux/fetch-sources.sh [repos-dir] [downloads-dir]
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPOS="${1:-$HOME/git}"
DOWNLOADS="${2:-/tmp/cap-linux/downloads}"

mkdir -p "$REPOS" "$DOWNLOADS"

fetch_and_verify() {
  url="$1"
  dest="$2"
  base=$(basename -- "$dest")
  if [ ! -f "$dest" ]; then
    echo "==> Downloading $base"
    curl -fsSL --retry 2 -o "$dest" "$url"
  fi
  echo "==> Verifying SHA256 for $base"
  (cd "$(dirname -- "$dest")" && grep "  $base\$" "$SCRIPT_DIR/SHA256SUMS" | sha256sum -c -)
}

apply_patch() {
  dir="$1"
  patch_file="$2"
  base=$(basename -- "$patch_file")
  if patch -d "$dir" -p1 -R --dry-run --silent < "$patch_file" >/dev/null 2>&1; then
    echo "==> Patch already applied: $base"
  else
    echo "==> Applying $base"
    patch -d "$dir" -p1 < "$patch_file"
  fi
}

MUSL_TAR="$DOWNLOADS/musl-1.2.6.tar.gz"
fetch_and_verify "https://distfiles.alpinelinux.org/distfiles/v3.25/musl-1.2.6.tar.gz" "$MUSL_TAR"
if [ ! -d "$REPOS/musl-1.2.6" ]; then
  tar -xzf "$MUSL_TAR" -C "$REPOS"
fi
apply_patch "$REPOS/musl-1.2.6" "$SCRIPT_DIR/musl-1.2.6.patch"

BUSYBOX_TAR="$DOWNLOADS/busybox-1.37.0.tar.bz2"
fetch_and_verify "https://distfiles.alpinelinux.org/distfiles/v3.24/busybox-1.37.0.tar.bz2" "$BUSYBOX_TAR"
if [ ! -d "$REPOS/busybox-1.37.0" ]; then
  tar -xjf "$BUSYBOX_TAR" -C "$REPOS"
fi
apply_patch "$REPOS/busybox-1.37.0" "$SCRIPT_DIR/busybox-1.37.0.patch"
