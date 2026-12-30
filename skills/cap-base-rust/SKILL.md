---
name: cap-base-rust
description: Write and compile Base Rust modules and CHERIoT/RV64Y FFI compartments using cap-rustc, cap-lang-rustc, and cap-make with edition 2024 rules and zero-unsafe discipline.
---

# Cap Base Rust Skill (`cap-rustc` and `cap-lang-rustc`)

Use this skill when writing Base Rust (`.rs`) code for CAP targets, building mixed Base Rust + C/C++ binaries or CHERIoT compartments, or emitting canonical Cap LISP from Rust for inference and proof.

## Base Rust Rules

Base Rust is the restricted, deterministic Rust subset accepted by `cap-rustc` and `cap-lang-rustc`:

1. **Edition 2024 FFI attribute syntax:** Exported symbols must use `#[unsafe(no_mangle)]` (not legacy `#[no_mangle]`, which fails with `X006` under edition 2024).
2. **Panic-free FFI boundaries:** Never call `panic!(...)`, `unwrap()`, or unwinding operations across `extern "C"` boundaries; return explicit error codes or bounded values.
3. **Zero external dependencies and freestanding compatibility:** Write self-contained modules using core integer, slice, array, struct, and enum types (`no_std`-friendly).
4. **Explicit ownership and bounds:** Prefer fixed-size arrays, slices, and explicit length parameters so `cap-infer` and `cap-prove` can discharge spatial and temporal checks cleanly.

## Compiling Base Rust with `cap-rustc` and `cap`

```bash
# Mixed Base Rust + C executable for RV64
cap build --release main.c util.rs --target rv64imac --abi lp64 -o prog

# Emit canonical Cap LISP from Base Rust for inference and proof
cap-rustc --edition 2024 --target riscv64imac-unknown-none-elf --emit-lisp util.rs -o util.lisp
cap-infer util.lisp -o util.inferred.lisp
cap-prove util.inferred.lisp --emit-proofs util.proof.lisp
cap-kernel util.proof.lisp

# Inspect supported cap-rustc target triples
cap-rustc --print target-list

# Compile a freestanding RV64 object file via cap-rustc
cap-rustc --target riscv64imac-unknown-none-elf --edition 2024 --emit=obj -O util.rs -o util.o

# Compile purecap RV64Y Base Rust via cap or cap-make (:target "rv64imacy_zicsr_zifencei")
cap build --release main.c util.rs --target rv64imacy_zicsr_zifencei --allow-draft y=0.9.10 -o prog
```

Supported `cap-rustc` triples include `riscv64gc-unknown-linux-gnu`, `riscv64gc-unknown-linux-musl`, `riscv64gc-unknown-none-elf`, `riscv64imac-unknown-none-elf`, `riscv32imac-unknown-none-elf`, and `riscv32cheriot-unknown-cheriotrtos`. For RV64Y purecap (`y`), invoke `cap build --target rv64imacy_zicsr_zifencei` or `cap make`.

### Key `cap-rustc` Options

- `--edition 2021|2024`: required for Base Rust (`cap-rustc` rejects default edition 2015).
- `--emit [link|metadata|dep-info|obj|lisp|asm-lisp]`: select output artifact kind.
- `--emit-lisp[=source|opt|lowered|asm-opt|all]` / `--emit-lisp-dir DIR`: inspect any stage of lowered Cap LISP.
- `--no-lisp`: disable automatic sibling `.lisp` emission beside `.o` files.
- `--crate-type [bin|lib|rlib]`, `--crate-name NAME`, `--target TARGET`, `-O`, `-g`.

## Mixed Base Rust + C/C++ FFI Pattern

### Base Rust Export (`util.rs`)

```rust
#[unsafe(no_mangle)]
pub extern "C" fn sum_squares(n: i32) -> i32 {
    if n <= 0 {
        return 0;
    }
    let mut acc: i32 = 0;
    let mut i: i32 = 1;
    while i <= n {
        acc = acc.wrapping_add(i.wrapping_mul(i));
        i += 1;
    }
    acc
}
```

### C Caller (`main.c`)

```c
extern int sum_squares(int n);

int main(void) {
    return sum_squares(5) == 55 ? 0 : 1;
}
```

### CHERIoT Rust Compartments (`project.lisp`)

- Keep each Rust compartment's FFI surface narrow (`extern "C"` with integer or bounded pointer parameters).
- Set explicit `:stack-size` (`>= 1024`) and `:trusted-stack-frames` (`>= 2`) in `project.lisp`.
- Validate with `cap make audit --sdk /path/to/cheriot-rtos/sdk --strict project.lisp` so `cap-policy` checks entry-point contracts (`P006`, `P009`) and compartment authority (`P010`).
