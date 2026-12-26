#!/usr/bin/env bash
# Build and run plain RV64 FreeBSD + VirtIO-net networking kernel in cap-riscv (OS-007).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"
SDK="${FREEBSD_SRC:-}"
TOOLS="${CAP_TOOLS_DIR:-}"
BUILD_DIR="${BUILD_DIR:-/tmp/cap-freebsd-rv64-run}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tools) TOOLS="$2"; shift 2 ;;
    --sdk) SDK="$2"; shift 2 ;;
    --build-dir) BUILD_DIR="$2"; shift 2 ;;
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
"$TOOLS/cap-make" build --sdk "$SDK" --build-dir "$BUILD_DIR/build" --jobs 4 "$SCRIPT_DIR/kernel/project.lisp"

exec "$TOOLS/cap-riscv" --sbi --target rv64imac_zicsr_zifencei --memory 256MiB \
  --cmdline "earlycon=sbi console=ttyS0" \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 $REPO_ROOT/examples/cap-riscv/net-bridge.py" \
  "$BUILD_DIR/build/freebsd_kernel.elf"
