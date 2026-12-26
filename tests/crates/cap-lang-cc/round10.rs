// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;
use crate::typing::typed;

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

fn round_trips(args: &[&str], source: &str) -> String {
    let mut all = args.to_vec();
    all.push("import");
    let first = cc(&all, source);
    assert_eq!(first.status, 0, "{source}\n{}", first.stderr);
    let r = cc(&["export"], &first.stdout);
    assert_eq!(r.status, 0, "{}\n{}", first.stdout, r.stderr);
    let second = cc(&all, &r.stdout);
    assert_eq!(second.status, 0, "{}\n{}", r.stdout, second.stderr);
    assert_eq!(
        crate::export::normal(&first.stdout),
        crate::export::normal(&second.stdout),
        "export:\n{}",
        r.stdout
    );
    r.stdout
}

fn line<'a>(out: &'a str, head: &str) -> &'a str {
    out.lines()
        .find(|l| l.starts_with(head))
        .unwrap_or_else(|| panic!("no `{head}` in:\n{out}"))
}

const RES: &str = "extern \"C\" int puts(const char *s);\n\
    struct Res { Res(int k) : n(k) {} ~Res() { puts(\"bye\"); } int n; };\n";

#[test]
fn capture_fields_say_how_they_were_captured_after_typing() {
    let out = import(
        "int f(int a) {\n    int *p = &a;\n    auto g = [p, &a]() -> int { return *p + a; };\n    return g();\n}\n",
    );
    let record = line(&out, "(record __cap_lambda_1");
    assert!(
        record.contains("p (ptr i32)") && record.contains(":cpp/capture :copy}"),
        "{out}"
    );
    assert!(
        record.contains("a (ptr i32)") && record.contains(":cpp/capture :ref}"),
        "{out}"
    );
}

#[test]
fn a_captured_pointer_and_a_reference_capture_export_apart() {
    let c = round_trips(
        &["--language", "c++"],
        "int f(int a) {\n    int *p = &a;\n    auto g = [p, &a]() -> int { return *p + a; };\n    return g();\n}\n",
    );
    assert!(c.contains("[p, &a]"), "{c}");
    assert!(c.contains("(*p)") || c.contains("*p"), "{c}");
}

#[test]
fn a_forwarding_auto_parameter_is_marked() {
    let out =
        parsed("void f(int a) {\n    auto bump = [](auto &&x) { x = x + 1; };\n    bump(a);\n}\n");
    let head = line(&out, "(defn cxx/_ZNK14__cap_lambda_1clI");
    assert!(
        head.contains("x (lease write int) {:cpp/auto :forward}"),
        "{out}"
    );
}

#[test]
fn an_rvalue_to_a_forwarding_auto_parameter_is_x005() {
    let out = import("void f() {\n    auto bump = [](auto &&x) { return x; };\n    bump(5);\n}\n");
    assert!(out.contains("__cap_lambda_1"), "{out}");
}

#[test]
fn a_copy_of_this_is_the_field_self() {
    let out = parsed(
        "struct S {\n    int n;\n    int get() { auto g = [*this]() { return n; }; return g(); }\n};\n",
    );
    assert!(out.contains("[__self S {:cpp/capture :copy}]"), "{out}");
    assert!(
        out.contains("(make __cap_lambda_1 {:__self (deref this)})"),
        "{out}"
    );
    assert!(
        out.contains("(addr-of (field (deref this) __self))"),
        "{out}"
    );
}

#[test]
fn a_lambda_may_return_a_deduced_reference() {
    let src = "int f(int a) {\n    auto g = [&]() -> auto & { return a; };\n    return g();\n}\n";
    let out = parsed(src);
    assert!(
        line(&out, "(defn cxx/_ZNK14__cap_lambda_1clEv").contains("(lease write __auto_type)"),
        "{out}"
    );
    assert!(
        out.contains("(return (borrow-mut (deref (field (deref this) a))))"),
        "{out}"
    );
    assert!(
        out.contains("(deref (call cxx/_ZNK14__cap_lambda_1clEv (addr-of g)))"),
        "{out}"
    );
    let typed = import(src);
    assert!(
        line(&typed, "(defn cxx/_ZNK14__cap_lambda_1clEv").contains("(lease write i32"),
        "{typed}"
    );
}

#[test]
fn an_object_with_a_destructor_captured_by_copy_is_owned_by_the_closure() {
    let out = parsed(&format!(
        "{RES}int f() {{ Res r(1); auto g = [r]() {{ return r.n; }}; return g(); }}\n"
    ));
    assert!(
        line(&out, "(record __cap_lambda_1").contains(":destructor "),
        "{out}"
    );
    assert!(out.contains("(move __cap_copy."), "{out}");
    assert!(out.contains("(defn cxx/_ZN14__cap_lambda_1D1Ev"), "{out}");
}

#[test]
fn atomic_builtins_are_atoms_on_a_view() {
    let out = typed(
        &[],
        "int f(int *p, int *e) {\n\
         int a = __atomic_load_n(p, __ATOMIC_ACQUIRE);\n\
         __atomic_store_n(p, a, __ATOMIC_RELEASE);\n\
         a = __atomic_exchange_n(p, 2, __ATOMIC_SEQ_CST);\n\
         a = __atomic_fetch_add(p, 1, __ATOMIC_RELAXED);\n\
         a = __atomic_or_fetch(p, 4, __ATOMIC_SEQ_CST);\n\
         return __atomic_compare_exchange_n(p, e, 3, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);\n}\n",
    );
    assert!(
        out.contains("(deref (deref (cast (ptr (atom i32)) p)))"),
        "{out}"
    );
    assert!(
        out.contains("(reset! (cast (ptr (atom i32)) p) a)"),
        "{out}"
    );
    assert!(
        out.contains("(reset-vals! (cast (ptr (atom i32)) p) (the i32 2))"),
        "{out}"
    );
    assert!(
        out.contains("(field ^{:order :relaxed} (swap-vals! (cast (ptr (atom i32)) p) add.wrap (the i32 1)) 0)"),
        "{out}"
    );
    assert!(
        out.contains("(swap! (cast (ptr (atom i32)) p) or (the i32 4))"),
        "{out}"
    );
    assert!(
        out.contains("(compare-and-set-vals! (cast (ptr (atom i32)) p) (deref e) (the i32 3))]"),
        "{out}"
    );
    assert!(
        out.contains(" 0) true (begin (set! (deref e) (field __cap_cas"),
        "{out}"
    );
    assert!(!out.contains("(compare-and-set! "), "{out}");
}

#[test]
fn every_compare_exchange_is_one_compare_and_set_vals() {
    for (call, desired, meta) in [
        (
            "__atomic_compare_exchange_n(p, e, 3, 1, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)",
            " (the i32 3))]",
            "(let [^{:c/weak true} __cap_cas.",
        ),
        (
            "__atomic_compare_exchange_n(p, e, 3, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)",
            " (the i32 3))]",
            "(let [__cap_cas.",
        ),
        (
            "__atomic_compare_exchange(p, e, d, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)",
            " (deref d))]",
            "(let [^{:c/by-pointer true} __cap_cas.",
        ),
        (
            "__atomic_compare_exchange(p, e, d, 1, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST)",
            " (deref d))]",
            "(let [^{:c/weak true, :c/by-pointer true} __cap_cas.",
        ),
    ] {
        let source = format!("int f(int *p, int *e, int *d) {{\n    return {call};\n}}\n");
        let out = typed(&[], &source);
        let want = format!("(compare-and-set-vals! (cast (ptr (atom i32)) p) (deref e){desired}");
        assert!(out.contains(&want), "{call}: {out}");
        assert!(out.contains(meta), "{call}: {out}");
        let first = crate::typing::typed_run(&[], &source);
        assert_eq!(first.status, 0, "{}", first.stderr);
        let r = cc(&["export"], &first.stdout);
        assert_eq!(r.status, 0, "{}\n{}", first.stdout, r.stderr);
        assert!(r.stdout.contains(call), "{call}: {}", r.stdout);
        let again = typed(&[], &r.stdout);
        assert_eq!(out, again, "export:\n{}", r.stdout);
    }
    for which in ["strong", "weak"] {
        let source = format!(
            "int f(_Atomic int *p, int *e) {{\n    return __c11_atomic_compare_exchange_{which}(p, e, 3, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);\n}}\n"
        );
        let out = typed(&[], &source);
        assert!(out.contains("(compare-and-set-vals! "), "{which}: {out}");
        assert_eq!(
            out.contains("^{:c/weak true}"),
            which == "weak",
            "{which}: {out}"
        );
    }
}

#[test]
fn atomic_builtins_work_on_a_cpp_member() {
    let out = import(
        "struct A {\n    int v;\n    int load() { return __atomic_load_n(&v, __ATOMIC_SEQ_CST); }\n    int add(int k) { return __atomic_fetch_add(&v, k, __ATOMIC_SEQ_CST); }\n};\nint f(A *a) { return a->load() + a->add(1); }\n",
    );
    assert!(
        out.contains("(deref (deref (cast (ptr (atom i32)) (addr-of (field (deref this) v)))))"),
        "{out}"
    );
    assert!(out.contains("(field (swap-vals! (cast (ptr (atom i32)) (addr-of (field (deref this) v))) add.wrap k) 0)"), "{out}");
}

#[test]
fn atomic_builtins_round_trip() {
    let c = round_trips(
        &[],
        "int f(int *p, int *e) {\n    __atomic_store_n(p, 1, __ATOMIC_SEQ_CST);\n    int a = __atomic_fetch_sub(p, 1, __ATOMIC_SEQ_CST);\n    return a + __atomic_compare_exchange_n(p, e, 3, 0, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);\n}\n",
    );
    assert!(c.contains("__atomic_fetch_sub("), "{c}");
}

#[test]
fn a_c11_atomic_object_is_an_atom() {
    let out = typed(&[], "_Atomic int x;\nint f(void) { x = 3; return x; }\n");
    assert!(out.contains("(atom i32)"), "{out}");
    assert!(out.contains("(reset! x (the i32 3))"), "{out}");
    assert!(out.contains("(deref x)"), "{out}");
    assert!(
        out.contains("^{:atom/call :generic} (reset! x (the i32 3))"),
        "{out}"
    );
    assert!(out.contains("^{:atom/call :generic} (deref x)"), "{out}");
    assert!(!out.contains("c/plain"), "{out}");
    let c = round_trips(
        &[],
        "int f(_Atomic int *p, int v) {\n    *p = v;\n    return *p + 1;\n}\n",
    );
    assert!(c.contains("int _Atomic *p"), "{c}");
    assert!(!c.contains("__atomic_"), "{c}");
    let v = typed(
        &[],
        "int f(_Atomic int *p, int v) { return (*p = v) + 1; }\n",
    );
    assert!(
        v.contains("(add.trap ^{:atom/call :generic} (reset! (deref p) v) (the i32 1))"),
        "{v}"
    );
    let r = crate::typing::typed_run(&[], "_Atomic int x;\nvoid f(void) { x += 1; }\n");
    assert_ne!(r.status, 0, "{}", r.stdout);
    assert!(r.stderr.contains("X005"), "{}", r.stderr);
}

#[test]
fn an_opaque_c_struct_is_a_declared_record() {
    let out = typed(
        &[],
        "struct foo;\nstruct foo *g(struct foo *p) { return p; }\n",
    );
    assert!(out.contains("(declare-record foo)"), "{out}");
    assert!(out.contains("[p (ptr foo)] (ptr foo)"), "{out}");
}

#[test]
fn a_typedef_names_an_unnamed_struct() {
    let out = typed(
        &[],
        "typedef struct { int a; } T;\nint g(T *t) { return t->a; }\n",
    );
    assert!(
        out.contains("(record T {:repr :c, :c/typedef true} [a i32])"),
        "{out}"
    );
}

#[test]
fn a_cpp_union_has_a_plain_name() {
    let out = import("union U { int a; float b; };\nint g(U *u) { return u->a; }\n");
    assert!(out.contains("(union U {:repr :c"), "{out}");
}
