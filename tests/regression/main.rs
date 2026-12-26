// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

#[test]
fn regression_struct_aligned_field_and_gnu_elvis_const_eval() {
    let dir = helpers::TempDir::new("reg-elvis-aligned");
    let src = dir.write(
        "reg.c",
        "struct s { int a; int b __attribute__((aligned(16))); };\n\
         enum { K = (0 ?: 7), SZ = sizeof(struct s) };\n\
         int check(void) { return K + SZ; }\n",
    );
    let out = dir.path.join("reg.lisp");
    let (status, _, stderr) = helpers::run_bin(
        "cap-lang-cc",
        &[
            "import",
            "--target",
            "rv64imacy",
            "--environment",
            "freestanding",
            src.to_str().unwrap(),
            "-o",
            out.to_str().unwrap(),
        ],
    )
    .expect("cap-lang-cc must be built");
    assert_eq!(
        status, 0,
        "struct aligned field + elvis const-eval regressed: {stderr}"
    );
}

#[test]
fn regression_purecap_rv64y_16_byte_stack_slot_alignment() {
    let dir = helpers::TempDir::new("reg-y-stack");
    let src = dir.write(
        "y_stack.c",
        "int use_ptr(int *p) { int x = *p; int *q = &x; return *q; }\n",
    );
    let obj = dir.path.join("y_stack.o");
    let (status, _, stderr) = helpers::run_bin(
        "cap-compat",
        &[
            "gcc",
            "-march=rv64imafdcy_zicsr_zifencei",
            "-mabi=l64pc128d",
            "--ignore-temporal",
            "--ignore-spatial",
            "-c",
            src.to_str().unwrap(),
            "-o",
            obj.to_str().unwrap(),
        ],
    )
    .expect("cap-compat must be built");
    assert_eq!(status, 0, "purecap RV64Y compilation regressed: {stderr}");
}

#[test]
fn regression_cap_color_before_help_exits_zero() {
    let (status, stdout, stderr) = helpers::run_bin("cap", &["--color", "always", "--help"])
        .expect("cap binary must be built");
    assert_eq!(status, 0, "cap --color always --help regressed: {stderr}");
    assert!(
        stdout.contains("cap"),
        "expected help output, got: {stdout}"
    );
}

#[test]
fn regression_cap_lang_asm_normalizes_numeric_byte_directives() {
    let dir = helpers::TempDir::new("reg-4byte");
    let asm_src = dir.write(
        "t.s",
        ".text\n1:\n  .2byte 0x1234\n  .4byte 1b - .\n  .8byte 0x1122334455667788\n",
    );
    let lisp_out = dir.path.join("t.s.lisp");
    let obj_out = dir.path.join("t.o");

    let (s1, _, e1) = helpers::run_bin(
        "cap-lang-asm",
        &[
            "import",
            "--target",
            "rv64imac",
            asm_src.to_str().unwrap(),
            "-o",
            lisp_out.to_str().unwrap(),
        ],
    )
    .expect("cap-lang-asm must be built");
    assert_eq!(s1, 0, "cap-lang-asm import failed: {e1}");

    let (s2, _, e2) = helpers::run_bin(
        "cap-as",
        &[
            "--target",
            "rv64imac",
            lisp_out.to_str().unwrap(),
            "-o",
            obj_out.to_str().unwrap(),
        ],
    )
    .expect("cap-as must be built");
    assert_eq!(
        s2, 0,
        "cap-as failed on imported .2byte/.4byte/.8byte: {e2}"
    );
}
