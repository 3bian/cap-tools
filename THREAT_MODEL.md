# CAP Threat Model and Trust Boundaries

This document defines the Trusted Computing Base (TCB), verification perimeter, and explicit trust assumptions of **Compilation Analysis and Proof (CAP)** (`3bian/cap-tools`).

## 1. Trusted Computing Base (TCB)

CAP minimizes its TCB to the standalone proof and refinement checker plus its three foundational libraries:

- **`cap-kernel`** (`crates/cap-kernel/`): Zero-search, deterministic proof certificate and machine-code refinement checker. Accepts `.proof.lisp` scripts containing `(theorem ...)`, `(rv64-refines ...)`, `(rv64-equiv ...)`, and `(asm-refines ...)` obligations. Rejects `(axiom ...)` by default unless explicitly disclosed via `--allow-axioms`.
- **`cap-common`** (`crates/cap-common/`): Windowed I/O, canonical CAP LISP reader/printer, diagnostics, and isolated OS syscall boundary (`crates/cap-common/src/system/`).
- **`cap-common-elf`** (`crates/cap-common-elf/`): Pure Base Rust ELF object reader/writer.
- **`cap-common-riscv`** (`crates/cap-common-riscv/`): Declarative RISC-V (`RV64I`, `RV64Y`, `CHERIoT`, `C`, `Zba`, `Zbb`, `Zcy`) instruction decoder and `tables/semantics/riscv.lisp` semantics loader.

All four crates are written strictly in **Base Rust** with **zero external Cargo dependencies** and **zero `unsafe` / `extern "..."` blocks**, enforced continuously by `tests/workspace/` (`cap_kernel_tcb_dependencies_pass`, `base_rust_passes`, `no_unsafe_passes`, `std_boundary_passes`).

## 2. Out-of-TCB Components

The following tools are **outside** the TCB; bugs in them cannot forge a valid proof accepted by standalone `cap-kernel`:

- **Prover & Synthesis:** `cap-prove` (VC generation, solver, counterexample search, declaration proof caching, combine-rule verification, compositional linking).
- **Optimizer:** `cap-opt` (source folding, inlining, SCEV, combine rules, compressed instruction selection, constant merging, LTO). Transformations are independently verified via `cap-prove validate-opt` / `validate-rules` and standalone `cap-kernel`.
- **Static Inference:** `cap-infer` (spatial/temporal/RAII/octagon/points-to/concurrency analysis). Emits explicit `:proven` / `:unproven` annotations; bug-finding stubs are tagged `:assurance :bug-finding` and never auto-trusted.
- **Compiler Pipeline & Frontends:** `cap-lisp`, `cap-as`, `cap-ld`, `cap-lang-cc`, `cap-lang-rustc`, `cap-lang-asm`, `cap-make`, `cap-compat`.
- **Policy, Lint & Inspection:** `cap-policy`, `cap-lint`, `cap-fmt`, `cap-query`, `cap-inspect`, `cap-lsp`, `cap-riscv`.

## 3. Trust Boundaries and Controls

| Boundary | Control / Mechanism | Failure Mode Caught |
| :--- | :--- | :--- |
| **Proof Soundness** | Standalone `cap-kernel` re-checks emitted `.proof.lisp` certificates without `--allow-axioms`; `cap-kernel --show <sym> --hashes` exposes elaborated statements, transitive dependencies, SHA-256 digests, and axioms. | Forged proof steps, silent axioms, statement weakening. |
| **Cache Freshness** | `cap-prove --cache-dir` keys entries by transitive SHA-256 content digest; release gates run `cap-prove --no-cache` and re-check certificates in fresh `cap-kernel`. | Stale or tampered proof caches masking broken proofs. |
| **Whole-Program Composition** | `cap-prove compose` links per-function certificates and emits `<NAME>.verdict.axioms` enumerating every proved symbol, missing required entry point, linked object, and remaining FFI/external axiom. | Missing object proof or undisclosed FFI axiom in final binary. |
| **Specs vs. Proofs Separation** | `cap-policy --specs-dir DIR --proofs-dir DIR --linked FILE` rejects `specs/` modules importing from `proofs/` and flags unlinked modules silently escaping proof audit. | Specification circularity or unverified shadow modules. |
| **CHERIoT Compartment Authority** | `cap-policy` cross-checks function `:needs` effect rows against compartment capability grants (`P010`), MMIO board maps, and sealed ABI layouts. | Undeclared host/device authority or compartment privilege escalation. |
| **Inline Assembly & FFI** | Unrefined `(asm ...)` / `(extern ...)` triggers `P005`; verified `(asm-fn ...)` routines emit `(asm-refines ...)` checked by `cap-kernel` against `tables/semantics/riscv.lisp` (`:axioms 0`). | Unaudited assembly escape hatches. |
| **Adversarial Input Resilience** | `cap-kernel` enforces explicit expression/S-expression recursion depth caps, checked arithmetic, and bounded capacities across malformed `.proof.lisp` and ELF inputs. | Stack overflow, panic, or OOM on hostile certificates. |

## 4. Explicit Verified vs. Assumed Perimeter

### Verified within Perimeter
- Functional `:pre`/`:post`, loop invariants, termination (`:decreases`), trap freedom (`:never-panics`), and machine-code refinement (`rv64-refines`, `rv64-equiv`, `asm-refines`) under `tables/semantics/riscv.lisp`.
- Absence of unapproved `(axiom ...)` steps (`:axioms 0`) on headline certificates.
- Capability monotonicity, natural capability alignment (16 B RV64Y, 8 B RV32Y/CHERIoT), and compartment boundary isolation.

### Assumed outside Software Proof Perimeter
- **Hardware Correctness:** Physical RV64I / RV64Y / CHERIoT CPU implementations conform to Sail / `tables/semantics/riscv.lisp` semantics (no silicon errata, microarchitectural fault injection, or Rowhammer).
- **Stack & Heap Exhaustion Boundaries:** Unless a function carries an explicit stack/heap bound proof or CHERIoT bounded stack compartment check, finite physical stack depth and allocator exhaustion remain explicit environmental assumptions.
- **Host OS & Build Environment:** The Rust compiler / Stage-0 bootstrap binary and filesystem executing `cap-kernel` are assumed non-malicious; Stage-1/Stage-2 self-hosting and deterministic SHA-256 receipts mitigate build-host drift.
- **Disclosed External Axioms:** Any external C/hardware FFI function listed in `<NAME>.verdict.axioms` is trusted at its documented `:pre`/`:post` contract boundary.
