#!/usr/bin/env bash
# Build and run purecap RV64Y CHERI-Zephyr + VirtIO-net networking self-test (OS-006).
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../../../.." && pwd)"
SDK="${ZEPHYR_SRC:-}"
TOOLS="${CAP_TOOLS_DIR:-}"
BUILD_DIR="${BUILD_DIR:-/tmp/cap-zephyr-cheri-net}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --tools) TOOLS="$2"; shift 2 ;;
    --sdk) SDK="$2"; shift 2 ;;
    --build-dir) BUILD_DIR="$2"; shift 2 ;;
    *) echo "Unknown arg: $1" >&2; exit 1 ;;
  esac
done

if [[ -z "$SDK" ]]; then
  SDK="$REPO_ROOT/.misc/git/cheri-zephyr"
fi
if [[ -z "$TOOLS" ]]; then
  if [[ -x "$REPO_ROOT/target/release/cap-riscv" ]]; then
    TOOLS="$REPO_ROOT/target/release"
  else
    TOOLS="$HOME/cap-tools"
  fi
fi

mkdir -p "$BUILD_DIR"
"$TOOLS/cap-make" build --sdk "$SDK" --build-dir "$BUILD_DIR" --jobs 4 "$SCRIPT_DIR/project.lisp"

exec "$TOOLS/cap-riscv" --target rv64imacy_zicsr_zifencei --privileges m --steps 40000000 \
  --device "ethernet,at=0x10001000,interrupt=2,io=program:python3 $REPO_ROOT/examples/cap-riscv/net-bridge.py" \
  "$BUILD_DIR/zephyr_cheri_net.elf"
