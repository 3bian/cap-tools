// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

use std::fs;

#[test]
fn e2e_c_source_through_full_lisp_pipeline_to_linked_elf() {
    let dir = helpers::TempDir::new("e2e-c-elf");
    let c_src = dir.write(
        "prog.c",
        "int compute(int a, int b) { return (a + b) * 2; }\n\
         int _start(void) { return compute(10, 11); }\n",
    );
    let lisp_file = dir.path.join("prog.lisp");
    let checked_file = dir.path.join("prog.checked.lisp");
    let lowered_file = dir.path.join("prog.lowered.lisp");
    let asm_lisp = dir.path.join("prog.s.lisp");
    let obj_file = dir.path.join("prog.o");
    let elf_file = dir.path.join("prog.elf");

    let (s1, _, e1) = helpers::run_bin(
        "cap-lang-cc",
        &[
            "import",
            "--target",
            "rv64imac",
            "--environment",
            "freestanding",
            c_src.to_str().unwrap(),
            "-o",
            lisp_file.to_str().unwrap(),
        ],
    )
    .expect("cap-lang-cc must be built");
    assert_eq!(s1, 0, "cap-lang-cc import failed: {e1}");

    let (sc, _, ec) = helpers::run_bin(
        "cap-lisp",
        &[
            "check",
            "--target",
            "rv64imac",
            "--environment",
            "freestanding",
            lisp_file.to_str().unwrap(),
            "-o",
            checked_file.to_str().unwrap(),
        ],
    )
    .expect("cap-lisp must be built");
    assert_eq!(sc, 0, "cap-lisp check failed: {ec}");

    let (sl, _, el) = helpers::run_bin(
        "cap-lisp",
        &[
            "lower",
            "--target",
            "rv64imac",
            "--environment",
            "freestanding",
            checked_file.to_str().unwrap(),
            "-o",
            lowered_file.to_str().unwrap(),
        ],
    )
    .expect("cap-lisp must be built");
    assert_eq!(sl, 0, "cap-lisp lower failed: {el}");

    let (s2, _, e2) = helpers::run_bin(
        "cap-lisp",
        &[
            "emit",
            "--target",
            "rv64imac",
            "--environment",
            "freestanding",
            lowered_file.to_str().unwrap(),
            "-o",
            asm_lisp.to_str().unwrap(),
        ],
    )
    .expect("cap-lisp must be built");
    assert_eq!(s2, 0, "cap-lisp emit failed: {e2}");

    let (s3, _, e3) = helpers::run_bin(
        "cap-as",
        &[
            "--target",
            "rv64imac",
            asm_lisp.to_str().unwrap(),
            "-o",
            obj_file.to_str().unwrap(),
        ],
    )
    .expect("cap-as must be built");
    assert_eq!(s3, 0, "cap-as failed: {e3}");

    let (s4, _, e4) = helpers::run_bin(
        "cap-ld",
        &[
            "--entry",
            "_start",
            obj_file.to_str().unwrap(),
            "-o",
            elf_file.to_str().unwrap(),
        ],
    )
    .expect("cap-ld must be built");
    assert_eq!(s4, 0, "cap-ld failed: {e4}");
    let bytes = fs::read(&elf_file).unwrap();
    assert!(
        bytes.starts_with(b"\x7fELF"),
        "linked output must be a valid ELF binary"
    );
}

#[test]
fn e2e_prove_then_standalone_cap_kernel_recheck() {
    let dir = helpers::TempDir::new("e2e-prove-kernel");
    let src = dir.write(
        "add.lisp",
        "(ns e2e-add {:stage :checked})\n\
         (defn inc {:total true, :pre [(>= x 0) (<= x 100)], :post [(>= result x) (<= result 101)]} [x i32] i32\n\
           (add.trap x 1))\n",
    );
    let cert = dir.path.join("add.proof.lisp");
    let (s1, out1, e1) = helpers::run_bin(
        "cap-prove",
        &[
            "prove",
            "--emit-proofs",
            cert.to_str().unwrap(),
            src.to_str().unwrap(),
        ],
    )
    .expect("cap-prove must be built");
    assert_eq!(s1, 0, "cap-prove failed:\n{out1}\n{e1}");
    assert!(
        cert.is_file(),
        "cap-prove must emit .proof.lisp certificate"
    );

    let (s2, out2, e2) = helpers::run_bin("cap-kernel", &[cert.to_str().unwrap()])
        .expect("cap-kernel must be built");
    assert_eq!(
        s2, 0,
        "standalone cap-kernel must re-check emitted certificate:\n{out2}\n{e2}"
    );
    assert!(
        out2.contains("(kernel-ok"),
        "unexpected kernel output: {out2}"
    );
}
