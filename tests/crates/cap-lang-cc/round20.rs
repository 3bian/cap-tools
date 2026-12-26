// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import_as(language: &str, source: &str) -> String {
    let r = cc(&["--language", language, "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn import(source: &str) -> String {
    import_as("c++", source)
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
fn a_forward_declare_keeps_initializes_and_counted_by() {
    let lisp = import(
        "template <typename T> struct S { T v; S(T x) : v(x) {} };\n\
         int f() { S<int> s(3); return s.v; }\n",
    );
    has(
        &lisp,
        "(declare cxx/_ZN1SIiEC1Ei [p0 (lease write S<i>) {:initializes true, :counted-by 1}, p1 i32] unit)",
    );
}

#[test]
fn a_returned_this_is_leased_from_this() {
    let lisp = import(
        "struct S { int v; S &operator=(const S &o) { v = o.v; return *this; } };\n\
         int f() { S a; S b; b.v = 2; a = b; return a.v; }\n",
    );
    has(
        &lisp,
        "[this (lease write S) {:initializes true, :counted-by 1}, o (lease read S)] (lease write S :from this)",
    );
    has(&lisp, "(borrow-mut a)");
    let out = round_trips(
        "struct S { int v; S &operator=(const S &o) { v = o.v; return *this; } };\n\
         int f() { S a; S b; b.v = 2; a = b; return a.v; }\n",
    );
    has(&out, "(a = b)");
}

#[test]
fn a_vtable_comes_after_the_declares_of_its_slots() {
    let lisp = import(
        "struct S { virtual int f() const { return 0; } };\n\
         int main() { S s; return s.f(); }\n",
    );
    let declare = lisp.find("(declare cxx/_ZNK1S1fEv").unwrap();
    let vtable = lisp.find("(def ^:const cxx/_ZTV1S").unwrap();
    assert!(declare < vtable, "{lisp}");
}

#[test]
fn a_class_templates_members_are_dotted_in_its_generic_form() {
    let source = "namespace a {\n\
                  template <typename T> struct S {\n\
                  T v;\n\
                  S(T x) : v(x) {}\n\
                  T get() const { return v; }\n\
                  T twice() const { return get() + get(); }\n\
                  ~S() {}\n\
                  };\n\
                  }\n\
                  int f() { a::S<int> s(3); return s.get(); }\n";
    let lisp = import(source);
    has(&lisp, "(record a.S<T_> {:destructor a.S<T_>.~S} [v T])");
    has(
        &lisp,
        "(defn a.S<T_>.S {:cpp/in-class true} [this (ptr a.S<T_>)",
    );
    has(&lisp, "(call a.S<T_>.get this)");
    lacks(&lisp, "_ZN1a1SIT_");
    let out = round_trips(source);
    has(&out, "return (get() + get());");
}

#[test]
fn a_member_defined_after_a_free_function_is_defined_outside_its_class() {
    let out = round_trips(
        "struct W { int n; void put(int x); };\n\
         int f() { W w; w.put(3); return w.n; }\n\
         void W::put(int x) { n = x; }\n",
    );
    has(&out, "void put(int x);\n};");
    has(&out, "void W::put(int x) {");
}

#[test]
fn a_c_typedef_is_kept_by_its_name() {
    let source = "typedef unsigned int word;\n\
                  typedef int (*op)(int);\n\
                  static int twice(int x) { return x + x; }\n\
                  word f(word a, op g) { word b = a + 1; return b + (word)g(2); }\n\
                  int main(void) { return (int)f(1, twice); }\n";
    let lisp = import_as("c", source);
    has(&lisp, "(deftype word u32)");
    has(&lisp, "(deftype op (fn [i32] i32))");
    has(&lisp, "[a word, g op] word");
    let out = round_trips_as("c", source);
    has(&out, "typedef unsigned int word;");
    has(&out, "typedef int (*op)(int);");
}
