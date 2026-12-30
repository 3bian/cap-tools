// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::{bin, temp_path};

fn workspace_root() -> PathBuf {
    let mut p = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    p.pop();
    p.pop();
    p
}

#[test]
fn compose_links_certificates_and_catches_missing_or_unexpected_axioms() {
    let c1 = temp_path("compose_a.proof.lisp");
    let c2 = temp_path("compose_b.proof.lisp");
    let c_ax = temp_path("compose_ax.proof.lisp");
    let manifest = temp_path("app.verdict.axioms");

    fs::write(
        &c1,
        b"(theorem alpha :hyps [(>= x 0)] :goal (>= (+ x 1) 1) :proof (farkas [(0 1)] 1))\n",
    )
    .unwrap();
    fs::write(
        &c2,
        b"(asm-refines :isa rv64imc :symbol beta :code [0x00b50533 0x00008067] :params [x y] :pre [(>= x 0) (<= x 100) (>= y 0) (<= y 100)] :spec (+ x y) :proofs [(refl)])\n",
    )
    .unwrap();
    fs::write(
        &c_ax,
        b"(theorem gamma :hyps [] :goal (= 1 1) :proof (axiom ffi_strlen))\n",
    )
    .unwrap();

    // 1. Clean composition of alpha + beta passes and emits .verdict.axioms with :axiom-count 0.
    let ok = Command::new(bin("cap-prove"))
        .args([
            "compose",
            "--require",
            "alpha",
            "--require",
            "beta",
            "-o",
            manifest.to_str().unwrap(),
            c1.to_str().unwrap(),
            c2.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        ok.status.success(),
        "compose failed:\n{}\n{}",
        String::from_utf8_lossy(&ok.stdout),
        String::from_utf8_lossy(&ok.stderr)
    );
    let mtxt = fs::read_to_string(&manifest).unwrap();
    assert!(mtxt.contains(":status :proved"), "{mtxt}");
    assert!(mtxt.contains("alpha") && mtxt.contains("beta"), "{mtxt}");
    assert!(mtxt.contains(":axiom-count 0"), "{mtxt}");
    assert!(mtxt.contains(":sha256 \""), "{mtxt}");

    // 2. Missing required symbol fails non-zero and records :missing-symbols!
    let miss = Command::new(bin("cap-prove"))
        .args([
            "compose",
            "--require",
            "alpha",
            "--require",
            "unproved_entry",
            "-o",
            manifest.to_str().unwrap(),
            c1.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(!miss.status.success(), "missing symbol must fail compose");
    let mtxt2 = fs::read_to_string(&manifest).unwrap();
    assert!(mtxt2.contains(":status :incomplete"), "{mtxt2}");
    assert!(mtxt2.contains("unproved_entry"), "{mtxt2}");

    // 3. Unexpected FFI axiom fails by default; with --allow-axioms it enumerates `ffi_strlen`.
    let ax_fail = Command::new(bin("cap-prove"))
        .args(["compose", c1.to_str().unwrap(), c_ax.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!ax_fail.status.success(), "unexpected axiom must fail compose");

    let ax_ok = Command::new(bin("cap-prove"))
        .args([
            "compose",
            "--allow-axioms",
            "-o",
            manifest.to_str().unwrap(),
            c1.to_str().unwrap(),
            c_ax.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(ax_ok.status.success());
    let mtxt3 = fs::read_to_string(&manifest).unwrap();
    assert!(mtxt3.contains("ffi_strlen"), "{mtxt3}");
    assert!(mtxt3.contains(":axiom-count 1"), "{mtxt3}");

    let _ = fs::remove_file(&c1);
    let _ = fs::remove_file(&c2);
    let _ = fs::remove_file(&c_ax);
    let _ = fs::remove_file(&manifest);
}

#[test]
fn opaque_by_default_unfold_and_digest_cache_with_no_cache_recheck() {
    let dir = temp_path("cache_dir");
    let _ = fs::create_dir_all(&dir);
    let opaque_file = temp_path("opaque.lisp");
    let unfold_file = temp_path("unfold.lisp");

    // 1. Opaque helper: WITHOUT `:unfold true`, caller cannot unfold `inc_helper`'s body!
    fs::write(
        &opaque_file,
        br#"(ns m {:stage :checked})
(defn inc_helper [x i32] i32 (add.trap x 1))
(defn caller {:total true, :pre [(>= x 0) (<= x 100)], :post [(>= result 1)]} [x i32] i32
  (inc_helper x))
"#,
    )
    .unwrap();
    let r_op = Command::new(bin("cap-prove"))
        .arg(&opaque_file)
        .output()
        .unwrap();
    assert!(
        !r_op.status.success(),
        "opaque helper must NOT be unfolded silently"
    );

    // 2. Explicit `:unfold true` lets caller prove its postcondition!
    fs::write(
        &unfold_file,
        br#"(ns m {:stage :checked})
(defn inc_helper {:unfold true} [x i32] i32 (add.trap x 1))
(defn caller {:total true, :pre [(>= x 0) (<= x 100)], :post [(>= result 1)]} [x i32] i32
  (inc_helper x))
"#,
    )
    .unwrap();
    let r_un = Command::new(bin("cap-prove"))
        .args([
            "--cache-dir",
            dir.to_str().unwrap(),
            unfold_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        r_un.status.success(),
        "explicit :unfold true must succeed:\n{}\n{}",
        String::from_utf8_lossy(&r_un.stdout),
        String::from_utf8_lossy(&r_un.stderr)
    );
    // Verify a cache entry was written.
    let entries: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .collect();
    assert!(!entries.is_empty(), "cache entry should be written");

    // 3. Corrupt cache entry + re-run with `--no-cache`: must re-verify fresh and STILL succeed on valid code,
    // AND fail closed when source is mutated to an invalid contract!
    let cached_path = entries[0].path();
    fs::write(&cached_path, b"(theorem bogus :hyps [] :goal (= 0 1) :proof (refl))\n").unwrap();
    let r_nocache = Command::new(bin("cap-prove"))
        .args([
            "--cache-dir",
            dir.to_str().unwrap(),
            "--no-cache",
            unfold_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        r_nocache.status.success(),
        "--no-cache must bypass stale/corrupt cache and re-prove fresh:\n{}",
        String::from_utf8_lossy(&r_nocache.stderr)
    );

    // Mutate source to broken postcondition -> must fail closed under `--no-cache`!
    fs::write(
        &unfold_file,
        br#"(ns m {:stage :checked})
(defn inc_helper {:unfold true} [x i32] i32 (add.trap x 1))
(defn caller {:total true, :pre [(>= x 0) (<= x 100)], :post [(>= result 999)]} [x i32] i32
  (inc_helper x))
"#,
    )
    .unwrap();
    let r_mut = Command::new(bin("cap-prove"))
        .args([
            "--cache-dir",
            dir.to_str().unwrap(),
            "--no-cache",
            unfold_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        !r_mut.status.success(),
        "mutated broken contract must fail closed under --no-cache"
    );

    let _ = fs::remove_file(&opaque_file);
    let _ = fs::remove_file(&unfold_file);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn form_index_only_seeks_single_function_in_large_file() {
    let f = temp_path("many_defns.lisp");
    let mut src = String::from("(ns big {:stage :checked})\n");
    for i in 0..120 {
        src.push_str(&format!(
            "(defn fn_{i} {{:total true, :pre [(>= x 0) (<= x 50)], :post [(>= result x)]}} [x i32] i32 (add.trap x 1))\n"
        ));
    }
    fs::write(&f, src).unwrap();

    let out = Command::new(bin("cap-prove"))
        .args(["--only", "fn_99", f.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "FormIndex --only lookup failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains(":unproved 0"), "{stdout}");
    assert!(stdout.contains(":proved "), "{stdout}");

    let _ = fs::remove_file(&f);
}

#[test]
fn asm_fn_refines_against_riscv_semantics_with_zero_axioms() {
    let f = temp_path("asm_fn.lisp");
    let pf = temp_path("asm_fn.proof.lisp");
    // add a0, a0, a1 (0x00b50533); ret (0x00008067)
    fs::write(
        &f,
        br#"(ns lowlevel {:stage :checked})
(asm-fn fast_add {:pre [(>= x 0) (<= x 1000) (>= y 0) (<= y 1000)], :spec (+ x y)}
  [x y]
  [0x00b50533 0x00008067])
"#,
    )
    .unwrap();
    let out = Command::new(bin("cap-prove"))
        .args(["--emit-proofs", pf.to_str().unwrap(), f.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "asm-fn prove failed:\n{stdout}\n{stderr}");
    assert!(stdout.contains(":axioms 0"), "{stdout}");

    // Re-check emitted `(asm-refines ...)` directly in standalone `cap-kernel`!
    let kout = Command::new(bin("cap-kernel"))
        .arg(&pf)
        .output()
        .unwrap();
    let kstdout = String::from_utf8_lossy(&kout.stdout);
    assert!(
        kout.status.success(),
        "cap-kernel rejected asm-refines:\n{kstdout}\n{}",
        String::from_utf8_lossy(&kout.stderr)
    );
    assert!(kstdout.contains(":axioms 0"), "{kstdout}");

    let _ = fs::remove_file(&f);
    let _ = fs::remove_file(&pf);
}

#[test]
fn validate_rules_proves_shipped_bitmanip_table_and_rejects_unsound_rule() {
    let table = workspace_root().join("tables/combine/bitmanip.lisp");
    let pf = temp_path("bitmanip.proof.lisp");

    let ok = Command::new(bin("cap-prove"))
        .args([
            "validate-rules",
            "--emit-proofs",
            pf.to_str().unwrap(),
            table.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&ok.stdout);
    let stderr = String::from_utf8_lossy(&ok.stderr);
    assert!(
        ok.status.success(),
        "validate-rules failed on tables/combine/bitmanip.lisp:\n{stdout}\n{stderr}"
    );
    assert!(stdout.contains(":proved 7"), "{stdout}");
    assert!(stdout.contains(":unproved 0"), "{stdout}");
    assert!(stdout.contains(":axioms 0"), "{stdout}");

    // Standalone cap-kernel MUST accept all 7 emitted universal rule proofs with :axioms 0!
    let kout = Command::new(bin("cap-kernel"))
        .arg(&pf)
        .output()
        .unwrap();
    let kstdout = String::from_utf8_lossy(&kout.stdout);
    assert!(
        kout.status.success(),
        "cap-kernel rejected rule proofs:\n{kstdout}\n{}",
        String::from_utf8_lossy(&kout.stderr)
    );
    assert!(kstdout.contains(":checked 7") && kstdout.contains(":axioms 0"), "{kstdout}");

    // Planted unsound combine rule (shift by 1 rewritten to sh2add!) MUST fail!
    let bad = temp_path("bad_combine.lisp");
    fs::write(
        &bad,
        b"(combine-rule broken-shift {:priority 3, :requires zba, :match [(slli ?t ?x 1) (add ?d ?t ?y)], :dead ?t, :emit (sh2add ?d ?x ?y)})\n",
    )
    .unwrap();
    let fail = Command::new(bin("cap-prove"))
        .args(["validate-rules", bad.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(!fail.status.success(), "unsound combine-rule MUST fail");

    let _ = fs::remove_file(&pf);
    let _ = fs::remove_file(&bad);
}

#[test]
fn counterexample_on_v001_and_pre_witness_synthesis() {
    // 1. Failing :post prints concrete falsifying counterexample (`x = 0`, `result = 1`).
    let bad = temp_path("ce_bad.lisp");
    fs::write(
        &bad,
        br#"(ns ce {:stage :checked})
(defn broken {:total true, :pre [(>= x 0) (<= x 50)], :post [(>= result 100)]} [x i32] i32
  (add.trap x 1))
"#,
    )
    .unwrap();
    let r_bad = Command::new(bin("cap-prove")).arg(&bad).output().unwrap();
    let stderr = String::from_utf8_lossy(&r_bad.stderr);
    assert!(!r_bad.status.success());
    assert!(stderr.contains("error[V001]"), "{stderr}");
    assert!(
        stderr.contains("counterexample:"),
        "failed VC must emit concrete counterexample:\n{stderr}"
    );
    assert!(stderr.contains("x = "), "{stderr}");

    // 2. Satisfiable :pre with `--witness` emits concrete witness assignment (`ASM-012`).
    let good = temp_path("ce_good.lisp");
    fs::write(
        &good,
        br#"(ns ce {:stage :checked})
(defn ok {:total true, :pre [(>= x 5) (<= x 10)], :post [(>= result 6)]} [x i32] i32
  (add.trap x 1))
"#,
    )
    .unwrap();
    let r_good = Command::new(bin("cap-prove"))
        .args(["--witness", good.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&r_good.stdout);
    assert!(r_good.status.success(), "{stdout}");
    assert!(
        stdout.contains("(pre-witness {:fn ok, :assignment \"x = "),
        "expected concrete :pre witness:\n{stdout}"
    );

    let _ = fs::remove_file(&bad);
    let _ = fs::remove_file(&good);
}

#[test]
fn stdlib_lemmas_verify_zero_axioms_and_survive_regalloc_reassignment() {
    let pf = temp_path("stdlib.proof.lisp");
    let out = Command::new(bin("cap-prove"))
        .args(["stdlib", "--emit-proofs", pf.to_str().unwrap()])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "cap-prove stdlib failed:\n{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains(":axioms 0"), "{stdout}");

    // Re-check emitted standard library in standalone `cap-kernel`!
    let kout = Command::new(bin("cap-kernel")).arg(&pf).output().unwrap();
    let kstdout = String::from_utf8_lossy(&kout.stdout);
    assert!(
        kout.status.success(),
        "cap-kernel rejected stdlib:\n{kstdout}\n{}",
        String::from_utf8_lossy(&kout.stderr)
    );
    assert!(kstdout.contains(":checked 6") && kstdout.contains(":axioms 0"), "{kstdout}");

    // Regalloc-resilience check: two differently register-allocated RV64I sequences
    // for `x + 1` (one using t0/t1, one using a2/a3) both validate against the SAME
    // symbolic source-level contract & proof with :axioms 0!
    let reg1 = temp_path("reg1.proof.lisp");
    let reg2 = temp_path("reg2.proof.lisp");
    // Sequence 1: addi t0, a0, 1 (0x00150293); addi a0, t0, 0 (0x00028513); ret (0x00008067)
    fs::write(
        &reg1,
        b"(asm-refines :isa rv64imc :symbol inc :code [0x00150293 0x00028513 0x00008067] :params [x] :pre [(>= x 0) (<= x 100)] :spec (+ x 1) :proofs [(refl)])\n",
    )
    .unwrap();
    // Sequence 2: addi a2, a0, 1 (0x00150613); addi a0, a2, 0 (0x00060513); ret (0x00008067)
    fs::write(
        &reg2,
        b"(asm-refines :isa rv64imc :symbol inc :code [0x00150613 0x00060513 0x00008067] :params [x] :pre [(>= x 0) (<= x 100)] :spec (+ x 1) :proofs [(refl)])\n",
    )
    .unwrap();
    for p in [&reg1, &reg2] {
        let ko = Command::new(bin("cap-kernel")).arg(p).output().unwrap();
        assert!(
            ko.status.success(),
            "regalloc-resilient proof failed:\n{}",
            String::from_utf8_lossy(&ko.stderr)
        );
    }

    let _ = fs::remove_file(&pf);
    let _ = fs::remove_file(&reg1);
    let _ = fs::remove_file(&reg2);
}

#[test]
fn equiv_command_proves_and_rejects_with_standalone_kernel() {
    let a = temp_path("equiv_a.lisp");
    let b = temp_path("equiv_b.lisp");
    let bad = temp_path("equiv_bad.lisp");
    let pf = temp_path("equiv_ok.proof.lisp");

    fs::write(
        &a,
        br#"(ns eq {:stage :checked})
(defn double-add [x i32] i32
  (add.wrap x x))
"#,
    )
    .unwrap();
    fs::write(
        &b,
        br#"(ns eq {:stage :checked})
(defn double-add [x i32] i32
  (mul.wrap x 2))
"#,
    )
    .unwrap();
    fs::write(
        &bad,
        br#"(ns eq {:stage :checked})
(defn double-add [x i32] i32
  (add.wrap x 1))
"#,
    )
    .unwrap();

    let ok = Command::new(bin("cap-prove"))
        .args([
            "equiv",
            a.to_str().unwrap(),
            b.to_str().unwrap(),
            "--fn",
            "double-add",
            "--check",
            "--emit-proofs",
            pf.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let ok_out = String::from_utf8_lossy(&ok.stdout);
    let ok_err = String::from_utf8_lossy(&ok.stderr);
    assert!(ok.status.success(), "equiv failed:\n{ok_out}\n{ok_err}");
    assert!(ok_out.contains(":axioms 0"), "{ok_out}");

    let k = Command::new(bin("cap-kernel")).arg(&pf).output().unwrap();
    assert!(
        k.status.success(),
        "cap-kernel rejected equiv proof:\n{}\n{}",
        String::from_utf8_lossy(&k.stdout),
        String::from_utf8_lossy(&k.stderr)
    );

    let fail = Command::new(bin("cap-prove"))
        .args([
            "equiv",
            a.to_str().unwrap(),
            bad.to_str().unwrap(),
            "--fn",
            "double-add",
            "--check",
        ])
        .output()
        .unwrap();
    assert!(
        !fail.status.success(),
        "non-equivalent LISP must be rejected"
    );

    let _ = fs::remove_file(&a);
    let _ = fs::remove_file(&b);
    let _ = fs::remove_file(&bad);
    let _ = fs::remove_file(&pf);
}
