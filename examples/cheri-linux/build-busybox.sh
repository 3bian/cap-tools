#!/bin/sh
# Build musl 1.2.6 static libc + static purecap RV64Y BusyBox 1.37.0 with cap-tools.
#
# Usage:
#   examples/cheri-linux/build-busybox.sh [OPTIONS] <output-busybox-path>
#
# Options:
#   --linux DIR    Path to CHERI-Linux source tree (default: ~/git/cheri-linux)
#   --musl DIR     Path to patched musl 1.2.6 source tree (default: ~/git/musl-1.2.6)
#   --busybox DIR  Path to patched BusyBox 1.37.0 source tree (default: ~/git/busybox-1.37.0)
#   --tools DIR    Directory containing cap-compat-* binaries (default: ~/cap-tools)
#   --work DIR     Out-of-tree build directory (default: /tmp/cap-os-build/busybox-work)
#   --jobs N       Parallel make jobs (default: 2)
set -eu

SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
REPO_ROOT=$(CDPATH= cd -- "$SCRIPT_DIR/../.." && pwd)

LINUX_SRC="${LINUX_SRC:-}"
MUSL_SRC="${MUSL_SRC:-$HOME/git/musl-1.2.6}"
BUSYBOX_SRC="${BUSYBOX_SRC:-$HOME/git/busybox-1.37.0}"
TOOLS="${CAP_TOOLS_DIR:-}"
WORK="/tmp/cap-os-build/busybox-work"
JOBS=2
OUT=""

while [ "$#" -gt 0 ]; do
  case "$1" in
    --linux) LINUX_SRC="$2"; shift 2 ;;
    --musl|--musl-src) MUSL_SRC="$2"; shift 2 ;;
    --busybox|--busybox-src) BUSYBOX_SRC="$2"; shift 2 ;;
    --tools) TOOLS="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --jobs|-j) JOBS="$2"; shift 2 ;;
    -h|--help) sed -n '2,13p' "$0"; exit 0 ;;
    -*) echo "Unknown option: $1" >&2; exit 1 ;;
    *) OUT="$1"; shift ;;
  esac
done

if [ -z "$OUT" ]; then
  echo "Usage: $0 [OPTIONS] <output-busybox-path>" >&2
  exit 1
fi

if [ -z "$LINUX_SRC" ]; then
  LINUX_SRC="$HOME/git/cheri-linux"
fi
if [ -z "$TOOLS" ]; then
  if [ -x "$HOME/cap-tools/cap-compat-gcc" ]; then
    TOOLS="$HOME/cap-tools"
  elif [ -x "$REPO_ROOT/target/release/cap-compat" ]; then
    TOOLS="$REPO_ROOT/target/release"
  fi
fi

if [ ! -f "$LINUX_SRC/Makefile" ] || [ ! -d "$LINUX_SRC/include/uapi" ]; then
  echo "error: Linux source tree not found at '$LINUX_SRC'" >&2
  exit 1
fi
if [ ! -f "$MUSL_SRC/configure" ]; then
  echo "error: musl source tree not found at '$MUSL_SRC'" >&2
  exit 1
fi
if [ ! -f "$BUSYBOX_SRC/Makefile" ]; then
  echo "error: BusyBox source tree not found at '$BUSYBOX_SRC'" >&2
  exit 1
fi
if [ ! -x "$TOOLS/cap-compat-gcc" ] && [ ! -x "$TOOLS/cap-compat" ]; then
  echo "error: cap-tools not found at '$TOOLS'" >&2
  exit 1
fi

if ! grep -q "define a_crash a_crash" "$MUSL_SRC/arch/riscv64/atomic_arch.h"; then
  echo "error: apply examples/cheri-linux/musl-1.2.6.patch to '$MUSL_SRC' first" >&2
  exit 1
fi
if ! grep -q "offsetof(sha256_ctx_t, total64)" "$BUSYBOX_SRC/libbb/hash_md5_sha.c"; then
  echo "error: apply examples/cheri-linux/busybox-1.37.0.patch to '$BUSYBOX_SRC' first" >&2
  exit 1
fi

LINUX_SRC=$(realpath "$LINUX_SRC")
MUSL_SRC=$(realpath "$MUSL_SRC")
BUSYBOX_SRC=$(realpath "$BUSYBOX_SRC")
TOOLS=$(realpath "$TOOLS")
WORK=$(realpath -m "$WORK")
OUT=$(realpath -m "$OUT")
mkdir -p \
  "$WORK/bin" "$WORK/extra" "$WORK/sysroot/usr/lib" "$WORK/sysroot/usr/include" \
  "$WORK/hdr-build" "$WORK/musl-build" "$WORK/bb-build" "$(dirname -- "$OUT")"

# 1. Install Linux RISC-V UAPI headers into sysroot
echo "[1/3] Installing Linux RISC-V UAPI headers..."
make -C "$LINUX_SRC" O="$WORK/hdr-build" ARCH=riscv headers >/dev/null
cp -a "$WORK/hdr-build/usr/include/." "$WORK/sysroot/usr/include/"

# 2. Build musl 1.2.6 static libc.a + crt{1,i,n}.o out-of-tree
echo "[2/3] Building purecap RV64Y musl static libc.a with cap-tools..."
MUSL_CC="$TOOLS/cap-compat-gcc --target=riscv64-unknown-linux-musl -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d --ignore-temporal --ignore-spatial"
(
  cd "$WORK/musl-build"
  CC="$MUSL_CC" AR="$TOOLS/cap-compat-ar" RANLIB="$TOOLS/cap-compat-ranlib" \
    "$MUSL_SRC/configure" --target=riscv64-linux-musl --prefix="$WORK/sysroot/usr" \
    --disable-shared --disable-wrapper --with-malloc=oldmalloc >/dev/null
  sed -i 's/-std=c99/-std=gnu11/g' config.mak
)
make -C "$WORK/musl-build" install-headers >/dev/null
make -C "$WORK/musl-build" -j"$JOBS" \
  obj/crt/crt1.o obj/crt/crti.o obj/crt/crtn.o \
  obj/src/math/frexp.o obj/src/stdio/vfprintf.o obj/src/time/__tz.o >/dev/null
cp "$WORK/musl-build/obj/crt/crt1.o" "$WORK/musl-build/obj/crt/crti.o" "$WORK/musl-build/obj/crt/crtn.o" "$WORK/sysroot/usr/lib/"
make -C "$WORK/musl-build" -j"$JOBS" -k all >/dev/null 2>&1 || true

compile_extra() {
  src="$1"
  obj="$2"
  "$TOOLS/cap-compat-gcc" \
    --target=riscv64-unknown-linux-musl -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany \
    --ignore-temporal --ignore-spatial -std=gnu11 -nostdinc -ffreestanding -fno-strict-aliasing \
    -D_XOPEN_SOURCE=700 \
    -I"$MUSL_SRC/arch/riscv64" -I"$MUSL_SRC/arch/generic" \
    -I"$WORK/musl-build/obj/src/internal" -I"$MUSL_SRC/src/include" -I"$MUSL_SRC/src/internal" \
    -I"$WORK/musl-build/obj/include" -I"$MUSL_SRC/include" -I"$WORK/sysroot/usr/include" -O2 \
    -c "$src" -o "$obj"
}

compile_extra "$SCRIPT_DIR/extra/simple_malloc.c" "$WORK/extra/simple_malloc.o"
compile_extra "$SCRIPT_DIR/extra/extra_libc.c" "$WORK/extra/extra_libc.o"

rm -f "$WORK/sysroot/usr/lib/libc.a"
find "$WORK/musl-build/obj/src" -name '*.o' \
  ! -path '*/src/malloc/free.o' ! -path '*/src/malloc/realloc.o' ! -path '*/src/malloc/calloc.o' \
  ! -path '*/src/malloc/lite_malloc.o' ! -path '*/src/malloc/malloc_usable_size.o' \
  ! -path '*/src/malloc/replaced.o' ! -path '*/src/malloc/oldmalloc/malloc.o' \
  ! -path '*/src/stdio/vfscanf.o' ! -path '*/src/stdlib/strtod.o' ! -path '*/src/regex/regerror.o' \
  | sort > "$WORK/musl_objs.list"
printf '%s\n%s\n' "$WORK/extra/simple_malloc.o" "$WORK/extra/extra_libc.o" >> "$WORK/musl_objs.list"
xargs -a "$WORK/musl_objs.list" "$TOOLS/cap-compat-ar" rcs "$WORK/sysroot/usr/lib/libc.a"

# 3. Configure and build static purecap RV64Y BusyBox out-of-tree via cap-compat-gcc --sysroot
echo "[3/3] Building purecap RV64Y BusyBox with cap-compat-gcc --sysroot..."
BB_CC="$TOOLS/cap-compat-gcc --sysroot=$WORK/sysroot --target=riscv64-unknown-linux-musl -march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany --ignore-temporal --ignore-spatial -std=gnu11 -ffreestanding"
make -C "$BUSYBOX_SRC" O="$WORK/bb-build" allnoconfig >/dev/null
CFG="$WORK/bb-build/.config"
while IFS= read -r line; do
  case "$line" in
    ""|\#*) continue ;;
    *=*) sym="${line%%=*}"; val="${line#*=}" ;;
    *) sym="$line"; val="y" ;;
  esac
  sed -i "s/^# ${sym} is not set/${sym}=${val}/" "$CFG"
  sed -i "s/^${sym}=.*/${sym}=${val}/" "$CFG"
  grep -q "^${sym}=" "$CFG" || echo "${sym}=${val}" >> "$CFG"
done < "$SCRIPT_DIR/busybox.config"
sed -i "s|^CONFIG_CROSS_COMPILER_PREFIX=.*|CONFIG_CROSS_COMPILER_PREFIX=\"$TOOLS/cap-compat-\"|" "$CFG"

make -C "$BUSYBOX_SRC" O="$WORK/bb-build" olddefconfig >/dev/null
make -C "$WORK/bb-build" -j"$JOBS" \
  ARCH=riscv CROSS_COMPILE="$TOOLS/cap-compat-" \
  CC="$BB_CC" HOSTCC=gcc busybox

cp "$WORK/bb-build/busybox" "$OUT"
chmod 755 "$OUT"
echo "Built static purecap RV64Y BusyBox: $OUT ($(du -h "$OUT" | cut -f1))"
