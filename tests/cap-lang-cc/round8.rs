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

fn round_trips(source: &str) {
    let first = import(source);
    let r = cc(&["export"], &first);
    assert_eq!(r.status, 0, "{first}\n{}", r.stderr);
    let second = import(&r.stdout);
    assert_eq!(
        crate::export::normal(&first),
        crate::export::normal(&second),
        "export:\n{}",
        r.stdout
    );
}

const RES: &str = "extern \"C\" int puts(const char *s);\n\
    struct Res { Res(int k) : n(k) {} ~Res() { puts(\"bye\"); } int n; };\n\
    int peek(const Res &r) { return r.n; }\n";

#[test]
fn assignment_calls_the_made_copy_assignment_not_set() {
    let out = parsed(&format!("{RES}void f() {{ Res a(1); Res b(2); a = b; }}\n"));
    assert!(
        out.contains("(call cxx/_ZN3ResaSERKS_ (addr-of a) (borrow b))"),
        "{out}"
    );
    assert!(!out.contains("(set! a b)"), "{out}");
    assert!(
        out.contains("(defn cxx/_ZN3ResaSERKS_ {:cpp/made \"copy\"}"),
        "{out}"
    );
    assert!(
        out.contains("(defn cxx/_ZN3ResC1ERKS_ {:cpp/made \"copy\"}"),
        "{out}"
    );
}

#[test]
fn a_copy_initialisation_calls_the_copy_constructor() {
    let out = parsed(&format!("{RES}void f() {{ Res a(1); Res c = a; }}\n"));
    assert!(
        out.contains("(call cxx/_ZN3ResC1ERKS_ (addr-of c) (borrow a))"),
        "{out}"
    );
}

#[test]
fn a_class_without_a_destructor_is_still_assigned_by_set() {
    let out = parsed("struct P { int x; };\nvoid f() { P a; P b; a = b; }\n");
    assert!(out.contains("(set! a b)"), "{out}");
    assert!(!out.contains("aSERKS_"), "{out}");
}

#[test]
fn a_temporary_is_bound_for_its_full_expression() {
    let out = parsed(&format!(
        "{RES}int f() {{ int k = 0; k = peek(Res(3)); return k; }}\n"
    ));
    assert!(out.contains("(begin (local __cap_tmp.1 Res) "), "{out}");
    assert!(
        out.contains("(borrow (deref (begin (call cxx/_ZN3ResC1Ei (addr-of __cap_tmp.1) (the int 3)) (addr-of __cap_tmp.1))))"),
        "{out}"
    );
}

#[test]
fn a_temporary_under_a_logical_operator_is_x005() {
    let out = parsed(&format!(
        "{RES}int f(int k) {{ return k && peek(Res(3)); }}\n"
    ));
    assert!(out.contains("cxx/_ZN3ResC1Ei"), "{out}");
}

#[test]
fn a_returned_temporary_is_moved() {
    let out = parsed(&format!("{RES}Res make() {{ return Res(4); }}\n"));
    assert!(
        out.contains("(return (begin (local __cap_tmp.1 Res) (call cxx/_ZN3ResC1Ei (addr-of __cap_tmp.1) (the int 4)) (move __cap_tmp.1)))"),
        "{out}"
    );
}

#[test]
fn a_local_initialised_from_a_temporary_is_constructed_in_place() {
    let out = parsed(&format!("{RES}void f() {{ Res x = Res(5); }}\n"));
    assert!(
        out.contains("(call cxx/_ZN3ResC1Ei (addr-of x) (the int 5))"),
        "{out}"
    );
    assert!(!out.contains("__cap_tmp"), "{out}");
}

#[test]
fn a_by_value_parameter_is_a_lease_of_the_callers_copy() {
    let out = parsed(&format!(
        "{RES}int take(Res r) {{ return r.n; }}\nint use() {{ Res a(1); return take(a); }}\n"
    ));
    assert!(out.contains("cxx/_Z4take3Res"), "{out}");
    assert!(out.contains("[r (lease write Res)]"), "{out}");
    assert!(
        out.contains("(borrow-mut (deref (begin (call cxx/_ZN3ResC1ERKS_ (addr-of __cap_copy.1) (borrow a)) (addr-of __cap_copy.1))))"),
        "{out}"
    );
    assert!(out.contains("(local __cap_copy.1 Res)"), "{out}");
}

#[test]
fn a_temporary_given_by_value_is_passed_as_it_is() {
    let out = parsed(&format!(
        "{RES}int take(Res r) {{ return r.n; }}\nint use() {{ return take(Res(2)); }}\n"
    ));
    assert!(
        out.contains(
            "(borrow-mut (deref (begin (call cxx/_ZN3ResC1Ei (addr-of __cap_tmp.1) (the int 2))"
        ),
        "{out}"
    );
    assert!(!out.contains("__cap_copy"), "{out}");
}

#[test]
fn copies_temporaries_and_by_value_parameters_round_trip() {
    round_trips(&format!(
        "{RES}int take(Res r) {{ return r.n; }}\n\
         int use() {{ Res a(1); Res b(2); a = b; Res c = a; int k = peek(Res(3)); return k + take(a) + take(Res(4)); }}\n\
         Res make() {{ return Res(5); }}\n"
    ));
}

#[test]
fn a_lambda_is_a_closure_record_and_its_call_operator() {
    let out = parsed(
        "int f(int a, int b) {\n    auto add = [a, &b](int x) -> int { return a + b + x; };\n    return add(1);\n}\n",
    );
    assert!(out.contains("(record __cap_lambda_1 {:cpp/lambda true} [a int {:cpp/capture :copy}, b (ptr int) {:cpp/capture :ref}])"), "{out}");
    assert!(
        out.contains("(defn cxx/_ZNK14__cap_lambda_1clEi {:private true} [this "),
        "{out}"
    );
    assert!(out.contains("(deref (field (deref this) b))"), "{out}");
    assert!(
        out.contains("(make __cap_lambda_1 {:a a, :b (addr-of b)})"),
        "{out}"
    );
    assert!(
        out.contains("(call cxx/_ZNK14__cap_lambda_1clEi (addr-of add) (the int 1))"),
        "{out}"
    );
}

#[test]
fn a_default_capture_takes_the_locals_the_body_names() {
    let out = parsed(
        "void f(int n) {\n    int k = 2;\n    auto g = [&]() { k = k + n; };\n    g();\n}\n",
    );
    assert!(out.contains("(record __cap_lambda_1 {:cpp/lambda true} [k (ptr int) {:cpp/capture :ref}, n (ptr int) {:cpp/capture :ref}])"), "{out}");
    assert!(
        out.contains("(make __cap_lambda_1 {:k (addr-of k), :n (addr-of n)})"),
        "{out}"
    );
}

#[test]
fn lambda_gaps_are_x005() {
    let out =
        parsed("struct S { int n; int f() { auto g = [*this]() { return n; }; return g(); } };\n");
    assert!(out.contains("[__self S {:cpp/capture :copy}]"), "{out}");
}
