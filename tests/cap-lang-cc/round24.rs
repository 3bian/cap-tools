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
fn a_bodiless_fallback_leaves_the_next_declaration_whole() {
    let r = cc(
        &["--language", "c++", "import"],
        "template <typename T, int K = 2>\n\
         T twice(T x) { T &&y = (T&&)x; return y * K; }\n\
         int f() { return 1; }",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(!r.stderr.contains("unknown type name"), "{}", r.stderr);
    has(&r.stdout, "(defn cxx/_Z1fv");
}

#[test]
fn inline_stays_on_a_generic_form() {
    let out = round_trips(
        "template <typename T> inline T id(T x) { return x; }\n\
         int f() { return id(3); }",
    );
    has(&out, "inline T id(T x)");
}

#[test]
fn const_parameters_of_function_pointers_round_trip() {
    let source = "int use(const char *s) { return 1; }\n\
                  const char *name(int k) { return \"x\"; }\n\
                  struct T { int (*cb)(const char *); const char *(*nm)(int); };\n\
                  int (*gp)(const char *) = use;\n\
                  int run(int (*cb)(const char *)) { return cb(\"q\"); }\n\
                  int f() { int (*lp)(const char *) = use; T t; t.cb = use; t.nm = name; \
                  return lp(\"a\") + gp(\"b\") + t.cb(\"c\") + run(use); }";
    let lisp = import(source);
    has(&lisp, "cb (fn [(ptr char)] i32) {:cpp/fn-const [[1]]}");
    has(&lisp, "nm (fn [i32] (ptr char)) {:cpp/result-const [1]}");
    has(&lisp, "(def ^{:cpp/fn-const [[1]]} gp");
    has(
        &lisp,
        "^{:mut true, :cpp/fn-const [[1]]} lp (the (fn [(ptr char)] i32)",
    );
    let out = exported(&lisp);
    has(&out, "int (*cb)(char const *);");
    has(&out, "char const *(*nm)(int);");
    has(&out, "int (*lp)(char const *) = use;");
    has(&out, "run(use)");
}

#[test]
fn an_ambiguous_deduction_is_x005() {
    let r = cc(
        &["--language", "c++", "import"],
        "template <typename T> int pick(T a, int b) { return 1; }\n\
         template <typename T> int pick(int a, T b) { return 2; }\n\
         int f() { return pick(1, 2); }",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    has(&r.stdout, "(defn cxx/_Z1fv");
}

#[test]
fn overloads_of_another_arity_are_no_ambiguity() {
    round_trips(
        "template <typename T> int pick(T a, int b) { return 1; }\n\
         template <typename T> int pick(T a) { return 2; }\n\
         int f() { return pick(1, 2) + pick(3); }",
    );
}

#[test]
fn auto_forward_exports_as_written() {
    let out = round_trips(
        "int first(auto &&r) { return r; }\n\
         int f() { int a = 1; return first(a); }",
    );
    has(&out, "int first(auto && r)");
}

#[test]
fn overloads_differing_in_references_are_chosen_by_their_arguments() {
    let source = "struct T { int a; };\n\
                  struct S {\n\
                  int v;\n\
                  S(int x) : v(x) {}\n\
                  S(const T &t) : v(t.a) {}\n\
                  int put(int x) { return v + x; }\n\
                  int put(const T &t) { return v + t.a; }\n\
                  };\n\
                  int f() { T t; t.a = 3; S b(2); S c(t); S d{t}; \
                  return b.v + c.v + d.v + b.put(1) + b.put(t); }";
    let lisp = import(source);
    has(&lisp, "(cxx/_ZN1SC1Ei (borrow-mut b) (the i32 2))");
    has(&lisp, "(cxx/_ZN1SC1ERK1T (borrow-mut c) (borrow t))");
    has(&lisp, "(cxx/_ZN1S3putEi (borrow b) (the i32 1))");
    has(&lisp, "(cxx/_ZN1S3putERK1T (borrow b) (borrow t))");
    round_trips(source);
}

#[test]
fn default_arguments_are_kept_and_given() {
    let out = round_trips(
        "int g(int c, bool bias = true);\n\
         int h(int c, int d = 3) { return c + d; }\n\
         int g(int c, bool bias) { return c + bias; }\n\
         int f() { return g(1) + g(2, false) + h(4); }",
    );
    has(&out, "int g(int c, bool bias = true);");
    has(&out, "int h(int c, int d = 3);");
    has(&out, "g(1)");
}

#[test]
fn default_arguments_of_templates_members_and_constructors() {
    let lisp = import(
        "struct R { int s; int start() const { return s; } };\n\
         int g(const auto &c, bool bias = true) { return c.start() + bias; }\n\
         struct S { int v; S(int x = 5) : v(x) {} int put(int x, int y = 2) { return v + x + y; } };\n\
         int f() { R r; r.s = 1; S a; return g(r) + a.put(1); }",
    );
    has(&lisp, "bias _Bool {:cpp/default true}");
    has(&lisp, "(borrow-mut a) (the i32 5))");
    has(&lisp, "(the i32 1) (the i32 2))");
    let out = exported(&lisp);
    has(&out, "int g(auto const& c, bool bias = true)");
    has(&out, "S(int x = 5)");
    has(&out, "int put(int x, int y = 2)");
}

#[test]
fn pointer_results_of_instances_and_overloads_are_class_operands() {
    let lisp = import(
        "struct S { int v; int get() { return v + 1; } int get() const { return v; } };\n\
         S g0; const S gs = g0;\n\
         template <typename T> const S *mk() { return &gs; }\n\
         const S *mo(int) { return &gs; }\n\
         const S *mo(long) { return &gs; }\n\
         int f() { return mk<int>()->get() + mo(1)->get(); }",
    );
    has(
        &lisp,
        "(cxx/_ZNK1S3getEv ^{:cpp/explicit-args true} (cxx/_Z2mkIiEPK1Sv))",
    );
    has(&lisp, "(cxx/_ZNK1S3getEv (cxx/_Z2moi (the i32 1)))");
    let out = exported(&lisp);
    has(&out, "S const *mk(void)");
}
