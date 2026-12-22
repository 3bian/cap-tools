// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, expand, lisp};

const C11: [(&str, &str); 9] = [
    ("int x = _Generic(1, int: 2, default: 3);", "_Generic"),
    ("_Static_assert(1, \"s\");", "_Static_assert"),
    ("_Alignas(8) int x;", "_Alignas"),
    ("int x = _Alignof(int);", "_Alignof"),
    ("_Noreturn void f(void);", "_Noreturn"),
    ("_Atomic int x;", "_Atomic"),
    ("_Thread_local int x;", "_Thread_local"),
    (
        "struct s { union { int a; float b; }; int c; };",
        "anonymous",
    ),
    ("char *s = u8\"x\";", "u8"),
];

fn version(std: &str) -> String {
    let flag = format!("-std={std}");
    expand(&[&flag], "__STDC_VERSION__ __STRICT_ANSI__\n")
        .trim()
        .to_string()
}

fn accepts_c11(std: &str) {
    let flag = format!("-std={std}");
    for (source, _) in C11 {
        let r = cc(&[&flag], source);
        assert_eq!(r.status, 0, "-std={std}: {source}\n{}", r.stderr);
    }
}

#[test]
fn c99() {
    assert_eq!(version("c99"), "199901L 1");
    for (source, word) in C11 {
        let r = cc(&["-std=c99"], source);
        assert_eq!(r.codes(), ["X005"], "{source}\n{}", r.stderr);
        assert!(r.stderr.contains(word), "{source}\n{}", r.stderr);
    }
    let r = cc(&["-std=c99"], "typeof(1) x;");
    assert_eq!(r.codes(), ["X006"], "{}", r.stderr);
    assert_eq!(
        expand(&["-std=c99"], "linux unix __linux__\n").trim(),
        "linux unix 1"
    );
}

#[test]
fn gnu99() {
    assert_eq!(version("gnu99"), "199901L __STRICT_ANSI__");
    accepts_c11("gnu99");
    assert_eq!(
        lisp(&["-std=gnu99"], "typeof(1) x;"),
        "(def x (typeof (the int 1)))"
    );
}

#[test]
fn c11() {
    assert_eq!(version("c11"), "201112L 1");
    accepts_c11("c11");
    let r = cc(&["-std=c11"], "typeof(1) x;");
    assert_eq!(r.codes(), ["X006"], "{}", r.stderr);
}

#[test]
fn gnu11() {
    assert_eq!(version("gnu11"), "201112L __STRICT_ANSI__");
    accepts_c11("gnu11");
    assert_eq!(expand(&[], "__STDC_VERSION__ linux\n").trim(), "201112L 1");
    assert_eq!(
        lisp(&["-std=gnu11"], "__typeof__(1) x;"),
        lisp(&[], "typeof(1) x;")
    );
}

#[test]
fn c17() {
    assert_eq!(version("c17"), "201710L 1");
    accepts_c11("c17");
}

#[test]
fn gnu17() {
    assert_eq!(version("gnu17"), "201710L __STRICT_ANSI__");
    accepts_c11("gnu17");
}

#[test]
fn an_unknown_dialect_is_a_usage_error() {
    let r = cc(&["-std=c23"], "");
    assert_eq!(
        (r.status, r.codes()),
        (2, vec!["C002".to_string()]),
        "{}",
        r.stderr
    );
}

#[test]
fn c23_attributes_are_accepted_in_every_dialect() {
    for std in ["c99", "gnu99", "c11", "gnu11", "c17", "gnu17"] {
        let flag = format!("-std={std}");
        assert_eq!(
            lisp(&[&flag], "[[gnu::cold, nodiscard]] int f(void);"),
            "(declare f {:gnu/cold true, :nodiscard true} [] int)"
        );
    }
}
