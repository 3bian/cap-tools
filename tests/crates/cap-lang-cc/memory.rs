// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, scratch};

fn many_functions(bytes: usize) -> String {
    let mut s = String::from(
        "typedef struct node { int value; struct node *next; } node;\n#define TWICE(x) ((x) + (x))\n",
    );
    let mut i = 0;
    while s.len() < bytes {
        s.push_str(&format!(
            "static int f{i}(node *n, int k) {{\n  int s = 0;\n  while (n) {{ s += TWICE(n->value) * k; n = n->next; }}\n  return s > {i} ? s : -s;\n}}\n"
        ));
        i += 1;
    }
    s
}

fn one_function(bytes: usize) -> String {
    let mut s = String::from("int f(int a) {\n");
    let mut i = 0;
    while s.len() < bytes {
        s.push_str(&format!("  a = a * {i} + (a >> 3);\n"));
        i += 1;
    }
    s.push_str("  return a;\n}\n");
    s
}

fn pages(name: &str, source: &str) -> usize {
    let dir = scratch(name);
    let input = dir.join("input.c");
    std::fs::write(&input, source).unwrap();
    let output = dir.join("output.lisp");
    let r = cc(
        &[
            "-v",
            "-o",
            output.to_str().unwrap(),
            input.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let line = r.stderr.lines().next().unwrap_or("");
    line.strip_prefix("cap-lang-cc parse: at most ")
        .and_then(|l| l.strip_suffix(" pages in use"))
        .unwrap_or_else(|| panic!("{line}"))
        .parse()
        .unwrap()
}

const BOUND: usize = 64 * 16;

#[test]
fn peak_pages_do_not_grow_with_the_input() {
    let small = pages("small", &many_functions(100_000));
    let large = pages("large", &many_functions(1_000_000));
    assert!(small <= BOUND, "{small}");
    assert_eq!(small, large);
}

#[test]
fn a_long_function_body_is_not_held_whole() {
    let small = pages("short-body", &one_function(10_000));
    let large = pages("long-body", &one_function(1_000_000));
    assert!(large <= BOUND, "{large}");
    assert_eq!(small, large);
}

#[test]
#[ignore]
fn fifty_megabytes_stay_within_the_rings() {
    let small = pages("small-50", &many_functions(100_000));
    let large = pages("fifty", &many_functions(50_000_000));
    assert!(large <= BOUND, "{large}");
    assert_eq!(small, large);
}

#[test]
fn without_v_nothing_is_said() {
    let r = cc(&[], "int x;\n");
    assert_eq!((r.status, r.stderr.as_str()), (0, ""));
}
