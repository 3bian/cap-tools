// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cap_lisp;

fn module(body: &str) -> String {
    format!("(ns control_test)\n{body}\n")
}

#[test]
fn complete_control_and_pattern_forms_check() {
    let src = "(defn f [x i32] i32\n\
                 (begin\n\
                   (defer unit)\n\
                   (if-consteval true 1 2)\n\
                   (match x)))";
    let r = cap_lisp(&["check"], &module(src));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn setjmp_and_longjmp_check() {
    let src = "(defn f [buf (ptr (jmp-buf))] i32\n\
                 (if (eq (setjmp buf) 0)\n\
                   (longjmp buf 1)\n\
                   (the i32 42)))";
    let r = cap_lisp(&["check"], &module(src));
    assert_eq!(r.status, 0, "{}", r.stderr);
}
