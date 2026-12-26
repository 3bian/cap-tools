// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    let r = cc(&["--language", "c++", "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn exported(lisp: &str) -> String {
    let r = cc(&["export"], lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

fn round_trips(source: &str) -> String {
    let first = import(source);
    let out = exported(&first);
    let second = import(&out);
    assert_eq!(
        crate::export::normal(&second),
        crate::export::normal(&first),
        "{out}"
    );
    out
}

fn has(text: &str, want: &str) {
    assert!(text.contains(want), "missing {want:?} in\n{text}");
}

#[test]
fn a_const_auto_local_reimports() {
    let lisp = import("int g; int f() { const auto t = &g; const auto *u = &g; return *t + *u; }");
    has(&lisp, ":cpp/const [0]} t (the (ptr i32)");
    has(&lisp, ":cpp/const [1]} u (the (ptr i32)");
}

#[test]
fn an_assignment_through_operator_brackets_exports_as_one() {
    let out = round_trips(
        "struct V { int a[4]; int &operator[](int i) { return a[i & 3]; } };\n\
         int f() { V v; v[0] = 1; v[1] += 2; return v[1]; }",
    );
    has(&out, "(v[0] = 1);");
    has(&out, "(v[1] += 2);");
}

#[test]
fn a_self_recursive_function_is_proven() {
    let r = cc(
        &["--language", "c++", "import"],
        "int get(int &p, int k) { if (k == 0) return p; return get(p, k - 1); }\n\
         int f() { int x = 3; return get(x, 2); }",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(unsafe ") && r.stderr.trim().is_empty(),
        "{}\n{}",
        r.stderr,
        r.stdout
    );
}

#[test]
fn const_members_and_pointer_results_take_the_const_twin() {
    let lisp = import(
        "struct S { int v; int get() { return v + 1; } int get() const { return v; } };\n\
         struct W { const S cs; S s; const S *cp; };\n\
         S gs0; const S gs = gs0;\n\
         const S *mk() { return &gs; }\n\
         int f(W &w) { return w.cs.get() + w.s.get() + w.cp->get() + mk()->get(); }",
    );
    has(&lisp, "(cxx/_ZNK1S3getEv (addr-of (field (deref w) cs)))");
    has(&lisp, "(cxx/_ZN1S3getEv (borrow (field (deref w) s)))");
    has(&lisp, "(cxx/_ZNK1S3getEv (field (deref w) cp))");
    has(&lisp, "(cxx/_ZNK1S3getEv (cxx/_Z2mkv))");
}

#[test]
fn a_construction_in_a_generic_body_exports_in_place() {
    let out = round_trips(
        "template <typename T> struct S { T v; S(T x) : v(x) {} T get() const { return v; } };\n\
         struct Q { int v; Q() : v(1) {} };\n\
         template <typename U> U f(U x) { S<int> s(3); Q q; return s.get() + q.v + x; }\n\
         int g() { return f(2L) + f(1); }",
    );
    has(&out, "S<int> s(3);");
    has(&out, "Q q;");
}

#[test]
fn a_static_local_follows_its_string_and_keeps_const() {
    let out = round_trips("int f() { static const char *t = \"yo\"; return t[0]; }");
    has(&out, "static char const *__cap_static_1 = \"yo\";");
}

#[test]
fn an_abbreviated_function_template_round_trips() {
    let out = round_trips(
        "struct R { int s; int start() const { return s; } int size() const { return 4; } };\n\
         int first(auto &&r) { return r.start(); }\n\
         int both(const auto &a, auto &b) { return a.start() + b.size(); }\n\
         int f() { R r; r.s = 3; R q; q.s = 1; return first(r) + both(r, q); }",
    );
    has(&out, "int first(auto && r) {");
    has(&out, "int both(auto const& a, auto & b) {");
}

#[test]
fn written_parameters_before_auto_take_defaults_and_explicit_values() {
    let out = round_trips(
        "struct R { int s; int start() const { return s; } int size() const { return 4; } };\n\
         template <typename T = int, int K = 2, bool P = true>\n\
         T build(int start, int size) { return (T)(start + size * K); }\n\
         template <typename T = int, int K = 2, bool P = true>\n\
         T build(auto &&range) { return build<T, K, P>(range.start(), range.size()); }\n\
         int f() { R r; r.s = 3; return build<int, 3>(r) + build(r); }",
    );
    has(
        &out,
        "template <typename T = int, int K = 2, bool P = true>\nT build(auto && range) {",
    );
    has(&out, "build<T, K, P>(");
    has(&out, "build<int, 3>(r)");
}
