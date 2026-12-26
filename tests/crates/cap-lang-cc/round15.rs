// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    let r = cc(&["--language", "c++", "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn proven(source: &str) -> String {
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

fn data(name: &str) -> String {
    std::fs::read_to_string(
        crate::root()
            .join("tests/crates/cap-lang-cc/data/cpp")
            .join(name),
    )
    .unwrap()
}

#[test]
fn the_data_goldens_import_and_round_trip() {
    for name in [
        "dispatch.cpp",
        "members.cpp",
        "order.cpp",
        "max.cpp",
        "move.cpp",
    ] {
        round_trips(&data(name));
    }
}

#[test]
fn a_vtable_is_a_constant_global() {
    let lisp = import(&data("dispatch.cpp"));
    assert!(lisp.contains("(def ^:const cxx/_ZTV5Shape "), "{lisp}");
    assert!(lisp.contains("(extern cxx/_ZdlPv "), "{lisp}");
    assert!(!lisp.contains("c/cxx/"), "{lisp}");
}

#[test]
fn a_string_literal_is_exported_bare() {
    let out = round_trips(&data("members.cpp"));
    assert!(out.contains("first(\"first\")"), "{out}");
    assert!(!out.contains("(unsigned char*)\""), "{out}");
}

#[test]
fn a_constructor_through_a_write_lease_is_a_declaration() {
    let out = round_trips(&data("order.cpp"));
    assert!(out.contains("Noisy a(\"a\");"), "{out}");
}

const NAMESPACES: &str = "namespace a {\nint x = 3;\nint f(int y);\nstruct P { int v; int get() const; };\nint P::get() const { return v + x; }\n}\n\
int a::f(int y) { return y + x; }\n\
namespace a { int g() { return f(1); } }\n\
int main() { a::P p; p.v = a::x; return (a::f(p.v) + a::g()) + p.get(); }\n";

#[test]
fn namespace_members_are_exported_inside_their_namespace() {
    let out = round_trips(NAMESPACES);
    assert!(out.contains("};\nint f(int y) {\nreturn (y + x);"), "{out}");
    assert!(
        out.contains("struct P {\nint v;\nint get() const {"),
        "{out}"
    );
    assert!(!out.contains("int a::f"), "{out}");
}

#[test]
fn a_namespace_variable_is_named_by_its_symbol_inside_the_namespace() {
    let p = parsed(NAMESPACES);
    assert!(p.contains("(return (add y cxx/_ZN1a1xE))"), "{p}");
}

#[test]
fn a_definition_qualified_by_its_namespace_is_read_in_it() {
    let p = parsed(NAMESPACES);
    assert!(p.contains("(defn cxx/_ZN1a1fEi {:cpp/name \"a.f\"}"), "{p}");
    assert!(p.contains("(defn cxx/_ZN1a1gEv {:cpp/name \"a.g\"}"), "{p}");
}

#[test]
fn a_parenthesized_qualified_call_is_an_expression() {
    let p = parsed(NAMESPACES);
    assert!(
        p.contains("(add (call cxx/_ZN1a1fEi (field p v)) (call cxx/_ZN1a1gEv))"),
        "{p}"
    );
}

const CONSTEXPR_LOOP: &str = "constexpr int sum(int x) { int s = 0; for (int i = 0; i < x; i++) { s += i; } return s; }\n\
constexpr int k = sum(4);\n\
int a[sum(3)];\n\
int main() { return k + sizeof(a); }\n";

#[test]
fn a_constexpr_function_with_a_loop_evaluates() {
    let p = parsed(CONSTEXPR_LOOP);
    assert!(
        p.contains("(def k {:cpp/constexpr \"constexpr\"} int 6)"),
        "{p}"
    );
    assert!(p.contains("(def a (array int 3))"), "{p}");
    let out = exported(&import(CONSTEXPR_LOOP));
    import(&out);
    assert!(out.contains("constexpr int sum(int x);"), "{out}");
}

#[test]
fn other_array_bounds_are_left_to_the_type_pass() {
    let p = parsed(
        "struct S { int a; int b; };\nint a[sizeof(int)];\nchar b[sizeof(S)];\nint c[(3)];\n",
    );
    assert!(p.contains("(def a (array int (sizeof int)))"), "{p}");
    assert!(p.contains("(def c (array int (the int 3)))"), "{p}");
}

#[test]
fn a_reference_structured_binding_round_trips() {
    let out = round_trips(
        "struct P { int x; int y; };\nint g(P p) { auto &[a, b] = p; return a - b; }\n",
    );
    assert!(out.contains("auto &[a, b] = p;"), "{out}");
    let out = round_trips(
        "struct P { int x; int y; };\nint g(P p) { int s = 0; if (s) { goto out; } { auto &[a, b] = p; s = a - b; } out: return s; }\n",
    );
    assert!(out.contains("auto &[a, b] = p;"), "{out}");
}

#[test]
fn a_generic_body_has_no_extra_block() {
    let out = round_trips(&data("max.cpp"));
    assert!(out.contains("T max(T a, T b) {\nreturn"), "{out}");
}

#[test]
fn an_array_range_for_element_has_its_type() {
    let out = round_trips(
        "int f() { int a[3] = {1, 2, 3}; int s = 0; for (int x : a) { s += x; } return s; }\n",
    );
    assert!(out.contains("for (int x : a)"), "{out}");
}

#[test]
fn value_initialisation_of_a_type_parameter() {
    let src = "template <typename T> T zero() { return T(); }\nint f() { return zero<int>(); }\n";
    let p = parsed(src);
    assert!(p.contains("(return (make T))"), "{p}");
    assert!(p.contains("(return (cast int (the int 0)))"), "{p}");
    let out = round_trips(src);
    assert!(out.contains("return T();"), "{out}");
    proven(src);
}

#[test]
fn a_generic_array_bound_is_written_as_an_expression() {
    let out = round_trips(
        "template <int K> struct B { int v[K + (1)]; };\nint f() { B<2> x; x.v[0] = 1; return x.v[0]; }\n",
    );
    assert!(out.contains("int v[(K + "), "{out}");
}

#[test]
fn this_stays_a_pointer_when_leased() {
    let out = round_trips(
        "struct P { int v; int get() const { return v; } };\nint main() { P p; p.v = 1; return p.get(); }\n",
    );
    assert!(out.contains("return (*this).v;"), "{out}");
}

const CONCEPTS: &str = "namespace c {\ntemplate <typename T>\nconcept Class = __is_class(T);\n\
template <typename T>\nconcept Small = sizeof(T) <= 4 && !Class<T>;\n\
template <typename T, typename U>\nconcept Both = Small<T> && Small<U>;\n}\nint f() { return 1; }\n";

#[test]
fn a_concept_is_a_generic_form_with_one_expression() {
    let p = parsed(CONCEPTS);
    assert!(
        p.contains("(template c.Class {:kind :concept} [(typename T)] (call __is_class T))"),
        "{p}"
    );
    assert!(p.contains("(satisfies c.Class T)"), "{p}");
    assert!(
        p.contains("(and-then (satisfies c.Small T) (satisfies c.Small U))"),
        "{p}"
    );
    let out = round_trips(CONCEPTS);
    assert!(
        out.contains("concept Both = (c::Small<T> && c::Small<U>);"),
        "{out}"
    );
}

#[test]
fn a_constraint_without_lisp_leaves_the_concept_bodiless() {
    let src = "template <typename T>\nconcept Callable = requires(T v) { v(); };\nint f() { return 1; }\n";
    let r = cc(&["--language", "c++"], src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains(
            "(template Callable {:kind :concept} [(typename T)] (requires [v T] (call v)))"
        ),
        "{}",
        r.stdout
    );
}
