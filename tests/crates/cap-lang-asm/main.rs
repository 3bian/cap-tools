// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::io::Write;
use std::process::{Command, Stdio};

fn run_asm(args: &[&str], stdin_data: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_cap-lang-asm"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin_data.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

#[test]
fn gnu_assembly_imports_to_cap_lisp_and_exports_back() {
    let gnu = ".text\n.globl add1\nadd1:\n  addi a0, a0, 1\n  ret\n";
    let (code, lisp, err) = run_asm(&["import", "--module", "add1_asm"], gnu);
    assert_eq!(code, 0, "{err}");
    assert!(lisp.contains("(ns add1_asm {:language :asm})"), "{lisp}");
    assert!(lisp.contains("(.text)"), "{lisp}");
    assert!(lisp.contains("(addi a0 a0 1)"), "{lisp}");

    let (code2, back, err2) = run_asm(&["export"], &lisp);
    assert_eq!(code2, 0, "{err2}");
    assert!(back.contains(".text"), "{back}");
    assert!(back.contains("add1:"), "{back}");
    assert!(back.contains("addi a0, a0, 1"), "{back}");
}
