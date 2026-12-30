---
name: cap-opt
description: Run and debug CAP source, assembly, and intra-compartment LTO optimisations with cap-opt, inspect emitted RISC-V/RV64Y/CHERIoT code with cap-as, and validate objects with cap-prove.
---

# Cap Optimisation and Disassembly Skill (`cap-opt` and `cap-as`)

Use this skill when optimising Cap LISP or assembly LISP, reducing code size with compressed RISC-V/RV64Y/CHERIoT encodings, bisecting miscompilations, or proving that optimised ELF `.o` machine code refines the checked specification.

## Optimisation Pipeline Stages

CAP optimises at three explicit, inspectable LISP levels:

1. **Source LISP (`.lisp` -> `.opt.lisp`):** Constant folding, dead code elimination, algebraic simplifications, lexical-dominance GVN/CSE (`gvn-cse`) and branch-condition SCCP (`sccp-fold`) preserving single-parent CHERI capability provenance, capability-safe SROA/Mem2Reg (`sroa-promote`) without integer-half splitting, straight-line store-to-load forwarding and non-volatile DSE (`dse-forward`) preserving `volatile-*` / secret-zeroing scrubs, SCEV bounds-check elision/hoisting (`scev-elide`, `scev-hoist`), trap-safe LICM (`licm-hoist`, refusing `.trap` hoists out of possibly 0-trip loops and effect barriers), capability-aware Loop Strength Reduction (`lsr-reduce` via `yaddi`/`cincaddr`), constant-time-safe jump threading (`jump-thread`) and branchless `if`-conversion (`if-convert`), and cross-function inlining (`--inline-from`).
2. **Intra-compartment LTO (`--lto`):** Whole-compartment dead-symbol stripping, intra-compartment constant-argument specialisation and dead-argument elimination (`ipa-cp`), and inlining driven by `<output>.build.lisp` (`--manifest`), strictly isolated to `--compartment NAME` so exported, sealed, and cross-compartment ABIs are never altered.
3. **Assembly LISP (`.s.lisp` -> `.s.opt.lisp`):** Peephole rewrites, register-move cleanup, constant-time-safe tail merging (`tail-merge`), bounded local basic-block load-use latency scheduling (`asm-schedule`) respecting `barriers::is_asm_barrier`, rodata constant merging, and compressed instruction selection (`--compress` for C / Zcy / CHERIoT 16-bit encodings).

### Constant-Time Guard (`:constant-time true`)

Functions annotated with `{:constant-time true}` (or assembly functions prefixed `ct_` / marked `.constant_time`) strictly skip jump threading (`jump-thread`), branchless `if`-conversion (`if-convert`), tail merging (`tail-merge`), and IPA-CP specialisation so secret-dependent timing channels are never introduced.

## Common Commands

```bash
# Optimise source Cap LISP for RV64Y
cap-opt --target rv64imafdcy_zicsr_zifencei main.lisp -o main.opt.lisp

# Optimise assembly LISP with compressed encodings and emit rule_fired facts
cap-opt --target rv64imafdcy_zicsr_zifencei --compress --facts opt.facts \
  main.s.lisp -o main.s.opt.lisp

# Intra-compartment LTO over a build manifest
cap-opt --lto --manifest prog.build.lisp --compartment app --entry entry \
  -o app.lto.lisp

# Assemble assembly LISP into an ELF object
cap-as --target rv64imafdcy_zicsr_zifencei --allow-draft y=0.9.10 \
  --relax main.s.opt.lisp -o main.o
```

## Disassembling and Verifying Purecap Machine Code (`cap-as --disassemble`)

Always verify that pure-capability targets emit genuine RV64Y (`ly`, `sy`, `yaddi`, `yadd`, `yaddrw`, `ybndsrw`, `ymv`) or CHERIoT instructions rather than silently falling back to scalar RV64GC:

```bash
# Purecap RV64Y userspace / CheriBSD ELF
cap-as --target rv64imafdcy_zicsr_zifencei --allow-draft y=0.9.10 \
  --disassemble prog.elf -o prog.s.lisp

# Hybrid+purecap CHERI-Linux kernel object (for example head.o)
cap-as --target rv64imafdcy_zyhybrid_zicsr_zifencei --allow-draft y=0.9.10 \
  --disassemble head.o -o head.s.lisp

# Quick count of purecap capability instructions
grep -cE '\((ly|sy|yaddi|yadd|yaddrw|ybndsrw|ymv)\b' prog.s.lisp
```

## Debugging Optimisations (`--bisect-limit` and `origin` Facts)

- **Bisect a misbehaving rewrite:** Pass `--bisect-limit N` to stop after `N` deterministic rewrites and binary-search the exact rewrite that changed behaviour.
- **Inspect which rewrite rules fired:** Emit `--facts opt.facts` and query `origin` rows where `kind = rule` with `cap-query`:
  ```bash
  cap-opt --target rv64imac --facts opt.facts main.lisp -o main.opt.lisp
  cap-query opt.facts '(select [name (count id)] {:from origin, :where (eq kind rule), :group-by [name]})'
  ```
- **Compressed trap instructions:** When `--compress` is active, runtime traps assemble as `(c.li t0 N)` followed by `(c.ebreak)` (match both with `grep -E '\((c\.)?ebreak\)'`).

## Translation Validation (Tier 3)

Verify source-level rewrites directly with `cap-prove validate-opt`, and after assembling to `.o` verify that the emitted RISC-V machine code refines the checked LISP specification; always re-check emitted certificates with standalone `cap-kernel` (`:axioms 0`):

```bash
cap-prove validate-opt main.lisp main.opt.lisp --emit-proofs opt.proof.lisp
cap-kernel opt.proof.lisp

cap-prove validate --isa rv64imc main.lisp main.o --emit-proofs main.proof.lisp
cap-kernel main.proof.lisp
```

Never skip `cap-kernel`: it independently verifies `.proof.lisp` and `rv64-refines` certificates in a minimal zero-search TCB.
