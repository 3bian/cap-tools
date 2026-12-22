---
name: cap-lisp
description: Write, check, format, and lower Cap LISP modules with ownership leases, explicit arithmetic semantics, RISC-V/CHERI targets, fast incremental workflows, and diagnostic fixes.
---

# Cap LISP skill

Use this skill when authoring, reading, checking, formatting, or lowering Cap LISP (`.lisp`, `.cap`) in the Cap toolchain.

## Core syntax

Every Cap LISP module starts with a single `ns` form. Declarations must appear before use (forward-declare mutual recursion with `declare`).

```lisp
(ns demo)

;; Records and tagged variants
(record point [x i32, y i32 {:align 8}])
(variant shape [none [], circle [r f32], square [side f32]])

;; Globals and constants
(def counter u32 0)
(def ^:const limit usize 64)

;; Functions: optional attribute map, typed [param type, ...] vector, return type, body
(defn sum-slice [s (slice u32)] u32
  (let [^:mut i (the usize 0)
        ^:mut acc (the u32 0)]
    (while (lt i (count s))
      (set! acc (add.wrap acc (index s i)))
      (set! i (add.wrap i 1)))
    acc))
```

### Ownership, leases, slices, and options

| Construct | Syntax | Semantics |
| --- | --- | --- |
| Mutable local | `(let [^:mut x (the u32 0)] (set! x 1))` | Immutable by default; `^:mut` allows `set!`. |
| Move / owner | `(own T)`, `(move o)`, `(cap-alloc T)`, `(cap-free (move o))` | Single owner; using `o` after move is `L001`. |
| Read lease | `(lease read T)`, `(borrow x)` | Shared immutable borrow; ends at last use. |
| Write lease | `(lease write T)`, `(borrow-mut x)` | Exclusive mutable borrow; conflicts give `L003`. |
| Derived lease | `(lease read T :from a)` | Ties returned lease lifetime to parameter `a`. |
| Dereference | `(deref r)`, `(field p a)` | Reads through a lease or accesses record field. |
| Slice ops | `(slice T)`, `(count s)`, `(subslice s start)`, `(index s i)`, `(bytes str-val)` | Bounds-tracked fat pointer / capability slice. |
| Optional value | `(option T)`, `(some? o)`, `(if-some [x o] then else)` | Unwraps `(option T)` safely without null deref. |
| Record / tag | `(make point {:x 1, :y 2})`, `(tag s)` | Constructs aggregate; inspects `variant` tag (e.g. `:circle`). |

### Explicit arithmetic, casts, and `unsafe`

Cap LISP has no silent overflow semantics: choose the overflow policy explicitly:

- **Trapping**: `add.trap`, `sub.trap`, `mul.trap`, `div.trap`, `rem.trap`, `shl.trap`, `shr.trap`, `sar.trap`, `cast.trap`
- **Wrapping / masking**: `add.wrap`, `sub.wrap`, `mul.wrap`, `div`, `rem`, `shl.mask`, `shr.mask`, `sar.mask`, `cast`
- **Saturating**: `add.sat`, `sub.sat`, `mul.sat`, `cast.sat`
- **Bitwise reinterpretation**: `cast.bits`
- **Comparisons & bitwise**: `eq`, `ne`, `lt`, `le`, `gt`, `ge`, `and`, `or`, `xor`, `not`

Every `unsafe` expression **must** carry a `{:safety "..."}` justification map (omitting it fails with `E007`):

```lisp
(defn from-addr [p ptraddr] (ptr u32)
  (unsafe {:safety "caller guarantees aligned valid address"}
    (cast.bits (ptr u32) p)))
```

## Targets and capability flavours

Target selection is controlled purely by CLI flags (inspect all targets with `cap targets`):

| Target | Capabilities | ABI / width | Required flags |
| --- | --- | --- | --- |
| `rv64imac` | Erased (default) | `lp64` / 64-bit | *(default)* |
| `rv64imac-softcaps` | Emulated RVY in software | `lp64` / 64-bit | `--target rv64imac-softcaps` |
| `rv64imacy` | Hardware RISC-V Y | `lp64` / 64-bit | `--target rv64imacy --allow-draft y=0.9.10` |
| `rv32emc_xcheriot` | Hardware CHERIoT 1.0 | `ilp32e` / 32-bit | `--target rv32emc_xcheriot` |

Common companion flags:
- `-hybrid` suffix (e.g., `rv64imacy-hybrid`) enables hybrid pointer/capability mode.
- `--abi ABI` overrides psABI (`lp64`, `lp64f`, `lp64d`, `lp64e`, `ilp32`, `ilp32f`, `ilp32d`, `ilp32e`).
- `--code-model medlow|medany` (default `medlow`).
- `--environment hosted|freestanding|kernel` (default `hosted`).

## CLI stages and fast incremental workflow

### High-level `cap` subcommands

- `cap check [FLAGS] FILES...`: convert (C/C++/Rust/LISP) and run `cap-lisp check`; stops before lowering/assembly.
- `cap build [FLAGS] FILES... -o OUT`: convert, check, lower, assemble, and link (`--release` runs `cap-opt`).
- `cap fmt FILE [-o OUT]`: print Cap LISP in canonical layout.
- `cap convert --to c|c++|rust|lisp FILE [-o OUT]`: convert between frontends and Cap LISP.
- `cap lint [--lint RULE=LEVEL] FILES...`: check Cap LISP lint rules (`--rust` for base-Rust rules).
- `cap infer [FLAGS] FILE`: infer RAII, temporal, and spatial safety annotations.
- `cap prove [MODE] [FLAGS] FILE`: optional formal verification (see `cap-prove` skill).
- `cap explain CODE`: print the built-in explanation for any diagnostic code.

### Direct `cap-lisp` pipeline stages

`cap-lisp [check|lower|emit] [FLAGS] [INPUT] [-o OUTPUT]` runs a single pass (or all three when the pass name is omitted):

```bash
# 1. Type, shape, feature, and lease check -> checked LISP
cap-lisp check --target rv64imac src.lisp -o src.checked.lisp

# 2. Lower checked LISP + register allocation -> lowered LISP
cap-lisp lower --target rv64imac src.checked.lisp -o src.lowered.lisp

# 3. Emit assembly LISP -> .s
cap-lisp emit --target rv64imac src.lowered.lisp -o src.s
```

Additional `cap-lisp` flags: `--interface FILE` (repeatable module interface for `import`), `--facts FILE`, `--function-sections`, `--data-sections`, `--message-format lisp`.

### Fast iteration loop

- **Function-prefix filtering**: `cap check --only PREFIX FILE` (or `cap-lisp check --only PREFIX FILE`) checks only functions whose names start with `PREFIX` (valid only with the `check` pass).
- **Persistent disk cache**: `--cache-dir DIR` caches module interfaces, check outputs, and assembled objects across runs (`cap check` and `cap build`).
- **Watch mode**: `--watch` re-runs `cap check` or `cap build` automatically whenever input files change.

```bash
cap check --only parse_ --cache-dir /tmp/cap-cache --watch src.lisp
```

## Common diagnostic fixes

Run `cap explain CODE` for the full reference text of any diagnostic.

### Expression, shape, and type errors (`E001`-`E008`)

| Code | Cause | Fix |
| --- | --- | --- |
| `E001` | Empty file or missing/duplicate leading `(ns name)` form. | Place exactly one `(ns ...)` form at the top of the file. |
| `E002` | Malformed form or deprecated spelling (`defun`, `module`, `defconst`, `defglobal`). | Use `defn`, `ns`, `(def ^:const ...)`, `(def ^{...} ...)`, and check arity/brackets. |
| `E003` | Undeclared identifier or call before declaration. | Import the symbol, define it earlier, or add `(declare name [...] ret)`. |
| `E004` | Unknown type name. | Declare the `record`/`variant`/`enum`/`deftype` or fix spelling. |
| `E005` | Type mismatch, or illegal type usage (passing `atom` by value, copying `volatile`/atom aggregate, or putting `own`/`lease`/`slice`/`str`/`cap`/`sealed` in a `union`). | Add an explicit `cast`/`the`, pass `(lease read (atom T))`, or replace `union` with `variant`. |
| `E006` | Invalid record layout (e.g., capability field misaligned). | Fix `{:align N}` or field ordering so capability fields align to capability width. |
| `E007` | `unsafe` form missing `{:safety "..."}`. | Add `{:safety "brief invariant"}` as the first argument to `unsafe`. |
| `E008` | Wrong pipeline stage input (e.g., lowered/assembly LISP passed to `check`, or empty input to `lower`/`emit`). | Feed source LISP to `check`, checked LISP to `lower`, and lowered LISP to `emit`. |

### Ownership and lease errors (`L001`-`L005`)

| Code | Cause | Fix |
| --- | --- | --- |
| `L001` | Use after move of an `(own T)` value. | Use the value before moving, pass a `lease`, or re-initialise a `^:mut` binding via `set!`. |
| `L002` | Use after `cap-free`. | Move `cap-free` after the final use or remove the trailing access. |
| `L003` | Overlapping write lease conflicts with another read/write lease or `set!`. | Finish using the earlier lease before taking the second (leases end at last use), or split borrows. |
| `L004` | Lease outlives the owner it borrows from. | Narrow the lease scope or keep the owner alive longer. |
| `L005` | Function returns a lease pointing to a local variable. | Return the owned value directly or return a lease tied `:from` a caller parameter. |

### Feature and capability target errors (`F001`-`F004`)

| Code | Cause | Fix |
| --- | --- | --- |
| `F001` | `cond-expand` matched no clause and lacks `(else ...)`. | Add a clause for the active target or provide a fallback `(else ...)` branch. |
| `F002` | Calling a feature-gated function where that feature may be absent. | Guard the call with `(if (feature-present? feat) ...)` or propagate `:requires`. |
| `F003` | Requested capability permissions are not representable on the target format. | Adjust `:permissions (...)` to match the target's capability model (RVY vs CHERIoT). |
| `F004` | Operation requires hardware capabilities or a different capability format. | Switch `--target` (e.g. `rv64imacy --allow-draft y=0.9.10` or `rv32emc_xcheriot`) or guard with `cond-expand`. |
