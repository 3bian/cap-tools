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

fn fails(source: &str, code: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_ne!(r.status, 0, "{source}\n{}", r.stdout);
    assert!(r.stderr.contains(code), "{source}\n{}", r.stderr);
    r.stderr
}

fn has(text: &str, want: &str) {
    assert!(text.contains(want), "no `{want}` in\n{text}");
}

#[test]
fn a_constexpr_variable_folds_to_its_value() {
    let out = parse(
        "constexpr int square(int x) { return x * x; }\nconstexpr int n = square(3) + 1;\nint f() { return n; }\n",
    );
    has(&out, "(def n {:cpp/constexpr \"constexpr\"} int 10)");
    has(
        &out,
        "(defn cxx/_Z6squarei {:cpp/name \"square\", :cpp/constexpr \"constexpr\"}",
    );
}

#[test]
fn loops_locals_and_recursion_evaluate() {
    let src = "constexpr int sum(int n) { int s = 0; for (int i = 1; i <= n; ++i) { s += i; } return s; }\n\
               constexpr int fact(int n) { return n <= 1 ? 1 : n * fact(n - 1); }\n\
               constexpr int w(int n) { int k = 0; while (true) { if (k == n) break; k++; } return k; }\n\
               static_assert(sum(10) == 55, \"sum\");\nstatic_assert(fact(5) == 120);\nstatic_assert(w(7) == 7);\nint f() { return 0; }\n";
    let out = parse(src);
    assert!(!out.contains("static-assert"), "{out}");
}

#[test]
fn a_failed_static_assert_is_x006() {
    fails("static_assert(1 + 1 == 3, \"no\");\n", "X006");
}

#[test]
fn signed_overflow_in_a_constant_is_x006() {
    let e = fails("constexpr int big = 2147483647 + 1;\n", "X006");
    assert!(e.contains("undefined behaviour"), "{e}");
}

#[test]
fn unsigned_arithmetic_wraps() {
    let out = parse("constexpr unsigned u = 0u - 1u;\nint f() { return 0; }\n");
    has(&out, "4294967295");
}

#[test]
fn if_constexpr_writes_only_the_branch_taken() {
    let out = parse(
        "int f() { if constexpr (sizeof(int) == 4) { return 1; } else { return undeclared_name; } }\n",
    );
    assert!(!out.contains("undeclared_name"), "{out}");
    assert!(!out.contains("(if "), "{out}");
}

#[test]
fn if_constexpr_in_a_template_instance_discards_the_other_branch() {
    let src = "template <typename T> int g(T x) { if constexpr (sizeof(T) <= 4) { return 1; } else { return 2; } }\nint f() { char c = 0; return g(c); }\n";
    let out = parse(src);
    assert!(!out.contains("(if "), "{out}");
}

#[test]
fn type_traits_are_answered_from_the_types() {
    let src = "struct A { virtual void f(); };\nstruct B : A { void f(); };\nstruct E {};\n\
               static_assert(__is_class(A) && __is_polymorphic(B) && __is_base_of(A, B));\n\
               static_assert(__is_empty(E) && !__is_empty(A));\n\
               static_assert(__is_integral(unsigned long) && !__is_integral(float) && __is_pointer(int*));\n\
               static_assert(__is_unsigned(bool) && __is_signed(int) && __is_const(const int));\n\
               int f() { return __is_enum(int) ? 1 : 0; }\n";
    let out = parse(src);
    has(&out, "false");
}

#[test]
fn has_builtin_answers_for_the_trait_rows() {
    let out = parse(
        "#if __has_builtin(__is_class) && __has_builtin(__is_trivially_destructible)\nint yes;\n#endif\n",
    );
    has(&out, "yes");
}

#[test]
fn a_static_assert_the_parse_pass_cannot_answer_goes_to_the_type_pass() {
    let out = parse(
        "extern \"C\" { struct S { int a; char b; }; }\nstatic_assert(sizeof(struct S) == 8);\n",
    );
    has(&out, "(static-assert ");
}

#[test]
fn a_constexpr_function_keeps_its_specifier_in_the_round_trip() {
    let lisp = import("constexpr int one() { return 1; }\nint f() { return one(); }\n");
    let r = cc(&["export"], &lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    has(&r.stdout, "constexpr int one()");
}

#[test]
fn a_member_template_has_its_generic_form_after_its_class() {
    let src = "namespace a { struct A { int v; template <typename T> T add(T x) { return x; } }; }\nint f() { a::A s; s.v = 1; return s.add<int>(2); }\n";
    let out = parse(src);
    let record = out.find("(record a.A").unwrap();
    let generic = out
        .find("(template a.A.add {:kind :member, :of a.A} [(typename T)]")
        .expect(&out);
    assert!(record < generic, "{out}");
    let lisp = import(src);
    let r = cc(&["export"], &lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    let class = r.stdout.find("struct A {").expect(&r.stdout);
    let member = r.stdout.find("template <typename T>").expect(&r.stdout);
    let close = r.stdout[class..].find("};").unwrap() + class;
    assert!(class < member && member < close, "{}", r.stdout);
}

#[test]
fn delete_of_a_polymorphic_object_calls_d0_through_the_vtable() {
    let src =
        "struct B { virtual ~B() {} };\nstruct D : B { ~D() {} };\nvoid f(B *p) { delete p; }\n";
    let out = parse(src);
    has(&out, "__deleting) __cap_delete.");
    let body = &out[out.find("(defn cxx/_Z1fP1B").unwrap()..];
    assert!(
        !body[..body.find("\n(").unwrap_or(body.len())].contains("_ZdlPv"),
        "{out}"
    );
}

fn line_with<'a>(text: &'a str, want: &str) -> &'a str {
    text.lines()
        .find(|l| l.contains(want))
        .unwrap_or_else(|| panic!("no `{want}` in\n{text}"))
}

#[test]
fn compile_time_functions_are_const_and_values_are_const_defs() {
    let src = "constexpr int square(int x) { return x * x; }\n\
               consteval int three() { return 3; }\n\
               constexpr int n = square(3) + 1;\n\
               int f() { return n + three(); }\n";
    let out = import(src);
    let sq = line_with(&out, "(defn cxx/_Z6squarei");
    assert!(sq.contains(":const true"), "{sq}");
    assert!(!sq.contains(":cpp/constexpr"), "{sq}");
    let th = line_with(&out, "(defn cxx/_Z5threev");
    assert!(th.contains(":const true"), "{th}");
    assert!(th.contains(":cpp/constexpr \"consteval\""), "{th}");
    has(&out, "(def ^:const n i32 (the i32 10))");
    let r = cc(&["export"], &out);
    assert_eq!(r.status, 0, "{out}\n{}", r.stderr);
    has(&r.stdout, "constexpr int square(");
    has(&r.stdout, "consteval int three(");
    has(&r.stdout, "constexpr int n = 10;");
}

#[test]
fn anonymous_namespace_functions_are_private() {
    let out = import(
        "namespace { int helper(int x) { return x + 1; } }\nint f() { return helper(1); }\n",
    );
    let h = line_with(&out, "_ZN12_GLOBAL__N_16helperEi {");
    assert!(h.starts_with("(defn "), "{h}");
    assert!(h.contains(":private true"), "{h}");
    assert!(!h.contains(":static true"), "{h}");
    let f = line_with(&out, "(defn cxx/_Z1fv");
    assert!(!f.contains(":private"), "{f}");
}
