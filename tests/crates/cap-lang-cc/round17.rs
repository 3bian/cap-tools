// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    import_for(&[], source)
}

fn import_for(target: &[&str], source: &str) -> String {
    let mut args = target.to_vec();
    args.extend_from_slice(&["--language", "c++", "import"]);
    let r = cc(&args, source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn parsed(source: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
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

#[test]
fn const_on_pointees_is_kept_for_the_export() {
    let source = "struct S { virtual const char *name() const = 0; const char *n; };\n\
        struct Q : S { const char *name() const { return \"q\"; } };\n\
        extern \"C\" int puts(const char *s);\n\
        const int G = 4;\nconst char *const T = \"t\";\n\
        const char *g(const char *p) { const int *q = 0; char *const r = 0; puts(p); return p; }";
    let lisp = import(source);
    for want in [
        "n (ptr char) {:cpp/const [1]}",
        ":cpp/result-const [1]}",
        "(def ^{:cpp/const [0]} G i32",
        "(def ^{:cpp/const [0 1]} T (ptr char)",
        "[p (ptr char) {:cpp/const [1]}]",
        "^{:mut true, :cpp/const [1]} q",
        "^{:mut true, :cpp/const [0]} r",
        "[s (ptr char) {:cpp/const [1]}] i32)",
        "str.1 (array char 2)",
    ] {
        assert!(lisp.contains(want), "{want}\n{lisp}");
    }
    let out = round_trips(source);
    for want in [
        "virtual char const *name() const = 0;",
        "char const *n;",
        "int puts(char const *s);",
        "int const G = 4;",
        "char const *const T = \"t\";",
        "char const *g(char const* p) {",
        "int const *q = 0;",
        "char *const r = 0;",
        "return p;",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
}

#[test]
fn char_and_unsigned_char_stay_apart() {
    let out = round_trips(
        "template <typename T> struct Bx { T v; };\nchar gc[4] = \"abc\";\nunsigned char gu[2] = {1, 2};\n\
         int f(unsigned char *b, char *c) { Bx<char> x; Bx<unsigned char> y; x.v = 'x'; y.v = 2; \
         return x.v + y.v + gc[0] + gu[0] + b[0] + c[0]; }",
    );
    for want in [
        "char gc[4]",
        "unsigned char gu[2]",
        "Bx<char> x;",
        "Bx<unsigned char> y;",
        "int f(unsigned char* b, char* c)",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
}

#[test]
fn templates_keep_their_source_order() {
    let out = round_trips(
        "int one(int x) { return x + 1; }\ntemplate <typename T> T mx(T a, T b) { return a > b ? a : b; }\n\
         template <typename T> struct Bx { T v; };\nint h(Bx<int> b) { return b.v; }\n\
         int f() { Bx<int> b; b.v = 2; return mx(one(1), 3) + h(b); }",
    );
    let one = out.find("int one(int x) {").unwrap();
    let mx = out.find("T mx(T a, T b) {").unwrap();
    let bx = out.find("struct Bx {").unwrap();
    assert!(one < mx && mx < bx, "{out}");
    assert!(out.find("int h(Bx<int> b)").unwrap() > bx, "{out}");
    let out = round_trips(
        "int f(){return 1;}\nconstexpr int K = 3;\ntemplate <typename T> T g(T x) { return x + K; }\n\
         int h() { return g(1) + f(); }",
    );
    let k = out.find("constexpr int K = 3;").unwrap();
    assert!(out.find("int f() {").unwrap() < k, "{out}");
    assert!(k < out.find("T g(T x) {").unwrap(), "{out}");
}

#[test]
fn a_structured_binding_in_a_flat_function_round_trips() {
    let out = round_trips(
        "struct P { int a; int b; };\nint main() { P p = {1, 2}; auto [x, y] = p; int s = x + y; \
         if (s) goto out; s = 1; out: return s; }",
    );
    assert!(out.contains("auto [x, y] = p;"), "{out}");
    assert!(!out.contains("int & x;"), "{out}");
    let out = round_trips(
        "struct P { int a; int b; };\nint g(P &q) { int arr[2] = {3, 4}; auto &[u, v] = q; \
         auto [m, n] = arr; u = 5; if (m) goto out; v = n; out: return u + v; }",
    );
    assert!(out.contains("auto &[u, v] = q;"), "{out}");
    assert!(out.contains("auto [m, n] = arr;"), "{out}");
}

#[test]
fn a_file_scope_using_directive_stays_at_file_scope() {
    let source = "namespace n { constexpr int K = 2; }\nusing namespace n;\nstatic_assert(K == 2);\n\
        int d[K];\nint h() { return d[0]; }";
    let out = round_trips(source);
    assert!(
        !out.contains("namespace n {\nusing namespace ::n;"),
        "{out}"
    );
    assert!(out.contains("}\nusing namespace ::n;"), "{out}");
    let lisp = parsed("namespace b { int x; }\nnamespace a { using namespace b; using b::x; }\n");
    assert!(lisp.contains("(using-namespace b {:in a})"), "{lisp}");
    assert!(lisp.contains("(using b.x {:in a})"), "{lisp}");
    round_trips(
        "namespace b { int x; }\nnamespace a { using namespace b; using b::x; int f() { return x; } }\n\
         using namespace a;\n",
    );
}

#[test]
fn sizeof_of_a_value_in_a_generic_body_is_exported() {
    let out = round_trips(
        "template <typename T> int w(T x) { return (int)sizeof(T) + static_cast<int>(sizeof(x)); }\n\
         int h() { return w(1); }",
    );
    assert!(out.contains("sizeof(x)"), "{out}");
}

#[test]
fn a_typedefd_value_parameter_is_what_it_names() {
    let source = "typedef unsigned long size_t;\nnamespace m { typedef int T; }\n\
        template <size_t I> int a() { return I; }\ntemplate <m::T I> int b() { return I; }\n\
        int h() { return a<1>() + b<2>(); }";
    let lisp = import(source);
    assert!(lisp.contains("[(value I unsigned-long)]"), "{lisp}");
    assert!(lisp.contains("[(value I int)]"), "{lisp}");
    let out = round_trips(source);
    assert!(out.contains("template <unsigned long I>"), "{out}");
}

#[test]
fn requires_expressions_are_generic_forms() {
    let source = "namespace c {\ntemplate <typename T>\nconcept IsBool = __is_same(T, bool);\n\
        template <typename T, typename U>\nconcept Same = __is_same(T, U);\n\
        template <typename T>\nconcept Callable = requires(T v) { v(); };\n\
        template <typename T>\nconcept Lazy = requires(T v) { { v() } -> IsBool; };\n\
        template <typename T>\nconcept Lockable = requires(T l, int t) { { l.lock() }; \
        { l.try_lock(t) } -> c::Same<bool>; typename T::type; requires sizeof(T) <= 8; };\n}\n\
        int f() { return 1; }";
    let lisp = import(source);
    for want in [
        "(template c.Callable {:kind :concept} [(typename T)] (requires [v T] (call v)))",
        "(requires [v T] (compound (call v) c.IsBool))",
        "(requires [l T, t int] (compound (call (field l lock))) \
         (compound (call (field l try_lock) t) (c.Same _Bool)) (type (member-type T type)) \
         (nested (le (sizeof T) (the int 8))))",
    ] {
        assert!(lisp.contains(want), "{want}\n{lisp}");
    }
    assert!(!lisp.contains(":uncovered"), "{lisp}");
    let out = round_trips(source);
    assert!(
        out.contains("concept Callable = requires(T v) { v(); };"),
        "{out}"
    );
    assert!(out.contains("{ v() } -> c::IsBool;"), "{out}");
    assert!(out.contains("typename T::type;"), "{out}");
}

#[test]
fn requires_expressions_are_evaluated_by_trial_reads() {
    round_trips(
        "namespace c {\ntemplate <typename T>\nconcept Lockable = requires(T l) { { l.lock() }; l.unlock(); };\n}\n\
         struct L { void lock() {} void unlock() {} };\nstruct N { void lock() {} };\n\
         static_assert(c::Lockable<L>);\nstatic_assert(!c::Lockable<N>);\n\
         static_assert(!c::Lockable<int>);\nint f() { return 1; }",
    );
}

#[test]
fn constrained_partial_specialisations_are_chosen_by_their_constraints() {
    let source = "namespace k {\ntemplate <typename T> concept Small = sizeof(T) <= 4;\n\
        template <typename T> concept Big = sizeof(T) > 4;\n}\n\
        template <typename T> struct A;\n\
        template <k::Small T> struct A<T> { int s() { return 1; } };\n\
        template <k::Big T> struct A<T> { int s() { return 2; } };\n\
        template <typename T> struct B { int t() { return 0; } };\n\
        template <typename T> requires k::Small<T> struct B<T*> { int t() { return 1; } };\n\
        int f() { A<int> a; A<long long> b; B<int> c; B<char*> d; return a.s() + b.s() + c.t() + d.t(); }";
    let lisp = import(source);
    for want in [
        "(defn cxx/_ZN1AIiE1sEv {:cpp/in-class true} [this (ptr A<i>) {:counted-by 1}] i32\n(return (the i32 1)))",
        "(defn cxx/_ZN1AIxE1sEv {:cpp/in-class true} [this (ptr A<x>) {:counted-by 1}] i32\n(return (the i32 2)))",
        "(defn cxx/_ZN1BIPcE1tEv {:cpp/in-class true} [this (ptr B<Pc>) {:counted-by 1}] i32\n(return (the i32 1)))",
    ] {
        assert!(lisp.contains(want), "{want}\n{lisp}");
    }
    let out = round_trips(source);
    for want in [
        "template <typename T>\nstruct A;",
        "template <k::Small T>\nstruct A<T> {",
        "requires k::Small<T>\nstruct B<T *> {",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
}

#[test]
fn constrained_member_templates_keep_their_clauses() {
    let lisp = import(
        "namespace k {\ntemplate <typename T> concept Small = sizeof(T) <= 4;\n\
         template <typename T> concept Big = sizeof(T) > 4;\n}\n\
         struct W {\n  int n;\n  template <typename T> void put(T x) requires(k::Small<T>) { n = (int)x; }\n\
         template <typename T> requires k::Big<T> void wide(T x) { n = (int)x; }\n};\n\
         int f() { W w; w.put<int>(3); w.wide<long long>(4LL); return w.n; }",
    );
    assert!(
        lisp.contains("(template W.wide {:kind :member, :of W, :requires (satisfies k.Big T)}"),
        "{lisp}"
    );
    assert!(
        lisp.contains(
            "(template W.put {:kind :member, :of W, :trailing-requires (satisfies k.Small T)}"
        ),
        "{lisp}"
    );
    let r = crate::cc(
        &["--language", "c++", "import"],
        "namespace k {\ntemplate <typename T> concept Small = sizeof(T) <= 4;\n}\n\
         struct W { int n; template <typename T> void put(T x) requires(k::Small<T>) { n = (int)x; } };\n\
         int f() { W w; w.put<long long>(3); return w.n; }",
    );
    assert!(
        r.stderr
            .contains("whose constraints these arguments satisfy"),
        "{}",
        r.stderr
    );
}
