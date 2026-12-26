// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    let r = cc(&["--language", "c++", "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn refused(source: &str, code: &str, detail: &str) {
    let r = cc(&["--language", "c++", "import"], source);
    assert_ne!(r.status, 0, "{source}\n{}", r.stdout);
    assert!(
        r.stderr.contains(code) && r.stderr.contains(detail),
        "{source}\n{}",
        r.stderr
    );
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
fn a_compound_requirement_checks_its_type_constraint() {
    let source = "template <typename T> concept IsBool = __is_same(T, bool);\n\
        template <typename T> concept Lazy = requires(T v) { { v() } -> IsBool; };\n\
        template <typename T> concept Twice = requires(T v) { { v + v } -> IsBool; };\n\
        using P = bool (*)();\nusing Q = int (*)();\n\
        static_assert(Lazy<P>);\nstatic_assert(!Lazy<Q>);\nstatic_assert(!Twice<int>);\n\
        int f() { return 0; }\n";
    round_trips(source);
}

#[test]
fn a_lambdas_deduced_result_leaves_the_requirement_unknown() {
    let lisp = import(
        "template <typename T> concept IsBool = __is_same(T, bool);\n\
         template <typename T> concept Lazy = requires(T v) { { v() } -> IsBool; };\n\
         template <typename T> requires Lazy<T> int chk(T c) { return c() ? 1 : 0; }\n\
         int f(int x) { return chk([&] { return x > 0; }); }\n",
    );
    has(&lisp, "(defn cxx/_Z3chkI14__cap_lambda_1EiT_");
}

#[test]
fn a_requirement_may_call_a_function_template_without_instantiating_it() {
    let source = "struct N { int n; };\n\
        template <typename T> int get(T v) { return v.n; }\n\
        template <typename T> concept HasGet = requires(T v) { get(v); };\n\
        static_assert(HasGet<N>);\nstatic_assert(HasGet<int>);\n\
        int f() { N x; x.n = 2; return get(x); }\n";
    let lisp = import(source);
    has(&lisp, "(requires [v T] (call (overload \"get\" get) v))");
    let out = round_trips(source);
    has(&out, "requires(T v) { get(v); }");
}

#[test]
fn member_templates_overload_by_their_constraints() {
    let source = "namespace k {\n\
        template <typename T> concept Small = sizeof(T) <= 4;\n\
        template <typename T> concept Big = sizeof(T) > 4;\n}\n\
        struct W {\n  int n;\n\
          template <typename T> void put(T x) requires(k::Small<T>) { n = 1; }\n\
          template <typename T> void put(T x) requires(k::Big<T>) { n = 2; }\n};\n\
        int f() { W w; w.put<int>(3); w.put<long long>(4LL); return w.n; }\n";
    let lisp = import(source);
    has(&lisp, "(set! (field (deref this) n) (the i32 1))");
    has(&lisp, "(set! (field (deref this) n) (the i32 2))");
    round_trips(source);
}

#[test]
fn member_templates_overloaded_otherwise_are_refused() {
    refused(
        "struct W { int n; template <typename T> void put(T x) { n = 1; } template <typename T> void put(T *x) { n = 2; } };\n",
        "X005",
        "overloaded member templates",
    );
}

#[test]
fn const_is_kept_under_a_reference_and_through_a_typedef() {
    let lisp = import(
        "typedef const char *cstr;\n\
         struct S { cstr c; };\n\
         void g(const char *&p, cstr q) { p = q; }\n",
    );
    has(&lisp, "[c (ptr char) {:cpp/const [1]}]");
    has(
        &lisp,
        "p (lease write (ptr char)) {:unread true, :cpp/const [1]}",
    );
    has(&lisp, "q (ptr char) {:cpp/const [1]}");
    round_trips(
        "void g(const char *&p, const char *q) { p = q; }\n\
         int h() { const char *a = \"x\"; g(a, \"y\"); return a[0]; }\n",
    );
}

#[test]
fn a_redeclared_constrained_specialisation_is_one_row() {
    let out = round_trips(
        "namespace k {\n\
         template <typename T> concept Small = sizeof(T) <= 4;\n\
         template <typename T> concept Big = sizeof(T) > 4;\n}\n\
         template <typename T> struct A;\n\
         template <k::Small T> struct A<T>;\n\
         template <k::Small T> struct A<T> { int s() { return 1; } };\n\
         template <k::Big T> struct A<T> { int s() { return 2; } };\n\
         int f() { A<int> a; A<long long> b; return a.s() + b.s(); }\n",
    );
    has(&out, "template <k::Small T>\nstruct A<T>;");
}

#[test]
fn a_class_before_a_template_stays_before_it() {
    let out = round_trips(
        "struct N { int n; };\n\
         template <typename T> int get(T v) { return v.n; }\n\
         int f() { N x; x.n = 2; return get(x); }\n",
    );
    let class = out.find("struct N {").expect(&out);
    let template = out.find("int get(T v)").expect(&out);
    assert!(class < template, "{out}");
}

#[test]
fn a_member_template_is_a_lisp_generic_form_called_as_a_member() {
    let source = "struct W { int n; template <typename T> T put(T x) { T r = x; n = (int)r; return r; } };\n\
        int f() { W w; w.put<int>(3); w.put(4L); return w.n; }\n";
    let lisp = import(source);
    has(
        &lisp,
        "(template W.put {:kind :member, :of W} [(typename T)] (defn W.put {:cpp/in-class true} [this (ptr W) {:counted-by 1}, x T] T",
    );
    let out = round_trips(source);
    has(&out, "template <typename T>\nT put(T x) {");
    has(&out, "w.put<int>(3);");
    has(&out, "w.put(4L);");
}

#[test]
fn a_class_templates_member_template_is_in_its_generic_form() {
    let source = "template <typename T> struct B { T v; template <typename U> U as() { return (U)v; } };\n\
        int f() { B<int> b; b.v = 2; return b.as<int>(); }\n";
    let lisp = import(source);
    has(
        &lisp,
        "(template B<T_>.as {:kind :member, :of B<T_>} [(typename U)] (defn B<T_>.as",
    );
    let out = round_trips(source);
    has(&out, "U as() {");
    has(&out, "return b.as<int>();");
}

#[test]
fn an_outside_member_definition_is_a_lisp_generic_form() {
    let source = "namespace a {\n\
        template <typename T> struct S { T v; S(T x); ~S(); T get() const; };\n\
        template <typename T> S<T>::S(T x) : v(x) {}\n\
        template <typename T> S<T>::~S() {}\n\
        template <typename U> U S<U>::get() const { return v; }\n}\n\
        int f() { a::S<int> s(3); return s.get(); }\n";
    let lisp = import(source);
    has(&lisp, "(template a.S.get {:kind :member} [(typename U)]");
    has(&lisp, "(defn a.S<T_>.get");
    let out = round_trips(source);
    has(&out, "S(T x);");
    has(&out, "S<T>::S(T x) : v(x) {");
    has(&out, "S<T>::~S() {");
    has(&out, "U S<U>::get() const {");
    has(&out, "S<int> s(3);");
}
