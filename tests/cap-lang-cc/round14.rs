// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    let r = cc(&["--language", "c++", "import"], source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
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
    let out = exported(&import(source));
    import(&out);
    out
}

const FOLDS: &str = "template <typename... Args> int s(Args... args) { return (0 + ... + args); }\n\
template <typename... Args> int t(Args... args) { return (args - ... - 10); }\n\
template <typename... Args> int all(Args... args) { return (args && ...); }\n\
int main() { return s(1, 2) + t(3, 4) + s() + all(1, 2); }\n";

#[test]
fn folds_name_their_operator_by_its_itanium_code() {
    let p = parsed(FOLDS);
    assert!(
        p.contains("(return (fold :pl :left args (the int 0)))"),
        "{p}"
    );
    assert!(
        p.contains("(return (fold :mi :right args (the int 10)))"),
        "{p}"
    );
    assert!(p.contains("(return (fold :aa :right args))"), "{p}");
    assert!(!p.contains(":uncovered"), "{p}");
}

#[test]
fn binary_folds_expand_in_their_instances() {
    let p = parsed(FOLDS);
    assert!(
        p.contains("(return (add (add (the int 0) args__0) args__1))"),
        "{p}"
    );
    assert!(
        p.contains("(return (sub args__0 (sub args__1 (the int 10))))"),
        "{p}"
    );
    assert!(p.contains("[] int (begin\n(return (the int 0))))"), "{p}");
}

#[test]
fn binary_folds_round_trip() {
    let out = round_trips(FOLDS);
    assert!(out.contains("return (0 + ... + args);"), "{out}");
    assert!(out.contains("return (args - ... - 10);"), "{out}");
}

const IF_CONSTEXPR: &str = "template <int N> int f() { if constexpr (N > 2) { return 1; } else { return 2; } }\n\
template <typename T> int g(T x) { if constexpr (__is_class(T)) return 1; return 0; }\n\
int main() { return f<3>() + g(1); }\n";

#[test]
fn a_dependent_if_constexpr_is_a_generic_form() {
    let p = parsed(IF_CONSTEXPR);
    assert!(p.contains("(if-constexpr (gt N (the int 2)) (begin"), "{p}");
    assert!(
        p.contains("(if-constexpr (call __is_class T) (return (the int 1)) (begin))"),
        "{p}"
    );
    assert!(p.contains("(defn cxx/_Z1fILi3EEiv"), "{p}");
    assert!(!p.contains(":uncovered"), "{p}");
}

#[test]
fn a_dependent_if_constexpr_round_trips() {
    let out = round_trips(IF_CONSTEXPR);
    assert!(out.contains("if constexpr ((N > 2)) {"), "{out}");
    assert!(out.contains("if constexpr (__is_class(T)) return"), "{out}");
}

#[test]
fn an_explicit_value_argument_is_read_to_its_closing_angle() {
    let src = "template <int N> int get() { return N; }\nint main() { return get<3>(); }\n";
    let p = parsed(src);
    assert!(p.contains("(call cxx/_Z3getILi3EEiv)"), "{p}");
    let out = round_trips(src);
    assert!(out.contains("return get<3>();"), "{out}");
}

#[test]
fn a_class_template_over_a_value_round_trips() {
    let src = "template <int N> struct B { int a[N]; int size() { return N; } };\nint main() { B<4> b; return b.size(); }\n";
    let p = parsed(src);
    assert!(
        p.contains("(template B {:kind :class} [(value N int)]"),
        "{p}"
    );
    assert!(p.contains("(record B<T_> [a (array int N)])"), "{p}");
    assert!(
        p.contains("(record B<Li4E> [a (array int (the int 4))])"),
        "{p}"
    );
    let out = round_trips(src);
    assert!(
        out.contains("template <int N>\nstruct B {\nint a[N];"),
        "{out}"
    );
    assert!(out.contains("B<4> b;"), "{out}");
    assert!(out.contains("return b.size();"), "{out}");
}

#[test]
fn a_deduced_bool_is_the_parse_pass_bool() {
    let src = "template <bool V> int pick() { return V ? 1 : 2; }\n\
template <typename T> T id(T x) { return x; }\n\
int main() { return pick<true>() + id(true); }\n";
    let p = parsed(src);
    assert!(p.contains("[x _Bool] _Bool"), "{p}");
    let out = round_trips(src);
    assert!(out.contains("pick<true>() + id(true)"), "{out}");
}

#[test]
fn a_default_type_argument_stops_at_its_end() {
    let src = "namespace a { template <typename T, typename U = T*> struct Pair { T x; U y; T get() const { return x; } }; }\n\
int f() { a::Pair<int> p; p.x = 1; return p.get(); }\n";
    let out = round_trips(src);
    assert!(
        out.contains("namespace a {\ntemplate <typename T, typename U = T *>\nstruct Pair {"),
        "{out}"
    );
    assert!(out.contains("a::Pair<int, int*> p;"), "{out}");
    assert!(out.contains("return p.get();"), "{out}");
}

#[test]
fn a_generic_body_keeps_its_locals_and_loops() {
    let src = "template <typename T> T get(T y) { int x = 1; T z = y; for (int i = 0; i < 3; i++) { z += i; } while (z > 100) z = z - 1; return z + x; }\n\
template <int N> int arr() { int a[N]; a[0] = 1; return a[0]; }\n\
int main() { return get(1) + arr<2>(); }\n";
    let out = round_trips(src);
    assert!(out.contains("int x = 1;\nT z = y;"), "{out}");
    assert!(
        out.contains("for (int i = 0; (i < 3); (i++)) {\n(z += i);\n}"),
        "{out}"
    );
    assert!(out.contains("while ((z > 100)) (z = (z - 1));"), "{out}");
    assert!(out.contains("return (z + x);"), "{out}");
    assert!(out.contains("int a[N];"), "{out}");
}

#[test]
fn a_range_for_over_an_array_is_proven() {
    let src =
        "int main() { int a[3] = {1, 2, 3}; int s = 0; for (int x : a) { s += x; } return s; }\n";
    let r = cc(&["--language", "c++", "import"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(unsafe ") && r.stderr.trim().is_empty(),
        "{}\n{}",
        r.stderr,
        r.stdout
    );
    let out = exported(&r.stdout);
    assert!(out.contains("for (int x : a) {"), "{out}");
}

#[test]
fn a_flat_functions_locals_keep_their_keys() {
    let src = "struct P { int a; int b; };\nint main() { P p = {1, 2}; auto [x, y] = p; int s = x + y; if (s) goto out; s = 1; out: return s; }\n";
    let lisp = import(src);
    assert!(
        lisp.contains("^{:mut true, :cpp/binding true} __cap_bind_1"),
        "{lisp}"
    );
}

const DEFAULTS: &str = "template <typename T = int> T z() { return 0; }\n\
template <int N = 3> int w() { return N; }\n\
template <typename T, typename U> T build(U u) { return u; }\n\
template <typename T, int K = 2> T scale(T x) { return x * K; }\n\
int main() { return z() + w() + w<5>() + build<int>(1) + scale(4) + z<long>(); }\n";

#[test]
fn function_templates_take_their_defaults() {
    let p = parsed(DEFAULTS);
    assert!(p.contains("(call cxx/_Z1zIiET_v)"), "{p}");
    assert!(p.contains("(call cxx/_Z1wILi3EEiv)"), "{p}");
    assert!(p.contains("(call cxx/_Z1wILi5EEiv)"), "{p}");
    assert!(
        p.contains("(call cxx/_Z5scaleIiLi2EET_S0_ (the int 4))"),
        "{p}"
    );
    assert!(p.contains("[(value N int {:default (the int 3)})]"), "{p}");
    let out = round_trips(DEFAULTS);
    assert!(out.contains("template <int N = 3>"), "{out}");
    assert!(out.contains("template <typename T, int K = 2>"), "{out}");
}

#[test]
fn part_explicit_arguments_deduce_the_rest() {
    let p = parsed(DEFAULTS);
    assert!(
        p.contains("(call cxx/_Z5buildIiiET_T0_ (the int 1))"),
        "{p}"
    );
    let out = round_trips(DEFAULTS);
    assert!(out.contains("build<int>(1)"), "{out}");
}
