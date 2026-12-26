// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

use std::fs;

#[test]
fn integration_cap_policy_routing_and_cli_boundary() {
    for sub in ["policy", "fmt", "lint"] {
        let bin_name = format!("cap-{sub}");
        let (s1, out1, err1) = helpers::run_bin(&bin_name, &["--help"])
            .unwrap_or_else(|| panic!("{bin_name} binary must be built for integration tests"));
        let (s2, out2, err2) = helpers::run_bin("cap", &[sub, "--help"])
            .expect("cap binary must be built for integration tests");
        assert_eq!(s1, 0, "{bin_name}: {err1}");
        assert_eq!(s2, 0, "cap {sub}: {err2}");
        assert_eq!(
            out1, out2,
            "`cap {sub} --help` must route identically to `{bin_name} --help`"
        );
    }
}

#[test]
fn integration_asm_import_to_cap_as_boundary() {
    let dir = helpers::TempDir::new("int-asm");
    let asm_src = dir.write(
        "tiny.s",
        ".text\n.globl tiny\ntiny:\n  addi a0, zero, 42\n  ret\n",
    );
    let lisp_out = dir.path.join("tiny.s.lisp");
    let obj_out = dir.path.join("tiny.o");

    let (s1, _, err1) = helpers::run_bin(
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
    .expect("cap-lang-asm binary must be built");
    assert_eq!(s1, 0, "cap-lang-asm import failed: {err1}");

    let (s2, _, err2) = helpers::run_bin(
        "cap-as",
        &[
            "--target",
            "rv64imac",
            lisp_out.to_str().unwrap(),
            "-o",
            obj_out.to_str().unwrap(),
        ],
    )
    .expect("cap-as binary must be built");
    assert_eq!(s2, 0, "cap-as failed: {err2}");
    assert!(obj_out.is_file() && fs::metadata(&obj_out).unwrap().len() > 0);
}

#[test]
fn integration_facts_dir_handoff_to_cap_query() {
    let dir = helpers::TempDir::new("int-facts");
    let facts_dir = dir.path.join("facts");
    fs::create_dir_all(&facts_dir).unwrap();
    let src = dir.write("u.c", "int add1(int x) { return x + 1; }\n");
    let obj = dir.path.join("u.o");

    let (s1, _, err1) = helpers::run_bin(
        "cap-compat",
        &[
            "gcc",
            "--ignore-temporal",
            "--ignore-spatial",
            "--facts-dir",
            facts_dir.to_str().unwrap(),
            "-c",
            src.to_str().unwrap(),
            "-o",
            obj.to_str().unwrap(),
        ],
    )
    .expect("cap-compat binary must be built");
    assert_eq!(s1, 0, "cap-compat gcc failed: {err1}");

    let fact_file = fs::read_dir(&facts_dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "facts"))
        .expect("expected emitted .facts file");

    let (s2, out2, err2) = helpers::run_bin(
        "cap-query",
        &[
            fact_file.to_str().unwrap(),
            "(select [id tool] {:from compilation})",
        ],
    )
    .expect("cap-query binary must be built");
    assert_eq!(s2, 0, "cap-query failed: {err2}");
    assert!(
        out2.contains("cap-compat-gcc"),
        "unexpected query output: {out2}"
    );
}
