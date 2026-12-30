#!/bin/sh
# Build Linux UAPI headers, purecap RV64Y musl 1.2.6, and static purecap RV64Y
# BusyBox 1.37.0 out-of-tree using cap-compat-gcc --sysroot.
#
# Usage:
#   examples/cheri-linux/build-userspace.sh [--linux DIR] [--repos DIR] [--build DIR] [--tools DIR] [--jobs N]
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)

REPOS="${CAP_REPOS:-$HOME/git}"
LINUX_SRC=""
BUILD="${CAP_BUILD:-/tmp/cap-linux}"
TOOLS="${CAP_TOOLS:-${CAP_TOOLS_DIR:-}}"
JOBS="${JOBS:-$(nproc 2>/dev/null || echo 2)}"

while [ "$#" -gt 0 ]; do
  case "$1" in
    --linux) LINUX_SRC="$2"; shift 2 ;;
    --repos) REPOS="$2"; shift 2 ;;
    --build) BUILD="$2"; shift 2 ;;
    --tools) TOOLS="$2"; shift 2 ;;
    --jobs|-j) JOBS="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 [--linux DIR] [--repos DIR] [--build DIR] [--tools DIR] [--jobs N]"
      exit 0
      ;;
    *) echo "Unknown option: $1" >&2; exit 1 ;;
  esac
done

if [ -z "$LINUX_SRC" ]; then
  LINUX_SRC="$REPOS/cheri-linux"
fi

if [ -z "$TOOLS" ]; then
  if command -v cap-compat-gcc >/dev/null 2>&1; then
    TOOLS=$(dirname -- "$(command -v cap-compat-gcc)")
  elif [ -x "$HOME/cap-tools/cap-compat-gcc" ]; then
    TOOLS="$HOME/cap-tools"
  elif [ -x "$REPO_ROOT/target/release/cap-compat" ]; then
    TOOLS="$REPO_ROOT/target/release"
  else
    echo "error: cap-compat-gcc not found (set PATH or pass --tools DIR)" >&2
    exit 1
  fi
fi

MUSL_SRC="$REPOS/musl-1.2.6"
BUSYBOX_SRC="$REPOS/busybox-1.37.0"

if [ ! -f "$LINUX_SRC/Makefile" ] || [ ! -d "$LINUX_SRC/include/uapi" ]; then
  echo "error: CHERI-Linux source tree not found at '$LINUX_SRC'" >&2
  exit 1
fi
if [ ! -f "$MUSL_SRC/configure" ]; then
  echo "error: musl-1.2.6 source tree not found at '$MUSL_SRC' (run fetch-sources.sh first)" >&2
  exit 1
fi
if [ ! -f "$BUSYBOX_SRC/Makefile" ]; then
  echo "error: busybox-1.37.0 source tree not found at '$BUSYBOX_SRC' (run fetch-sources.sh first)" >&2
  exit 1
fi

LINUX_SRC=$(realpath "$LINUX_SRC")
MUSL_SRC=$(realpath "$MUSL_SRC")
BUSYBOX_SRC=$(realpath "$BUSYBOX_SRC")
TOOLS=$(realpath "$TOOLS")
BUILD=$(realpath -m "$BUILD")

mkdir -p "$BUILD/headers" "$BUILD/musl" "$BUILD/busybox" "$BUILD/rootfs" "$BUILD/sysroot/usr/include"

# 1. Linux UAPI headers
make -C "$LINUX_SRC" O="$BUILD/headers" ARCH=riscv headers
cp -a "$BUILD/headers/usr/include/." "$BUILD/sysroot/usr/include/"

# 2. Purecap musl 1.2.6 (--ignore-temporal/--ignore-spatial for unmodified upstream C)
(
  cd "$BUILD/musl"
  "$MUSL_SRC/configure" \
    --target=riscv64-linux-musl --prefix="$BUILD/sysroot/usr" \
    --disable-shared --disable-wrapper --with-malloc=oldmalloc \
    CROSS_COMPILE="$TOOLS/cap-compat-" \
    CFLAGS="--target=riscv64-unknown-linux-musl -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany --ignore-temporal --ignore-spatial"
)
make -C "$BUILD/musl" -j"$JOBS" install

# 3. Purecap static BusyBox 1.37.0 using cap-compat-gcc --sysroot
make -C "$BUSYBOX_SRC" O="$BUILD/busybox" allnoconfig
cat "$SCRIPT_DIR/busybox.config" >> "$BUILD/busybox/.config"
make -C "$BUSYBOX_SRC" O="$BUILD/busybox" olddefconfig
make -C "$BUILD/busybox" -j"$JOBS" \
  ARCH=riscv CROSS_COMPILE="$TOOLS/cap-compat-" HOSTCC=gcc \
  CONFIG_PREFIX="$BUILD/rootfs" \
  CONFIG_EXTRA_CFLAGS="--sysroot=$BUILD/sysroot --target=riscv64-unknown-linux-musl -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany --ignore-temporal --ignore-spatial -std=gnu11 -ffreestanding" \
  install
