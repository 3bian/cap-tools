#!/usr/bin/env bash
# Build a static RV64GC BusyBox 1.36.1 binary + musl 1.2.5 sysroot 100% with cap-tools.
#
# Usage:
#   examples/cheri-linux/build-busybox.sh [OPTIONS] <output-busybox-path>
#
# Options:
#   --linux DIR       Path to Linux 7.1 source tree (for UAPI headers; default: ~/git/linux)
#   --tools DIR       Directory containing cap-compat-* binaries (default: ~/cap-tools or target/release)
#   --work DIR        Working build directory (default: /tmp/cap-os-build/busybox-work)
#   --musl-src DIR    Existing musl 1.2.5 source directory (otherwise downloaded)
#   --busybox-src DIR Existing BusyBox 1.36.1 source directory (otherwise downloaded)
#   --jobs N          Parallel make jobs (default: 2)
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/../.." && pwd)"

LINUX_SRC=""
TOOLS="${CAP_TOOLS_DIR:-}"
WORK="/tmp/cap-os-build/busybox-work"
MUSL_SRC=""
BUSYBOX_SRC=""
JOBS=2
OUT=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --linux) LINUX_SRC="$2"; shift 2 ;;
    --tools) TOOLS="$2"; shift 2 ;;
    --work) WORK="$2"; shift 2 ;;
    --musl-src) MUSL_SRC="$2"; shift 2 ;;
    --busybox-src) BUSYBOX_SRC="$2"; shift 2 ;;
    --jobs|-j) JOBS="$2"; shift 2 ;;
    -h|--help)
      sed -n '2,13p' "$0"
      exit 0
      ;;
    -*) echo "Unknown option: $1" >&2; exit 1 ;;
    *) OUT="$1"; shift ;;
  esac
done

if [[ -z "$OUT" ]]; then
  echo "Usage: $0 [--linux DIR] [--tools DIR] [--work DIR] [--jobs N] <output-busybox-path>" >&2
  exit 1
fi

if [[ -z "$LINUX_SRC" ]]; then
  if [[ -f "$HOME/git/linux/Makefile" && -d "$HOME/git/linux/include/uapi" ]]; then
    LINUX_SRC="$HOME/git/linux"
  elif [[ -f "$REPO_ROOT/.misc/git/linux/Makefile" && -d "$REPO_ROOT/.misc/git/linux/include/uapi" ]]; then
    LINUX_SRC="$REPO_ROOT/.misc/git/linux"
  else
    echo "error: Linux source tree not found at ~/git/linux; clone it or pass --linux DIR" >&2
    exit 1
  fi
fi

if [[ ! -f "$LINUX_SRC/Makefile" || ! -d "$LINUX_SRC/include/uapi" ]]; then
  echo "error: '$LINUX_SRC' is not a Linux kernel source tree (missing Makefile or include/uapi)" >&2
  echo "Clone Linux first: git clone --depth 1 --branch codasip-cheri-riscv-7.1 https://github.com/CHERI-Alliance/linux.git ~/git/linux" >&2
  exit 1
fi

if [[ -z "$TOOLS" ]]; then
  if [[ -x "$HOME/cap-tools/cap-compat-gcc" ]]; then
    TOOLS="$HOME/cap-tools"
  elif [[ -x "$REPO_ROOT/target/release/cap-compat" ]]; then
    TOOLS="$REPO_ROOT/target/release"
  else
    echo "error: cap-tools not found; run 'cap install ~/cap-tools' or pass --tools DIR" >&2
    exit 1
  fi
fi

LINUX_SRC="$(realpath "$LINUX_SRC")"
TOOLS="$(realpath "$TOOLS")"
WORK="$(realpath -m "$WORK")"
OUT="$(realpath -m "$OUT")"
mkdir -p "$WORK"/{src,bin,extra,sysroot/usr/lib,hdr-build,musl-build,bb-build} "$(dirname "$OUT")"

if [[ ! -x "$TOOLS/cap-compat-gcc" && -x "$TOOLS/cap-compat" ]]; then
  mkdir -p "$WORK/tools"
  for bin in "$TOOLS"/cap*; do
    [[ -x "$bin" && ! -d "$bin" ]] && ln -sf "$bin" "$WORK/tools/$(basename "$bin")"
  done
  for alias in gcc cc ld ar ranlib nm strip objcopy objdump readelf; do
    ln -sf "$TOOLS/cap-compat" "$WORK/tools/cap-compat-$alias"
  done
  TOOLS="$WORK/tools"
fi

MUSL_VER="1.2.5"
BB_VER="1.36.1"

fetch() {
  local dst="$1"
  shift
  local url
  for url in "$@"; do
    if command -v curl >/dev/null 2>&1; then
      if curl -fsSL "$url" -o "$dst"; then
        return 0
      fi
    elif command -v wget >/dev/null 2>&1; then
      if wget -qO "$dst" "$url"; then
        return 0
      fi
    else
      echo "error: need curl or wget to download $url" >&2
      exit 1
    fi
  done
  echo "error: failed to download $dst from all mirrors" >&2
  return 1
}

# 1. Prepare musl 1.2.5 and BusyBox 1.36.1 working copies (never mutate caller's trees)
if [[ -n "$MUSL_SRC" ]]; then
  rm -rf "$WORK/src/musl"
  cp -a "$MUSL_SRC" "$WORK/src/musl"
elif [[ ! -f "$WORK/src/musl/configure" ]]; then
  echo "[1/5] Downloading musl-$MUSL_VER..."
  fetch "$WORK/musl.tar.gz" \
    "https://musl.libc.org/releases/musl-${MUSL_VER}.tar.gz" \
    "https://git.musl-libc.org/cgit/musl/snapshot/musl-${MUSL_VER}.tar.gz"
  rm -rf "$WORK/src/musl" "$WORK/src/musl-${MUSL_VER}"
  tar -xzf "$WORK/musl.tar.gz" -C "$WORK/src"
  mv "$WORK/src/musl-${MUSL_VER}" "$WORK/src/musl"
fi

if [[ -n "$BUSYBOX_SRC" ]]; then
  rm -rf "$WORK/src/busybox"
  cp -a "$BUSYBOX_SRC" "$WORK/src/busybox"
elif [[ ! -f "$WORK/src/busybox/Makefile" ]]; then
  echo "[1/5] Downloading busybox-$BB_VER..."
  if fetch "$WORK/busybox.tar.bz2" "https://busybox.net/downloads/busybox-${BB_VER}.tar.bz2"; then
    rm -rf "$WORK/src/busybox" "$WORK/src/busybox-${BB_VER}"
    tar -xjf "$WORK/busybox.tar.bz2" -C "$WORK/src"
    mv "$WORK/src/busybox-${BB_VER}" "$WORK/src/busybox"
  else
    BB_TAG="${BB_VER//./_}"
    fetch "$WORK/busybox.tar.gz" "https://github.com/mirror/busybox/archive/refs/tags/${BB_TAG}.tar.gz"
    rm -rf "$WORK/src/busybox" "$WORK/src/busybox-${BB_TAG}"
    tar -xzf "$WORK/busybox.tar.gz" -C "$WORK/src"
    mv "$WORK/src/busybox-${BB_TAG}" "$WORK/src/busybox"
  fi
fi

# 2. Build and install Linux RISC-V UAPI headers into sysroot (no rsync required)
echo "[2/5] Installing Linux RISC-V UAPI headers from $LINUX_SRC..."
make -C "$LINUX_SRC" O="$WORK/hdr-build" ARCH=riscv headers >/dev/null
mkdir -p "$WORK/sysroot/usr/include"
cp -a "$WORK/hdr-build/usr/include/." "$WORK/sysroot/usr/include/"

# 3. Build musl 1.2.5 static RV64GC libc.a + crt{1,i,n}.o with cap-tools
echo "[3/5] Building musl $MUSL_VER static libc.a with cap-tools..."
if ! grep -q "define a_crash a_crash" "$WORK/src/musl/arch/riscv64/atomic_arch.h"; then
  printf '\n#define a_crash a_crash\nstatic inline void a_crash(void) { __asm__ __volatile__("ebreak" ::: "memory"); }\n' \
    >> "$WORK/src/musl/arch/riscv64/atomic_arch.h"
fi

MUSL_CC="$TOOLS/cap-compat-gcc --target=riscv64-unknown-linux-musl -march=rv64imafdc_zicsr_zifencei -mabi=lp64d --ignore-temporal --ignore-spatial"
(
  cd "$WORK/musl-build"
  CC="$MUSL_CC" AR="$TOOLS/cap-compat-ar" RANLIB="$TOOLS/cap-compat-ranlib" \
    "$WORK/src/musl/configure" \
    --target=riscv64-linux-musl \
    --prefix="$WORK/sysroot/usr" \
    --disable-shared --disable-wrapper --with-malloc=oldmalloc >/dev/null
  sed -i 's/-std=c99/-std=gnu11/g' config.mak
)

make -C "$WORK/musl-build" install-headers >/dev/null
make -C "$WORK/musl-build" -j"$JOBS" -k obj/crt/crt1.o obj/crt/crti.o obj/crt/crtn.o >/dev/null
cp "$WORK/musl-build/obj/crt/crt1.o" "$WORK/musl-build/obj/crt/crti.o" "$WORK/musl-build/obj/crt/crtn.o" \
  "$WORK/sysroot/usr/lib/"

# Compile musl objects (files using 128-bit long double are replaced by C11 double shims below)
make -C "$WORK/musl-build" -j"$JOBS" -k all >/dev/null 2>&1 || true
make -C "$WORK/musl-build" obj/src/math/frexp.o >/dev/null

sed -E \
  -e 's/\blong double\b/double/g' \
  -e 's/\bfrexpl\b/frexp/g' \
  -e 's/\bLDBL_/DBL_/g' \
  -e 's/(0[xX][0-9a-fA-F]+(\.[0-9a-fA-F]*)?[pP][+-]?[0-9]+|[0-9]+(\.[0-9]*)?[eE][+-]?[0-9]+|[0-9]+\.[0-9]+)[lL]\b/\1/g' \
  "$WORK/src/musl/src/stdio/vfprintf.c" > "$WORK/extra/vfprintf.c"
sed 's/\bindex\b/tz_index/g' "$WORK/src/musl/src/time/__tz.c" > "$WORK/extra/__tz.c"

cat <<'EOF' > "$WORK/extra/simple_malloc.c"
#define _GNU_SOURCE
#include <stddef.h>
#include <stdint.h>
#include <string.h>
#include <sys/mman.h>
#include <errno.h>

struct hdr {
    size_t map_size;
    size_t req_size;
};

static struct hdr *alloc_table[4096];
static void *ptr_table[4096];
static size_t table_used;

void *malloc(size_t n) {
    if (n == 0) n = 1;
    size_t total = ((n + 64 + 4095) & ~(size_t)4095);
    void *p = mmap(NULL, total, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) {
        errno = ENOMEM;
        return NULL;
    }
    struct hdr *h = (struct hdr *)p;
    h->map_size = total;
    h->req_size = n;
    void *ret = (void *)((char *)p + 64);
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == NULL) {
            alloc_table[i] = h;
            ptr_table[i] = ret;
            return ret;
        }
    }
    if (table_used < 4096) {
        alloc_table[table_used] = h;
        ptr_table[table_used] = ret;
        table_used++;
    }
    return ret;
}

void *__libc_malloc(size_t n) { return malloc(n); }
void *__libc_malloc_impl(size_t n) { return malloc(n); }

void *calloc(size_t nmemb, size_t size) {
    if (size && nmemb > (size_t)-1 / size) {
        errno = ENOMEM;
        return NULL;
    }
    size_t total = nmemb * size;
    void *p = malloc(total);
    if (p) memset(p, 0, total);
    return p;
}

void *__libc_calloc(size_t nmemb, size_t size) { return calloc(nmemb, size); }

void free(void *p) {
    if (!p) return;
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == p) {
            struct hdr *h = alloc_table[i];
            ptr_table[i] = NULL;
            alloc_table[i] = NULL;
            munmap(h, h->map_size);
            return;
        }
    }
}

void __libc_free(void *p) { free(p); }

void *realloc(void *p, size_t n) {
    if (!p) return malloc(n);
    if (n == 0) { free(p); return NULL; }
    size_t old_n = 0;
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == p) {
            old_n = alloc_table[i]->req_size;
            if (n <= alloc_table[i]->map_size - 64) {
                alloc_table[i]->req_size = n;
                return p;
            }
            break;
        }
    }
    void *np = malloc(n);
    if (!np) return NULL;
    if (old_n) memcpy(np, p, old_n < n ? old_n : n);
    free(p);
    return np;
}

void *__libc_realloc(void *p, size_t n) { return realloc(p, n); }
size_t malloc_usable_size(void *p) {
    for (size_t i = 0; i < table_used; i++) {
        if (ptr_table[i] == p) return alloc_table[i]->req_size;
    }
    return 0;
}
void __malloc_donate(char *start, char *end) { (void)start; (void)end; }
EOF

cat <<'EOF' > "$WORK/extra/extra_libc.c"
#include <stdio.h>
#include <stdlib.h>
#include <stdarg.h>
#include <stdint.h>
#include <string.h>
#include <ctype.h>
#include <regex.h>

size_t regerror(int e, const regex_t *restrict preg, char *restrict buf, size_t size) {
    (void)preg;
    const char *msg = e == 0 ? "No error" : "Regular expression error";
    size_t len = strlen(msg) + 1;
    if (size > 0) {
        size_t n = len < size ? len : size;
        memcpy(buf, msg, n);
        buf[size - 1] = '\0';
    }
    return len;
}

double strtod(const char *restrict s, char **restrict endp) {
    const char *p = s;
    while (isspace((unsigned char)*p)) p++;
    int neg = 0;
    if (*p == '-') { neg = 1; p++; }
    else if (*p == '+') { p++; }
    double val = 0.0;
    int any = 0;
    while (*p >= '0' && *p <= '9') {
        val = val * 10.0 + (double)(*p - '0');
        p++; any = 1;
    }
    if (*p == '.') {
        p++;
        double frac = 0.1;
        while (*p >= '0' && *p <= '9') {
            val += (double)(*p - '0') * frac;
            frac *= 0.1;
            p++; any = 1;
        }
    }
    if (any && (*p == 'e' || *p == 'E')) {
        const char *ep = p + 1;
        int eneg = 0;
        if (*ep == '-') { eneg = 1; ep++; }
        else if (*ep == '+') { ep++; }
        if (*ep >= '0' && *ep <= '9') {
            int exp = 0;
            while (*ep >= '0' && *ep <= '9') {
                if (exp < 1000) exp = exp * 10 + (*ep - '0');
                ep++;
            }
            p = ep;
            while (exp-- > 0) val = eneg ? (val / 10.0) : (val * 10.0);
        }
    }
    if (endp) *endp = (char *)(any ? p : s);
    return neg ? -val : val;
}

float strtof(const char *restrict s, char **restrict endp) {
    return (float)strtod(s, endp);
}

int vfscanf(FILE *restrict f, const char *restrict fmt, va_list ap) {
    int matched = 0;
    int ch = EOF;
    while (*fmt) {
        if (isspace((unsigned char)*fmt)) {
            while (isspace((unsigned char)*fmt)) fmt++;
            while ((ch = fgetc(f)) != EOF && isspace(ch)) {}
            if (ch != EOF) ungetc(ch, f);
            continue;
        }
        if (*fmt != '%') {
            ch = fgetc(f);
            if (ch != (unsigned char)*fmt) {
                if (ch != EOF) ungetc(ch, f);
                break;
            }
            fmt++;
            continue;
        }
        fmt++;
        int suppress = 0;
        if (*fmt == '*') { suppress = 1; fmt++; }
        int width = 0;
        while (*fmt >= '0' && *fmt <= '9') { width = width * 10 + (*fmt - '0'); fmt++; }
        int longs = 0;
        while (*fmt == 'l') { longs++; fmt++; }
        if (*fmt == 'h') { while (*fmt == 'h') fmt++; }
        if (*fmt == 'z') { longs = 1; fmt++; }
        char conv = *fmt++;
        if (conv == '%') {
            ch = fgetc(f);
            if (ch != '%') { if (ch != EOF) ungetc(ch, f); break; }
            continue;
        }
        if (conv == 'c') {
            int n = width ? width : 1;
            char *dst = suppress ? NULL : va_arg(ap, char *);
            for (int i = 0; i < n; i++) {
                ch = fgetc(f);
                if (ch == EOF) return matched ? matched : EOF;
                if (dst) dst[i] = (char)ch;
            }
            if (!suppress) matched++;
            continue;
        }
        while ((ch = fgetc(f)) != EOF && isspace(ch)) {}
        if (ch == EOF) return matched ? matched : EOF;
        if (conv == 's') {
            char *dst = suppress ? NULL : va_arg(ap, char *);
            int i = 0;
            while (ch != EOF && !isspace(ch)) {
                if (dst) dst[i] = (char)ch;
                i++;
                if (width && i >= width) break;
                ch = fgetc(f);
            }
            if (ch != EOF && isspace(ch)) ungetc(ch, f);
            if (dst) dst[i] = '\0';
            if (!suppress) matched++;
        } else if (conv == 'd' || conv == 'i' || conv == 'u' || conv == 'x' || conv == 'X' || conv == 'o') {
            int base = (conv == 'x' || conv == 'X') ? 16 : (conv == 'o' ? 8 : (conv == 'i' ? 0 : 10));
            int neg = 0, any = 0;
            unsigned long long val = 0;
            int cnt = 0;
            if (ch == '-' || ch == '+') {
                neg = (ch == '-');
                cnt++;
                ch = (width && cnt >= width) ? EOF : fgetc(f);
            }
            if (base == 0) {
                if (ch == '0') {
                    any = 1; cnt++;
                    ch = (width && cnt >= width) ? EOF : fgetc(f);
                    if (ch == 'x' || ch == 'X') {
                        base = 16; cnt++;
                        ch = (width && cnt >= width) ? EOF : fgetc(f);
                    } else {
                        base = 8;
                    }
                } else {
                    base = 10;
                }
            }
            while (ch != EOF) {
                int d = -1;
                if (ch >= '0' && ch <= '9') d = ch - '0';
                else if (ch >= 'a' && ch <= 'f') d = ch - 'a' + 10;
                else if (ch >= 'A' && ch <= 'F') d = ch - 'A' + 10;
                if (d < 0 || d >= base) { ungetc(ch, f); break; }
                val = val * (unsigned long long)base + (unsigned long long)d;
                any = 1; cnt++;
                if (width && cnt >= width) break;
                ch = fgetc(f);
            }
            if (!any) break;
            if (!suppress) {
                if (conv == 'd' || conv == 'i') {
                    long long sval = neg ? -(long long)val : (long long)val;
                    if (longs >= 2) *va_arg(ap, long long *) = sval;
                    else if (longs == 1) *va_arg(ap, long *) = (long)sval;
                    else *va_arg(ap, int *) = (int)sval;
                } else {
                    unsigned long long uval = neg ? (0ULL - val) : val;
                    if (longs >= 2) *va_arg(ap, unsigned long long *) = uval;
                    else if (longs == 1) *va_arg(ap, unsigned long *) = (unsigned long)uval;
                    else *va_arg(ap, unsigned int *) = (unsigned int)uval;
                }
                matched++;
            }
        } else {
            ungetc(ch, f);
            break;
        }
    }
    return matched;
}
EOF

EXTRA_FLAGS=(
  --target=riscv64-unknown-linux-musl -march=rv64imafdc_zicsr_zifencei -mabi=lp64d -mcmodel=medany
  --ignore-temporal --ignore-spatial -std=gnu11 -nostdinc -ffreestanding -fno-strict-aliasing
  -D_XOPEN_SOURCE=700
  -I"$WORK/src/musl/arch/riscv64" -I"$WORK/src/musl/arch/generic"
  -I"$WORK/musl-build/obj/src/internal" -I"$WORK/src/musl/src/include" -I"$WORK/src/musl/src/internal"
  -I"$WORK/musl-build/obj/include" -I"$WORK/src/musl/include" -I"$WORK/src/musl/src/time"
  -I"$WORK/sysroot/usr/include" -O2
)

"$TOOLS/cap-compat-gcc" "${EXTRA_FLAGS[@]}" -c "$WORK/extra/vfprintf.c" -o "$WORK/musl-build/obj/src/stdio/vfprintf.o"
"$TOOLS/cap-compat-gcc" "${EXTRA_FLAGS[@]}" -c "$WORK/extra/__tz.c" -o "$WORK/musl-build/obj/src/time/__tz.o"
"$TOOLS/cap-compat-gcc" "${EXTRA_FLAGS[@]}" -c "$WORK/extra/simple_malloc.c" -o "$WORK/extra/simple_malloc.o"
"$TOOLS/cap-compat-gcc" "${EXTRA_FLAGS[@]}" -c "$WORK/extra/extra_libc.c" -o "$WORK/extra/extra_libc.o"

rm -f "$WORK/sysroot/usr/lib/libc.a"
find "$WORK/musl-build/obj/src" -name '*.o' \
  ! -path '*/src/malloc/free.o' \
  ! -path '*/src/malloc/realloc.o' \
  ! -path '*/src/malloc/calloc.o' \
  ! -path '*/src/malloc/lite_malloc.o' \
  ! -path '*/src/malloc/malloc_usable_size.o' \
  ! -path '*/src/malloc/replaced.o' \
  ! -path '*/src/malloc/oldmalloc/malloc.o' \
  ! -path '*/src/stdio/vfscanf.o' \
  ! -path '*/src/stdlib/strtod.o' \
  ! -path '*/src/regex/regerror.o' \
  | sort > "$WORK/musl_objs.list"
printf '%s\n%s\n' "$WORK/extra/simple_malloc.o" "$WORK/extra/extra_libc.o" >> "$WORK/musl_objs.list"
xargs -a "$WORK/musl_objs.list" "$TOOLS/cap-compat-ar" rcs "$WORK/sysroot/usr/lib/libc.a"

# 4. Create cap-musl-* cross-compiler wrappers
echo "[4/5] Creating cap-musl-* wrappers..."
for tool in ar ranlib nm strip objcopy objdump ld; do
  rm -f "$WORK/bin/cap-musl-$tool"
  printf '#!/usr/bin/env bash\nexec "%s/cap-compat-%s" "$@"\n' "$TOOLS" "$tool" > "$WORK/bin/cap-musl-$tool"
  chmod +x "$WORK/bin/cap-musl-$tool"
done

cat <<EOF > "$WORK/bin/cap-musl-gcc"
#!/usr/bin/env bash
set -euo pipefail
TOOLS="$TOOLS"
SYSROOT="$WORK/sysroot/usr"
EOF
cat <<'EOF' >> "$WORK/bin/cap-musl-gcc"
COMPILE_ONLY=0
RELOCATABLE=0
OUT=""
ARGS=()
PASS_NEXT=""
for a in "$@"; do
  if [[ -n "$PASS_NEXT" ]]; then
    if [[ "$PASS_NEXT" == "-o" ]]; then OUT="$a"; else ARGS+=("$PASS_NEXT" "$a"); fi
    PASS_NEXT=""
    continue
  fi
  case "$a" in
    -c|-S|-E) COMPILE_ONLY=1; ARGS+=("$a") ;;
    -r) RELOCATABLE=1 ;;
    -nostdlib|-static|-Wl,*) ;;
    -o) PASS_NEXT="-o" ;;
    -o*) OUT="${a#-o}" ;;
    -lm|-lresolv|-lc|-lgcc|-lrt|-lpthread) ;;
    -falign-*|-fno-guess-branch-probability|-finline-limit=*|-fno-builtin-strlen|-funsigned-char|-fomit-frame-pointer|-fno-unwind-tables|-fno-asynchronous-unwind-tables|-fstrict-aliasing|-fno-strict-aliasing) ;;
    -include|-isystem|-MF|-MT|-MQ|-x) PASS_NEXT="$a" ;;
    *) ARGS+=("$a") ;;
  esac
done

BASE_FLAGS=(
  --target=riscv64-unknown-linux-musl
  -march=rv64imafdc_zicsr_zifencei
  -mabi=lp64d
  -mcmodel=medany
  --ignore-temporal
  --ignore-spatial
  -std=gnu11
  -nostdinc
  -ffreestanding
  -isystem "$SYSROOT/include"
)

if [[ "$COMPILE_ONLY" -eq 1 ]]; then
  if [[ -n "$OUT" ]]; then
    exec "$TOOLS/cap-compat-gcc" "${BASE_FLAGS[@]}" "${ARGS[@]}" -o "$OUT"
  else
    exec "$TOOLS/cap-compat-gcc" "${BASE_FLAGS[@]}" "${ARGS[@]}"
  fi
fi

if [[ "$RELOCATABLE" -eq 1 ]]; then
  LINK_INPUTS=()
  for a in "${ARGS[@]}"; do
    case "$a" in
      *.o|*.a) LINK_INPUTS+=("$a") ;;
    esac
  done
  exec "$TOOLS/cap-compat-ld" -r -o "$OUT" "${LINK_INPUTS[@]}"
fi

TMPDIR_L="$(mktemp -d)"
trap 'rm -rf "$TMPDIR_L"' EXIT
CFLAGS_L=()
LINK_INPUTS=()
IDX=0
for a in "${ARGS[@]}"; do
  case "$a" in
    *.c|*.S|*.s)
      OBJ="$TMPDIR_L/in_$IDX.o"
      IDX=$((IDX+1))
      "$TOOLS/cap-compat-gcc" "${BASE_FLAGS[@]}" "${CFLAGS_L[@]}" -c "$a" -o "$OBJ"
      LINK_INPUTS+=("$OBJ")
      ;;
    *.o|*.a)
      LINK_INPUTS+=("$a")
      ;;
    -l*|-L*) ;;
    *)
      CFLAGS_L+=("$a")
      ;;
  esac
done
OUT_ARG=(-o "${OUT:-a.out}")
exec "$TOOLS/cap-compat-ld" -static --gc-sections "${OUT_ARG[@]}" \
  "$SYSROOT/lib/crt1.o" "$SYSROOT/lib/crti.o" \
  "${LINK_INPUTS[@]}" \
  --start-group "$SYSROOT/lib/libc.a" --end-group \
  "$SYSROOT/lib/crtn.o"
EOF
chmod +x "$WORK/bin/cap-musl-gcc"

# 5. Patch BusyBox working copy for strict subobject/negative-index checks and build
echo "[5/5] Configuring and building BusyBox $BB_VER with cap-tools..."
python3 - "$WORK/src/busybox" <<'PY'
import os, sys
root = sys.argv[1]
def patch(rel, old, new):
    path = os.path.join(root, rel)
    s = open(path).read()
    if new in s:
        return
    if old in s:
        open(path, "w").write(s.replace(old, new, 1))

patch("libbb/kernel_version.c",
"""\tt = name.release - 1;
\tr = 1;
\tdo {
\t\tr <<= 8;
\t\tif (t) {
\t\t\tr += atoi(++t);
\t\t\tt = strchr(t, '.');
\t\t}
\t} while (r < 0x1000000);""",
"""\tt = name.release;
\tr = 1;
\tdo {
\t\tr <<= 8;
\t\tif (t) {
\t\t\tr += atoi(t);
\t\t\tt = strchr(t, '.');
\t\t\tif (t) t++;
\t\t}
\t} while (r < 0x1000000);""")

patch("networking/interface.c",
    "\tmemset(&ife->FIRST_TO_ZERO, 0,",
    "\tmemset((char *)ife + offsetof(struct interface, FIRST_TO_ZERO), 0,")

patch("libbb/hash_md5_sha.c",
    "\tmemcpy(&ctx->total64, init256, sizeof(init256));",
    "\tmemcpy((char *)ctx + offsetof(sha256_ctx_t, total64), init256, sizeof(init256));")

patch("libbb/procps.c",
    "\t\tmemset(&sp->vsz, 0, sizeof(*sp) - offsetof(procps_status_t, vsz));",
    "\t\tmemset((char *)sp + offsetof(procps_status_t, vsz), 0, sizeof(*sp) - offsetof(procps_status_t, vsz));")

patch("procps/free.c",
"""#ifdef __linux__
# include <sys/sysinfo.h>
#endif""",
    "#include <sys/sysinfo.h>")
PY

make -C "$WORK/src/busybox" O="$WORK/bb-build" allnoconfig >/dev/null
CFG="$WORK/bb-build/.config"
enable() {
  for sym in "$@"; do
    sed -i "s/^# ${sym} is not set/${sym}=y/" "$CFG"
    grep -q "^${sym}=" "$CFG" || echo "${sym}=y" >> "$CFG"
  done
}
enable \
  CONFIG_STATIC CONFIG_LONG_OPTS CONFIG_FEATURE_SYSLOG \
  CONFIG_BUSYBOX CONFIG_SHOW_USAGE CONFIG_FEATURE_VERBOSE_USAGE \
  CONFIG_ASH CONFIG_SH_IS_ASH CONFIG_BASH_IS_NONE \
  CONFIG_ASH_OPTIMIZE_FOR_SIZE CONFIG_ASH_INTERNAL_GLOB \
  CONFIG_ASH_ECHO CONFIG_ASH_PRINTF CONFIG_ASH_TEST CONFIG_ASH_CMDCMD \
  CONFIG_FEATURE_EDITING CONFIG_FEATURE_EDITING_HISTORY \
  CONFIG_INIT CONFIG_FEATURE_USE_INITTAB CONFIG_HALT CONFIG_POWEROFF CONFIG_REBOOT \
  CONFIG_MOUNT CONFIG_UMOUNT CONFIG_DMESG CONFIG_UNAME CONFIG_HOSTNAME \
  CONFIG_FREE CONFIG_PS CONFIG_KILL CONFIG_SLEEP CONFIG_ID CONFIG_ENV \
  CONFIG_PRINTENV CONFIG_DATE \
  CONFIG_LS CONFIG_FEATURE_LS_FILETYPES CONFIG_FEATURE_LS_FOLLOWLINKS \
  CONFIG_FEATURE_LS_RECURSIVE CONFIG_FEATURE_LS_WIDTH CONFIG_FEATURE_LS_SORTFILES \
  CONFIG_CAT CONFIG_ECHO CONFIG_PWD CONFIG_MKDIR CONFIG_RMDIR CONFIG_RM \
  CONFIG_CP CONFIG_MV CONFIG_LN CONFIG_TOUCH CONFIG_CHMOD \
  CONFIG_HEAD CONFIG_TAIL CONFIG_WC CONFIG_GREP CONFIG_SED \
  CONFIG_SORT CONFIG_UNIQ CONFIG_CUT CONFIG_TR CONFIG_STAT CONFIG_DF \
  CONFIG_HEXDUMP CONFIG_TRUE CONFIG_FALSE CONFIG_TEST CONFIG_TEST1 CONFIG_TEST2 \
  CONFIG_BASENAME CONFIG_DIRNAME CONFIG_SYNC CONFIG_MKNOD CONFIG_DD \
  CONFIG_CLEAR CONFIG_WHICH CONFIG_TEE \
  CONFIG_IFCONFIG CONFIG_FEATURE_IFCONFIG_STATUS CONFIG_FEATURE_IFCONFIG_HW \
  CONFIG_ROUTE CONFIG_UDHCPC CONFIG_PING CONFIG_FEATURE_FANCY_PING \
  CONFIG_WGET CONFIG_NC CONFIG_NSLOOKUP CONFIG_ARP \
  CONFIG_IP CONFIG_FEATURE_IP_ADDRESS CONFIG_FEATURE_IP_LINK CONFIG_FEATURE_IP_ROUTE
sed -i "s|^CONFIG_CROSS_COMPILER_PREFIX=.*|CONFIG_CROSS_COMPILER_PREFIX=\"$WORK/bin/cap-musl-\"|" "$CFG"

set +o pipefail
yes "" | make -C "$WORK/src/busybox" O="$WORK/bb-build" oldconfig >/dev/null
set -o pipefail
make -C "$WORK/bb-build" -j"$JOBS" \
  ARCH=riscv CROSS_COMPILE="$WORK/bin/cap-musl-" \
  CC="$WORK/bin/cap-musl-gcc" HOSTCC=gcc busybox

cp "$WORK/bb-build/busybox" "$OUT"
chmod 755 "$OUT"
echo "Built static RV64GC BusyBox: $OUT ($(du -h "$OUT" | cut -f1))"
