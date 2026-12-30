---
name: cap-retrofit
description: Retrofit legacy C and C++ codebases to memory-safe Cap LISP and purecap RV64Y (l64pc128d) using cap-infer, cap-prove upgrade, and cap-compat drop-in cross-compilation.
---

# Cap Retrofitting and Purecap Porting Skill (`cap-infer` and `cap-compat`)

Use this skill when migrating C or C++ code to memory-safe Cap LISP, triaging `cap-infer` spatial/temporal/RAII findings, or porting upstream C/C++ packages to pure-capability RISC-V RV64Y (`l64pc128d`) with `cap-compat`.

## Core Workflow

1. **Import C/C++ to canonical Cap LISP:**
   ```bash
   cap convert --to lisp main.c -o main.lisp
   cap-cc --emit-lisp main.c -o main.lisp
   ```
2. **Run LISP-direct safety inference and unified reports:**
   ```bash
   cap-infer main.lisp -o main.inferred.lisp --facts main.facts
   cap-infer --report all --format human main.lisp
   cap-infer --report purecap --format lisp --facts main.facts main.lisp
   ```
3. **Run whole-tree Stage 5 inference and reports over a linked build manifest:**
   ```bash
   # Generates prog.facts beside prog.build.lisp (required by cap-policy/cap-query --manifest)
   cap-infer --manifest prog.build.lisp
   cap-infer --manifest prog.build.lisp --follow-shared-libs --roots main
   cap-infer --manifest prog.build.lisp --report purecap --format human
   ```
4. **Upgrade proven obligations and erase checked overflow traps:**
   ```bash
   cap-prove upgrade --erase-traps main.inferred.lisp -o main.proven.lisp
   ```

## Inference Diagnostics and Triage

| Code | Meaning | Action |
| --- | --- | --- |
| `X001` | Definite temporal violation (use-after-free or double-free) | Always fails the build. Fix ownership/aliasing or guard `realloc(ptr, 0)` paths so `ptr` is never freed twice. |
| `X002` | Definite spatial violation (proven out-of-bounds read/write) | Always fails the build. Fix the length argument (for example, `strncmp(buf, LITERAL, sizeof(LITERAL))` instead of a wider struct field size). |
| `W030` | Conditional RAII resource leak on an exit path | Promote to `(own T)` with a destructor or add explicit release on error/early-return paths. |
| `W035` | Temporal safety unproven statically | Add contracts (`--contracts`), use `--manifest` whole-tree inference, or pass `--ignore-temporal` during staged porting. |
| `W036` | Spatial bounds safety unproven statically | Add `:counted-by` / bounds preconditions, use `--manifest`, or pass `--ignore-spatial` during staged porting. |

### Staged Porting Flags

- `--ignore-spatial` / `--ignore-temporal`: wrap unproven sites in `(unsafe {:ignore :spatial|:temporal})` so legacy C compiles while `X001`/`X002` definite bugs still fail loudly.
- `--ignore-raii`: allow unproven RAII ownership even under `--strict-safety`.
- `--strict-safety`: turn unproven `W030`/`W035`/`W036` sites into hard `X003`/`X004` errors once retrofitting is complete.
- `--defer-cross-tu-warnings`: defer external-callee warnings to Stage 5 `cap-infer --manifest`.
- `--report summary|hotspots|purecap|all` + `--format human|lisp`: emit unified LISP-direct safety and purecap porting hazard reports (also writes `infer_finding` facts when `--facts` is set; forwarded thinly by `cap-compat-gcc --report=VIEW`).
- `--emit-signatures FILE` / `--contracts FILE`: export and import cross-TU inferred contracts.

## Pure-Capability RV64Y (`l64pc128d`) C Porting Checklist

When cross-compiling C/C++ for purecap RV64Y (`-march=rv64imafdcy_zicsr_zifencei -mabi=l64pc128d -mcmodel=medany`):

1. **Data model invariants:** `sizeof(int) = 4`, `sizeof(long) = 8`, `sizeof(size_t) = 8`, `sizeof(ptrdiff_t) = 8`, `sizeof(void *) = 16`, `alignof(void *) = 16`, `sizeof(uintptr_t) = 16`, `alignof(max_align_t) = 16`.
2. **Never truncate pointers through 64-bit integers:** Route pointer-to-integer casts through `uintptr_t` / `intptr_t` (`__UINTPTR_TYPE__` / `__INTPTR_TYPE__`), never `long`, `unsigned long`, `size_t`, or `ptrdiff_t`.
3. **16-byte alignment in custom allocators:** Round pool/slab headers and chunk alignments to `alignof(max_align_t)` (16 bytes), never 8 bytes (`sizeof(double)` / `& ~7`), or `ly`/`sy` traps on alignment faults.
4. **Capability provenance and bounds:**
   - Avoid bitwise `|`/`^`/`+` combining two `uintptr_t` capabilities (ambiguous provenance).
   - Never form negative-offset base pointers before a buffer (`buf - offset`); keep an in-bounds capability plus an integer offset.
   - Pass capability pointers directly to variadic `ioctl()` / `prctl()` / `syscall()`, never cast to `(unsigned long)`.
5. **Intrinsics and inline assembly:**
   - Include `<cheriintrin.h>` (installed by `cap install`) for `cheri_bounds_set`, `cheri_length_get`, `cheri_tag_get`, `cheri_tag_clear`, `cheri_perms_get`, `cheri_perms_and`, `cheri_address_get`, `cheri_address_set`.
   - Use `"C"` / `"=C"` / `"+C"` inline-assembly constraints for capability pointer operands (scalar `"r"` strips tags and bounds).

## Drop-in Cross-Compilation (`cap-compat-*`)

```bash
cap-compat-gcc \
  --sysroot=/path/to/sysroot \
  --target=riscv64-unknown-linux-musl \
  -march=rv64imafdcy_zicsr_zifencei \
  -mabi=l64pc128d -mcmodel=medany \
  -fwrapv \
  --ignore-temporal --ignore-spatial \
  --no-lisp -static -O2 main.c -o main
```

- **Pass `-fwrapv` for legacy C packages:** By default, `cap-lang-cc` lowers signed C arithmetic to `.trap` (`T05` overflow traps emitting `c.ebreak`). Compression, hash, shell, and `gnulib` code that relies on two's-complement signed wraparound will hit runtime `Trace/breakpoint trap` unless compiled with `-fwrapv`.
- **GNU `gnulib` static inline linkage:** Define `-D_GL_EXTERN_INLINE_STDHEADER_BUG=1` if a `gnulib` build reports duplicate `K002` symbols on `c_is*` helpers.
- **Avoid `libtool` archive extraction (`ar x`):** `cap-compat-ar` supports archive creation/indexing (`rcs`) and deletion (`d`), not `x`; merge convenience objects directly with `cap-compat-ar rcs`.
- **Static builds and ELF `.symver` directives:** `cap-as` rejects GNU shared-library `.symver` directives with `A004`; disable symbol versioning or omit compat `.symver` wrappers when building static archives.
- **Bounded scope limits (`R010`):** Very large monolithic legacy C functions can hit `R010: limit exceeded: more variables in scope than inference keeps`; refactor giant switch/match bodies into smaller helper functions so `cap-infer` stays within its bounded window.
- Pass `--no-lisp` when compiling large third-party C trees if sibling `.lisp`/`.opt.lisp`/`.s.lisp` artifacts are not needed beside every `.o`.
- Pass `--facts-dir DIR` to collect per-TU `.facts` streams for `cap-query` triage across multi-file builds.
- Remember that `cap-compat-gcc` invokes `cap-infer` on every TU: definite `X001`/`X002` bugs are still caught even with `--ignore-temporal --ignore-spatial`.
