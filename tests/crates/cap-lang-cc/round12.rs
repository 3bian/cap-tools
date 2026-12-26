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

fn round_trips(source: &str) -> String {
    let first = cc(&["--language", "c++", "import"], source);
    assert_eq!(first.status, 0, "{source}\n{}", first.stderr);
    let r = cc(&["export"], &first.stdout);
    assert_eq!(r.status, 0, "{}\n{}", first.stdout, r.stderr);
    let second = cc(&["--language", "c++", "import"], &r.stdout);
    assert_eq!(second.status, 0, "{}\n{}", r.stdout, second.stderr);
    assert_eq!(
        crate::export::normal(&first.stdout),
        crate::export::normal(&second.stdout),
        "export:\n{}",
        r.stdout
    );
    r.stdout
}

const RANGE: &str =
    "struct R { int a[3]; int *begin() { return a; } int *end() { return a + 3; } };\n";

#[test]
fn a_range_for_round_trips_as_a_range_for() {
    let first = import(&format!(
        "{RANGE}int f(R &r) {{ int s = 0; for (auto &x : r) s += x; return s; }}\n"
    ));
    let r1 = cc(&["export"], &first);
    assert_eq!(r1.status, 0, "{first}\n{}", r1.stderr);
    assert!(r1.stdout.contains("for (int & x : r)"), "{}", r1.stdout);
    let second = import(&r1.stdout);
    let r2 = cc(&["export"], &second);
    assert_eq!(r2.status, 0, "{second}\n{}", r2.stderr);
    assert_eq!(r1.stdout, r2.stdout);
}

#[test]
fn a_range_for_over_an_array_round_trips() {
    let out = round_trips(
        "int f() { int a[4] = {1, 2, 3, 4}; int s = 0; for (int x : a) { s += x; } return s; }\n",
    );
    assert!(out.contains(" : a)"), "{out}");
}

const PAIR: &str = "struct P { int first; char *second; };\nP g();\n";

#[test]
fn a_structured_binding_reads_the_fields() {
    let out = parsed(&format!(
        "{PAIR}int f() {{ auto [n, s] = g(); return n + *s; }}\n"
    ));
    assert!(out.contains("(local __cap_bind_1"), "{out}");
    assert!(out.contains("(field __cap_bind_1 first)"), "{out}");
    assert!(out.contains("(field __cap_bind_1 second)"), "{out}");
}

#[test]
fn a_structured_binding_of_an_array_reads_its_elements() {
    let out = parsed("int f() { int a[2] = {1, 2}; auto &[x, y] = a; return x + y; }\n");
    assert!(out.contains("(local __cap_bind_1"), "{out}");
    assert!(out.contains("(local y"), "{out}");
}

#[test]
fn a_structured_binding_with_too_many_names_is_refused() {
    let r = cc(
        &["--language", "c++", "import"],
        &format!("{PAIR}int f() {{ auto [a, b, c] = g(); return a; }}\n"),
    );
    assert_ne!(r.status, 0, "{}", r.stdout);
    assert!(r.stderr.contains("X005"), "{}", r.stderr);
}

#[test]
fn a_structured_binding_round_trips() {
    let out = round_trips(&format!(
        "{PAIR}int f() {{ auto [n, s] = g(); return n; }}\n"
    ));
    assert!(out.contains("auto [n, s] = g();"), "{out}");
}

#[test]
fn an_auto_reference_is_still_a_declarator() {
    let out = parsed("int f(int y) { auto &x = y; x = 2; return y; }\n");
    assert!(out.contains("(local x"), "{out}");
}

#[test]
fn a_member_reference_result_round_trips() {
    let out = round_trips(
        "struct V { int a[4]; int &front() { return a[0]; } };\n\
         int f(V &v) { v.front() = 1; return v.front(); }\n",
    );
    assert!(!out.contains("*(v"), "{out}");
}

#[test]
fn a_subscript_operator_round_trips_as_a_subscript() {
    let first = import(
        "struct V { int a[4]; int &operator[](int i) { return a[i]; } };\n\
         int f() { V v; v[1] = 2; return v[1]; }\n",
    );
    let r1 = cc(&["export"], &first);
    assert_eq!(r1.status, 0, "{first}\n{}", r1.stderr);
    assert!(r1.stdout.contains("v[1] = 2"), "{}", r1.stdout);
    let second = import(&r1.stdout);
    let r2 = cc(&["export"], &second);
    assert_eq!(r2.status, 0, "{second}\n{}", r2.stderr);
    assert_eq!(r1.stdout, r2.stdout);
}

#[test]
fn a_variadic_template_warns_that_it_has_no_body() {
    let r = cc(
        &["--language", "c++"],
        "template <typename... Args> int count(Args... args) { return sizeof...(Args); }\n\
         int f() { return count(1); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(template count {:kind :function} [(typename Args {:pack true})]"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_bodiless_generic_form_exports_as_a_comment() {
    let lisp = import(
        "template <typename T, typename... Args> T first(T t, Args... args) { return t; }\n",
    );
    let r = cc(&["export"], &lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    assert!(
        r.stdout
            .contains("template <typename T, typename ... Args>\nT first(T t, Args ...args)"),
        "{}",
        r.stdout
    );
}

#[test]
fn long_follows_the_target_in_deduction() {
    let source = "template <typename T> T max(T a, T b) { return a < b ? b : a; }\n\
                  long f(long l, unsigned u) { return max(l + u, 0ul); }\n";
    let r = cc(&["--language", "c++", "--target", "rv32imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("cxx/_Z3maxImET_S0_S0_"), "{}", r.stdout);
    let r = cc(
        &["--language", "c++", "--target", "rv64imac"],
        "template <typename T> T max(T a, T b) { return a < b ? b : a; }\n\
         long f(long l, unsigned u) { return max(l + u, 0l); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("cxx/_Z3maxIlET_S0_S0_"), "{}", r.stdout);
}

#[test]
fn a_closure_returning_auto_reference_keeps_it() {
    let out =
        parsed("int f(int y) { auto g = [&]() -> auto & { return y; }; g() = 3; return y; }\n");
    assert!(out.contains(":cpp/auto \"ref\""), "{out}");
}

#[test]
fn a_closure_returning_auto_reference_round_trips() {
    let out = round_trips(
        "int f(int y) { auto g = [&]() -> auto & { return y; }; g() = 3; return y; }\n",
    );
    assert!(out.contains("-> auto &"), "{out}");
}

#[test]
fn a_non_type_parameter_is_bound_to_its_value() {
    let out = parsed(
        "template <unsigned N> unsigned twice() { return N + N; }\n\
         unsigned f() { return twice<3>(); }\n",
    );
    assert!(out.contains("cxx/_Z5twiceILj3EEjv"), "{out}");
    assert!(out.contains("(the unsigned 3)"), "{out}");
}

#[test]
fn a_non_type_parameter_has_a_bodiless_generic_form() {
    let r = cc(
        &["--language", "c++"],
        "template <int N> int get() { return N; }\nint f() { return get<2>(); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(template get {:kind :function} [(value N int)]"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_class_template_takes_a_value_and_a_default() {
    let out = parsed(
        "template <typename T, int N = 4> struct Buf { T a[N]; };\n\
         int f() { Buf<char> b; Buf<int, 2> c; return sizeof(b.a) + sizeof(c.a); }\n",
    );
    assert!(
        out.contains("Buf<cLi4EE>") || out.contains("Buf<cLi4E>"),
        "{out}"
    );
    assert!(out.contains("Buf<iLi2E>"), "{out}");
}

#[test]
fn if_constexpr_reads_a_non_type_argument() {
    let out = parsed(
        "template <bool B> int pick() { if constexpr (B) { return 1; } else { return 2; } }\n\
         int f() { return pick<true>() + pick<false>(); }\n",
    );
    assert!(out.contains("cxx/_Z4pickILb1EEiv"), "{out}");
    assert!(out.contains("cxx/_Z4pickILb0EEiv"), "{out}");
}
