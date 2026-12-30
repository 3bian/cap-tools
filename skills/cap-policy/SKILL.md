---
name: cap-policy
description: Audit CAP trust boundaries, manifests, SBOMs, proof verdicts, custom policy rules, and binary-only vendor compartments using cap-policy and cap-inspect.
---

# Cap Policy and Trust-Boundary Auditing Skill (`cap-policy` and `cap-inspect`)

Use this skill when auditing contracts, proofs, unsafe regions, compartment authority, SBOM artifacts, or binary-only third-party vendor objects before release.

## Core Commands

```bash
# Audit LISP + proof certificates directly
cap-policy main.lisp main.proof.lisp

# Audit a linked build manifest and its Stage 5 whole-tree facts
# (Run cap-infer --manifest first so prog.facts exists beside prog.build.lisp; otherwise C006)
cap-infer --manifest prog.build.lisp
cap-policy --manifest --strict prog.build.lisp

# Enforce custom project rules and emit policy_finding facts
cap-policy --strict --rules rules.lisp --facts policy.facts project.lisp

# Inspect manifests, ELF headers, archives, targets, and diagnostic codes
cap-inspect inspect prog.build.lisp
cap-inspect inspect prog.elf
cap-inspect explain P004
cap-inspect targets
```

## Built-in Policy Codes (`P001`-`P012`)

| Code | What It Catches | Typical Remediation |
| --- | --- | --- |
| `P001` | Vacuous `:post` (tautology like `true` or `(= x x)`) | Strengthen `:post` to assert a real functional property. |
| `P002` | Contradictory `:pre` (unsatisfiable) | Fix unsatisfiable precondition so `:post` is not vacuously proved. |
| `P003` | Unchecked `(axiom ...)` or `--allow-axioms` | Replace axioms with kernel-checked proof steps. |
| `P004` | Suppressed safety check (`(unsafe {:ignore ...})` or `--ignore-spatial`/`--ignore-temporal`) | Prove or refactor the site and remove the waiver. |
| `P005` | Unverified FFI or inline/external assembly boundary (`extern`, `asm`, `.S`) | Isolate behind audited wrappers with explicit contracts. |
| `P006` | Missing `:pre`/`:post` contract on `:entry true` entry point | Add explicit entry-point contracts at the trust boundary. |
| `P007` | Contracted function missing a passing proof verdict | Run `cap-prove` and re-check with `cap-kernel`. |
| `P008` | Proved function missing `rv64-refines` ELF translation validation | Run `cap-prove validate` against the compiled `.o`. |
| `P009` | Unbounded raw `(ptr T)` on `:entry true` entry point | Add `:counted-by` bounds, `:pre` constraints, or use a `lease`. |
| `P010` | Over-broad CHERIoT compartment authority (ambient malloc, raw `:mmio`, writable `:shared-objects`) | Add `-DCHERIOT_NO_AMBIENT_MALLOC` and drop unnecessary MMIO/shared grants. |
| `P011` | `unsafe_region` count exceeds `:unsafe-regions` budget in `project.lisp` | Reduce unsafe regions or review and justify the budget. |
| `P012` | Violation of a custom `(policy ...)` rule loaded via `--rules` | Satisfy the custom rule's `:require`, `:forbid`, or `:max-unsafe` clause. |

## Policy Control Flags

- `--strict`: promote all policy warnings to hard errors (recommended in release gates).
- `--allow CODE` / `--deny CODE`: selectively waive or escalate comma-separated codes (repeatable).
- `--specs-dir DIR` / `--proofs-dir DIR`: enforce separation between specification modules and proof-internal helpers.
- `--linked FILE`: mark linked artifacts as part of the verified build.
- `--no-semantic`: disable SMT/solver unsatisfiability checks on `:pre` when running fast syntactic scans.

## Custom Policy Rules (`--rules rules.lisp`)

```lisp
(policy crypto-compartment
  {:match {:compartment "crypto"}
   :forbid [P003 P004]
   :require [P006 P007 P008]
   :max-unsafe 0})
```

## Auditing Build Manifests, SBOMs, and Vendor Objects

Every `cap-ld` / `cap-make` link emits sibling audit artifacts beside `<output>`:
- `<output>.build.lisp`: unit manifest, target/ABI metadata, flags, and `:shared-libs` links.
- `<output>.sbom.lisp`: component inventory and pre-/post-link `section_digest` SHA-256 hashes.
- `<output>.verdict.axioms`: explicit record of any trusted axioms (must be empty for axiom-free releases).

For binary-only third-party vendor `.o`/`.a` compartments:
1. Verify `cap-inspect inspect firmware.sbom.lisp` reports matching pre-link and post-link SHA-256 section digests with zero source/IR required.
2. Confirm `cap-policy --manifest --strict firmware.build.lisp` enforces least authority (`P010`) and isolates vendor FFI boundaries (`P005`, `P009`).
3. Never trust a prover exit code alone: always re-check emitted `.proof.lisp` files with standalone `cap-kernel` (minimal TCB: `cap-common`, `cap-common-elf`, `cap-common-riscv`).
