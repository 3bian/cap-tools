// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod demos;
mod wave4;

use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub(crate) fn bin(name: &str) -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p.push("target");
    p.push("debug");
    p.push(name);
    p
}

pub(crate) fn temp_path(name: &str) -> PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("cap_prove_test_{}_{}", std::process::id(), name));
    p
}

#[test]
fn tier1_auto_proves_inc_and_clamp_and_kernel_rechecks() {
    let src = br#"(ns demo {:stage :checked})
(defn inc {:total true, :pre [(>= x 0) (<= x 100)], :post [(>= result x) (<= result 101)]} [x i32] i32
  (add.trap x 1))
(defn clamp {:total true, :pre [(>= lo 0) (<= lo hi)], :post [(>= result lo) (<= result hi)]} [x i32 lo i32 hi i32] i32
  (if (lt x lo) lo (if (gt x hi) hi x)))
"#;
    let in_file = temp_path("tier1.lisp");
    let proof_file = temp_path("tier1.proof.lisp");
    fs::write(&in_file, src).unwrap();

    let out = Command::new(bin("cap-prove"))
        .arg("--emit-proofs")
        .arg(&proof_file)
        .arg(&in_file)
        .output()
        .expect("run cap-prove");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "cap-prove failed: {stdout}\n{stderr}");
    assert!(
        stdout.contains(":tier 1")
            && stdout.contains(":unproved 0")
            && stdout.contains(":axioms 0"),
        "unexpected verdict: {stdout}"
    );

    let kout = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel");
    let kstdout = String::from_utf8_lossy(&kout.stdout);
    let kstderr = String::from_utf8_lossy(&kout.stderr);
    assert!(
        kout.status.success(),
        "cap-kernel rejected emitted proofs: {kstdout}\n{kstderr}"
    );
    assert!(
        kstdout.contains("(kernel-ok"),
        "unexpected kernel output: {kstdout}"
    );

    let _ = fs::remove_file(&in_file);
    let _ = fs::remove_file(&proof_file);
}

#[test]
fn unprovable_contract_emits_v001_and_structured_goal() {
    let src = br#"(ns bad {:stage :checked})
(defn broken {:total true, :pre [(>= x 0)], :post [(>= result 100)]} [x i32] i32
  (add.trap x 1))
"#;
    let in_file = temp_path("bad_v001.lisp");
    fs::write(&in_file, src).unwrap();

    let out = Command::new(bin("cap-prove"))
        .arg(&in_file)
        .output()
        .expect("run cap-prove");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "broken contract must fail");
    assert!(
        stderr.contains("error[V001]"),
        "expected V001, got: {stderr}"
    );
    assert!(
        stderr.contains("(goal broken."),
        "expected open goal, got: {stderr}"
    );

    let _ = fs::remove_file(&in_file);
}

#[test]
fn tier2_manual_proof_discharges_and_forged_proof_gives_v002() {
    let src = br#"(ns manual {:stage :checked})
(defn mystery {:pre [(>= x 0)], :post [(>= result 100)]} [x i32] i32
  (add.wrap x 1))
"#;
    let in_file = temp_path("tier2.lisp");
    let bad_proof = temp_path("tier2_bad.proof.lisp");
    let ax_proof = temp_path("tier2_ax.proof.lisp");
    fs::write(&in_file, src).unwrap();
    fs::write(&bad_proof, b"(proof mystery.post.0.0 (farkas [(0 1)] 1))\n").unwrap();
    fs::write(&ax_proof, b"(proof mystery.post.0.0 (axiom user-lemma))\n").unwrap();

    let out_bad = Command::new(bin("cap-prove"))
        .arg("--proofs")
        .arg(&bad_proof)
        .arg(&in_file)
        .output()
        .expect("run cap-prove bad manual");
    let stderr_bad = String::from_utf8_lossy(&out_bad.stderr);
    assert!(!out_bad.status.success(), "forged manual proof must fail");
    assert!(
        stderr_bad.contains("error[V002]"),
        "expected V002, got: {stderr_bad}"
    );

    let out_ax = Command::new(bin("cap-prove"))
        .arg("--allow-axioms")
        .arg("--proofs")
        .arg(&ax_proof)
        .arg(&in_file)
        .output()
        .expect("run cap-prove axiom");
    let stdout_ax = String::from_utf8_lossy(&out_ax.stdout);
    let stderr_ax = String::from_utf8_lossy(&out_ax.stderr);
    assert!(
        out_ax.status.success(),
        "expected axiom tier 2 pass: {stdout_ax}\n{stderr_ax}"
    );
    assert!(
        stdout_ax.contains(":tier 2") && stdout_ax.contains(":axioms 1"),
        "expected tier 2 with disclosed axiom: {stdout_ax}"
    );

    let _ = fs::remove_file(&in_file);
    let _ = fs::remove_file(&bad_proof);
    let _ = fs::remove_file(&ax_proof);
}

#[test]
fn recursive_total_function_checks_decreases_and_missing_gives_v004() {
    let ok_src = br#"(ns rec {:stage :checked})
(defn countdown {:total true, :pre [(>= n 0)], :decreases n} [n i32] i32
  (if (eq n 0) 0 (countdown (sub.trap n 1))))
"#;
    let bad_src = br#"(ns recbad {:stage :checked})
(defn loop_forever {:total true, :pre [(>= n 0)]} [n i32] i32
  (if (eq n 0) 0 (loop_forever (sub.trap n 1))))
"#;
    let ok_file = temp_path("rec_ok.lisp");
    let bad_file = temp_path("rec_bad.lisp");
    fs::write(&ok_file, ok_src).unwrap();
    fs::write(&bad_file, bad_src).unwrap();

    let out_ok = Command::new(bin("cap-prove"))
        .arg(&ok_file)
        .output()
        .unwrap();
    assert!(
        out_ok.status.success(),
        "valid decreases must pass: {}",
        String::from_utf8_lossy(&out_ok.stderr)
    );

    let out_bad = Command::new(bin("cap-prove"))
        .arg(&bad_file)
        .output()
        .unwrap();
    let stderr_bad = String::from_utf8_lossy(&out_bad.stderr);
    assert!(!out_bad.status.success(), "missing decreases must fail");
    assert!(
        stderr_bad.contains("error[V004]"),
        "expected V004, got: {stderr_bad}"
    );

    let _ = fs::remove_file(&ok_file);
    let _ = fs::remove_file(&bad_file);
}

#[test]
fn cap_infer_unproven_bounds_upgraded_to_proven() {
    let src = br#"(ns infer_up {:stage :checked})
(defn safe_read {:verdict :unproven, :pre [(>= i 0) (< i 10)]} [arr (array i32 10) i i32] i32
  (unsafe {:ignore :spatial} (index arr i)))
"#;
    let in_file = temp_path("infer_in.lisp");
    let out_file = temp_path("infer_out.lisp");
    fs::write(&in_file, src).unwrap();

    let out = Command::new(bin("cap-prove"))
        .arg("upgrade")
        .arg("-o")
        .arg(&out_file)
        .arg(&in_file)
        .output()
        .expect("run cap-prove upgrade");
    assert!(
        out.status.success(),
        "upgrade failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let upgraded = fs::read_to_string(&out_file).unwrap();
    assert!(upgraded.contains(":verdict :proven"), "got: {upgraded}");
    assert!(
        !upgraded.contains("(unsafe"),
        "unsafe wrapper not stripped: {upgraded}"
    );
    assert!(
        upgraded.contains("(index arr i)"),
        "inner expr lost: {upgraded}"
    );

    let _ = fs::remove_file(&in_file);
    let _ = fs::remove_file(&out_file);
}

#[test]
fn tier3_rv64i_validates_real_compiled_object_and_catches_tampering() {
    let src = br#"(ns tier3_demo)
(defn inc {:total true, :pre [(>= x 0) (<= x 100)], :post [(>= result x) (<= result 101)]} [x i32] i32
  (add.trap x 1))
(defn clamp {:total true, :pre [(>= lo 0) (<= lo hi)], :post [(>= result lo) (<= result hi)]} [x i32 lo i32 hi i32] i32
  (if (lt x lo) lo (if (gt x hi) hi x)))
"#;
    let src_file = temp_path("t3_src.lisp");
    let chk_file = temp_path("t3_chk.lisp");
    let asm_file = temp_path("t3.s");
    let obj_file = temp_path("t3.o");
    let proof_file = temp_path("t3.proof.lisp");
    fs::write(&src_file, src).unwrap();

    let chk = Command::new(bin("cap-lisp"))
        .arg("check")
        .arg(&src_file)
        .arg("-o")
        .arg(&chk_file)
        .output()
        .expect("run cap-lisp check");
    assert!(
        chk.status.success(),
        "cap-lisp check failed: {}",
        String::from_utf8_lossy(&chk.stderr)
    );

    let comp = Command::new(bin("cap-lisp"))
        .arg("--target")
        .arg("rv64i")
        .arg(&src_file)
        .arg("-o")
        .arg(&asm_file)
        .output()
        .expect("run cap-lisp compile");
    assert!(
        comp.status.success(),
        "cap-lisp compile failed: {}",
        String::from_utf8_lossy(&comp.stderr)
    );

    let asm = Command::new(bin("cap-as"))
        .arg("--target")
        .arg("rv64i")
        .arg(&asm_file)
        .arg("-o")
        .arg(&obj_file)
        .output()
        .expect("run cap-as");
    assert!(
        asm.status.success(),
        "cap-as failed: {}",
        String::from_utf8_lossy(&asm.stderr)
    );

    let val = Command::new(bin("cap-prove"))
        .arg("validate")
        .arg("--emit-proofs")
        .arg(&proof_file)
        .arg(&chk_file)
        .arg(&obj_file)
        .output()
        .expect("run cap-prove validate");
    let vstdout = String::from_utf8_lossy(&val.stdout);
    let vstderr = String::from_utf8_lossy(&val.stderr);
    assert!(
        val.status.success(),
        "cap-prove validate failed: {vstdout}\n{vstderr}"
    );
    assert!(
        vstdout.contains(":tier 3")
            && vstdout.contains(":validated 2")
            && vstdout.contains(":unproved 0")
            && vstdout.contains(":axioms 0"),
        "expected tier 3 validation verdict, got: {vstdout}"
    );

    let kout = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel");
    let kstdout = String::from_utf8_lossy(&kout.stdout);
    let kstderr = String::from_utf8_lossy(&kout.stderr);
    assert!(
        kout.status.success(),
        "cap-kernel rejected RV64I proof: {kstdout}\n{kstderr}"
    );
    assert!(
        kstdout.contains(":rv64 2") && kstdout.contains(":axioms 0"),
        "expected :rv64 2, got: {kstdout}"
    );

    let mut elf = fs::read(&obj_file).unwrap();
    let needle = [0x93u8, 0x05, 0x10, 0x00];
    let pos = elf
        .windows(4)
        .position(|w| w == needle)
        .expect("expected addi a1, zero, 1 encoding in .o");
    elf[pos + 2] = 0x20;
    fs::write(&obj_file, &elf).unwrap();

    let bad_val = Command::new(bin("cap-prove"))
        .arg("validate")
        .arg(&chk_file)
        .arg(&obj_file)
        .output()
        .expect("run cap-prove validate on tampered .o");
    let bad_stderr = String::from_utf8_lossy(&bad_val.stderr);
    assert!(
        !bad_val.status.success(),
        "tampered .o MUST fail translation validation!"
    );
    assert!(
        bad_stderr.contains("error[V003]"),
        "expected V003 on tampered .o, got: {bad_stderr}"
    );

    let bad_kern = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel on tampered .o");
    assert!(
        !bad_kern.status.success(),
        "cap-kernel MUST reject certificate after .o tampering!"
    );

    let _ = fs::remove_file(&src_file);
    let _ = fs::remove_file(&chk_file);
    let _ = fs::remove_file(&asm_file);
    let _ = fs::remove_file(&obj_file);
    let _ = fs::remove_file(&proof_file);
}

#[test]
fn rust_and_c_frontends_flow_through_cap_prove_and_cap_kernel() {
    let rs_src = br#"#[cap::total]
#[cap::requires = "(>= x 0)"]
#[cap::requires = "(<= x 100)"]
#[cap::ensures = "(>= result x)"]
#[cap::ensures = "(<= result 101)"]
pub fn inc_rs(x: i32) -> i32 {
    x + 1
}
"#;
    let rs_file = temp_path("e2e_rs.rs");
    let rs_lisp = temp_path("e2e_rs.lisp");
    let rs_chk = temp_path("e2e_rs_chk.lisp");
    let rs_s = temp_path("e2e_rs.s");
    let rs_o = temp_path("e2e_rs.o");
    let rs_pf = temp_path("e2e_rs.proof.lisp");
    fs::write(&rs_file, rs_src).unwrap();

    assert!(
        Command::new(bin("cap-lang-rustc"))
            .arg("import")
            .arg(&rs_file)
            .arg("-o")
            .arg(&rs_lisp)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(bin("cap-lisp"))
            .arg("check")
            .arg(&rs_lisp)
            .arg("-o")
            .arg(&rs_chk)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(bin("cap-lisp"))
            .arg("--target")
            .arg("rv64i")
            .arg(&rs_lisp)
            .arg("-o")
            .arg(&rs_s)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(bin("cap-as"))
            .arg("--target")
            .arg("rv64i")
            .arg(&rs_s)
            .arg("-o")
            .arg(&rs_o)
            .status()
            .unwrap()
            .success()
    );
    let val = Command::new(bin("cap-prove"))
        .arg("validate")
        .arg("--emit-proofs")
        .arg(&rs_pf)
        .arg(&rs_chk)
        .arg(&rs_o)
        .output()
        .unwrap();
    let vout = String::from_utf8_lossy(&val.stdout);
    assert!(
        val.status.success() && vout.contains(":tier 3") && vout.contains(":validated 1"),
        "Rust Tier 3 failed: {vout}\n{}",
        String::from_utf8_lossy(&val.stderr)
    );
    assert!(
        Command::new(bin("cap-kernel"))
            .arg(&rs_pf)
            .status()
            .unwrap()
            .success()
    );

    let c_src = br#"[[cap::total, cap::requires("(>= x 0)"), cap::requires("(<= x 50)"), cap::ensures("(>= result x)")]]
int inc_c(int x) {
    return x + 1;
}
"#;
    let c_file = temp_path("e2e_c.c");
    let c_lisp = temp_path("e2e_c.lisp");
    let c_chk = temp_path("e2e_c_chk.lisp");
    let c_pf = temp_path("e2e_c.proof.lisp");
    fs::write(&c_file, c_src).unwrap();

    assert!(
        Command::new(bin("cap-lang-cc"))
            .arg("import")
            .arg(&c_file)
            .arg("-o")
            .arg(&c_lisp)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(bin("cap-lisp"))
            .arg("check")
            .arg(&c_lisp)
            .arg("-o")
            .arg(&c_chk)
            .status()
            .unwrap()
            .success()
    );
    let cval = Command::new(bin("cap-prove"))
        .arg("--emit-proofs")
        .arg(&c_pf)
        .arg(&c_chk)
        .output()
        .unwrap();
    let cout = String::from_utf8_lossy(&cval.stdout);
    assert!(
        cval.status.success() && cout.contains(":tier 1") && cout.contains(":unproved 0"),
        "C Tier 1 failed: {cout}\n{}",
        String::from_utf8_lossy(&cval.stderr)
    );
    assert!(
        Command::new(bin("cap-kernel"))
            .arg(&c_pf)
            .status()
            .unwrap()
            .success()
    );

    for f in [
        &rs_file, &rs_lisp, &rs_chk, &rs_s, &rs_o, &rs_pf, &c_file, &c_lisp, &c_chk, &c_pf,
    ] {
        let _ = fs::remove_file(f);
    }
}

#[test]
fn loop_invariant_proves_while_loop_and_emits_kernel_loop_induct() {
    let dir = std::env::temp_dir();
    let src_file = dir.join("cap_prove_loop_induct.lisp");
    let proof_file = dir.join("cap_prove_loop_induct.proof.lisp");

    let src = br#"(ns loop_demo)
(defn double_sum
  {:pre [(>= n 0) (<= n 1000)]
   :post [(= result (* 2 n))]
   :total true}
  [n i32] i32
  (let [i 0 acc 0]
    (while {:invariant (and (>= i 0) (and (<= i n) (= acc (* 2 i))))
            :decreases (- n i)}
      (< i n)
      (set! acc (+ acc 2))
      (set! i (+ i 1)))
    acc))
"#;
    fs::write(&src_file, src).unwrap();

    let out = Command::new(bin("cap-prove"))
        .arg("--emit-proofs")
        .arg(&proof_file)
        .arg(&src_file)
        .output()
        .expect("run cap-prove on while loop");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        out.status.success(),
        "loop_invariant prove failed: {stdout}\n{stderr}"
    );
    assert!(
        stdout.contains(":tier 1") && stdout.contains(":unproved 0"),
        "expected tier 1 verdict, got: {stdout}"
    );

    let proof_text = fs::read_to_string(&proof_file).unwrap();
    assert!(
        proof_text.contains("(loop-induct "),
        "expected emitted (loop-induct ...) certificate, got:\n{proof_text}"
    );

    let kout = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel on loop-induct certificate");
    assert!(
        kout.status.success(),
        "cap-kernel rejected loop-induct certificate: {}",
        String::from_utf8_lossy(&kout.stderr)
    );

    let _ = fs::remove_file(&src_file);
    let _ = fs::remove_file(&proof_file);
}

#[test]
fn bitvector_alignment_and_unsafe_disjoint_copy_prove_and_upgrade() {
    let dir = std::env::temp_dir();
    let src_file = dir.join("cap_prove_bv_unsafe.lisp");
    let proof_file = dir.join("cap_prove_bv_unsafe.proof.lisp");
    let up_file = dir.join("cap_prove_bv_unsafe.upgraded.lisp");

    let src = br#"(ns bv_unsafe)
(defn ring_mask
  {:pre [(>= idx 0)]
   :post [(>= result 0) (< result 16)]}
  [idx i32] i32
  (band idx 15))

(defn midpoint
  {:pre [(>= lo 0) (<= lo hi)]
   :post [(>= result lo) (<= result hi)]}
  [lo i32 hi i32] i32
  (+ lo (shr (- hi lo) 1)))

(defn copy_and_read
  {:verdict :unproven
   :pre [(>= n 0) (<= (+ dst n) src) (= (band base 7) 0) (>= i 0) (< (* (+ i 1) 8) (- top base)) (>= base 0)]}
  [dst i64 src i64 n i64 base i64 top i64 i i64] i64
  (begin
    (unsafe {:ignore :aliasing} (copy-bytes dst src n))
    (unsafe {:ignore :alignment :align 8} (deref (+ base (* i 8))))
    0))
"#;
    fs::write(&src_file, src).unwrap();

    let pout = Command::new(bin("cap-prove"))
        .arg("--emit-proofs")
        .arg(&proof_file)
        .arg(&src_file)
        .output()
        .expect("run cap-prove on bv & unsafe");
    let pstdout = String::from_utf8_lossy(&pout.stdout);
    let pstderr = String::from_utf8_lossy(&pout.stderr);
    assert!(
        pout.status.success(),
        "bv/unsafe prove failed: {pstdout}\n{pstderr}"
    );
    assert!(
        pstdout.contains(":tier 1") && pstdout.contains(":unproved 0"),
        "expected tier 1 verdict, got: {pstdout}"
    );

    let kout = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel on bv/unsafe proofs");
    assert!(
        kout.status.success(),
        "cap-kernel rejected bv/unsafe proofs: {}",
        String::from_utf8_lossy(&kout.stderr)
    );

    let uout = Command::new(bin("cap-prove"))
        .arg("upgrade")
        .arg(&src_file)
        .arg("-o")
        .arg(&up_file)
        .output()
        .expect("run cap-prove upgrade");
    assert!(
        uout.status.success(),
        "upgrade failed: {}",
        String::from_utf8_lossy(&uout.stderr)
    );
    let upgraded = fs::read_to_string(&up_file).unwrap();
    assert!(
        upgraded.contains(":verdict :proven")
            && !upgraded.contains(":ignore :aliasing")
            && !upgraded.contains(":ignore :alignment"),
        "expected wrappers stripped and verdict upgraded, got:\n{upgraded}"
    );

    let _ = fs::remove_file(&src_file);
    let _ = fs::remove_file(&proof_file);
    let _ = fs::remove_file(&up_file);
}

#[test]
fn cap_opt_translation_validation_source_and_object_equiv() {
    let dir = std::env::temp_dir();
    let before_lisp = dir.join("cap_prove_opt_before.lisp");
    let after_lisp = dir.join("cap_prove_opt_after.lisp");
    let before_s = dir.join("cap_prove_opt_before.s.lisp");
    let after_s = dir.join("cap_prove_opt_after.s.lisp");
    let before_o = dir.join("cap_prove_opt_before.o");
    let after_o = dir.join("cap_prove_opt_after.o");
    let src_pf = dir.join("cap_prove_opt_src.proof.lisp");
    let obj_pf = dir.join("cap_prove_opt_obj.proof.lisp");

    let before_src = br#"(ns opt_tv)
(defn compute [x i64] i64
  (let [unused (the i64 99)]
    (if true
      (add.wrap (add.wrap x x) (sub.wrap 10 4))
      (add.wrap x 999))))
"#;
    fs::write(&before_lisp, before_src).unwrap();

    let opt = Command::new(bin("cap-opt"))
        .arg(&before_lisp)
        .arg("-o")
        .arg(&after_lisp)
        .output()
        .expect("run cap-opt on source");
    assert!(
        opt.status.success(),
        "cap-opt failed: {}",
        String::from_utf8_lossy(&opt.stderr)
    );

    let tv_src = Command::new(bin("cap-prove"))
        .arg("validate-opt")
        .arg("--emit-proofs")
        .arg(&src_pf)
        .arg(&before_lisp)
        .arg(&after_lisp)
        .output()
        .expect("run cap-prove validate-opt");
    let tv_stdout = String::from_utf8_lossy(&tv_src.stdout);
    assert!(
        tv_src.status.success()
            && tv_stdout.contains(":tier 3")
            && tv_stdout.contains(":unproved 0"),
        "validate-opt failed: {tv_stdout}\n{}",
        String::from_utf8_lossy(&tv_src.stderr)
    );
    assert!(
        Command::new(bin("cap-kernel"))
            .arg(&src_pf)
            .status()
            .unwrap()
            .success(),
        "cap-kernel rejected source validate-opt certificate"
    );

    let c1 = Command::new(bin("cap-lisp"))
        .args(["--target", "rv64i"])
        .arg(&before_lisp)
        .arg("-o")
        .arg(&before_s)
        .output()
        .unwrap();
    assert!(
        c1.status.success(),
        "{}",
        String::from_utf8_lossy(&c1.stderr)
    );
    let c2 = Command::new(bin("cap-lisp"))
        .args(["--target", "rv64i"])
        .arg(&after_lisp)
        .arg("-o")
        .arg(&after_s)
        .output()
        .unwrap();
    assert!(
        c2.status.success(),
        "{}",
        String::from_utf8_lossy(&c2.stderr)
    );

    let after_opt_s = dir.join("cap_prove_opt_after_opt.s.lisp");
    let opt_asm = Command::new(bin("cap-opt"))
        .arg(&after_s)
        .arg("-o")
        .arg(&after_opt_s)
        .output()
        .unwrap();
    assert!(
        opt_asm.status.success(),
        "{}",
        String::from_utf8_lossy(&opt_asm.stderr)
    );

    assert!(
        Command::new(bin("cap-as"))
            .args(["--target", "rv64i"])
            .arg(&before_s)
            .arg("-o")
            .arg(&before_o)
            .status()
            .unwrap()
            .success()
    );
    assert!(
        Command::new(bin("cap-as"))
            .args(["--target", "rv64i"])
            .arg(&after_opt_s)
            .arg("-o")
            .arg(&after_o)
            .status()
            .unwrap()
            .success()
    );

    let tv_obj = Command::new(bin("cap-prove"))
        .arg("validate-equiv")
        .args(["--symbol", "compute", "--params", "1", "--emit-proofs"])
        .arg(&obj_pf)
        .arg(&before_o)
        .arg(&after_o)
        .output()
        .expect("run cap-prove validate-equiv");
    let obj_stdout = String::from_utf8_lossy(&tv_obj.stdout);
    assert!(
        tv_obj.status.success()
            && obj_stdout.contains(":tier 3")
            && obj_stdout.contains(":validated 1"),
        "validate-equiv failed: {obj_stdout}\n{}",
        String::from_utf8_lossy(&tv_obj.stderr)
    );
    let kobj = Command::new(bin("cap-kernel"))
        .arg(&obj_pf)
        .output()
        .expect("run cap-kernel on rv64-equiv");
    let kobj_out = String::from_utf8_lossy(&kobj.stdout);
    assert!(
        kobj.status.success() && kobj_out.contains(":rv64 1") && kobj_out.contains(":axioms 0"),
        "cap-kernel rejected rv64-equiv: {kobj_out}\n{}",
        String::from_utf8_lossy(&kobj.stderr)
    );

    let mut bad_elf = fs::read(&after_o).unwrap();
    if let Some(p) = bad_elf
        .windows(4)
        .position(|w| w[0] == 0x13 && (w[2] & 0xf0) == 0x60 && w[3] == 0x00)
    {
        bad_elf[p + 2] = (bad_elf[p + 2] & 0x0f) | 0x70;
        fs::write(&after_o, &bad_elf).unwrap();
        assert!(
            !Command::new(bin("cap-kernel"))
                .arg(&obj_pf)
                .status()
                .unwrap()
                .success(),
            "cap-kernel MUST reject tampered after_o in rv64-equiv!"
        );
    }

    for f in [
        &before_lisp,
        &after_lisp,
        &before_s,
        &after_s,
        &after_opt_s,
        &before_o,
        &after_o,
        &src_pf,
        &obj_pf,
    ] {
        let _ = fs::remove_file(f);
    }
}

#[test]
fn cap_opt_validate_opt_and_equiv_preserve_traps() {
    let dir = std::env::temp_dir();
    let before_lisp = dir.join("cap_prove_trap_before.lisp");
    let after_lisp = dir.join("cap_prove_trap_after.lisp");
    let before_s = dir.join("cap_prove_trap_before.s.lisp");
    let after_s = dir.join("cap_prove_trap_after.s.lisp");
    let after_opt_s = dir.join("cap_prove_trap_after_opt.s.lisp");
    let before_o = dir.join("cap_prove_trap_before.o");
    let after_o = dir.join("cap_prove_trap_after.o");
    let src_pf = dir.join("cap_prove_trap_src.proof.lisp");
    let obj_pf = dir.join("cap_prove_trap_obj.proof.lisp");

    let src = br#"(ns trapopt)
(defn checked_inc {:pre [(>= x 0) (<= x 1000)], :post [(>= result 1)]} [x i32] i32
  (let [unused (the i32 42)
        step (add.wrap (the i32 1) (the i32 2))]
    (if true
      (add.trap x step)
      (the i32 0))))
"#;
    fs::write(&before_lisp, src).unwrap();

    let opt_src = Command::new(bin("cap-opt"))
        .arg(&before_lisp)
        .arg("-o")
        .arg(&after_lisp)
        .output()
        .expect("run cap-opt on trapping source");
    assert!(
        opt_src.status.success(),
        "cap-opt failed: {}",
        String::from_utf8_lossy(&opt_src.stderr)
    );
    let after_text = fs::read_to_string(&after_lisp).unwrap();
    assert!(
        after_text.contains("add.trap"),
        "cap-opt must preserve add.trap: {after_text}"
    );

    let tv_src = Command::new(bin("cap-prove"))
        .arg("validate-opt")
        .arg("--emit-proofs")
        .arg(&src_pf)
        .arg(&before_lisp)
        .arg(&after_lisp)
        .output()
        .expect("run cap-prove validate-opt");
    assert!(
        tv_src.status.success(),
        "validate-opt failed: {}\n{}",
        String::from_utf8_lossy(&tv_src.stdout),
        String::from_utf8_lossy(&tv_src.stderr)
    );
    let ksrc = Command::new(bin("cap-kernel"))
        .arg(&src_pf)
        .output()
        .expect("run cap-kernel on validate-opt");
    assert!(
        ksrc.status.success(),
        "cap-kernel rejected validate-opt proof: {}",
        String::from_utf8_lossy(&ksrc.stderr)
    );

    for (inp, outp) in [(&before_lisp, &before_s), (&after_lisp, &after_s)] {
        let c = Command::new(bin("cap-lisp"))
            .args(["--target", "rv64i"])
            .arg(inp)
            .arg("-o")
            .arg(outp)
            .output()
            .unwrap();
        assert!(c.status.success(), "{}", String::from_utf8_lossy(&c.stderr));
    }
    let opt_asm = Command::new(bin("cap-opt"))
        .arg(&after_s)
        .arg("-o")
        .arg(&after_opt_s)
        .output()
        .unwrap();
    assert!(
        opt_asm.status.success(),
        "{}",
        String::from_utf8_lossy(&opt_asm.stderr)
    );
    for (s_in, o_out) in [(&before_s, &before_o), (&after_opt_s, &after_o)] {
        assert!(
            Command::new(bin("cap-as"))
                .args(["--target", "rv64i"])
                .arg(s_in)
                .arg("-o")
                .arg(o_out)
                .status()
                .unwrap()
                .success()
        );
    }

    let tv_obj = Command::new(bin("cap-prove"))
        .arg("validate-equiv")
        .args(["--symbol", "checked_inc", "--params", "1", "--emit-proofs"])
        .arg(&obj_pf)
        .arg(&before_o)
        .arg(&after_o)
        .output()
        .expect("run cap-prove validate-equiv");
    let obj_out = String::from_utf8_lossy(&tv_obj.stdout);
    assert!(
        tv_obj.status.success() && obj_out.contains(":validated 1"),
        "validate-equiv failed: {obj_out}\n{}",
        String::from_utf8_lossy(&tv_obj.stderr)
    );
    let kobj = Command::new(bin("cap-kernel"))
        .arg(&obj_pf)
        .output()
        .expect("run cap-kernel on trap rv64-equiv");
    assert!(
        kobj.status.success(),
        "cap-kernel rejected trap rv64-equiv: {}",
        String::from_utf8_lossy(&kobj.stderr)
    );

    for f in [
        &before_lisp,
        &after_lisp,
        &before_s,
        &after_s,
        &after_opt_s,
        &before_o,
        &after_o,
        &src_pf,
        &obj_pf,
    ] {
        let _ = fs::remove_file(f);
    }
}

#[test]
fn vacuous_precondition_is_rejected() {
    let dir = std::env::temp_dir();
    let src_path = dir.join("cap_prove_vacuous_pre.lisp");
    fs::write(
        &src_path,
        b"(ns vacuous)\n(defn impossible {:pre [(> x 10) (< x 5)], :post [(= result 999)]} [x i32] i32 x)\n",
    )
    .unwrap();
    let out = Command::new(bin("cap-prove"))
        .arg(&src_path)
        .output()
        .expect("run cap-prove on vacuous :pre");
    let _ = fs::remove_file(&src_path);
    let combined = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        !out.status.success(),
        "VAC-003: vacuous :pre was falsely accepted:\n{combined}"
    );
    assert!(combined.contains("V004"), "{combined}");
    assert!(combined.contains("vacuous"), "{combined}");
}

#[test]
fn validate_opt_rejects_poison_undef_and_cheri_load_widening() {
    let dir = std::env::temp_dir();
    let cases: [(&str, &[u8], &[u8]); 4] = [
        (
            "undef_to_poison",
            b"(ns u2p {:stage :checked})\n(defn f [x i32] i32 (undef i32))\n",
            b"(ns u2p {:stage :checked})\n(defn f [x i32] i32 (poison i32))\n",
        ),
        (
            "undef_add_to_mul2",
            b"(ns ua2m {:stage :checked})\n(defn f [x i32] i32 (let [y (undef i32)] (add.wrap y y)))\n",
            b"(ns ua2m {:stage :checked})\n(defn f [x i32] i32 (let [y (undef i32)] (mul.wrap y 2)))\n",
        ),
        (
            "poison_to_trap",
            b"(ns p2t {:stage :checked})\n(defn f [x i32] i32 (poison i32))\n",
            b"(ns p2t {:stage :checked})\n(defn f [x i32] i32 (trap))\n",
        ),
        (
            "cheri_load_widening",
            b"(ns clw {:stage :checked})\n(defn f [p (ptr u8)] u8 (load u8 p))\n",
            b"(ns clw {:stage :checked})\n(defn f [p (ptr u8)] u8 (cast u8 (load u64 p)))\n",
        ),
    ];
    for (name, before, after) in cases {
        let bp = dir.join(format!("cap_prove_{name}_before.lisp"));
        let ap = dir.join(format!("cap_prove_{name}_after.lisp"));
        fs::write(&bp, before).unwrap();
        fs::write(&ap, after).unwrap();
        let out = Command::new(bin("cap-prove"))
            .args(["validate-opt"])
            .arg(&bp)
            .arg(&ap)
            .output()
            .expect("run cap-prove validate-opt");
        let _ = fs::remove_file(&bp);
        let _ = fs::remove_file(&ap);
        assert!(
            !out.status.success(),
            "validate-opt falsely accepted {name}: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
}
