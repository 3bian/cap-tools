#!/bin/sh
# Boot a cap-tools-built CheriBSD RV64Y purecap kernel with CPIO rootfs and
# VirtIO-net networking in cap-riscv.
#
# Usage:
#   examples/cheribsd/run-cheribsd.sh <kernel.elf> <rootfs.cpio> [--selftest] [--tools DIR]
set -eu

if [ "$#" -lt 2 ]; then
  echo "Usage: $0 <kernel.elf> <rootfs.cpio> [--selftest] [--tools DIR]" >&2
  exit 1
fi

KERNEL=$(realpath "$1")
ROOTFS=$(realpath "$2")
shift 2

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)
TOOLS="${CAP_TOOLS:-${CAP_TOOLS_DIR:-}}"
SELFTEST=0

while [ "$#" -gt 0 ]; do
  case "$1" in
    --selftest) SELFTEST=1; shift ;;
    --shell) SELFTEST=0; shift ;;
    --tools) TOOLS="$2"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 <kernel.elf> <rootfs.cpio> [--selftest] [--tools DIR]"
      exit 0
      ;;
    *) echo "Unknown arg: $1" >&2; exit 1 ;;
  esac
done

if [ -z "$TOOLS" ]; then
  if command -v cap-riscv >/dev/null 2>&1; then
    TOOLS=$(dirname -- "$(command -v cap-riscv)")
  elif [ -x "$HOME/cap-tools/cap-riscv" ]; then
    TOOLS="$HOME/cap-tools"
  elif [ -x "$REPO_ROOT/target/release/cap-riscv" ]; then
    TOOLS="$REPO_ROOT/target/release"
  else
    echo "error: cap-riscv not found (set PATH or pass --tools DIR)" >&2
    exit 1
  fi
fi

CMDLINE="earlycon=sbi console=ttyS0"
if [ "$SELFTEST" -eq 1 ]; then
  CMDLINE="$CMDLINE cap.selftest=1"
fi

exec "$TOOLS/cap-riscv" --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB \
  --cmdline "$CMDLINE" \
  --initrd "$ROOTFS" \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 $REPO_ROOT/examples/cap-riscv/net-bridge.py" \
  "$KERNEL"
