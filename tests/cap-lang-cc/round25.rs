// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn parsed(source: &str) -> String {
    let r = cc(&["--language", "c++", "parse"], source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
    r.stdout
}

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
fn inline_is_kept_on_a_function() {
    let source = "inline int g(int x) { return x; }\n\
                  static inline int h(int x) { return x; }\n\
                  int f() { return g(1) + h(2); }";
    has(&import(source), "{:cpp/inline true, :cpp/name \"g\"}");
    let out = round_trips(source);
    has(&out, "inline int g(int x)");
    has(&out, "static inline int h(int x)");
}

#[test]
fn a_call_given_defaults_is_marked_and_comes_back_as_written() {
    let source = "struct S {\n\
                    int v;\n\
                    S(int x = 5) : v(x) {}\n\
                    int put(int x, int y = 2) { return v + x + y; }\n\
                  };\n\
                  int g(int c, bool bias = true) { return c + bias; }\n\
                  int f() { S a; S b(3); return a.put(1) + b.put(1, 4) + g(1); }";
    let lisp = import(source);
    has(&lisp, "^{:cpp/defaults 1} (cxx/_Z1gib (the i32 1) true)");
    has(&lisp, "^{:cpp/defaults 1} (cxx/_ZN1SC1Ei (borrow-mut a)");
    let out = round_trips(source);
    has(&out, "S a;");
    has(&out, "S b(3);");
    has(&out, "a.put(1)");
    has(&out, "g(1)");
}

#[test]
fn free_overloads_are_chosen_in_the_parse_pass() {
    let lisp = parsed(
        "int f(int x) { return x; }\n\
         long f(long x) { return x; }\n\
         double f(double x) { return x; }\n\
         int use(short s, float x) { return f(s) + f(2L) + (int)f(x); }",
    );
    assert!(!lisp.contains("(overload"), "{lisp}");
    has(&lisp, "(call cxx/_Z1fi s)");
    has(&lisp, "(call cxx/_Z1fl (the long 2))");
    has(&lisp, "(call cxx/_Z1fd x)");
}

#[test]
fn member_and_constructor_overloads_are_chosen_in_the_parse_pass() {
    let source = "struct S {\n\
                    int v;\n\
                    S() : v(0) {}\n\
                    S(int x) : v(x) {}\n\
                    int get() const { return v; }\n\
                    int get(int k) const { return v + k; }\n\
                  };\n\
                  int f() { S a; S b(2); return a.get() + b.get(3); }";
    let lisp = parsed(source);
    assert!(!lisp.contains("(overload"), "{lisp}");
    has(&lisp, "(call cxx/_ZN1SC1Ev (addr-of a))");
    has(&lisp, "(call cxx/_ZN1SC1Ei (addr-of b) (the int 2))");
    round_trips(source);
}

#[test]
fn a_const_twin_is_still_left_to_the_type_pass() {
    let lisp = parsed(
        "struct S { int v; int get() { return v; } int get() const { return v; } };\n\
         int f(const S &s) { return s.get(); }",
    );
    has(&lisp, "(call cxx/_ZNK1S3getEv (addr-of (deref s)))");
}

#[test]
fn a_trailing_requires_clause_names_the_parameters() {
    round_trips(
        "template <typename T> concept IsRange = requires(T r) { r.start(); r.size(); };\n\
         struct R { int s; int start() const { return s; } int size() const { return 4; } };\n\
         template <typename T = int>\n\
         T build(auto &&range) requires(IsRange<decltype(range)>) { return (T)(range.start()); }\n\
         int f() { R r; r.s = 3; return build(r); }",
    );
}

#[test]
fn using_bool_for_c_spelling_is_taken() {
    let lisp = import("using _Bool = bool;\nint f(_Bool b) { return b; }");
    has(&lisp, "[b bool]");
}
