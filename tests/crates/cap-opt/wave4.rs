// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;
use std::process::Command;
use std::sync::Once;

use crate::{bin, check, fired, opt, scratch};

static PROVE_TOOLS: Once = Once::new();

fn assert_validate_opt_zero_axioms(dir: &Path, label: &str, before: &str, after: &str) {
    PROVE_TOOLS.call_once(|| {
        let build = Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "cap-prove", "-p", "cap-kernel"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(build.success(), "building cap-prove/cap-kernel failed");
    });
    let before_p = dir.join(format!("{label}.before.lisp"));
    let after_p = dir.join(format!("{label}.after.lisp"));
    let proof_p = dir.join(format!("{label}.proof.lisp"));
    std::fs::write(&before_p, before).unwrap();
    std::fs::write(&after_p, after).unwrap();
    let v = Command::new(bin("cap-prove"))
        .args([
            "validate-opt",
            "--emit-proofs",
            proof_p.to_str().unwrap(),
            before_p.to_str().unwrap(),
            after_p.to_str().unwrap(),
        ])
        .current_dir(dir)
        .output()
        .unwrap();
    let vo = String::from_utf8_lossy(&v.stdout);
    let ve = String::from_utf8_lossy(&v.stderr);
    assert!(
        v.status.success(),
        "validate-opt failed for {label}:\n{vo}\n{ve}\nbefore:\n{before}\nafter:\n{after}"
    );
    let k = Command::new(bin("cap-kernel"))
        .args([proof_p.to_str().unwrap()])
        .current_dir(dir)
        .output()
        .unwrap();
    let ko = String::from_utf8_lossy(&k.stdout);
    let ke = String::from_utf8_lossy(&k.stderr);
    assert!(
        k.status.success(),
        "cap-kernel failed for {label}:\n{ko}\n{ke}"
    );
    assert!(
        ko.contains(":axioms 0") || ke.contains(":axioms 0"),
        "expected :axioms 0 for {label}:\n{ko}\n{ke}"
    );
}

#[test]
fn gvn_cse_and_sccp_fold_while_refusing_distinct_capability_merges() {
    let dir = scratch("wave4-gvn-sccp");
    // 1. Positive GVN/CSE + branch-condition SCCP (`eq x 0` folds x -> 0 in then-arm).
    let src = "(ns m)\n\
(defn calc [a i32, b i32, x i32] i32\n\
  (let [t (add.wrap (mul.wrap a 3) b)]\n\
    (if (eq x 0)\n\
      (add.wrap x (add.wrap (mul.wrap a 3) b))\n\
      (add.wrap t (add.wrap (mul.wrap a 3) b)))))\n";
    let r = opt(&dir, &["-v"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(fired(&r) >= 2, "expected GVN+SCCP to fire: {}", r.stderr);
    // Repeated `(add.wrap (mul.wrap a 3) b)` replaced with dominating `t`; `x` in then-arm folded to `0`.
    let dup_count = r.stdout.matches("(add.wrap (mul.wrap a 3) b)").count();
    assert_eq!(
        dup_count, 1,
        "GVN must eliminate duplicate pure subexpression:\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("(add.wrap x "),
        "SCCP must fold `x` to `0` inside `(eq x 0)` then-arm:\n{}",
        r.stdout
    );
    let chk = check(&dir, &r.stdout);
    assert_eq!(chk.status, 0, "{}\n{}", r.stdout, chk.stderr);
    assert_validate_opt_zero_axioms(&dir, "gvn_sccp", src, &r.stdout);

    // 2. Negative: distinct-provenance capabilities MUST NOT be merged by GVN (`CAP-004`).
    let cap_src = "(ns m)\n\
(declare use_two [p (ptr u8), q (ptr u8)] i32)\n\
(defn keep_caps [p (ptr u8), q (ptr u8)] i32\n\
  (let [c1 (yaddi p 4), c2 (yaddi q 4)]\n\
    (use_two c1 c2)))\n";
    let rc = opt(&dir, &["-v"], cap_src);
    assert_eq!(rc.status, 0, "{}", rc.stderr);
    assert!(
        rc.stdout.contains("(yaddi p 4)") && rc.stdout.contains("(yaddi q 4)"),
        "distinct capability derivations must stay separate:\n{}",
        rc.stdout
    );

    // 3. Bisect limit stops GVN/SCCP deterministically at 0.
    let rb = opt(&dir, &["-v", "--bisect-limit", "0"], src);
    assert_eq!(rb.status, 0, "{}", rb.stderr);
    assert_eq!(fired(&rb), 0);
    assert_eq!(rb.stdout.matches("(add.wrap (mul.wrap a 3) b)").count(), 3);
}

#[test]
fn sroa_promotes_whole_capability_record_and_dse_preserves_volatile_scrub() {
    let dir = scratch("wave4-sroa-dse");
    // 1. Non-escaping local record `{:p p :len n}` promotes to whole scalar/capability bindings (`L009`).
    let sroa_src = "(ns m)\n\
(record Slice [p (ptr u8), len usize])\n\
(defn slice_len [p (ptr u8), n usize] usize\n\
  (let [s (make Slice {:p p, :len n})]\n\
    (add.wrap (field s len) (the usize 1))))\n";
    let r = opt(&dir, &["-v"], sroa_src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(make Slice") && r.stdout.contains("sroa.s.p") && r.stdout.contains("sroa.s.len"),
        "expected SROA promotion keeping whole capability binding:\n{}",
        r.stdout
    );
    let chk = check(&dir, &r.stdout);
    assert_eq!(chk.status, 0, "{}\n{}", r.stdout, chk.stderr);

    // 2. Pure scalar SROA passes `cap-prove validate-opt` (`:axioms 0`).
    let pure_sroa = "(ns m)\n\
(record Pair [a i32, b i32])\n\
(defn sum_pair [x i32, y i32] i32\n\
  (let [p (make Pair {:a x, :b y})]\n\
    (add.wrap (field p a) (field p b))))\n";
    let rp = opt(&dir, &["-v"], pure_sroa);
    assert_eq!(rp.status, 0, "{}", rp.stderr);
    assert!(!rp.stdout.contains("(make Pair"), "{}", rp.stdout);
    assert_validate_opt_zero_axioms(&dir, "sroa_pair", pure_sroa, &rp.stdout);

    // 3. Dead non-volatile store eliminated while `volatile-zero` secret scrub survives (`OPT-008`).
    let dse_src = "(ns m)\n\
(declare volatile-zero [p (ptr u8), n usize] unit)\n\
(defn scrub_and_ret [buf (ptr u8)] i32\n\
  (let [^:mut x (the i32 0)]\n\
    (set! x 11)\n\
    (set! x 42)\n\
    (volatile-zero buf (the usize 32))\n\
    (return x)))\n";
    let rd = opt(&dir, &["-v"], dse_src);
    assert_eq!(rd.status, 0, "{}", rd.stderr);
    assert!(
        !rd.stdout.contains("(set! x 11)"),
        "dead non-volatile store `(set! x 11)` must be eliminated:\n{}",
        rd.stdout
    );
    assert!(
        rd.stdout.contains("(volatile-zero buf"),
        "volatile secret-zeroing scrub MUST survive DSE:\n{}",
        rd.stdout
    );
}

#[test]
fn licm_hoists_pure_invariants_refuses_zero_trip_traps_and_lsr_uses_yaddi() {
    let dir = scratch("wave4-licm-lsr");
    // 1. LICM hoists pure `(mul.wrap a b)` out of a loop while keeping `div.trap` inside 0-trip loop!
    let licm_src = "(ns m)\n\
(defn loop_work [n i32, a i32, b i32, d i32] i32\n\
  (let [^:mut i 0, ^:mut acc 0]\n\
    (while (lt i n)\n\
      (set! acc (add.wrap acc (add.wrap (mul.wrap a b) (div.trap a d))))\n\
      (set! i (add.wrap i 1)))\n\
    acc))\n";
    let r = opt(&dir, &["-v"], licm_src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("licm."),
        "pure loop-invariant `(mul.wrap a b)` must hoist:\n{}",
        r.stdout
    );
    let while_pos = r.stdout.find("(while").expect("while loop present");
    let div_pos = r.stdout.find("(div.trap").expect("div.trap present");
    assert!(
        div_pos > while_pos,
        "trapping `div.trap` MUST stay inside possibly 0-trip loop:\n{}",
        r.stdout
    );
    let mul_pos = r.stdout.find("(mul.wrap a b)").expect("hoisted mul.wrap");
    assert!(
        mul_pos < while_pos,
        "pure `(mul.wrap a b)` MUST be hoisted before `(while`:\n{}",
        r.stdout
    );
    assert_validate_opt_zero_axioms(&dir, "licm_trap_safe", licm_src, &r.stdout);

    // 2. Capability-aware LSR turns `(yadd base (mul.wrap i 8))` into iterative `yaddi`.
    let lsr_src = "(ns m)\n\
(declare touch [p (ptr u8)] unit)\n\
(defn walk [base (ptr u8), n i32] unit\n\
  (let [^:mut i 0]\n\
    (while (lt i n)\n\
      (touch (yadd base (mul.wrap i 8)))\n\
      (set! i (add.wrap i 1)))))\n";
    let rl = opt(&dir, &["-v"], lsr_src);
    assert_eq!(rl.status, 0, "{}", rl.stderr);
    assert!(
        rl.stdout.contains("lsr.") && rl.stdout.contains("(yaddi lsr."),
        "capability LSR must lower stride-mul to iterative `yaddi`:\n{}",
        rl.stdout
    );
    assert!(
        !rl.stdout.contains("(mul.wrap i 8)"),
        "original stride multiply should be replaced by induction pointer:\n{}",
        rl.stdout
    );

    // 3. Barrier refusal: loop containing `volatile-store` must NOT hoist!
    let barrier_src = "(ns m)\n\
(declare volatile-store [p (ptr u32), v u32] unit)\n\
(defn mmio_loop [reg (ptr u32), n u32, a u32, b u32] unit\n\
  (let [^:mut i (the u32 0)]\n\
    (while (lt i n)\n\
      (volatile-store reg (mul.wrap a b))\n\
      (set! i (add.wrap i (the u32 1))))))\n";
    let rb = opt(&dir, &["-v"], barrier_src);
    assert_eq!(rb.status, 0, "{}", rb.stderr);
    assert!(
        !rb.stdout.contains("licm."),
        "LICM MUST NOT hoist across volatile barrier:\n{}",
        rb.stdout
    );
}

#[test]
fn constant_time_blocks_cfg_transforms_while_ordinary_functions_optimize() {
    let dir = scratch("wave4-ct-cfg");
    let src = "(ns m)\n\
(defn normal_fn [c bool, x i32, y i32] i32\n\
  (if c (if c x y) x))\n\
(defn ct_fn {:constant-time true} [c bool, x i32, y i32] i32\n\
  (if c (if c x y) x))\n";
    let r = opt(&dir, &["-v"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let normal_part = r
        .stdout
        .split("(defn normal_fn")
        .nth(1)
        .unwrap()
        .split("(defn ct_fn")
        .next()
        .unwrap();
    let ct_part = r.stdout.split("(defn ct_fn").nth(1).unwrap();
    assert!(
        !normal_part.contains("(if c (if c"),
        "ordinary function should apply jump-threading / if-conversion:\n{normal_part}"
    );
    assert!(
        ct_part.contains("(if c (if c x y) x)"),
        ":constant-time true function MUST NOT undergo jump-threading / if-conversion:\n{ct_part}"
    );
    assert_validate_opt_zero_axioms(&dir, "ct_cfg", src, &r.stdout);

    // Assembly tail-merging optimizes ordinary functions and skips `ct_` functions.
    let asm = "(label normal_tail)\n\
(beqz a0 .L_alt)\n\
(li a0 7)\n\
(ret)\n\
(label .L_alt)\n\
(li a0 7)\n\
(ret)\n\
(label ct_secret_fn)\n\
(beqz a0 .L_ct_alt)\n\
(li a0 9)\n\
(ret)\n\
(label .L_ct_alt)\n\
(li a0 9)\n\
(ret)\n";
    let ra = opt(&dir, &["-v"], asm);
    assert_eq!(ra.status, 0, "{}", ra.stderr);
    let normal_asm = ra.stdout.split("(label ct_secret_fn)").next().unwrap();
    let ct_asm = ra.stdout.split("(label ct_secret_fn)").nth(1).unwrap();
    assert!(
        normal_asm.contains("(j .L_alt)"),
        "ordinary assembly tail should cross-jump to .L_alt:\n{normal_asm}"
    );
    assert!(
        !ct_asm.contains("(j .L_ct_alt)"),
        "constant-time assembly function MUST NOT tail-merge:\n{ct_asm}"
    );
}

#[test]
fn lto_ipa_cp_specializes_internal_helper_preserving_exports_and_compartments() {
    let dir = scratch("wave4-ipa-cp");
    let u1 = dir.join("unit1.lisp");
    let u2 = dir.join("vault.lisp");
    let manifest = dir.join("app.build.lisp");
    // Internal helper is intentionally > 32 nodes (or `:inline :never`) so it is NOT inlined,
    // allowing IPA-CP to specialize its constant `mode` argument and drop the dead parameter!
    std::fs::write(
        &u1,
        "(ns app {:compartment net})\n\
(defn internal_mix {:inline :never} [x i32, mode i32] i32\n\
  (if (eq mode 1)\n\
    (add.wrap (mul.wrap x 3) 5)\n\
    (sub.wrap x 1)))\n\
(defn public_api {:export true} [x i32, mode i32] i32\n\
  (add.wrap (internal_mix x 1) mode))\n\
(defn main [x i32] i32\n\
  (add.wrap (internal_mix x 1) (public_api x 1)))\n",
    )
    .unwrap();
    std::fs::write(
        &u2,
        "(ns vault {:compartment vault})\n\
(defn sealed_op {:export true, :sealed true} [x i32, flag i32] i32\n\
  (add.wrap x flag))\n",
    )
    .unwrap();
    std::fs::write(
        &manifest,
        "(entry [main public_api])\n\
(unit {:lisp \"unit1.lisp\", :compartment net})\n\
(unit {:lisp \"vault.lisp\", :compartment vault})\n",
    )
    .unwrap();

    let out_lisp = dir.join("net.ipa.lisp");
    let facts_file = dir.join("net.ipa.facts");
    let r = opt(
        &dir,
        &[
            "-v",
            "--lto",
            "--manifest",
            manifest.to_str().unwrap(),
            "--compartment",
            "net",
            "--facts",
            facts_file.to_str().unwrap(),
            "-o",
            out_lisp.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = std::fs::read_to_string(&out_lisp).unwrap();
    // 1. Internal helper specialized: `mode` parameter dropped and `(eq 1 1)` folded away!
    assert!(
        out.contains("(defn internal_mix {:inline :never} [x i32] i32"),
        "IPA-CP must specialize and drop constant parameter `mode`:\n{out}"
    );
    assert!(
        !out.contains("(internal_mix x 1)") && out.contains("(internal_mix x)"),
        "call sites must drop the eliminated constant argument:\n{out}"
    );
    // 2. Exported API ABI stayed untouched (still takes `[x i32 mode i32]`).
    assert!(
        out.contains("(defn public_api {:export true} [x i32 mode i32] i32"),
        "exported function ABI MUST NOT be altered by IPA-CP:\n{out}"
    );
    let facts = std::fs::read_to_string(&facts_file).unwrap();
    assert!(facts.contains("ipa-cp"), "facts must record ipa-cp:\n{facts}");
}

#[test]
fn assembly_scheduler_hides_load_use_latency_and_respects_barriers() {
    let dir = scratch("wave4-asm-sched");
    // 1. Independent `addi a2 a2 1` hoists between `ld a1 (0 a0)` and `add a3 a1 a4`.
    let asm = "(label sched_ok)\n\
(ld a1 (0 a0))\n\
(add a3 a1 a4)\n\
(addi a2 a2 1)\n\
(ret)\n\
(label sched_barrier)\n\
(ld a1 (0 a0))\n\
(add a3 a1 a4)\n\
(fence rw rw)\n\
(addi a2 a2 1)\n\
(ret)\n";
    let r = opt(&dir, &["-v"], asm);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let ok_fn = r
        .stdout
        .split("(label sched_ok)")
        .nth(1)
        .unwrap()
        .split("(label sched_barrier)")
        .next()
        .unwrap();
    let bar_fn = r.stdout.split("(label sched_barrier)").nth(1).unwrap();
    let pos_ld = ok_fn.find("(ld a1").unwrap();
    let pos_addi = ok_fn.find("(addi a2 a2 1)").unwrap();
    let pos_add = ok_fn.find("(add a3 a1 a4)").unwrap();
    assert!(
        pos_ld < pos_addi && pos_addi < pos_add,
        "scheduler must hoist independent ALU into load-use stall:\n{ok_fn}"
    );
    let b_fence = bar_fn.find("(fence rw rw)").unwrap();
    let b_addi = bar_fn.find("(addi a2 a2 1)").unwrap();
    assert!(
        b_fence < b_addi,
        "scheduler MUST NOT hoist instruction past fence barrier:\n{bar_fn}"
    );

    // 2. End-to-end `cap-lisp` -> `cap-opt` (including scheduler/tail-merge) -> `cap-as` ->
    // `cap-prove validate` -> standalone `cap-kernel` (`:axioms 0`) on RV64IMC!
    crate::tools();
    PROVE_TOOLS.call_once(|| {
        let build = Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "cap-prove", "-p", "cap-kernel"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(build.success(), "building cap-prove/cap-kernel failed");
    });
    let src_p = dir.join("sched_e2e.lisp");
    let chk_p = dir.join("sched_e2e.checked.lisp");
    let low_p = dir.join("sched_e2e.lowered.lisp");
    let asm_p = dir.join("sched_e2e.s.lisp");
    let opt_asm_p = dir.join("sched_e2e.s.opt.lisp");
    let obj_p = dir.join("sched_e2e.o");
    let proof_p = dir.join("sched_e2e.proof.lisp");
    std::fs::write(
        &src_p,
        "(ns sched_e2e)\n\
(defn add_scaled {:total true, :pre [(>= a 0) (<= a 1000) (>= b 0) (<= b 1000)], :post [(>= result 7)]} [a i32, b i32] i32\n\
  (add.trap (add.trap a b) 7))\n",
    )
    .unwrap();
    for (tool, args) in [
        (
            "cap-lisp",
            vec!["check", "--target", "rv64imc", src_p.to_str().unwrap(), "-o", chk_p.to_str().unwrap()],
        ),
        (
            "cap-lisp",
            vec!["lower", "--target", "rv64imc", chk_p.to_str().unwrap(), "-o", low_p.to_str().unwrap()],
        ),
        (
            "cap-lisp",
            vec!["emit", "--target", "rv64imc", low_p.to_str().unwrap(), "-o", asm_p.to_str().unwrap()],
        ),
        (
            "cap-opt",
            vec!["--target", "rv64imc", asm_p.to_str().unwrap(), "-o", opt_asm_p.to_str().unwrap()],
        ),
        (
            "cap-as",
            vec!["--target", "rv64imc", opt_asm_p.to_str().unwrap(), "-o", obj_p.to_str().unwrap()],
        ),
        (
            "cap-prove",
            vec![
                "validate",
                "--isa",
                "rv64imc",
                "--emit-proofs",
                proof_p.to_str().unwrap(),
                chk_p.to_str().unwrap(),
                obj_p.to_str().unwrap(),
            ],
        ),
    ] {
        let out = Command::new(bin(tool))
            .args(&args)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{tool} {:?} failed:\n{}\n{}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let krn = Command::new(bin("cap-kernel"))
        .args([proof_p.to_str().unwrap()])
        .current_dir(&dir)
        .output()
        .unwrap();
    let ko = String::from_utf8_lossy(&krn.stdout);
    let ke = String::from_utf8_lossy(&krn.stderr);
    assert!(krn.status.success(), "cap-kernel failed:\n{ko}\n{ke}");
    assert!(
        ko.contains(":axioms 0") || ke.contains(":axioms 0"),
        "expected :axioms 0:\n{ko}\n{ke}"
    );
}
