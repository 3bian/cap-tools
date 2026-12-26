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
