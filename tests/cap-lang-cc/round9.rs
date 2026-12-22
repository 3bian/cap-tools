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

fn line<'a>(out: &'a str, head: &str) -> &'a str {
    out.lines()
        .find(|l| l.starts_with(head))
        .unwrap_or_else(|| panic!("no `{head}` in:\n{out}"))
}

const RES: &str = "extern \"C\" int puts(const char *s);\n\
    struct Res { Res(int k) : n(k) {} ~Res() { puts(\"bye\"); } int n; int same(Res o) { return o.n; } };\n";

#[test]
fn the_made_copy_assignment_returns_a_write_lease_of_this() {
    let out = parsed(&format!("{RES}void f() {{ Res a(1); Res b(2); a = b; }}\n"));
    let head = line(&out, "(defn cxx/_ZN3ResaSERKS_");
    assert!(
        head.contains("other (lease read Res)] (lease write Res)"),
        "{out}"
    );
    assert!(out.contains("(return (borrow-mut (deref this)))"), "{out}");
}

#[test]
fn a_by_value_parameter_of_the_class_being_defined_is_a_lease() {
    let out = parsed(&format!(
        "{RES}int g() {{ Res a(1); Res b(2); return a.same(b); }}\n"
    ));
    let head = line(&out, "(declare cxx/_ZN3Res4sameES_");
    assert!(head.contains("o (lease write Res)"), "{out}");
    assert!(out.contains("__cap_copy."), "{out}");
}

#[test]
fn a_lambda_result_is_deduced_by_the_type_pass() {
    let out = parsed("int f(int a) {\n    auto g = [a]() { return a + 1; };\n    return g();\n}\n");
    assert!(
        line(&out, "(defn cxx/_ZNK14__cap_lambda_1clEv").contains("] __auto_type"),
        "{out}"
    );
    let typed =
        import("int f(int a) {\n    auto g = [a]() { return a + 1; };\n    return g();\n}\n");
    let head = line(&typed, "(defn cxx/_ZNK14__cap_lambda_1clEv");
    assert!(
        head.ends_with("] i32") || head.contains("] i32 "),
        "{typed}"
    );
}

#[test]
fn a_generic_lambda_is_instantiated_per_call() {
    let src = "long f(int a, long b) {\n    auto g = [](auto x) { return x; };\n    return g(a) + g(b);\n}\n";
    let out = parsed(src);
    assert!(
        out.contains("(record __cap_lambda_1 {:cpp/lambda true} [])"),
        "{out}"
    );
    assert!(
        out.contains("(call cxx/_ZNK14__cap_lambda_1clIiEEDaT_ (addr-of g) a)"),
        "{out}"
    );
    assert!(
        out.contains("(call cxx/_ZNK14__cap_lambda_1clIlEEDaT_ (addr-of g) b)"),
        "{out}"
    );
    assert!(
        line(&out, "(defn cxx/_ZNK14__cap_lambda_1clIiEEDaT_").contains("x int {:cpp/auto true}"),
        "{out}"
    );
    assert!(
        out.find("(defn cxx/_ZNK14__cap_lambda_1clIlEEDaT_")
            .unwrap()
            < out.find("(defn cxx/_Z1fil").unwrap(),
        "{out}"
    );
}

#[test]
fn an_auto_reference_parameter_is_a_lease_of_the_argument() {
    let out =
        parsed("void f(int a) {\n    auto bump = [](auto &x) { x = x + 1; };\n    bump(a);\n}\n");
    assert!(
        out.contains("(call cxx/_ZNK14__cap_lambda_1clIiEEvRT_ (addr-of bump) (borrow-mut a))"),
        "{out}"
    );
}

#[test]
fn a_lambda_captures_this_and_reaches_members_through_it() {
    let out = parsed(
        "struct S {\n    int n;\n    int get() { auto g = [this]() { return n; }; return g(); }\n    int all() { auto h = [&]() { return n + get(); }; return h(); }\n};\n",
    );
    assert!(
        out.contains("(record __cap_lambda_1 {:cpp/lambda true} [__this (ptr S)])"),
        "{out}"
    );
    assert!(
        out.contains("(field (deref (field (deref this) __this)) n)"),
        "{out}"
    );
    assert!(
        out.contains("(make __cap_lambda_1 {:__this this})"),
        "{out}"
    );
    assert!(
        out.contains("(call cxx/_ZN1S3getEv (field (deref this) __this))"),
        "{out}"
    );
}

#[test]
fn an_init_capture_is_a_field_of_its_value_type() {
    let out = parsed(
        "int f(int a) {\n    auto g = [k = a, &r = a]() { return k + r; };\n    return g();\n}\n",
    );
    assert!(out.contains("(record __cap_lambda_1 {:cpp/lambda true} [k int {:cpp/capture :copy}, r (ptr int) {:cpp/capture :ref}])"), "{out}");
    assert!(
        out.contains("(make __cap_lambda_1 {:k a, :r (addr-of a)})"),
        "{out}"
    );
}

#[test]
fn a_function_template_call_deduces_its_arguments() {
    let out =
        parsed("template <typename T> T id(T x) { return x; }\nint f(int a) { return id(a); }\n");
    assert!(out.contains("(call cxx/_Z2idIiET_S0_ a)"), "{out}");
}

#[test]
fn a_lambda_given_to_a_function_template_is_its_argument() {
    let out = parsed(
        "template <typename F> int apply(F f) { return f(1); }\nint g(int a) { return apply([a](int x) -> int { return a + x; }); }\n",
    );
    assert!(out.contains("_Z5applyI14__cap_lambda_1EiT_"), "{out}");
    assert!(
        out.contains("(call cxx/_ZNK14__cap_lambda_1clEi (addr-of f) (the int 1))"),
        "{out}"
    );
}

#[test]
fn lambdas_round_trip() {
    round_trips(
        "int f(int a, int b) {\n    auto add = [a, &b](int x) -> int { return a + b + x; };\n    return add(1);\n}\n",
    );
    round_trips(
        "int f(int a) {\n    int *p = &a;\n    auto g = [p, &a]() -> int { return *p + a; };\n    return g();\n}\n",
    );
}

#[test]
fn a_generic_lambda_round_trips() {
    round_trips(
        "long f(int a, long b) {\n    auto g = [](auto x) { return x; };\n    return g(a) + g(b);\n}\n",
    );
}
