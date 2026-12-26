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

fn no_text(text: &str) {
    for line in text
        .lines()
        .filter(|l| l.starts_with("(template ") && !l.contains(":kind :member"))
    {
        let clean = match line.find("(loc \"") {
            Some(at) => &line[..at],
            None => line,
        };
        assert!(!clean.contains('"'), "C++ text in a generic form:\n{line}");
    }
}

const BOX: &str = "namespace a { template <typename T> struct Box { T v; T get() { return v; } }; }\nint f() { a::Box<int> b; b.v = 2; return b.get(); }\n";

#[test]
fn a_class_template_keeps_its_generic_form() {
    let out = parse(BOX);
    has(
        &out,
        "(template a.Box {:kind :class} [(typename T)] (record a.Box<T_> [v T])",
    );
    has(&out, "(defn a.Box<T_>.get");
    no_text(&out);
}

#[test]
fn a_class_instance_is_a_record_named_by_its_arguments() {
    let out = parse(BOX);
    has(&out, "(record a.Box<i> [v int])");
    has(&out, "(declare cxx/_ZN1a3BoxIiE3getEv");
    has(&out, "(defn cxx/_ZN1a3BoxIiE3getEv");
    let record = out.find("(record a.Box<i>").unwrap();
    assert!(record < out.find("(defn cxx/_Z1fv").unwrap(), "{out}");
}

#[test]
fn an_unused_member_of_a_class_instance_is_not_defined() {
    let out = parse(
        "template <typename T> struct W { T v; T twice() { return v + v; } };\nint g() { W<int> w; w.v = 1; return w.v; }\n",
    );
    has(&out, "(declare cxx/_ZN1WIiE5twiceEv");
    assert!(!out.contains("(defn cxx/_ZN1WIiE5twiceEv"), "{out}");
}

#[test]
fn a_default_template_argument_names_earlier_parameters() {
    let out = parse(
        "template <typename T, typename U = T*> struct P { T a; U b; };\nint h() { P<int> p; p.a = 1; p.b = &p.a; return *p.b; }\n",
    );
    has(&out, "(record P<iPi> [a int, b (ptr int)])");
    has(
        &out,
        "(template P {:kind :class} [(typename T) (typename U {:default (ptr T)})]",
    );
}

#[test]
fn a_function_template_keeps_its_generic_form() {
    let out = parse(
        "template <typename T>\nT max(T a, T b) {\n    return a > b ? a : b;\n}\nint m() { return max<int>(1, 2); }\n",
    );
    has(&out, "(template max {:kind :function} [(typename T)]");
    has(
        &out,
        "(defn max {:cpp/name \"max\", :cpp/template \"max\"} [a T, b T] T",
    );
    no_text(&out);
    has(&out, ":cpp/template \"max\"");
}

#[test]
fn export_writes_the_generic_form_not_the_instances() {
    let lisp = import(BOX);
    let r = cc(&["export"], &lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    has(&r.stdout, "template <typename T>\nstruct Box {");
    has(&r.stdout, "T v;");
    assert!(!r.stdout.contains("struct Box<"), "{}", r.stdout);
    has(&r.stdout, "a::Box<int> b;");
}

#[test]
fn an_enum_of_a_namespace_is_dotted() {
    let out = parse(
        "namespace n { enum Color { Red, Green = 3 }; int f(Color c) { return c == Green ? 1 : 0; } }\nint g() { return n::Red; }\n",
    );
    has(&out, "(enum n.Color");
    has(&out, "n.Red _");
    has(&out, "(return n.Red)");
    has(&out, "cxx/_ZN1n1fENS_5ColorE");
}

#[test]
fn classes_of_one_name_in_two_namespaces_are_two_classes() {
    let out = parse(
        "namespace a { struct S { int x; }; }\nnamespace b { struct S { long y; }; }\nint f(a::S s, b::S t) { return s.x + (int)t.y; }\n",
    );
    has(&out, "(record a.S [x int])");
    has(&out, "(record b.S [y long])");
    has(&out, "[s a.S, t b.S]");
}

#[test]
fn a_nested_instance_is_made_inside_the_argument_list() {
    let out = parse(
        "template <typename T> struct Box { T v; };\nint f() { Box<Box<int>> b; b.v.v = 1; return b.v.v; }\n",
    );
    has(&out, "(record Box<i> [v int])");
    has(&out, "(record Box<3BoxIiE> [v Box<i>])");
    let inner = out.find("(record Box<i>").unwrap();
    assert!(inner < out.find("(record Box<3BoxIiE>").unwrap(), "{out}");
}

#[test]
fn an_argument_is_one_type_where_the_parameter_is() {
    let out = parse(
        "template <typename T> struct C { const T p; };\nint g(C<int*> *c) { return *c->p; }\n",
    );
    has(&out, "(record C<Pi> [p (const (ptr int))])");
}

#[test]
fn a_polymorphic_instance_names_its_vtable_by_itanium() {
    let out = parse(
        "namespace a { template <typename T> struct S { virtual T f() { return 0; } }; }\nint h() { a::S<int> s; return s.f(); }\n",
    );
    has(&out, "(def ^:const cxx/_ZTVN1a1SIiEE vtable-object.a.S<i>");
    has(&out, "(addr-of (field cxx/_ZTVN1a1SIiEE __slots))");
}

#[test]
fn an_explicit_specialisation_is_its_own_class() {
    let out = parse(
        "template <typename T> struct S { T x; };\ntemplate <> struct S<int> { long y; };\nlong f() { S<int> s; s.y = 1; S<char> t; t.x = 2; return s.y + t.x; }\n",
    );
    has(&out, "(record S<i> [y long])");
    has(&out, "(record S<c> [x char])");
    has(&out, "(template S {:kind :class, :specializes [int]} []");
}

#[test]
fn the_most_specialised_partial_specialisation_is_chosen() {
    let src = "template <typename T, typename U> struct S { int which; };\n\
template <typename T> struct S<T, T> { char same; };\n\
template <typename T> struct S<T*, T> { long ptr; };\n\
int f() { S<int, long> a; a.which = 0; S<int, int> b; b.same = 1; S<int*, int> c; c.ptr = 2; return a.which + b.same + c.ptr; }\n";
    let out = parse(src);
    has(&out, "(record S<il> [which int])");
    has(&out, "(record S<ii> [same char])");
    has(&out, "(record S<Pii> [ptr long])");
    has(
        &out,
        "(template S {:kind :class, :specializes [(ptr T) T]} [(typename T)]",
    );
}

#[test]
fn two_equally_specialised_matches_are_ambiguous() {
    let src = "template <typename T, typename U> struct S { int x; };\n\
template <typename T> struct S<T, int> { int y; };\n\
template <typename T> struct S<int, T> { int z; };\n\
int f() { S<int, int> s; return 0; }\n";
    let r = cc(&["--language", "c++"], src);
    assert!(
        r.stderr.contains("error[X006]") && r.stderr.contains("ambiguous"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_member_defined_outside_its_class() {
    let out = parse("struct A { int v; int get(int k); };\nint A::get(int n) { return v + n; }\n");
    has(
        &out,
        "(defn cxx/_ZN1A3getEi {:cpp/in-class true} [this (ptr A) {:counted-by 1}, n int] int",
    );
}

#[test]
fn a_class_template_member_defined_outside_is_read_per_instance() {
    let src = "template <typename T> struct Box { T v; T get(); Box(T x); };\n\
template <typename U> U Box<U>::get() { return v; }\n\
template <typename U> Box<U>::Box(U x) { v = x; }\n\
int f() { Box<int> b(3); return b.get(); }\n";
    let out = parse(src);
    has(&out, "(template Box.get {:kind :member} [(typename U)]");
    has(
        &out,
        "(defn Box<T_>.get {:cpp/in-class true} [this (ptr Box<T_>) {:counted-by 1}] U",
    );
    has(&out, "(defn cxx/_ZN3BoxIiE3getEv");
    has(&out, "(defn cxx/_ZN3BoxIiEC1Ei");
}

#[test]
fn a_volatile_member_function_has_a_volatile_this() {
    let out = parse(
        "struct Uart { int status; bool can_write() volatile { return status != 0; } };\nbool f(volatile Uart *u) { return u->can_write(); }\n",
    );
    has(&out, "cxx/_ZNV4Uart9can_writeEv");
    has(&out, "[this (ptr (volatile Uart))");
}

#[test]
fn a_vtable_object_has_the_itanium_header() {
    let out = parse(
        "struct B { virtual ~B() {} virtual int f() { return 1; } };\nint g(B *b) { return b->f(); }\n",
    );
    has(
        &out,
        "(record vtable-object.B [__offset_to_top (ptr void), __rtti (ptr void), __slots vtable.B])",
    );
    has(
        &out,
        "__destructor (ptr (fn [this (ptr B)] void)), __deleting",
    );
    has(
        &out,
        "(def ^:const cxx/_ZTV1B vtable-object.B (make vtable-object.B {:__offset_to_top",
    );
    has(&out, ":__deleting cxx/_ZN1BD0Ev");
    has(&out, "(addr-of (field cxx/_ZTV1B __slots))");
    has(&out, "(defn cxx/_ZN1BD0Ev");
}

#[test]
fn outside_definitions_go_through_the_declarator() {
    let out = parse(
        "namespace n { struct C { C(int v); ~C(); int get() const; bool operator==(const C &o) const; int x; }; }\nn::C::C(int v) : x(v) {}\nn::C::~C() {}\nint n::C::get() const { return x; }\nbool n::C::operator==(const n::C &o) const { return x == o.x; }\n",
    );
    has(&out, "(defn cxx/_ZN1n1CC1Ei");
    has(&out, "(defn cxx/_ZN1n1CD1Ev");
    has(&out, "(defn cxx/_ZNK1n1C3getEv");
    has(&out, "(defn cxx/_ZNK1n1CeqERKS0_");
}

#[test]
fn a_class_directly_in_std_is_unscoped() {
    let out = parse(
        "namespace std { struct foo { int x; }; int g(foo *p); }\nint h(std::foo *p) { return std::g(p); }\n",
    );
    has(&out, "cxx/_ZSt1gPSt3foo");
}

#[test]
fn a_member_template_is_instantiated_at_its_call() {
    let out = parse(
        "struct A { int k; template <typename T> T add(T x) { return x + k; } };\nint f(A *a) { return a->add<int>(2); }\n",
    );
    has(&out, "(declare cxx/_ZN1A3addIiEET_S1_");
    has(&out, "(defn cxx/_ZN1A3addIiEET_S1_");
}

#[test]
fn an_explicit_specialisation_of_a_function_template() {
    let out = parse(
        "template <typename T> T id(T x) { return x; }\ntemplate <> int id<int>(int x) { return x + 1; }\nint f() { return id<int>(1); }\n",
    );
    has(
        &out,
        "(template id {:kind :function, :specializes [int]} []",
    );
    has(&out, "(defn cxx/_Z2idIiET_S0_");
}

#[test]
fn a_class_template_in_a_function_templates_signature() {
    let out = parse(
        "template <typename T> struct Box { T v; };\ntemplate <typename T> T open(Box<T> *b) { return b->v; }\nint f(Box<int> *b) { return open<int>(b); }\n",
    );
    has(&out, "(declare cxx/_Z4openIiET_P3BoxIS0_E");
}

#[test]
fn a_partial_specialisation_member_defined_outside() {
    let out = parse(
        "template <typename T> struct S { int f() { return 0; } };\ntemplate <typename T> struct S<T*> { int f(); };\ntemplate <typename T> int S<T*>::f() { return 1; }\nint g() { S<int*> s; return s.f(); }\n",
    );
    has(&out, "(defn cxx/_ZN1SIPiE1fEv");
}

#[test]
fn a_pattern_naming_a_class_template() {
    let out = parse(
        "template <typename T> struct Box { T v; };\ntemplate <typename T> struct S { int f() { return 0; } };\ntemplate <typename T> struct S<Box<T>> { T w; };\nint g() { S<Box<int>> s; s.w = 3; return s.w; }\n",
    );
    has(&out, "(record S<3BoxIiE> [w int])");
}

fn round_trip(source: &str) -> (String, String) {
    let first = import(source);
    let r = cc(&["export"], &first);
    assert_eq!(r.status, 0, "{first}\n{}", r.stderr);
    let second = import(&r.stdout);
    (first, second)
}

fn kept_forms(lisp: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut current = String::new();
    let mut keep = false;
    for line in lisp.lines() {
        if depth == 0 {
            keep = line.starts_with("(template ")
                || line.starts_with("(using")
                || line.starts_with("(namespace-alias ");
            current.clear();
        }
        if keep {
            current.push_str(line);
            current.push('\n');
        }
        for c in line.chars() {
            if c == '(' {
                depth += 1;
            } else if c == ')' {
                depth -= 1;
            }
        }
        if depth == 0 && keep {
            out.push(crate::export::normal(&current));
        }
    }
    out
}

#[test]
fn a_class_template_round_trips_as_lisp() {
    let (first, second) = round_trip(
        "namespace a { template <typename T, typename U = T*> struct Pair { T x; U y; T get() const { return x; } }; }\nint f() { a::Pair<int> p; p.x = 1; return p.get(); }\n",
    );
    no_text(&first);
    let forms = kept_forms(&first);
    assert!(!forms.is_empty(), "{first}");
    assert_eq!(forms, kept_forms(&second), "{first}\n----\n{second}");
}

#[test]
fn a_function_template_round_trips_as_lisp() {
    let (first, second) = round_trip(
        "namespace m { template <typename T> T larger(T a, T b) { return a > b ? a : b; } }\nint f() { return m::larger<int>(1, 2); }\n",
    );
    no_text(&first);
    let forms = kept_forms(&first);
    assert!(!forms.is_empty(), "{first}");
    assert_eq!(forms, kept_forms(&second), "{first}\n----\n{second}");
}

#[test]
fn a_dependent_name_is_a_member_type() {
    let out = parse(
        "template <typename T> struct Holder { typename T::value v; };\nstruct I { typedef int value; };\n",
    );
    has(&out, "(member-type T value)");
    no_text(&out);
}

#[test]
fn using_forms_are_written_at_namespace_and_block_scope() {
    let src = "namespace a { namespace b { int f(int x) { return x; } } }\nusing a::b::f;\nnamespace ab = a::b;\nint g() { using namespace a::b; return f(1); }\n";
    let out = parse(src);
    has(&out, "(using a.b.f)");
    has(&out, "(namespace-alias ab a.b)");
    has(&out, "(using-namespace a.b)");
}

#[test]
fn a_file_with_usings_round_trips() {
    let src = "namespace a { namespace b { int f(int x) { return x; } } }\nusing a::b::f;\nnamespace ab = a::b;\nint g() { using namespace a::b; return f(1); }\n";
    let (first, second) = round_trip(src);
    let exported = cc(&["export"], &first).stdout;
    has(&exported, "using ::a::b::f;");
    has(&exported, "namespace ab = ::a::b;");
    has(&exported, "using namespace ::a::b;");
    assert_eq!(
        kept_forms(&first),
        kept_forms(&second),
        "{first}\n----\n{second}"
    );
}
