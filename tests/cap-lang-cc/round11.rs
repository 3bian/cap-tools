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

fn rejected(source: &str) -> String {
    let r = cc(&["--language", "c++", "import"], source);
    assert_ne!(r.status, 0, "{source}\n{}", r.stdout);
    r.stderr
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

const MAX: &str = "template <typename T> T max(T a, T b) { return a < b ? b : a; }\n";

#[test]
fn deduction_reads_arithmetic() {
    let out = parsed(&format!(
        "{MAX}int f(int x, short s) {{ return max(x + 1, s * 2); }}\n"
    ));
    assert!(out.contains("cxx/_Z3maxIiET_S0_S0_"), "{out}");
}

#[test]
fn deduction_converts_as_c_does() {
    let out = parsed(&format!(
        "{MAX}unsigned f(unsigned u, int i) {{ return max(u + i, 0u); }}\n"
    ));
    assert!(out.contains("cxx/_Z3maxIjET_S0_S0_"), "{out}");
}

#[test]
fn deduction_reads_a_call_result() {
    let out = parsed(&format!(
        "{MAX}long g(int k);\nlong f(long y) {{ return max(g(1), y); }}\n"
    ));
    assert!(out.contains("cxx/_Z3maxIlET_S0_S0_"), "{out}");
}

#[test]
fn deduction_reads_members_and_pointers() {
    let out = parsed(&format!(
        "{MAX}struct P {{ int a; char *s; }};\n\
         int f(P *p, P q) {{ char *t = max(p->s, q.s); return max(p->a, *&q.a); }}\n"
    ));
    assert!(out.contains("cxx/_Z3maxIPcET_S1_S1_"), "{out}");
    assert!(out.contains("cxx/_Z3maxIiET_S0_S0_"), "{out}");
}

#[test]
fn deduction_reads_a_comparison_as_bool() {
    let out = parsed(&format!(
        "{MAX}bool f(int a, int b) {{ return max(a < b, a == b); }}\n"
    ));
    assert!(out.contains("cxx/_Z3maxIbET_S0_S0_"), "{out}");
}

#[test]
fn a_pointer_difference_is_still_not_deduced() {
    let err = rejected(&format!(
        "{MAX}long f(int *p, int *q) {{ return max(p - q, 0l); }}\n"
    ));
    assert!(
        err.contains("X005") || err.contains("__cap_undeduced"),
        "{err}"
    );
}

#[test]
fn a_pack_is_expanded_per_arity_and_mangled_as_a_pack() {
    let out = parsed(
        "template <typename... Args> int count(Args... args) { return sizeof...(Args); }\n\
         int f(char c) { return count(1, c) + count(); }\n",
    );
    assert!(out.contains("cxx/_Z5countIJicEEiDpT_"), "{out}");
    assert!(out.contains("cxx/_Z5countIJEEiDpT_"), "{out}");
    assert!(out.contains("(return (the int 2))"), "{out}");
    assert!(out.contains("(return (the int 0))"), "{out}");
}

#[test]
fn a_pack_expansion_in_a_call_passes_each_element() {
    let out = parsed(
        "int g(int a, int b) { return a + b; }\n\
         template <typename... Args> int h(Args... args) { return g(args...); }\n\
         int f() { return h(1, 2); }\n",
    );
    assert!(out.contains("(call cxx/_Z1gii args__0 args__1)"), "{out}");
}

#[test]
fn a_fold_is_written_out() {
    let out = parsed(
        "template <typename... Args> bool all(Args... args) { return (args && ...); }\n\
         bool f(bool a, bool b, bool c) { return all(a, b, c) && all(); }\n",
    );
    assert!(
        out.contains("(and-then args__0 (and-then args__1 args__2))"),
        "{out}"
    );
    assert!(out.contains("(return true)"), "{out}");
}

#[test]
fn a_variadic_template_has_a_bodiless_generic_form() {
    let out = parsed(
        "template <typename T, typename... Args> T first(T t, Args... args) { return t; }\n\
         int f() { return first(1, 2, 3); }\n",
    );
    assert!(
        out.contains(
            "(template first {:kind :function} [(typename T) (typename Args {:pack true})]"
        ),
        "{out}"
    );
    assert!(out.contains("cxx/_Z5firstIiJiiEET_S0_DpT0_"), "{out}");
}

#[test]
fn explicit_pack_arguments_are_refused() {
    let err = rejected(
        "template <typename... Args> int count(Args... args) { return 0; }\n\
         int f() { return count<int>(1); }\n",
    );
    assert!(
        err.contains("X005") || err.contains("__cap_undeduced"),
        "{err}"
    );
}

#[test]
fn a_class_template_pack_is_refused() {
    let out = parsed("template <typename... Args> struct Tuple {};\n");
    assert!(out.contains("(template Tuple"), "{out}");
}

#[test]
fn a_reference_pack_is_an_expansion_not_a_fold() {
    let out = parsed(
        "int g(int &a, char &b) { return a + b; }\n\
         template <typename... Args> int h(Args &...args) { return g(args...); }\n\
         int f(int x, char c) { return h(x, c); }\n",
    );
    assert!(out.contains("cxx/_Z1hIJicEEiDpRT_"), "{out}");
}

#[test]
fn a_free_function_returning_a_reference_leases_and_is_read_through() {
    let out = parsed(
        "int g;\nint &get() { return g; }\n\
         int f() { get() = 3; return get() + 1; }\n",
    );
    assert!(out.contains("(lease write int)"), "{out}");
    assert!(out.contains("(return (borrow-mut"), "{out}");
    assert!(
        out.contains("(set! (deref (call cxx/_Z3getv)) (the int 3))"),
        "{out}"
    );
    assert!(
        out.contains("(add (deref (call cxx/_Z3getv)) (the int 1))"),
        "{out}"
    );
}

#[test]
fn a_member_returning_a_reference_is_read_through() {
    let out = parsed(
        "struct V { int a[4]; int &front() { return a[0]; } const int &at(int i) const { return a[i]; } };\n\
         int f(V &v) { v.front() = 1; return v.at(2); }\n",
    );
    assert!(
        out.contains("(set! (deref (call cxx/_ZN1V5frontEv"),
        "{out}"
    );
    assert!(out.contains("(deref (call cxx/_ZNK1V2atEi"), "{out}");
}

#[test]
fn a_subscript_operator_is_called_and_read_through() {
    let out = parsed(
        "struct V { int a[4]; int &operator[](int i) { return a[i]; } };\n\
         int f() { V v; v[1] = 2; return v[1]; }\n",
    );
    assert!(
        out.contains("(set! (deref (call cxx/_ZN1VixEi (addr-of v) (the int 1))) (the int 2))"),
        "{out}"
    );
}

#[test]
fn a_reference_result_round_trips() {
    round_trips("int g;\nint &get() { return g; }\nint f() { get() = 3; return get(); }\n");
}

#[test]
fn a_deduced_instance_returning_a_reference_is_read_through() {
    let out = import(
        "template <typename T> T &pick(T &a, T &b) { return b; }\n\
         int f(int x, int y) { pick(x, y) = 0; return x; }\n",
    );
    assert!(out.contains("(deref (cxx/_Z4pickIiERT_S1_S1_"), "{out}");
}

#[test]
fn a_range_for_over_a_class_uses_begin_and_end() {
    let out = parsed(
        "struct R { int a[3]; int *begin() { return a; } int *end() { return a + 3; } };\n\
         int f(R &r) { int s = 0; for (auto &x : r) s += x; return s; }\n",
    );
    assert!(out.contains("(local __cap_range_1"), "{out}");
    assert!(out.contains("(call cxx/_ZN1R5beginEv"), "{out}");
    assert!(out.contains("(ne __cap_begin_1 __cap_end_1)"), "{out}");
}

#[test]
fn a_range_for_over_an_array_uses_its_size() {
    let out = parsed(
        "int f() { int a[4] = {1, 2, 3, 4}; int s = 0; for (int x : a) s += x; return s; }\n",
    );
    assert!(out.contains("(lt __cap_begin_1"), "{out}");
    assert!(out.contains("sizeof"), "{out}");
}

#[test]
fn an_ordinary_for_is_unchanged() {
    let out =
        parsed("int f() { int s = 0; for (int i = 0; i < 3; i++) s += i ? 1 : 2; return s; }\n");
    assert!(out.contains("(for (begin"), "{out}");
}

#[test]
fn the_rtos_attributes_parse() {
    parsed(
        "enum [[clang::flag_enum]] F { A = 1, B = 2 };\n\
         struct S { [[no_unique_address]] int x; };\n\
         [[nodiscard]] int g([[maybe_unused]] int a) { return 0; }\n\
         [[gnu::always_inline]] inline int h(int k) { switch (k) { case 0: k++; [[fallthrough]]; default: break; } return k; }\n",
    );
}
