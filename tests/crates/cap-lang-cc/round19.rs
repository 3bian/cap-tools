// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    import_as("c++", source)
}

fn import_as(language: &str, source: &str) -> String {
    let r = cc(&["--language", language, "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn exported(lisp: &str) -> String {
    let r = cc(&["export"], lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

fn round_trips_as(language: &str, source: &str) -> String {
    let first = import_as(language, source);
    let out = exported(&first);
    let second = import_as(language, &out);
    assert_eq!(
        crate::export::normal(&second),
        crate::export::normal(&first),
        "{out}"
    );
    out
}

fn round_trips(source: &str) -> String {
    round_trips_as("c++", source)
}

fn has(text: &str, want: &str) {
    assert!(text.contains(want), "missing {want:?} in\n{text}");
}

fn lacks(text: &str, unwanted: &str) {
    assert!(
        !text.contains(unwanted),
        "unexpected {unwanted:?} in\n{text}"
    );
}

#[test]
fn a_declare_before_its_definition_takes_the_inferred_leases() {
    let lisp = import(
        "struct W { int n; template <typename T> void put(T x) { n = (int)x; } };\n\
         int f() { W w; w.n = 0; w.put<int>(3); return w.n; }\n",
    );
    has(
        &lisp,
        "(declare cxx/_ZN1W3putIiEEvT_ [p0 (lease write W) {:initializes true, :counted-by 1}, p1 i32] unit)",
    );
}

#[test]
fn an_initializes_parameter_is_a_write_lease() {
    let lisp = import(
        "template <typename T> struct S { T v; S(T x); ~S(); };\n\
         template <typename T> S<T>::S(T x) : v(x) {}\n\
         template <typename T> S<T>::~S() {}\n\
         int f() { S<int> s(3); return s.v; }\n",
    );
    has(&lisp, "[this (lease write S<i>) {:initializes true");
}

#[test]
fn an_outside_member_generic_body_is_named_by_its_member() {
    let source = "namespace a {\n\
         template <typename T> struct S { T v; T get() const; void set(T x); };\n\
         template <typename U> U S<U>::get() const { return v; }\n\
         template <typename T> void S<T>::set(T x) { v = x; }\n\
         }\n\
         int f() { a::S<int> s; s.set(3); return s.get(); }\n";
    let lisp = import(source);
    has(&lisp, "(template a.S.get {:kind :member} [(typename U)]");
    has(
        &lisp,
        "(defn a.S<T_>.get {:cpp/in-class true} [this (ptr (const a.S<T_>))",
    );
    has(
        &lisp,
        "(defn a.S<T_>.set {:cpp/in-class true} [this (ptr a.S<T_>)",
    );
    lacks(&lisp, "(defn cxx/_ZNK1a1SIT_E3getEv");
    let out = round_trips(source);
    has(&out, "U S<U>::get() const {");
}

#[test]
fn template_arguments_are_written_only_where_the_source_wrote_them() {
    let source = "template <typename T> T max(T a, T b) { return a > b ? a : b; }\n\
         template <typename T> T zero() { return (T)0; }\n\
         template <typename T, typename U> T build(U u) { return u; }\n\
         struct W { int n; template <typename T> void put(T x) { n = (int)x; } };\n\
         int f() { W w; w.n = 0; w.put<int>(3); w.put(4L);\n\
         return max<int>(1, max(2, 3)) + zero<int>() + build<int>(1); }\n";
    let lisp = import(source);
    has(&lisp, "^{:cpp/explicit-args true} (cxx/_ZN1W3putIiEEvT_");
    has(&lisp, "^{:cpp/explicit-args 1} (cxx/_Z5buildIiiET_T0_");
    let out = round_trips(source);
    has(&out, "w.put<int>(3);");
    has(&out, "w.put(4L);");
    has(&out, "max<int>(1, max(2, 3))");
    has(&out, "zero<int>()");
    has(&out, "build<int>(1)");
}

#[test]
fn an_auto_local_deduces_from_its_initializer() {
    round_trips(
        "template <typename T> struct Bx { T v; };\n\
         template <typename T> T id(T x) { return x; }\n\
         int f() { Bx<char> a; a.v = 'x'; auto c = a.v; auto d = 3L; return id(c) + id(d); }\n",
    );
}

#[test]
fn a_typedef_is_a_deftype_and_spelled_by_its_name() {
    let source = "typedef int myint;\n\
         using uptr = unsigned long;\n\
         typedef unsigned int u32;\n\
         namespace a { struct S { myint n; uptr p; }; }\n\
         myint g(myint x, u32 n) { uptr u = 3; myint y = (myint)u; return x + y + (int)n; }\n";
    let lisp = import(source);
    has(&lisp, "(deftype myint i32)");
    has(&lisp, "(deftype uptr u64)");
    lacks(&lisp, "(deftype u32");
    has(&lisp, "(record a.S {:repr :c} [n myint, p uptr])");
    has(&lisp, "[x myint, n u32] myint");
    let out = round_trips(source);
    has(&out, "typedef int myint;");
    has(&out, "myint g(myint x, ");
}

#[test]
fn an_origin_note_is_read_back_as_the_form_it_lowered() {
    let source = "unsigned f(unsigned x, unsigned y) { return /* cap:origin rust shr.mask */ (x >> (y & 31)) + 1; }\n\
         int g(int x, int y) { return /* cap:origin rust sar.mask */ (x >> (y & 31)); }\n\
         int k(int y) { return /* cap:origin cpp fold */ (y + 1); }\n";
    for language in ["c", "c++"] {
        let lisp = import_as(language, source);
        has(&lisp, "(shr.mask x y)");
        has(&lisp, "(sar.mask x y)");
        has(
            &lisp,
            "^{:origin {:from :cpp, :form fold}} (add.trap y (the i32 1))",
        );
        let out = round_trips_as(language, source);
        has(&out, "/* cap:origin rust shr.mask */ (x >> (y & 31))");
    }
}

#[test]
fn an_origin_note_whose_mask_does_not_fit_keeps_the_metadata() {
    let lisp = import_as(
        "c",
        "unsigned char h(unsigned char x, int y) { return /* cap:origin rust shr.mask */ (x >> (y & 31)); }\n",
    );
    has(&lisp, "^{:origin {:from :rust, :form shr.mask}} (sar.trap");
}

#[test]
fn a_cast_keeps_its_const_pointees() {
    let source = "const char *h(char *p) { return (const char *)p; }\n\
         int u(const char *s) { return *(const unsigned char *)s; }\n";
    let lisp = import(source);
    has(&lisp, "^{:cpp/const [1]} (cast (ptr char) p)");
    let out = round_trips(source);
    has(&out, "((char const *)p)");
    has(&out, "((unsigned char const *)s)");
}

#[test]
fn a_function_pointer_parameter_is_demangled() {
    let out = round_trips(
        "using P = bool (*)();\n\
         bool g(bool (*v)()) { return v(); }\n\
         int h(int (*f)(int, char), int x) { return f(x, 1); }\n\
         bool k(P v) { return v(); }\n",
    );
    has(&out, "int h(int (*f)(int, char), int x)");
    has(&out, "typedef bool (*P)(void);");
}

#[test]
fn a_lambdas_deduced_result_answers_a_requirement() {
    let lisp = import(
        "template <typename T> concept IsBool = __is_same(T, bool);\n\
         template <typename T> concept Lazy = requires(T v) { { v() } -> IsBool; };\n\
         template <typename T> requires Lazy<T> int chk(T c) { return c() ? 1 : 0; }\n\
         int f(int x) { return chk([&] { return x > 0; }); }\n",
    );
    has(&lisp, "(defn cxx/_Z3chkI14__cap_lambda_1EiT_");
}

#[test]
fn a_dependent_member_template_is_a_member_form() {
    let source = "struct W { int n; template <typename T> void put(T x) { n = (int)x; } };\n\
         template <typename T> concept Puts = requires(T v) { v.put<int>(3); };\n\
         static_assert(Puts<W>);\n\
         int f() { W w; w.n = 0; w.put<int>(2); return w.n; }\n";
    let lisp = import(source);
    has(
        &lisp,
        "(requires [v T] (call (member v put [int]) (the int 3)))",
    );
    let out = round_trips(source);
    has(&out, "v.template put<int>(3)");
}
