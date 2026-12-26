#!/usr/bin/env bash
# Boot a cap-tools-built purecap RV64Y CHERI-Linux Image with the BusyBox sample rootfs
# and live VirtIO-net networking in cap-riscv.
#
# Usage:
#   examples/cheri-linux/run-linux.sh <Image> <rootfs.cpio> [--selftest] [--tools DIR]
set -euo pipefail

if [[ $# -lt 2 ]]; then
  echo "Usage: $0 <Image> <rootfs.cpio> [--selftest] [--tools DIR]" >&2
  exit 1
fi

IMAGE="$(realpath "$1")"
ROOTFS="$(realpath "$2")"
shift 2

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
TOOLS="${CAP_TOOLS_DIR:-}"
SELFTEST=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    --selftest) SELFTEST=1; shift ;;
    --tools) TOOLS="$2"; shift 2 ;;
    *) echo "Unknown arg: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$TOOLS" ]]; then
  if [[ -x "$REPO_ROOT/target/release/cap-riscv" ]]; then
    TOOLS="$REPO_ROOT/target/release"
  else
    TOOLS="$HOME/cap-tools"
  fi
fi

CMDLINE="earlycon=sbi console=ttyS0 pty.legacy_count=0"
if [[ "$SELFTEST" -eq 1 ]]; then
  CMDLINE="$CMDLINE cap.selftest=1"
fi

exec "$TOOLS/cap-riscv" --sbi --target rv64imafdcy_zyhybrid_zicsr_zifencei --memory 256MiB \
  --cmdline "$CMDLINE" \
  --initrd "$ROOTFS" \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 $REPO_ROOT/examples/cap-riscv/net-bridge.py" \
  "$IMAGE"
