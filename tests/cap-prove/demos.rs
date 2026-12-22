// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::Path;
use std::process::Command;

use crate::{bin, temp_path};

#[test]
fn flagship_demo_a_verified_cheriot_compartment_driver() {
    let asm_src = br#"(.text)
(.globl driver_subslice)
(.type driver_subslice function)
(label driver_subslice)
(cincaddrimm c10 c10 16)
(csetboundsexact c10 c10 a1)
(candperm c10 c10 a2)
(cgetlen a0 c10)
(cjalr c0 c1 0)
(.size driver_subslice (- (here) driver_subslice))
"#;
    let s_file = temp_path("demo_a_cheriot.s.lisp");
    let o_file = temp_path("demo_a_cheriot.o");
    let proof_file = temp_path("demo_a_cheriot.proof.lisp");
    let bad_proof_file = temp_path("demo_a_cheriot_bad.proof.lisp");
    fs::write(&s_file, asm_src).unwrap();

    let as_out = Command::new(bin("cap-as"))
        .args(["--target", "rv32emc_xcheriot"])
        .arg(&s_file)
        .arg("-o")
        .arg(&o_file)
        .output()
        .expect("run cap-as cheriot");
    assert!(
        as_out.status.success(),
        "cap-as cheriot failed: {}",
        String::from_utf8_lossy(&as_out.stderr)
    );

    let cert = format!(
        "(rv64-refines :isa cheriot :object \"{}\" :symbol driver_subslice \
         :params [cap_in len mask] \
         :cap-params [(10 b0 t0 b0 p0)] \
         :pre [(>= len 0) (<= (+ (+ b0 16) len) t0)] \
         :spec len \
         :proofs [(assume 0) (farkas [] 1) (assume 1) (eq-split (farkas [] 1) (farkas [] 1))])\n",
        o_file.display()
    );
    fs::write(&proof_file, &cert).unwrap();

    let kout = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel on cheriot .o");
    let kstdout = String::from_utf8_lossy(&kout.stdout);
    let kstderr = String::from_utf8_lossy(&kout.stderr);
    assert!(
        kout.status.success(),
        "cap-kernel rejected valid CHERIoT driver proof: {kstdout}\n{kstderr}"
    );
    assert!(
        kstdout.contains("(kernel-ok {:checked 1, :rv64 1, :axioms 0})"),
        "unexpected kernel output: {kstdout}"
    );

    let bad_cert = format!(
        "(rv64-refines :isa cheriot :object \"{}\" :symbol driver_subslice \
         :params [cap_in len mask] \
         :cap-params [(10 b0 t0 b0 p0)] \
         :pre [(>= len 0)] \
         :spec len \
         :proofs [(assume 0) (farkas [] 1) (farkas [(0 1)] 1) (eq-split (farkas [] 1) (farkas [] 1))])\n",
        o_file.display()
    );
    fs::write(&bad_proof_file, &bad_cert).unwrap();
    let kbad = Command::new(bin("cap-kernel"))
        .arg(&bad_proof_file)
        .output()
        .expect("run cap-kernel on weakened cheriot proof");
    assert!(
        !kbad.status.success(),
        "cap-kernel MUST reject CHERIoT proof missing upper-bound precondition"
    );

    let _ = fs::remove_file(&s_file);
    let _ = fs::remove_file(&o_file);
    let _ = fs::remove_file(&proof_file);
    let _ = fs::remove_file(&bad_proof_file);
}

#[test]
fn flagship_demo_b_legacy_c_erase_traps_and_cap_opt_tier3_validation() {
    let c_src = br#"[[cap::total]]
[[cap::requires("(>= x 0)")]]
[[cap::requires("(<= x 1000)")]]
[[cap::ensures("(>= result x)")]]
[[cap::ensures("(<= result 1007)")]]
int bump7(int x) {
    return x + 7;
}
"#;
    let c_file = temp_path("demo_b.c");
    let raw_lisp = temp_path("demo_b.raw.lisp");
    let checked_lisp = temp_path("demo_b.checked.lisp");
    let erased_lisp = temp_path("demo_b.erased.lisp");
    let lowered_lisp = temp_path("demo_b.lower.lisp");
    let opt_lisp = temp_path("demo_b.opt.lisp");
    let asm_lisp = temp_path("demo_b.s.lisp");
    let obj_file = temp_path("demo_b.opt.o");
    let proof_file = temp_path("demo_b.opt.proof.lisp");
    fs::write(&c_file, c_src).unwrap();

    let cc = Command::new(bin("cap-lang-cc"))
        .arg("import")
        .arg(&c_file)
        .arg("-o")
        .arg(&raw_lisp)
        .output()
        .expect("run cap-lang-cc");
    assert!(
        cc.status.success(),
        "cap-lang-cc failed: {}",
        String::from_utf8_lossy(&cc.stderr)
    );

    let chk = Command::new(bin("cap-lisp"))
        .args(["check", "--target", "rv64imac"])
        .arg(&raw_lisp)
        .arg("-o")
        .arg(&checked_lisp)
        .output()
        .expect("run cap-lisp check");
    assert!(
        chk.status.success(),
        "cap-lisp check failed: {}",
        String::from_utf8_lossy(&chk.stderr)
    );

    let up = Command::new(bin("cap-prove"))
        .args(["upgrade", "--erase-traps"])
        .arg(&checked_lisp)
        .arg("-o")
        .arg(&erased_lisp)
        .output()
        .expect("run cap-prove upgrade --erase-traps");
    assert!(
        up.status.success(),
        "cap-prove upgrade --erase-traps failed: {}",
        String::from_utf8_lossy(&up.stderr)
    );
    let erased_text = fs::read_to_string(&erased_lisp).unwrap();
    assert!(
        !erased_text.contains("add.trap") && erased_text.contains("add.wrap"),
        "expected proved `add.trap` to be safely erased to `add.wrap`, got:\n{erased_text}"
    );

    assert!(
        Command::new(bin("cap-lisp"))
            .args(["lower", "--target", "rv64imac"])
            .arg(&erased_lisp)
            .arg("-o")
            .arg(&lowered_lisp)
            .status()
            .unwrap()
            .success()
    );
    let opt = Command::new(bin("cap-opt"))
        .args(["--target", "rv64imac"])
        .arg(&lowered_lisp)
        .arg("-o")
        .arg(&opt_lisp)
        .output()
        .expect("run cap-opt");
    assert!(
        opt.status.success(),
        "cap-opt failed: {}",
        String::from_utf8_lossy(&opt.stderr)
    );
    let em = Command::new(bin("cap-lisp"))
        .args(["emit", "--target", "rv64imac"])
        .arg(&opt_lisp)
        .arg("-o")
        .arg(&asm_lisp)
        .output()
        .expect("run cap-lisp emit");
    assert!(
        em.status.success(),
        "cap-lisp emit failed: {}",
        String::from_utf8_lossy(&em.stderr)
    );
    let asm_text = fs::read_to_string(&asm_lisp).unwrap();
    assert!(
        !asm_text.contains("(ebreak)"),
        "expected zero ebreak traps after proven trap erasure + cap-opt:\n{asm_text}"
    );
    let as_out = Command::new(bin("cap-as"))
        .args(["--target", "rv64imac"])
        .arg(&asm_lisp)
        .arg("-o")
        .arg(&obj_file)
        .output()
        .expect("run cap-as");
    assert!(
        as_out.status.success(),
        "cap-as failed: {}",
        String::from_utf8_lossy(&as_out.stderr)
    );

    let val = Command::new(bin("cap-prove"))
        .args(["validate", "--emit-proofs"])
        .arg(&proof_file)
        .arg(&checked_lisp)
        .arg(&obj_file)
        .output()
        .expect("run cap-prove validate on cap-opt object");
    let vstdout = String::from_utf8_lossy(&val.stdout);
    let vstderr = String::from_utf8_lossy(&val.stderr);
    assert!(
        val.status.success(),
        "Tier 3 validation of cap-opt .o failed: {vstdout}\n{vstderr}"
    );
    assert!(
        vstdout.contains(":tier 3") && vstdout.contains(":validated 1"),
        "expected :tier 3 :validated 1, got: {vstdout}"
    );

    let kout = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel on cap-opt proofs");
    assert!(
        kout.status.success(),
        "cap-kernel rejected cap-opt proofs: {}",
        String::from_utf8_lossy(&kout.stderr)
    );

    for f in [
        &c_file,
        &raw_lisp,
        &checked_lisp,
        &erased_lisp,
        &lowered_lisp,
        &opt_lisp,
        &asm_lisp,
        &obj_file,
        &proof_file,
    ] {
        let _ = fs::remove_file(f);
    }
}

#[test]
fn flagship_demo_c_ring_window_invariants_and_effect_discipline() {
    let rs_src = br#"#[cap::total]
#[cap::effects = "[:pure]"]
#[cap::invariant = "[(>= victim 0) (< victim slots) (>= slots 2) (<= slots 1024)]"]
#[cap::ensures = "(>= result 0)"]
#[cap::ensures = "(< result slots)"]
pub fn next_victim(victim: i32, slots: i32) -> i32 {
    let next = victim + 1;
    if next < slots {
        next
    } else {
        0
    }
}
"#;
    let rs_file = temp_path("demo_c_window.rs");
    let raw_lisp = temp_path("demo_c_window.raw.lisp");
    let proof_file = temp_path("demo_c_window.proof.lisp");
    fs::write(&rs_file, rs_src).unwrap();

    let rc = Command::new(bin("cap-lang-rustc"))
        .arg(&rs_file)
        .arg("-o")
        .arg(&raw_lisp)
        .output()
        .expect("run cap-lang-rustc");
    assert!(
        rc.status.success(),
        "cap-lang-rustc failed: {}",
        String::from_utf8_lossy(&rc.stderr)
    );

    let pout = Command::new(bin("cap-prove"))
        .arg("--emit-proofs")
        .arg(&proof_file)
        .arg(&raw_lisp)
        .output()
        .expect("run cap-prove on ring window");
    let pstdout = String::from_utf8_lossy(&pout.stdout);
    let pstderr = String::from_utf8_lossy(&pout.stderr);
    assert!(
        pout.status.success(),
        "cap-prove failed on ring window: {pstdout}\n{pstderr}"
    );
    assert!(
        pstdout.contains(":tier 1") && pstdout.contains(":unproved 0"),
        "expected :tier 1 :unproved 0, got: {pstdout}"
    );

    let kout = Command::new(bin("cap-kernel"))
        .arg(&proof_file)
        .output()
        .expect("run cap-kernel on ring window proofs");
    assert!(
        kout.status.success(),
        "cap-kernel rejected ring window proofs: {}",
        String::from_utf8_lossy(&kout.stderr)
    );

    let impure_file = temp_path("demo_c_impure.lisp");
    fs::write(
        &impure_file,
        br#"(ns impure {:stage :checked})
(defn bad_pure {:effects [:pure], :pre [(>= x 0)], :post [(>= result 0)]} [x i32] i32
  (vreset! reg x)
  x)
"#,
    )
    .unwrap();
    let bad = Command::new(bin("cap-prove"))
        .arg(&impure_file)
        .output()
        .expect("run cap-prove on impure function");
    let bstderr = String::from_utf8_lossy(&bad.stderr);
    assert!(
        !bad.status.success() && bstderr.contains("V004"),
        "expected V004 effect violation for vreset! in :pure function, got: {bstderr}"
    );

    let _ = fs::remove_file(&rs_file);
    let _ = fs::remove_file(&raw_lisp);
    let _ = fs::remove_file(&proof_file);
    let _ = fs::remove_file(&impure_file);
}

#[test]
fn agent_skills_exist_and_document_workflows() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap();
    let lisp_skill = fs::read_to_string(root.join("skills/cap-lisp/SKILL.md")).unwrap();
    let prove_skill = fs::read_to_string(root.join("skills/cap-prove/SKILL.md")).unwrap();
    assert!(lisp_skill.starts_with("---\n") && lisp_skill.contains("name: cap-lisp"));
    assert!(lisp_skill.contains("rv32emc_xcheriot") && lisp_skill.contains("--cache-dir"));
    assert!(prove_skill.starts_with("---\n") && prove_skill.contains("name: cap-prove"));
    assert!(
        prove_skill.contains("cap-kernel")
            && prove_skill.contains("rv64-refines")
            && prove_skill.contains("V001")
    );
}
