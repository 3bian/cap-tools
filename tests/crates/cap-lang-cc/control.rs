// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::root;
use crate::typing::{typed, typed_run};

#[test]
fn duffs_device_as_a_golden() {
    let source =
        std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/data/duff.c")).unwrap();
    let golden_path = root().join("tests/crates/cap-lang-cc/data/duff.lisp");
    let r = typed_run(&[], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    if std::env::var("CAP_BLESS").is_ok() {
        std::fs::write(&golden_path, &r.stdout).unwrap();
    }
    let golden = std::fs::read_to_string(&golden_path).unwrap();
    assert_eq!(
        r.stdout, golden,
        "tests/crates/cap-lang-cc/data/duff.lisp differs"
    );
    assert!(golden.contains("(tagbody"), "{golden}");
    assert!(golden.contains("\n(case 7 (go sw.1.c2))\n"), "{golden}");
    assert!(golden.contains("\nsw.1.c2\n"), "{golden}");
    assert!(golden.contains("(go loop.2.top))"), "{golden}");
    assert!(
        golden.contains("(begin (set! (deref to) (deref from)) (set! to (addr-of (index to (the isize 1)))) (set! from (addr-of (index from (the isize 1)))))"),
        "{golden}"
    );
}

fn without_locs(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(" (loc \"") {
        out.push_str(&rest[..at]);
        let end = rest[at..].find(')').unwrap();
        rest = &rest[at + end + 1..];
    }
    out.push_str(rest);
    out
}

#[test]
fn a_switch_with_cases_at_its_top_is_a_cap_switch() {
    let out = without_locs(&typed(
        &[],
        "int f(int x) { int r = 0;\n\
           switch (x) {\n\
           case 1: case 2: r = 10; break;\n\
           case 3: r = 20;\n\
           case 4: r += 1; break;\n\
           case 5 ... 7: r = 5; break;\n\
           default: r = -1;\n\
           }\n\
           return r; }",
    ));
    assert!(out.contains("(switch x"), "{out}");
    assert!(
        out.contains("(case 1 (fallthrough))\n(case 2 (set! r (the i32 10)))"),
        "{out}"
    );
    assert!(
        out.contains("(case 3 (set! r (the i32 20)) (fallthrough))"),
        "{out}"
    );
    assert!(
        out.contains("(case 4 (set! r (add.trap r (the i32 1))))"),
        "{out}"
    );
    assert!(
        out.contains(
            "(case 5 (fallthrough))\n(case 6 (fallthrough))\n(case 7 (set! r (the i32 5)))"
        ),
        "{out}"
    );
    assert!(out.contains("(default (set! r (the i32 -1)))"), "{out}");
    assert!(!out.contains("tagbody"), "{out}");
}

#[test]
fn a_break_inside_a_case_goes_to_the_end_tag() {
    let out = typed(
        &[],
        "int f(int x) { int r = 0; switch (x) { case 1: if (r) break; r = 2; break; } return r; }",
    );
    assert!(out.contains("(tagbody (switch x"), "{out}");
    assert!(out.contains("(if (ne r (the i32 0)) (go end.1))"), "{out}");
    assert!(out.contains(" end.1)"), "{out}");
}

#[test]
fn goto_makes_the_function_flat() {
    let out = typed(
        &[],
        "int g(int n) { int i = 0; again: i++; if (i < n) goto again; return i; }",
    );
    assert!(
        out.contains("(let [^:mut i (the i32 (uninit i32))]\n(tagbody"),
        "{out}"
    );
    assert!(out.contains("\nagain\n"), "{out}");
    assert!(out.contains("(go again)"), "{out}");
    assert!(out.contains("(set! i (the i32 0))"), "{out}");
    let out = typed(
        &[],
        "int g(int n) { { int i = 1; a: n += i; } { int i = 2; b: n += i; } return n; }",
    );
    assert!(
        out.contains("(let [^:mut i (the i32 (uninit i32)), ^:mut i.2 (the i32 (uninit i32))]"),
        "{out}"
    );
    assert!(out.contains("(set! n (add.trap n i.2))"), "{out}");
    let out = typed(&[], "int g(int n) { { int i = 1; n += i; } l: return n; }");
    assert!(out.contains("(let [^:mut i (the i32 1)]"), "{out}");
}

#[test]
fn loops_keep_continue_and_break() {
    let out = typed(
        &[],
        "int f(int n) { int s = 0;\n\
           for (int i = 0; i < n; i++) { if (i == 2) continue; if (i == 5) break; s += i; }\n\
           while (n > 0) { n--; if (n == 3) continue; }\n\
           do { n++; } while (n < 5);\n\
           for (;;) break;\n\
           return s; }",
    );
    assert!(out.contains("(while (lt i n) (tagbody "), "{out}");
    assert!(out.contains("(go next.1)"), "{out}");
    assert!(out.contains("(break)"), "{out}");
    assert!(out.contains("(continue)"), "{out}");
    assert!(
        out.contains("(if (lt n (the i32 5)) (begin) (break)))"),
        "{out}"
    );
    assert!(out.contains("(loop (begin (break)))"), "{out}");
}

#[test]
fn setjmp_and_longjmp_are_covered() {
    let out = typed(
        &[],
        "typedef long jmp_buf[8]; int setjmp(jmp_buf b); void longjmp(jmp_buf b, int v); jmp_buf b; int f(void) { if (setjmp(b)) return 1; longjmp(b, 2); return 0; }",
    );
    assert!(out.contains("(setjmp "), "{out}");
    assert!(out.contains("(longjmp "), "{out}");
}

#[test]
fn variable_length_arrays_are_covered() {
    for source in [
        "void f(int n) { int a[n]; a[0] = 1; }",
        "void f(void) { const int n = 4; int a[n]; a[0] = 1; }",
        "int k = 3; void f(void) { int a[k + 1]; a[0] = 1; }",
    ] {
        let out = typed(&[], source);
        assert!(out.contains("(vla-alloc "), "{source}: {out}");
    }
    let out = typed(
        &[],
        "enum { N = 4 }; void f(void) { int a[N]; int b[sizeof(int) * 2]; int c[N + 1 - 1]; a[0] = b[0] = c[0] = 1; }",
    );
    assert!(out.contains("(uninit (array i32 4))"), "{out}");
    assert!(out.contains("(uninit (array i32 8))"), "{out}");
}

#[test]
fn long_double_and_complex_are_covered() {
    for (source, want) in [
        ("long double x;", "f128"),
        ("double f(long double x) { return 1.0; }", "f128"),
        ("_Complex double z;", "(complex f64)"),
        ("float _Complex z;", "(complex f32)"),
    ] {
        let out = typed(&[], source);
        assert!(out.contains(want), "{source}: {out}");
    }
}

#[test]
fn x005_names_the_c_line() {
    let r = typed_run(
        &[],
        "int a;\n\nint f(int n) {\n  int x = 1;\n  return g(x);\n}\n",
    );
    assert_eq!(r.codes(), vec!["X005"], "{}", r.stderr);
    assert!(r.stderr.contains("<stdin>:5:"), "{}", r.stderr);
}

#[test]
fn a_break_before_more_statements_is_kept() {
    let out = without_locs(&typed(
        &[],
        "int f(int x) { int r = 0; switch (x) { case 1: r = 1; break; r = 2; case 2: r = 3; } return r; }",
    ));
    assert!(
        out.contains("(case 1 (set! r (the i32 1)) (go end.1) (set! r (the i32 2)) (fallthrough))"),
        "{out}"
    );
    assert!(out.contains(" end.1)"), "{out}");
}

#[test]
fn a_flat_switch_goes_to_its_default() {
    let out = without_locs(&typed(
        &[],
        "int f(int x, int n) { int r = 0; switch (x) { default: r = 9; while (n--) { case 1: r++; } } return r; }",
    ));
    assert!(
        out.contains("(case 1 (go sw.1.c1))\n(default (go sw.1.default)))"),
        "{out}"
    );
    assert!(out.contains("\nsw.1.default\n"), "{out}");
}

#[test]
fn jumps_out_of_structured_parts_of_flat_functions() {
    let out = without_locs(&typed(
        &[],
        "int f(int n, int a, int b) { while (n) { if (a) break; retry: n--; if (b) goto retry; } return n; }",
    ));
    assert!(
        out.contains("(if (ne a (the i32 0)) (go loop.3.end))"),
        "{out}"
    );
    let out = without_locs(&typed(
        &[],
        "int f(int n, int a, int b) { while (n) { if (a) continue; retry: n--; if (b) goto retry; } return n; }",
    ));
    assert!(
        out.contains("(if (ne a (the i32 0)) (go loop.2.next))"),
        "{out}"
    );
    let out = without_locs(&typed(
        &[],
        "int f(int x, int n) { int r = 0; switch (x) { if (n) break; case 1: while (n--) { case 2: r++; } } return r; }",
    ));
    assert!(
        out.contains("(if (ne n (the i32 0)) (go sw.1.end))"),
        "{out}"
    );
    let out = without_locs(&typed(
        &[],
        "int f(int x, int n) { int r = 0; while (n) { l: n--; switch (x) { case 1: continue; default: r++; } } return r; }",
    ));
    assert!(out.contains("(case 1 (go loop.2.next))"), "{out}");
}
