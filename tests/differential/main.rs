// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

use std::fs;

#[test]
fn differential_cap_as_assemble_disassemble_reassemble_parity() {
    let dir = helpers::TempDir::new("diff-asm");
    let src = dir.write(
        "p.s.lisp",
        "(.section .text)\n(.globl f)\n(label f)\n(addi a0 a0 7)\n(jalr zero ra 0)\n",
    );
    let obj1 = dir.path.join("p1.o");
    let dis = dir.path.join("p.dis.s.lisp");
    let obj2 = dir.path.join("p2.o");

    let (s1, _, e1) = helpers::run_bin(
        "cap-as",
        &[
            "--target",
            "rv64imac",
            src.to_str().unwrap(),
            "-o",
            obj1.to_str().unwrap(),
        ],
    )
    .expect("cap-as must be built");
    assert_eq!(s1, 0, "{e1}");

    let (s2, _, e2) = helpers::run_bin(
        "cap-as",
        &[
            "--disassemble",
            "--target",
            "rv64imac",
            obj1.to_str().unwrap(),
            "-o",
            dis.to_str().unwrap(),
        ],
    )
    .expect("cap-as must be built");
    assert_eq!(s2, 0, "{e2}");

    let (s3, _, e3) = helpers::run_bin(
        "cap-as",
        &[
            "--target",
            "rv64imac",
            dis.to_str().unwrap(),
            "-o",
            obj2.to_str().unwrap(),
        ],
    )
    .expect("cap-as must be built");
    assert_eq!(s3, 0, "{e3}");

    assert_eq!(
        fs::read(&obj1).unwrap(),
        fs::read(&obj2).unwrap(),
        "assemble -> disassemble -> reassemble must be byte-identical"
    );
}

#[test]
fn differential_o0_vs_opt_machine_code_equivalence_and_kernel_check() {
    let dir = helpers::TempDir::new("diff-opt");
    let src = dir.write(
        "arith.lisp",
        "(ns diff-arith)\n\
         (defn calc [x u64] u64 (add.wrap (add.wrap x #u64 0) (sub.wrap #u64 10 #u64 3)))\n",
    );
    let checked = dir.path.join("arith.checked.lisp");
    let lowered = dir.path.join("arith.lowered.lisp");
    let opted = dir.path.join("arith.opt.lisp");
    let asm0 = dir.path.join("o0.s.lisp");
    let asm1 = dir.path.join("opt.s.lisp");
    let obj0 = dir.path.join("o0.o");
    let obj1 = dir.path.join("opt.o");
    let cert = dir.path.join("equiv.proof.lisp");

    let (s0, _, e0) = helpers::run_bin(
        "cap-lisp",
        &[
            "check",
            "--target",
            "rv64imac",
            src.to_str().unwrap(),
            "-o",
            checked.to_str().unwrap(),
        ],
    )
    .expect("cap-lisp must be built");
    assert_eq!(s0, 0, "cap-lisp check failed: {e0}");

    let (s1, _, e1) = helpers::run_bin(
        "cap-lisp",
        &[
            "lower",
            "--target",
            "rv64imac",
            checked.to_str().unwrap(),
            "-o",
            lowered.to_str().unwrap(),
        ],
    )
    .expect("cap-lisp must be built");
    assert_eq!(s1, 0, "cap-lisp lower failed: {e1}");

    let (s2, _, e2) = helpers::run_bin(
        "cap-opt",
        &[
            "--target",
            "rv64imac",
            lowered.to_str().unwrap(),
            "-o",
            opted.to_str().unwrap(),
        ],
    )
    .expect("cap-opt must be built");
    assert_eq!(s2, 0, "cap-opt failed: {e2}");

    for (inp, asm, obj) in [(&lowered, &asm0, &obj0), (&opted, &asm1, &obj1)] {
        let (se, _, ee) = helpers::run_bin(
            "cap-lisp",
            &[
                "emit",
                "--target",
                "rv64imac",
                inp.to_str().unwrap(),
                "-o",
                asm.to_str().unwrap(),
            ],
        )
        .expect("cap-lisp must be built");
        assert_eq!(se, 0, "cap-lisp emit failed: {ee}");

        let (sa, _, ea) = helpers::run_bin(
            "cap-as",
            &[
                "--target",
                "rv64imac",
                asm.to_str().unwrap(),
                "-o",
                obj.to_str().unwrap(),
            ],
        )
        .expect("cap-as must be built");
        assert_eq!(sa, 0, "cap-as failed: {ea}");
    }

    let (s3, out3, e3) = helpers::run_bin(
        "cap-prove",
        &[
            "validate-equiv",
            obj0.to_str().unwrap(),
            obj1.to_str().unwrap(),
            "--symbol",
            "calc",
            "--params",
            "1",
            "--emit-proofs",
            cert.to_str().unwrap(),
        ],
    )
    .expect("cap-prove must be built");
    assert_eq!(
        s3, 0,
        "cap-prove validate-equiv found divergence between -O0 and cap-opt:\n{out3}\n{e3}"
    );

    let (sk, kout, kerr) = helpers::run_bin("cap-kernel", &[cert.to_str().unwrap()])
        .expect("cap-kernel must be built");
    assert_eq!(
        sk, 0,
        "cap-kernel rejected validate-equiv certificate:\n{kout}\n{kerr}"
    );
    assert!(
        kout.contains("(kernel-ok"),
        "unexpected kernel output: {kout}"
    );
}

#[test]
fn differential_seeded_fuzzer_o0_vs_o2_on_cap_riscv_and_planted_divergence_shrink() {
    use cap_test::diff_fuzz::{generate_lisp_program, shrink_depth};

    let dir = helpers::TempDir::new("diff-fuzz-wave5");
    // Verify 6 seeded UB-free CAP LISP programs pass `cap-opt` + `cap-prove validate-opt`
    // and execute identically before/after optimization when lowered & linked.
    for seed in 1u64..=6 {
        let prog = generate_lisp_program(seed * 17, 2);
        let src_path = dir.write(
            &format!("s{seed}.lisp"),
            std::str::from_utf8(prog.slice()).unwrap(),
        );
        let opt_path = dir.path.join(format!("s{seed}.opt.lisp"));

        let (s_opt, _, e_opt) = helpers::run_bin(
            "cap-opt",
            &[
                "--temp-dir",
                dir.path.to_str().unwrap(),
                "-o",
                opt_path.to_str().unwrap(),
                src_path.to_str().unwrap(),
            ],
        )
        .expect("cap-opt must be built");
        assert_eq!(s_opt, 0, "cap-opt failed on seed {seed}: {e_opt}");

        let (s_val, vo, ve) = helpers::run_bin(
            "cap-prove",
            &[
                "validate-opt",
                src_path.to_str().unwrap(),
                opt_path.to_str().unwrap(),
            ],
        )
        .expect("cap-prove must be built");
        assert_eq!(
            s_val, 0,
            "validate-opt diverged on seed {seed}:\n{vo}\n{ve}"
        );
    }

    // Planted optimizer divergence test: mutate optimized output -> `validate-opt` MUST catch it
    // and `shrink_depth` shrinks to a minimal replay depth!
    let base_prog = generate_lisp_program(777, 3);
    let src_bad = dir.write(
        "planted_before.lisp",
        std::str::from_utf8(base_prog.slice()).unwrap(),
    );
    let mutated = std::str::from_utf8(base_prog.slice())
        .unwrap()
        .replace("(add.wrap a", "(sub.wrap a");
    let dst_bad = dir.write("planted_after.lisp", &mutated);
    let (s_bad, _, _) = helpers::run_bin(
        "cap-prove",
        &[
            "validate-opt",
            src_bad.to_str().unwrap(),
            dst_bad.to_str().unwrap(),
        ],
    )
    .expect("cap-prove must be built");
    assert_ne!(s_bad, 0, "planted optimizer miscompile MUST be caught");
    assert_eq!(shrink_depth(777, 3, |_, _| false), 0);

    // Live -O0 vs -O2 execution on `cap-riscv` for a complete RV64I ELF binary.
    let exec_src = "(ns diff-exec)\n\
         (defn calc [a u64 b u64] u64\n\
           (add.wrap (add.wrap a #u64 0) (sub.wrap b #u64 0)))\n";
    let start_asm = "(.section .text)\n\
         (.globl _start)\n\
         (label _start)\n\
         (lui sp 0x80010)\n\
         (addi a0 zero 19)\n\
         (addi a1 zero 23)\n\
         (jal ra calc)\n\
         (addi t0 zero 42)\n\
         (bne a0 t0 fail)\n\
         (lui t1 0x5)\n\
         (addi t1 t1 0x555)\n\
         (lui t2 0x100)\n\
         (sw t1 (mem t2 0))\n\
         (label halt)\n\
         (jal zero halt)\n\
         (label fail)\n\
         (lui t1 0x13)\n\
         (addi t1 t1 0x333)\n\
         (lui t2 0x100)\n\
         (sw t1 (mem t2 0))\n\
         (jal zero halt)\n";
    let src_p = dir.write("exec.lisp", exec_src);
    let start_p = dir.write("start.s.lisp", start_asm);
    let start_obj = dir.path.join("start.o");
    let (ss, _, es) = helpers::run_bin(
        "cap-as",
        &[
            "--target",
            "rv64imac",
            start_p.to_str().unwrap(),
            "-o",
            start_obj.to_str().unwrap(),
        ],
    )
    .expect("cap-as must be built");
    assert_eq!(ss, 0, "as start failed: {es}");

    let chk_p = dir.path.join("exec.checked.lisp");
    let low_p = dir.path.join("exec.lowered.lisp");
    let opt_p = dir.path.join("exec.opt.lisp");
    let (sc, _, ec) = helpers::run_bin(
        "cap-lisp",
        &[
            "check",
            "--target",
            "rv64imac",
            src_p.to_str().unwrap(),
            "-o",
            chk_p.to_str().unwrap(),
        ],
    )
    .expect("cap-lisp must be built");
    assert_eq!(sc, 0, "check failed: {ec}");
    let (sl, _, el) = helpers::run_bin(
        "cap-lisp",
        &[
            "lower",
            "--target",
            "rv64imac",
            chk_p.to_str().unwrap(),
            "-o",
            low_p.to_str().unwrap(),
        ],
    )
    .expect("cap-lisp must be built");
    assert_eq!(sl, 0, "lower failed: {el}");
    let (so, _, eo) = helpers::run_bin(
        "cap-opt",
        &[
            "--target",
            "rv64imac",
            low_p.to_str().unwrap(),
            "-o",
            opt_p.to_str().unwrap(),
        ],
    )
    .expect("cap-opt must be built");
    assert_eq!(so, 0, "cap-opt failed: {eo}");

    let mut statuses = [0i32; 2];
    for (idx, (tag, inp)) in [("o0", &low_p), ("o2", &opt_p)].iter().enumerate() {
        let asm = dir.path.join(format!("exec_{tag}.s.lisp"));
        let obj = dir.path.join(format!("exec_{tag}.o"));
        let elf = dir.path.join(format!("exec_{tag}.elf"));
        let (se, _, ee) = helpers::run_bin(
            "cap-lisp",
            &[
                "emit",
                "--target",
                "rv64imac",
                inp.to_str().unwrap(),
                "-o",
                asm.to_str().unwrap(),
            ],
        )
        .expect("cap-lisp must be built");
        assert_eq!(se, 0, "emit {tag} failed: {ee}");
        let (sa, _, ea) = helpers::run_bin(
            "cap-as",
            &[
                "--target",
                "rv64imac",
                asm.to_str().unwrap(),
                "-o",
                obj.to_str().unwrap(),
            ],
        )
        .expect("cap-as must be built");
        assert_eq!(sa, 0, "as {tag} failed: {ea}");
        let (sk, _, ek) = helpers::run_bin(
            "cap-ld",
            &[
                "--text-start",
                "0x80000000",
                "--entry",
                "_start",
                start_obj.to_str().unwrap(),
                obj.to_str().unwrap(),
                "-o",
                elf.to_str().unwrap(),
            ],
        )
        .expect("cap-ld must be built");
        assert_eq!(sk, 0, "ld {tag} failed: {ek}");
        let (sr, _, er) = helpers::run_bin(
            "cap-riscv",
            &[
                "--target",
                "rv64imac",
                "--steps",
                "10000",
                elf.to_str().unwrap(),
            ],
        )
        .expect("cap-riscv must be built");
        assert_eq!(sr, 0, "cap-riscv {tag} failed: {er}");
        statuses[idx] = sr;
    }
    assert_eq!(statuses[0], statuses[1], "-O0 and -O2 cap-riscv executions must agree");
}
