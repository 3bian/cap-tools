---
name: cap-prove
description: Verify Cap LISP, Rust, and C contracts (Tiers 0-3), upgrade cap-infer obligations, write cap-kernel proof certificates, and validate RV64I/RV64Y/CHERIoT machine code.
---

# Cap Formal Verification Skill (`cap-prove` and `cap-kernel`)

Use this skill when writing contracts, discharging verification conditions, upgrading `cap-infer` safety verdicts, writing manual proof certificates, or validating compiled RISC-V ELF object files.

## Verification Tiers (0-3)

Verification is strictly opt-in: code without contracts compiles and checks with zero overhead.

| Tier | Meaning | How It Is Reached |
| --- | --- | --- |
| **Tier 0** | Unverified / open obligations | No contracts, or any VC failed / rejected (`:unproved > 0`). |
| **Tier 1** | Automated kernel-checked proof | `cap prove FILE.lisp` discharges all VCs automatically and `cap-kernel` accepts them (`:axioms 0`). |
| **Tier 2** | Manual proof certificates / axioms | `cap prove --proofs FILE.proof.lisp [--allow-axioms] FILE.lisp` discharges remaining VCs via `cap-kernel`. |
| **Tier 3** | Machine-code translation validation | `cap prove validate CHECKED.lisp OBJECT.o` proves contracts **and** verifies real ELF `.o` bytes refine the checked spec. |

## Writing Contracts

Contract predicates use prefix S-expression syntax over integer linear arithmetic (`+`, `-`, `*`, `=`, `!=`, `<`, `<=`, `>`, `>=`, `and`, `or`, `not`, `implies`, `ite`) and bitvector operations (`band`, `bor`, `bxor`, `shl`, `shr`). Postconditions bind the return value to `result`.

- `:pre` / `requires`: preconditions assumed on function entry.
- `:post` / `ensures`: postconditions proved on every return path.
- `:total`: proves absence of reachable traps (e.g. `add.trap`/`sub.trap` overflow) and requires termination on recursion/loops.
- `:decreases`: non-negative termination measure strictly decreasing on every recursive call or `while` iteration (required for recursive `:total` functions; missing it is `V004`).
- `while {:invariant PRED :decreases EXPR}`: loop invariants and termination measures verified via multi-variable induction (`loop-induct`).
- `unsafe {:ignore :spatial|:aliasing|:alignment :align N}`: explicit safety proof obligations checked and stripped by `cap prove upgrade`.

### Cap LISP

```lisp
(ns demo {:stage :checked})

(defn inc
  {:total true,
   :pre [(>= x 0) (<= x 100)],
   :post [(>= result x) (<= result 101)]}
  [x i32] i32
  (add.trap x 1))

(defn countdown
  {:total true, :pre [(>= n 0)], :decreases n}
  [n i32] i32
  (if (eq n 0) 0 (countdown (sub.trap n 1))))
```

### Rust (`cap-lang-rustc`)

```rust
#[cap::total]
#[cap::requires = "(>= x 0)"]
#[cap::requires = "(<= x 100)"]
#[cap::ensures = "(>= result x)"]
#[cap::ensures = "(<= result 101)"]
pub fn inc_rs(x: i32) -> i32 {
    x + 1
}

#[cap::total]
#[cap::requires = "(>= n 0)"]
#[cap::decreases = "n"]
pub fn countdown_rs(n: i32) -> i32 {
    if n == 0 { 0 } else { countdown_rs(n - 1) }
}
```

### C / C++ (`cap-lang-cc`)

```c
[[cap::total,
  cap::requires("(>= x 0)"),
  cap::requires("(<= x 50)"),
  cap::ensures("(>= result x)")]]
int inc_c(int x) {
    return x + 1;
}

[[cap::total, cap::requires("(>= n 0)"), cap::decreases("n")]]
int countdown_c(int n) {
    return n == 0 ? 0 : countdown_c(n - 1);
}
```

## CLI Commands and Workflows

### 1. Prove Contracts (Tiers 1-2)

```bash
cap prove [--only PREFIX] [--proofs MANUAL.proof.lisp] [--allow-axioms] [--emit-proofs OUT.proof.lisp] FILE.lisp
```

### 2. Validate Compiled ELF Object and `cap-opt` Translation Validation (Tier 3)

```bash
cap-lisp check src.lisp -o src.checked.lisp
cap-lisp --target rv64i src.lisp -o src.s
cap-as --target rv64i src.s -o src.o
cap prove validate [--isa rv64imc|rv64imcy|cheriot] --emit-proofs src.proof.lisp src.checked.lisp src.o

# Source-level cap-opt translation validation:
cap prove validate-opt [--only PREFIX] [--emit-proofs opt.proof.lisp] before.lisp after.lisp

# Functional equivalence between two CAP LISP files (auto-checked by cap-kernel with :axioms 0):
cap prove equiv --fn FN --check --emit-proofs equiv.proof.lisp a.lisp b.lisp

# Object-level relational machine-code equivalence (rv64-equiv):
cap prove validate-equiv [--isa rv64imc|rv64imcy|cheriot] --symbol FN --params N [--pre PRED] [--emit-proofs equiv.proof.lisp] before.o after.o
```

### 3. Upgrade `cap-infer` Unproven Sites

Discharges spatial bounds, alignment (`(= (band ptr (- A 1)) 0)`), and disjoint-copy aliasing (`(or (<= (+ dst len) src) (<= (+ src len) dst))`) VCs under preconditions/type bounds, strips proved `(unsafe {:ignore :spatial|:aliasing|:alignment ...} EXPR)` wrappers, and upgrades `:verdict :unproven` to `:verdict :proven`:

```bash
cap prove upgrade [--only PREFIX] -o upgraded.lisp inferred.lisp
```

### 4. Independent Offline Re-checking (`cap-kernel`)

`cap-kernel` is the small, zero-search trusted checker. Re-verify any emitted or handwritten `.proof.lisp` file independently:

```bash
cap-kernel [--allow-axioms] FILE.proof.lisp
```

Success output:
```lisp
(kernel-ok {:checked N, :rv64 V, :axioms A})
```

## Proof Certificate Language (`cap-kernel`)

Standalone files contain `(theorem ...)` and `(rv64-refines ...)` forms. Manual `--proofs` files passed to `cap prove` match VC names via `(proof VC_NAME PROOF)` or `(theorem VC_NAME ... :proof PROOF)`.

```lisp
(theorem inc-post
  :hyps [(>= x 0) (<= x 100) (= result (+ x 1))]
  :goal (>= result x)
  :proof (farkas [(2 :ge 1)] 1))
```

### Kernel Rules

| Rule | Syntax | Behaviour |
| --- | --- | --- |
| `farkas` | `(farkas [(IDX [:le\|:ge] W) ...] [:le\|:ge] GW)` | Exact `i128` linear combination of `W_i * L(hyp_i) + GW * L(not goal)` (`W >= 0`), cancelling all variables to `0 <= -k`. Use `:le`/`:ge` to select a direction from an `=` hypothesis (or `!=` goal). |
| `ite-branch` | `(ite-branch COND P_THEN P_ELSE)` | Splits on `COND` vs `(not COND)` and reduces matching `(ite COND T E)` terms in hypotheses and goal. |
| `eq-split` | `(eq-split P_LE P_GE)` | Proves `(= a b)` by proving `(<= a b)` and `(<= b a)`. |
| `ne-elim` | `(ne-elim IDX P_LT P_GT)` | Eliminates hypothesis `(!= a b)` (or `(not (= a b))`) into `(< a b)` and `(> a b)` branches. |
| `case-split` | `(case-split COND P_TRUE P_FALSE)` | Proves goal under `COND` and under `(not COND)`. |
| `and-intro` | `(and-intro P_A P_B)` | Proves `(and A B)` from proofs of `A` and `B`. |
| `and-elim-l` / `and-elim-r` | `(and-elim-l IDX P)` / `(and-elim-r IDX P)` | Projects left/right conjunct of hypothesis `IDX` into context. |
| `or-intro-l` / `or-intro-r` | `(or-intro-l P)` / `(or-intro-r P)` | Proves `(or A B)` from a proof of `A` or `B`. |
| `or-elim` | `(or-elim IDX P_L P_R)` | Eliminates hypothesis `(or A B)` into branches assuming `A` and `B`. |
| `implies-intro` | `(implies-intro P)` | Proves `(implies A B)` by assuming `A` and proving `B`. |
| `loop-induct` | `(loop-induct :vars [v...] :init [e...] :next [n...] :cond C :inv I :base P_B :step P_S :exit P_E)` | Multi-variable loop induction with automatic frame-hypothesis preservation: checks base, inductive step (`inv && cond => inv[v:=next]`), and exit (`inv && !cond => goal`). |
| `bv-lemma` | `(bv-lemma KIND ... P_SUB P_CONT)` | Sound linear envelopes for bitvectors (`shl-mul`, `shr-div`, `and-mask`, `and-mask-any`, `align-down`, `or-bound`, `aligned-step`) combined with Ackermannised Farkas. |
| `assume` | `(assume IDX)` | Closes goal matching hypothesis `IDX` (or closes any goal from a `false` hypothesis). |
| `contra` | `(contra I J)` | Closes any goal when hypotheses `I` and `J` are direct negations. |
| `refl` | `(refl)` | Closes `(= a a)`. |
| `const-eval` | `(const-eval)` | Closes a ground boolean expression that constant-evaluates to `true`. |
| `rvwmo-litmus` | `(rvwmo-litmus NAME :events [...] :rf [...] :co [...] :expect forbidden\|allowed)` | Native `cap-kernel` RVWMO weak-memory litmus verifier checking PPO, `fence`, `lr`/`sc`, and release-acquire ordering with zero external tools. |
| `axiom` | `(axiom NAME)` | Opt-in trusted step; **rejected** unless `--allow-axioms` is passed, and always counted in `:axioms`. |

## Machine-Code Refinement (`rv64-refines`)

`cap-kernel` decodes real ELF `.o` bytes and symbolically executes them directly against the Sail-derived `tables/semantics/riscv.lisp` semantics table for **RV64I/M/C**, **RV64Y**, and **CHERIoT 1.0**:

```lisp
(rv64-refines
  :isa rv64imcy
  :object "build/subslice.o"
  :symbol narrow_len
  :params [cap_in len]
  :cap-params [(10 b0 t0 b0 p0)]
  :pre [(>= len 0) (<= (+ (+ b0 16) len) t0)]
  :spec len
  :proofs [(assume 0) (farkas [] 1) (assume 1)
           (eq-split (farkas [] 1) (farkas [] 1))])
```

- `:isa` *(optional, default `rv64imc`)*:
  - `rv64imc` (alias `rv64imac`): 64-bit ELF, RV64I/M/C integer ABI.
  - `rv64imcy` (aliases `rv64imacy`, `rvy`): 64-bit ELF, RV64Y capabilities (`yaddi`, `ybndsw`, `ylenr`, `sy`, etc.).
  - `cheriot` (alias `rv32emc_xcheriot`): 32-bit ELF, CHERIoT 1.0 capabilities (`cincaddrimm`, `csetboundsexact`, `ccleartag`, `cgettag`, `cjalr`, etc.).
- `:cap-params` *(optional)*: list of `(REG BASE TOP ADDR PERMS)` tuples initialising register `REG` (`1..31`) to a tagged, unsealed symbolic capability.
- `:cuts` *(optional)*: list of `(PC [(REG VAR)...] INVARIANT)` loop/diamond cut-points so loops in compiled ELF code are verified without unbounded unrolling (every edge entering `PC` proves `INVARIANT`; exploration restarts symbolically from `PC` assuming `INVARIANT`).
- `:callees` *(optional)*: list of `(CALL_PC [PRE...] POST)` summaries for non-leaf calls (verifies `PRE` at `CALL_PC`, clobbers caller-saved registers, binds fresh return value `a0` assuming `POST`).
- **Relational equivalence (`rv64-equiv`)**: `(rv64-equiv :isa ISA :before A.o :after B.o :symbol FN :params [...] :pre [...] :proofs [...])` symbolically executes both objects and checks return-value equality and trap safety across every path pair.
- **What `cap-kernel` enforces automatically on every path**:
  1. Stack pointer (`sp` / `x2`) returns to entry offset `0`.
  2. Callee-saved registers are preserved (`ra, gp, tp, s0..s11` on RV64I/Y; `cra, cgp, ctp, cs0, cs1` on CHERIoT).
  3. Every `ebreak` / trap path is provably unreachable (`hyps => false`).
  4. Every capability memory access and bounds narrowing stays tagged, unsealed, and in bounds (`base <= addr` and `addr + width <= top`).
  5. Every returning path satisfies `(= a0 spec)` (plus signed 32-bit no-wrap bounds for `Sext32` returns).

## Reading Verdicts and Handling `V001`-`V004`

`cap prove` prints a single structured verdict line on stdout (or stderr for `upgrade`):

```lisp
(verdict {:tier N, :proved P, :validated V, :unproved U, :axioms A})
```

- `:tier`: achieved tier (`0`-`3`; drops to `0` if any VC is unproved, rejected, or malformed).
- `:proved`: number of VCs discharged and accepted by `cap-kernel`.
- `:validated`: number of functions whose ELF machine code passed Tier 3 refinement.
- `:unproved`: open goals or failed validations (exit status `1` when non-zero).
- `:axioms`: total `(axiom ...)` steps used (always `0` unless `--allow-axioms` was enabled).

### Verification Diagnostics

| Code | Meaning | Resolution |
| --- | --- | --- |
| `V001` | Open verification condition (printed as `(goal NAME :hyps [...] :goal G)`). | Strengthen `:pre`, fix the implementation, or supply `(proof NAME ...)` via `--proofs`. |
| `V002` | Proof certificate rejected by `cap-kernel` (bad weight, non-contradiction, rule mismatch, or disallowed axiom). | Inspect the kernel rejection message; check hypothesis indices, signs/directions (`:le`/`:ge`), or pass `--allow-axioms` if intentional. |
| `V003` | Machine code in `OBJECT.o` failed Tier 3 refinement (wrong return value, reachable trap, ABI/callee-saved violation, or out-of-bounds capability). | Re-check that `OBJECT.o` matches `CHECKED.lisp`, inspect trap paths/ABI preservation, and verify capability preconditions. |
| `V004` | Malformed contract attribute or recursive `:total` function missing `:decreases`. | Fix `:pre`/`:post`/`:decreases` S-expression syntax or add `:decreases EXPR` to recursive `:total` functions. |
