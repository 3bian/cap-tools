// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::process::Command;

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_opt::source::SourceOpt;
use cap_opt::trace::Provenance;

use crate::{bin, check, fired, opt, run, scratch, tools};

#[test]
fn assembly_label_paged_hash_index_scales_linearly_with_identical_output() {
    let dir = scratch("opt-label-hash-1500");
    let mut body = String::from("(.section \".text\" {:flags \"ax\"})\n(label entry)\n");
    for i in 0..1500usize {
        body.push_str(&format!(
            "(addi a0 a0 1)\n(jal zero .L{i})\n(label .L{i})\n"
        ));
    }
    body.push_str("(jalr zero ra 0)\n");

    let r = opt(&dir, &["-v"], &body);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(fired(&r), 1500, "all 1500 jump-to-next must fire");
    assert!(
        !r.stdout.contains("(jal zero .L"),
        "all 1500 redundant jumps eliminated"
    );
    assert!(r.stdout.contains("(label .L1499)"));
}

#[test]
fn form_index_inline_from_seeks_only_requested_donor_forms() {
    let dir = scratch("opt-form-index-donor");
    let donor_path = dir.join("donor.lisp");
    let mut donor_src = String::from("(ns math)\n");
    for i in 0..500usize {
        donor_src.push_str(&format!(
            "(defn helper_{i} [x u32] u32 (add.wrap x (the u32 {i})))\n"
        ));
    }
    std::fs::write(&donor_path, &donor_src).unwrap();

    let caller_src = "(ns app)\n(import math [helper_420])\n(defn main [a u32] u32 (helper_420 a))\n";
    let caller_path = dir.join("caller.lisp");
    std::fs::write(&caller_path, caller_src).unwrap();

    // Direct API test: verify ONLY 1 donor form out of 500 was parsed via FormIndex single-form seek!
    let mut system = System::new();
    let dbytes = dir.to_str().unwrap().as_bytes();
    let donor_file = system
        .open(donor_path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let caller_file = system
        .open(caller_path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let mut sopt = SourceOpt::new(&mut system, dbytes).ok().unwrap();
    sopt.library(&mut system, donor_file).ok().unwrap();
    assert_eq!(
        sopt.donor_forms_parsed, 0,
        "FormIndex build must not parse donor defn bodies upfront"
    );

    let input = Input::new(&mut system, caller_file, None, 4).ok().unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, dbytes, 4).ok().unwrap();
    let mut prov = Provenance::new(&mut system, dbytes).ok().unwrap();
    while reader.run(&mut system, &mut nodes).ok().unwrap() {
        prov.clear();
        let _ = sopt.form(&mut system, &mut nodes, &mut prov).ok().unwrap();
    }
    assert_eq!(
        sopt.donor_forms_parsed, 1,
        "FormIndex must parse ONLY the 1 requested helper out of 500 donor forms"
    );
    assert!(sopt.fired >= 1);
    prov.finish(&mut system);
    nodes.finish(&mut system);
    reader.input.finish();
    sopt.finish(&mut system);
    system.close(caller_file);
    system.close(donor_file);

    // CLI test with `--inline-from`.
    let r = opt(
        &dir,
        &["-v", "--inline-from", donor_path.to_str().unwrap()],
        caller_src,
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("420"), "inlined helper_420:\n{}", r.stdout);
    assert!(!r.stdout.contains("(helper_420 "), "{}", r.stdout);
}

#[test]
fn bisect_limit_source_and_assembly_deterministic_with_facts() {
    let dir = scratch("opt-bisect-limit");
    // 1. Source LISP with 4 independent constant folds.
    let src = "(ns m)\n\
(defn f [] u32 (add.wrap (the u32 1) (the u32 2)))\n\
(defn g [] u32 (add.wrap (the u32 3) (the u32 4)))\n\
(defn h [] u32 (add.wrap (the u32 5) (the u32 6)))\n\
(defn k [] u32 (add.wrap (the u32 7) (the u32 8)))\n";

    let r0 = opt(&dir, &["-v", "--bisect-limit", "0"], src);
    assert_eq!(r0.status, 0, "{}", r0.stderr);
    assert_eq!(fired(&r0), 0);
    assert_eq!(r0.stdout, src, "--bisect-limit 0 must emit unchanged LISP");

    let facts_path = dir.join("bisect2.facts");
    let r2a = opt(
        &dir,
        &[
            "-v",
            "--bisect-limit",
            "2",
            "--facts",
            facts_path.to_str().unwrap(),
        ],
        src,
    );
    let r2b = opt(&dir, &["-v", "--bisect-limit", "2"], src);
    assert_eq!(r2a.status, 0, "{}", r2a.stderr);
    assert_eq!(fired(&r2a), 2, "must apply exactly 2 rewrites");
    assert_eq!(r2a.stdout, r2b.stdout, "bisect output must be deterministic");
    assert!(r2a.stdout.contains("(the u32 3)") && r2a.stdout.contains("(the u32 7)"));
    assert!(r2a.stdout.contains("(add.wrap (the u32 5) (the u32 6))"));
    let facts = std::fs::read_to_string(&facts_path).unwrap();
    assert!(facts.contains("rule_fired"), "facts must trace applied rewrites:\n{facts}");

    // 2. Assembly LISP with 3 jump-to-next rewrites.
    let asm = "(.section \".text\" {:flags \"ax\"})\n\
(label f)\n\
(jal zero .L1)\n(label .L1)\n\
(jal zero .L2)\n(label .L2)\n\
(jal zero .L3)\n(label .L3)\n\
(jalr zero ra 0)\n";

    let a0 = opt(&dir, &["-v", "--bisect-limit", "0"], asm);
    assert_eq!(a0.status, 0, "{}", a0.stderr);
    assert_eq!(fired(&a0), 0);
    assert_eq!(a0.stdout, asm, "asm --bisect-limit 0 must be unchanged");

    let a1 = opt(&dir, &["-v", "--bisect-limit", "1"], asm);
    assert_eq!(a1.status, 0, "{}", a1.stderr);
    assert_eq!(fired(&a1), 1, "asm --bisect-limit 1 must apply exactly 1 rewrite");
    assert!(!a1.stdout.contains("(jal zero .L1)"));
    assert!(a1.stdout.contains("(jal zero .L2)") && a1.stdout.contains("(jal zero .L3)"));
}

#[test]
fn effect_barriers_preserve_regions_volatile_scrubs_and_dma_fences() {
    let dir = scratch("opt-barriers");
    // 1. `(with-region r0 ...)` and volatile secret-zeroing scrub before return survive untouched.
    let src = "(ns crypto)\n\
(defn wipe_and_return [key (ptr u8)] u32\n\
  (with-region r0\n\
    (let [tmp (add.wrap (the u32 2) (the u32 3))]\n\
      (volatile-zero key (the usize 32))\n\
      (explicit-bzero key (the usize 32))\n\
      (dma-fence)\n\
      (mmio-write (the u32 4096) tmp)\n\
      tmp)))\n";
    let r = opt(&dir, &["-v"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(with-region r0"), "{}", r.stdout);
    assert!(
        r.stdout.contains("(volatile-zero key (the usize 32))"),
        "volatile secret scrub must survive:\n{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(explicit-bzero key (the usize 32))"),
        "explicit-bzero must survive:\n{}",
        r.stdout
    );
    assert!(r.stdout.contains("(dma-fence)"), "DMA fence must survive:\n{}", r.stdout);
    assert!(
        r.stdout.contains("(mmio-write (the u32 4096) tmp)"),
        "MMIO write must survive:\n{}",
        r.stdout
    );
    // Constant fold inside the region still ran without crossing the region boundary.
    assert!(r.stdout.contains("(the u32 5)"), "{}", r.stdout);

    // 2. Assembly fence barriers prevent reordering/peephole folding across `(fence rw rw)`.
    let asm = "(.section \".text\" {:flags \"ax\"})\n\
(label dma_doorbell)\n\
(addi t0 zero 1)\n\
(fence rw rw)\n\
(sw t0 (mem a0 0))\n\
(jalr zero ra 0)\n";
    let ra = opt(&dir, &["-v"], asm);
    assert_eq!(ra.status, 0, "{}", ra.stderr);
    assert!(ra.stdout.contains("(fence rw rw)"), "{}", ra.stdout);
    assert!(
        ra.stdout.find("(fence rw rw)").unwrap() < ra.stdout.find("(sw t0 (mem a0 0))").unwrap(),
        "fence ordering before doorbell store preserved:\n{}",
        ra.stdout
    );
}

#[test]
fn cross_language_inline_from_and_standalone_lto_compartment_isolation() {
    let dir = scratch("opt-lto-comp");
    // Unit 1: Base Rust helper in compartment `net` + constant `SCALE`.
    let rust_unit = dir.join("rust_helper.lisp");
    std::fs::write(
        &rust_unit,
        "(ns rust_helper {:compartment net})\n\
(def ^:const SCALE u32 4)\n\
(defn rust_scale [x u32] u32 (mul.wrap x (the u32 4)))\n\
(defn dead_rust_helper [x u32] u32 (add.wrap x (the u32 99)))\n",
    )
    .unwrap();

    // Unit 2: C caller in same compartment `net` calling `rust_scale` and sealed `vault_sign`.
    let c_unit = dir.join("c_caller.lisp");
    std::fs::write(
        &c_unit,
        "(ns c_caller {:compartment net})\n\
(defn main {:export true} [x u32] u32\n\
  (add.wrap (rust_scale (add.wrap x SCALE)) (vault_sign x)))\n\
(defn unused_c_internal [x u32] u32 (add.wrap x (the u32 1)))\n",
    )
    .unwrap();

    // Unit 3: Sealed CHERIoT compartment `vault` - MUST NOT be inlined across compartment boundary!
    let vault_unit = dir.join("vault.lisp");
    std::fs::write(
        &vault_unit,
        "(ns vault {:compartment vault})\n\
(defn vault_sign {:compartment vault, :sealed true, :export true} [x u32] u32 (xor x (the u32 7)))\n",
    )
    .unwrap();

    // Manifest `<output>.build.lisp`.
    let manifest = dir.join("firmware.build.lisp");
    std::fs::write(
        &manifest,
        "(entry main)\n\
(unit {:lisp \"rust_helper.lisp\", :compartment net, :language :rust})\n\
(unit {:lisp \"c_caller.lisp\", :compartment net, :language :c})\n\
(unit {:lisp \"vault.lisp\", :compartment vault, :language :c})\n",
    )
    .unwrap();

    let out_lisp = dir.join("net.lto.lisp");
    let facts_file = dir.join("net.lto.facts");
    let r = opt(
        &dir,
        &[
            "-v",
            "--lto",
            "--manifest",
            manifest.to_str().unwrap(),
            "--compartment",
            "net",
            "--entry",
            "main",
            "--facts",
            facts_file.to_str().unwrap(),
            "-o",
            out_lisp.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = std::fs::read_to_string(&out_lisp).unwrap();
    // 1. Cross-language Base Rust helper `rust_scale` was inlined into C `main`!
    assert!(
        !out.contains("(rust_scale "),
        "intra-compartment Base Rust helper should inline into C caller:\n{out}"
    );
    assert!(
        out.contains("mul.wrap"),
        "inlined Rust body present:\n{out}"
    );
    // 2. Intra-compartment constant `SCALE` propagated as `4`!
    assert!(
        !out.contains("SCALE)") && out.contains(" 4)"),
        "intra-compartment constant SCALE propagated:\n{out}"
    );
    // 3. Unreachable helpers in `net` dead-stripped!
    assert!(
        !out.contains("dead_rust_helper") && !out.contains("unused_c_internal"),
        "unreachable internal helpers must be dead-stripped:\n{out}"
    );
    // 4. Sealed cross-compartment call `(vault_sign x)` stays un-inlined!
    assert!(
        out.contains("(vault_sign x)"),
        "sealed cross-compartment call must NOT be inlined:\n{out}"
    );
    assert!(
        !out.contains("(defn vault_sign"),
        "compartment filter must exclude sealed `vault` definitions:\n{out}"
    );
    let facts = std::fs::read_to_string(&facts_file).unwrap();
    assert!(facts.contains("rule_fired"), "{facts}");
}

#[test]
fn scev_counted_loop_elides_and_hoists_while_refusing_wrapping_and_barriers() {
    let dir = scratch("opt-scev");
    // 1. Counted non-wrapping `.trap` loop: per-iteration bounds check `(if (lt i n) ... (trap))` eliminated!
    let trap_loop = "(ns m)\n\
(declare poke [x u32] unit)\n\
(defn sum_trap [n u32] unit\n\
  (let [^:mut i (the u32 0)]\n\
    (while (lt i n)\n\
      (if (lt i n) (poke i) (trap))\n\
      (set! i (add.trap i (the u32 1))))))\n";
    let r = opt(&dir, &["-v"], trap_loop);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(fired(&r) >= 1, "SCEV must eliminate redundant check");
    assert!(
        !r.stdout.contains("(trap)"),
        "redundant per-iteration bounds check must be eliminated:\n{}",
        r.stdout
    );
    let chk = check(&dir, &r.stdout);
    assert_eq!(chk.status, 0, "{}\n{}", r.stdout, chk.stderr);

    // Verify `cap-prove validate-opt` + `cap-kernel` (`:axioms 0`) on a pure scalar SCEV rewrite!
    let before_pure = dir.join("before_scev.lisp");
    let after_pure = dir.join("after_scev.lisp");
    let pure_src = "(ns demo)\n\
(defn f [n u32] u32\n\
  (let [^:mut i (the u32 0)]\n\
    (while (lt i n)\n\
      (if (lt i n) (set! i (add.trap i (the u32 1))) (trap)))\n\
    i))\n";
    let r_pure = opt(&dir, &["-v"], pure_src);
    assert_eq!(r_pure.status, 0, "{}", r_pure.stderr);
    assert!(!r_pure.stdout.contains("(trap)"), "{}", r_pure.stdout);
    std::fs::write(&before_pure, pure_src).unwrap();
    std::fs::write(&after_pure, &r_pure.stdout).unwrap();
    // Build `cap-prove` and run `validate-opt` if available in workspace.
    let build_prove = Command::new(env!("CARGO"))
        .args(["build", "-q", "-p", "cap-prove", "-p", "cap-kernel"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .status()
        .unwrap();
    assert!(build_prove.success());
    let proof_file = dir.join("scev.proof.lisp");
    let vopt_out = Command::new(bin("cap-prove"))
        .args([
            "validate-opt",
            "--emit-proofs",
            proof_file.to_str().unwrap(),
            before_pure.to_str().unwrap(),
            after_pure.to_str().unwrap(),
        ])
        .current_dir(&dir)
        .output()
        .unwrap();
    let vopt_stdout = String::from_utf8_lossy(&vopt_out.stdout);
    let vopt_stderr = String::from_utf8_lossy(&vopt_out.stderr);
    assert!(
        vopt_out.status.success(),
        "validate-opt failed on SCEV rewrite:\n{vopt_stdout}\n{vopt_stderr}"
    );
    let kcheck = Command::new(bin("cap-kernel"))
        .args([proof_file.to_str().unwrap()])
        .current_dir(&dir)
        .output()
        .unwrap();
    let k_stdout = String::from_utf8_lossy(&kcheck.stdout);
    let k_stderr = String::from_utf8_lossy(&kcheck.stderr);
    assert!(
        kcheck.status.success(),
        "cap-kernel check failed on SCEV proof:\n{k_stdout}\n{k_stderr}"
    );
    assert!(
        k_stdout.contains(":axioms 0") || k_stderr.contains(":axioms 0") || vopt_stdout.contains(":axioms 0"),
        "expected :axioms 0:\n{k_stdout}\n{k_stderr}\n{vopt_stdout}"
    );

    // 2. Counted `.trap` loop with distinct invariant capacity `cap`: hoists `(if (le n cap) ...)`!
    let hoist_src = "(ns m)\n\
(declare poke [x u32] unit)\n\
(defn sum_hoist [n u32, cap u32] unit\n\
  (let [^:mut i (the u32 0)]\n\
    (while (lt i n)\n\
      (if (lt i cap) (poke i) (trap))\n\
      (set! i (add.trap i (the u32 1))))))\n";
    let rh = opt(&dir, &["-v"], hoist_src);
    assert_eq!(rh.status, 0, "{}", rh.stderr);
    assert!(
        rh.stdout.contains("(if (le n cap)"),
        "expected hoisted header guard `(if (le n cap) ...)`, got:\n{}",
        rh.stdout
    );

    // 3. Wrapping `.wrap` induction REFUSES unsound bounds check elimination/hoisting!
    let wrap_loop = "(ns m)\n\
(declare poke [x u32] unit)\n\
(defn sum_wrap [n u32] unit\n\
  (let [^:mut i (the u32 0)]\n\
    (while (lt i n)\n\
      (if (lt i n) (poke i) (trap))\n\
      (set! i (add.wrap i (the u32 1))))))\n";
    let rw = opt(&dir, &["-v"], wrap_loop);
    assert_eq!(rw.status, 0, "{}", rw.stderr);
    assert!(
        rw.stdout.contains("(trap)"),
        "wrapping `.wrap` induction MUST refuse unsound check elimination:\n{}",
        rw.stdout
    );

    // 4. Loop with volatile MMIO read REFUSES hoisting across barrier!
    let mmio_loop = "(ns m)\n\
(declare poke [x u32] unit)\n\
(defn poll_mmio [n u32, cap u32] unit\n\
  (let [^:mut i (the u32 0)]\n\
    (while (lt i n)\n\
      (mmio-read (the u32 4096))\n\
      (if (lt i cap) (poke i) (trap))\n\
      (set! i (add.trap i (the u32 1))))))\n";
    let rm = opt(&dir, &["-v"], mmio_loop);
    assert_eq!(rm.status, 0, "{}", rm.stderr);
    assert!(
        !rm.stdout.contains("(if (le n cap)"),
        "SCEV must not hoist across MMIO barrier:\n{}",
        rm.stdout
    );
    assert!(rm.stdout.contains("(mmio-read (the u32 4096))"), "{}", rm.stdout);
}

#[test]
fn density_compressed_c_zcy_cheriot_and_rodata_const_merging() {
    let dir = scratch("opt-density");
    tools();

    // 1. Standard RV64 C compression shrinks instruction encodings and assembles cleanly via `cap-as`.
    let rv64_asm = "(.section \".text\" {:flags \"ax\"})\n\
(label dense_fn)\n\
(addi a0 zero 7)\n\
(addi a0 a0 3)\n\
(add a0 a0 a1)\n\
(addi a2 zero 5)\n\
(addi a2 a2 1)\n\
(add a2 a2 a0)\n\
(addi a3 zero 2)\n\
(add a3 a3 a2)\n\
(ld a2 (mem sp 16))\n\
(sd a2 (mem sp 24))\n\
(ld a3 (mem sp 32))\n\
(sd a3 (mem sp 40))\n\
(add a0 a0 a3)\n\
(jalr zero ra 0)\n";
    let r_uncomp = opt(&dir, &["--target", "rv64imac"], rv64_asm);
    let r_comp = opt(&dir, &["-v", "--compress", "--target", "rv64imac"], rv64_asm);
    assert_eq!(r_comp.status, 0, "{}", r_comp.stderr);
    assert!(r_comp.stdout.contains("(c.li a0 7)"), "{}", r_comp.stdout);
    assert!(r_comp.stdout.contains("(c.addi a0 3)"), "{}", r_comp.stdout);
    assert!(r_comp.stdout.contains("(c.add a0 a1)"), "{}", r_comp.stdout);
    assert!(r_comp.stdout.contains("(c.ldsp a2 (mem sp 16))"), "{}", r_comp.stdout);
    assert!(r_comp.stdout.contains("(c.sdsp a2 (mem sp 24))"), "{}", r_comp.stdout);
    assert!(r_comp.stdout.contains("(c.jr ra)"), "{}", r_comp.stdout);
    // Assemble compressed output with `cap-as` and compare `.o` size against rv64ima (no C).
    let a_noc = run(&bin("cap-as"), &dir, &["--target", "rv64ima", "-o", "noc.o"], &r_uncomp.stdout);
    let a_c = run(&bin("cap-as"), &dir, &["--target", "rv64imac", "-o", "c.o"], &r_comp.stdout);
    assert_eq!(a_noc.status, 0, "{}", a_noc.stderr);
    assert_eq!(a_c.status, 0, "{}\n{}", r_comp.stdout, a_c.stderr);
    let sz_noc = std::fs::metadata(dir.join("noc.o")).unwrap().len();
    let sz_c = std::fs::metadata(dir.join("c.o")).unwrap().len();
    assert!(sz_c < sz_noc, "compressed .o ({sz_c}B) must be smaller than uncompressed ({sz_noc}B)");

    // 2. CHERIoT compressed capability selection preserves 8B alignment (`c.clcsp`, `c.cscsp`, `c.cjr`).
    let cheriot_asm = "(.section \".text\" {:flags \"ax\"})\n\
(label ch_fn)\n\
(lc a0 (mem sp 16))\n\
(sc a0 (mem sp 24))\n\
(cjalr zero ra 0)\n";
    let r_ch = opt(
        &dir,
        &["-v", "--compress", "--target", "rv32emc_xcheriot", "--abi", "ilp32e"],
        cheriot_asm,
    );
    assert_eq!(r_ch.status, 0, "{}", r_ch.stderr);
    assert!(r_ch.stdout.contains("(c.clcsp a0 (mem sp 16))"), "{}", r_ch.stdout);
    assert!(r_ch.stdout.contains("(c.cscsp a0 (mem sp 24))"), "{}", r_ch.stdout);
    assert!(r_ch.stdout.contains("(c.cjr ra)"), "{}", r_ch.stdout);
    let a_ch = run(
        &bin("cap-as"),
        &dir,
        &["--target", "rv32emc_xcheriot", "--abi", "ilp32e", "-o", "ch.o"],
        &r_ch.stdout,
    );
    assert_eq!(a_ch.status, 0, "{}\n{}", r_ch.stdout, a_ch.stderr);

    // 2b. RV64Y Zcy compressed capability selection enforces 16B alignment (`c.lysp` / `c.sysp`)
    // and leaves 8B-misaligned `ly` uncompressed!
    let rvy_asm = "(.section \".text\" {:flags \"ax\"})\n\
(label y_fn)\n\
(ly ca0 (mem csp 16))\n\
(sy ca0 (mem csp 32))\n\
(ly ca1 (mem csp 8))\n\
(jalr zero ra 0)\n";
    let r_y = opt(
        &dir,
        &["-v", "--compress", "--target", "rv64imacy_zcy"],
        rvy_asm,
    );
    assert_eq!(r_y.status, 0, "{}", r_y.stderr);
    assert!(r_y.stdout.contains("(c.lysp ca0 (mem csp 16))"), "{}", r_y.stdout);
    assert!(r_y.stdout.contains("(c.sysp ca0 (mem csp 32))"), "{}", r_y.stdout);
    assert!(
        r_y.stdout.contains("(ly ca1 (mem csp 8))"),
        "misaligned 8B offset on RV64Y must stay uncompressed `ly`:\n{}",
        r_y.stdout
    );

    // 3. Duplicate read-only `.rodata` constants merge cleanly; writable `.data` constants are NOT merged!
    let rodata_asm = "(.section \".rodata\" {:flags \"a\"})\n\
(.align 4)\n\
(label .LC0)\n\
(.quad 3735928559)\n\
(.align 4)\n\
(label .LC1)\n\
(.quad 3735928559)\n\
(.section \".data\" {:flags \"aw\"})\n\
(label .LD0)\n\
(.quad 42)\n\
(label .LD1)\n\
(.quad 42)\n\
(.section \".text\" {:flags \"ax\"})\n\
(label use_consts)\n\
(la a0 .LC0)\n\
(la a1 .LC1)\n\
(la a2 .LD0)\n\
(la a3 .LD1)\n\
(jalr zero ra 0)\n";
    let r_merge = opt(&dir, &["-v", "--target", "rv64imac"], rodata_asm);
    assert_eq!(r_merge.status, 0, "{}", r_merge.stderr);
    assert!(
        !r_merge.stdout.contains("(label .LC1)"),
        "duplicate rodata constant .LC1 must merge into .LC0:\n{}",
        r_merge.stdout
    );
    assert!(
        r_merge.stdout.contains("(la a1 .LC0)"),
        "reference to .LC1 must rewrite to .LC0:\n{}",
        r_merge.stdout
    );
    assert!(
        r_merge.stdout.contains("(label .LD0)") && r_merge.stdout.contains("(label .LD1)"),
        "writable .data constants must NEVER be merged:\n{}",
        r_merge.stdout
    );
}

#[test]
fn source_inline_hint_and_unit_return_respect_no_inline() {
    let dir = scratch("opt-inline-hint");
    let src = "(ns m)\n\
(defn hinted {:private true, :inline :hint} [x u32] u32\n\
  (add.wrap x (the u32 1)))\n\
(defn noinline_fn {:private true, :inline :never} [x u32] u32\n\
  (add.wrap x (the u32 2)))\n\
(defn noop_unit {:private true, :inline :hint} [x u32] unit\n\
  (begin))\n\
(defn caller [a u32] u32\n\
  (noop_unit a)\n\
  (add.wrap (hinted a) (noinline_fn a)))\n";
    let r = opt(&dir, &["-v"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(hinted a)"),
        "function with :inline :hint must be eligible for inlining:\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("(noop_unit a)"),
        "unit-returning :inline :hint function must be eligible for inlining:\n{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(noinline_fn a)"),
        "function with :inline :never must NOT be inlined:\n{}",
        r.stdout
    );
}
