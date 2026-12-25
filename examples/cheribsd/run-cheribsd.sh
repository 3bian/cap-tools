#!/usr/bin/env bash
# Build and run the CheriBSD RV64Y pure-capability kernel with sample CPIO
# rootfs, BusyBox ELF, and live VirtIO-net networking in cap-riscv.
#
# Usage:
#   examples/cheribsd/run-cheribsd.sh [--shell] [--busybox PATH] [--tools DIR]
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
SDK="${CHERIBSD_SRC:-}"
TOOLS="${CAP_TOOLS_DIR:-}"
BUILD_DIR="${BUILD_DIR:-/tmp/cap-cheribsd-run}"
BUSYBOX=""
SHELL_MODE=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --shell) SHELL_MODE=1; shift ;;
    --busybox) BUSYBOX="$2"; shift 2 ;;
    --tools) TOOLS="$2"; shift 2 ;;
    --sdk) SDK="$2"; shift 2 ;;
    *) echo "Unknown arg: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$SDK" ]]; then
  if [[ -d "$HOME/git/cheribsd" ]]; then
    SDK="$HOME/git/cheribsd"
  else
    SDK="$REPO_ROOT/.misc/git/cheribsd"
  fi
fi

if [[ -z "$TOOLS" ]]; then
  if [[ -x "$REPO_ROOT/target/release/cap-riscv" ]]; then
    TOOLS="$REPO_ROOT/target/release"
  else
    TOOLS="$HOME/cap-tools"
  fi
fi

mkdir -p "$BUILD_DIR"
"$SCRIPT_DIR/make-rootfs.sh" "$BUILD_DIR/cheribsd-rootfs.cpio" "$BUSYBOX"
"$TOOLS/cap-make" build --sdk "$SDK" --build-dir "$BUILD_DIR/build" --jobs 4 "$SCRIPT_DIR/kernel/project.lisp"

CMDLINE="earlycon=sbi console=ttyS0"
if [[ "$SHELL_MODE" -eq 1 ]]; then
  CMDLINE="$CMDLINE cap.shell=1"
fi

exec "$TOOLS/cap-riscv" --sbi --target rv64imacy_zicsr_zifencei --memory 256MiB \
  --cmdline "$CMDLINE" \
  --initrd "$BUILD_DIR/cheribsd-rootfs.cpio" \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 $REPO_ROOT/examples/cap-riscv/net-bridge.py" \
  "$BUILD_DIR/build/cheribsd_kernel.elf"
