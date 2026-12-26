// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn parse(source: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
    r.stdout
}

fn import(source: &str) -> String {
    let r = cc(&["--language", "c++", "import"], source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn has(text: &str, want: &str) {
    assert!(text.contains(want), "no `{want}` in\n{text}");
}

#[test]
fn a_function_of_a_namespace_has_its_symbol_and_a_dotted_source_name() {
    let out = parse("namespace a {\nint f(int x) { return x; }\n}\n");
    has(&out, "(defn cxx/_ZN1a1fEi {:cpp/name \"a.f\"} [x int] int");
    assert!(!out.contains("(namespace a"), "{out}");
    assert!(!out.contains("end-namespace"), "{out}");
}

#[test]
fn nested_namespace_definitions_nest_the_prefix() {
    let out = parse("namespace a::b {\nint g();\n}\n");
    has(&out, "(declare cxx/_ZN1a1b1gEv {:cpp/name \"a.b.g\"}");
}

#[test]
fn an_inline_namespace_is_declared_once_and_kept_in_the_mangled_name() {
    let out = parse(
        "namespace std {\ninline namespace v1 {\nint h();\n}\n}\nnamespace std { inline namespace v1 { int i(); } }\nint k() { return std::h(); }\n",
    );
    has(&out, "(namespace std.v1 {:inline true})");
    assert_eq!(out.matches("(namespace std.v1").count(), 1, "{out}");
    has(&out, "{:cpp/name \"std.v1.h\"}");
    has(&out, "(call cxx/_ZNSt2v11hEv)");
}

#[test]
fn an_anonymous_namespace_is_global_n_1_with_internal_linkage() {
    let out = parse("namespace {\nint k() { return 1; }\n}\nint m() { return k(); }\n");
    has(&out, "cxx/_ZN12_GLOBAL__N_11kEv");
    has(&out, ":cpp/name \"_GLOBAL__N_1.k\"");
    has(&out, ":private true");
}

#[test]
fn a_reopened_namespace_is_the_same_namespace() {
    let out = parse("namespace a { int f(int); }\nnamespace a { int g() { return f(1); } }\n");
    has(&out, "(call cxx/_ZN1a1fEi (the int 1))");
}

#[test]
fn using_directive_brings_a_namespace_into_lookup_and_writes_nothing() {
    let out = parse("namespace a { int f(int); }\nusing namespace a;\nint g() { return f(1); }\n");
    has(&out, "(using-namespace a)");
    has(&out, "(call cxx/_ZN1a1fEi (the int 1))");
}

#[test]
fn using_declaration_brings_one_name() {
    let out = parse("namespace a { int f(int); }\nusing a::f;\nint g() { return f(2); }\n");
    has(&out, "(using a.f)");
    has(&out, "(call cxx/_ZN1a1fEi (the int 2))");
}

#[test]
fn a_block_using_lasts_to_the_end_of_its_block() {
    let out = parse(
        "namespace a { int f(int); }\nnamespace b { int f(int); }\nint g() { { using namespace a; f(3); } { using b::f; f(4); } return 0; }\n",
    );
    has(&out, "(call cxx/_ZN1a1fEi (the int 3))");
    has(&out, "(call cxx/_ZN1b1fEi (the int 4))");
}

#[test]
fn a_statement_may_begin_with_a_qualified_call() {
    let out = parse(
        "namespace a { int f(int); typedef int T; }\nint g() { a::f(5); a::T x = 6; return x; }\n",
    );
    has(&out, "(call cxx/_ZN1a1fEi (the int 5))");
    has(&out, "(local x a.T (the int 6))");
}

#[test]
fn a_class_of_a_namespace_has_a_dotted_record_name() {
    let out = parse(
        "namespace n {\nstruct S { int v; };\nint get(S s) { return s.v; }\n}\nint h(n::S s) { return s.v; }\n",
    );
    has(&out, "(record n.S");
    has(&out, "[s n.S]");
}

#[test]
fn a_variable_of_a_namespace_is_named_by_its_symbol() {
    let out = parse(
        "namespace n { int counter = 1; }\nint h() { return n::counter + 1; }\nnamespace n { int g() { return counter; } }\n",
    );
    has(
        &out,
        "(def cxx/_ZN1n7counterE {:cpp/name \"n.counter\"} int",
    );
    has(&out, "(add cxx/_ZN1n7counterE (the int 1))");
    has(&out, "(return cxx/_ZN1n7counterE)");
}

#[test]
fn a_qualified_name_is_looked_up_in_its_namespace() {
    let out = parse(
        "namespace a { namespace b { int f(int); } }\nint g() { return a::b::f(3) + ::a::b::f(4); }\n",
    );
    has(&out, "(call cxx/_ZN1a1b1fEi (the int 3))");
    has(&out, "(call cxx/_ZN1a1b1fEi (the int 4))");
}

#[test]
fn a_namespace_alias_names_its_target() {
    let out = parse(
        "namespace long_name { int f(int); }\nnamespace s = long_name;\nint g() { return s::f(5); }\n",
    );
    has(&out, "(namespace-alias s long_name)");
    has(&out, "(call cxx/_ZN9long_name1fEi (the int 5))");
}

#[test]
fn an_alias_declaration_is_a_deftype() {
    let out = parse("using I = int;\nI twice(I x) { return 2 * x; }\n");
    has(&out, "(deftype I int)\n");
    has(&out, "cxx/_Z5twicei");
}

#[test]
fn a_type_may_be_named_through_its_namespace() {
    let out = parse("namespace n { typedef int T; }\nn::T id(n::T x) { return x; }\n");
    has(&out, "(deftype n.T int)");
    has(&out, "[x n.T]");
    has(&out, "cxx/_Z2idi");
}

#[test]
fn overloads_are_kept_and_the_type_pass_picks_one() {
    let source = "int f(int x) { return x; }\nlong f(long x) { return x + 1; }\nint g() { return f(1); }\nlong h() { return f(2L); }\n";
    let out = parse(source);
    has(&out, "(defn cxx/_Z1fi {:cpp/name \"f\"}");
    has(&out, "(defn cxx/_Z1fl {:cpp/name \"f\"}");
    has(&out, "(call cxx/_Z1fi (the int 1))");
    has(&out, "(call cxx/_Z1fl (the long 2))");
    assert!(!out.contains("(overload"), "{out}");
    let typed = import(source);
    has(&typed, "(cxx/_Z1fi (the i32 1))");
    has(&typed, "(cxx/_Z1fl (the i64 2))");
    has(&typed, ":cpp/name \"f\"");
}

#[test]
fn an_ambiguous_call_is_x006() {
    let r = cc(
        &["--language", "c++", "import"],
        "int f(long x);\nint f(short x);\nint g() { return f(1); }\n",
    );
    assert!(r.stderr.contains("X006"), "{}", r.stderr);
}

#[test]
fn argument_dependent_lookup_finds_the_namespace_of_a_class() {
    let out = parse(
        "namespace n {\nstruct S { int v; };\nint get(S s) { return s.v; }\n}\nint h(n::S s) { return get(s); }\n",
    );
    has(&out, "cxx/_ZN1n3getENS_1SE");
    has(&out, "(call cxx/_ZN1n3getENS_1SE s)");
}

#[test]
fn a_free_operator_on_class_objects_is_a_call() {
    let out = parse(
        "struct V { int x; };\nV operator+(V a, V b) { V r; r.x = a.x + b.x; return r; }\nint f(V a, V b) { V c = a + b; return c.x; }\n",
    );
    has(&out, "{:cpp/name \"operator+\"}");
    has(&out, "(call cxx/_Zpl1VS_ a b)");
    let named = parse(
        "struct V { int x; };\nV operator+(V a, V b) { V r; r.x = a.x + b.x; return r; }\nint f(V a, V b) { V c = operator+(a, b); return c.x; }\n",
    );
    has(&named, "(call cxx/_Zpl1VS_ a b)");
}

#[test]
fn a_member_operator_is_a_member_call() {
    let out = parse(
        "struct V {\nint x;\nbool operator==(const V &o) const { return x == o.x; }\n};\nbool f(V a, V b) { return a == b; }\n",
    );
    has(&out, "cxx/_ZNK1VeqERKS_");
    has(&out, "(call cxx/_ZNK1VeqERKS_ (addr-of a) (borrow b))");
}

#[test]
fn auto_and_decltype_reuse_the_c_forms() {
    let out = parse(
        "int f(int a) { auto x = a + 1; decltype(a) y = x; decltype(auto) z = y; return z; }\n",
    );
    has(&out, "(local x __auto_type (add a (the int 1)))");
    has(&out, "(local y int x)");
    has(&out, "(local z __auto_type y)");
    let typed = import("int f(int a) { auto x = a + 1; return x; }\n");
    assert!(!typed.contains("__auto_type"), "{typed}");
}

#[test]
fn inline_is_read_again_when_no_namespace_follows() {
    let out = parse("inline int one() { return 1; }\ninline namespace v { int two(); }\n");
    has(&out, "cxx/_Z3onev");
    has(&out, "(namespace v {:inline true})");
    assert!(!out.contains("end-namespace"), "{out}");
    has(&out, "cxx/_ZN1v3twoEv");
}

#[test]
fn a_template_in_a_namespace_nests_its_instance_name() {
    let out = parse(
        "namespace n {\ntemplate <typename T> T id(T x) { return x; }\n}\nint g() { return n::id<int>(1); }\n",
    );
    has(&out, "cxx/_ZN1n2idIiEET_S1_");
    has(&out, "{:cpp/name \"n.id\", :cpp/template \"n.id\"}");
}

#[test]
fn export_rebuilds_namespace_blocks_from_the_prefixes() {
    let lisp = import(
        "namespace a {\nnamespace b { int f(int x) { return x; } }\nint g() { return b::f(1); }\n}\nint h() { return a::g(); }\n",
    );
    let r = cc(&["export"], &lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    has(&r.stdout, "namespace a {\nnamespace b {\n");
    has(&r.stdout, "return a::g();");
}
