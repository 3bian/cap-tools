// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn ok(source: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "failed for:\n{source}\nstderr:\n{}", r.stderr);
    r.stdout
}

#[test]
fn template_template_params_and_class_alias_packs() {
    let out = ok(r#"
template <typename... Ts> struct Tuple {};
template <typename... Ts> using List = Tuple<Ts...>;
template <int... Ns> struct IntSeq {};
template <template <typename...> class C, typename T>
struct Wrap {
    C<T> inner;
};
template <typename... Ts, typename Last>
struct Tail {};
int f() { return 0; }
"#);
    assert!(out.contains("(template Tuple"), "{out}");
    assert!(out.contains("(template Wrap"), "{out}");
}

#[test]
fn nested_and_member_template_specialisations() {
    let out = ok(r#"
template <class T>
struct Outer {
    template <class U>
    int pair(U u) { return 1; }
};
template <>
template <class U>
int Outer<int>::pair(U u) { return 2; }
"#);
    assert!(out.contains("(template Outer"), "{out}");
}

#[test]
fn sfinae_soft_reject_during_deduction() {
    let out = ok(r#"
struct HasVal { using type = int; };
struct NoVal {};
template <class T>
typename T::type pick(T x) { return 1; }
template <class T>
int pick(T x) { return 2; }
int f(HasVal a, NoVal b) {
    return pick(a) + pick(b);
}
"#);
    assert!(out.contains("cxx/_Z4pick"), "{out}");
}

#[test]
fn ctad_and_user_defined_deduction_guides() {
    let out = ok(r#"
template <class T>
struct Box {
    T v;
    Box(T x) : v(x) {}
};
Box(int) -> Box<int>;
int f() {
    Box b(42);
    return b.v;
}
"#);
    assert!(out.contains("Box<i>"), "{out}");
}

#[test]
fn concepts_constrained_params_and_subsumption() {
    let out = ok(r#"
template <class T>
concept Integral = __is_integral(T);
template <class T>
concept SignedInt = Integral<T> && (sizeof(T) >= 4);
template <class T, class U>
concept SameAs = __is_same(T, U);
template <Integral T>
int classify(T x) { return 1; }
template <SignedInt T>
int classify(T x) { return 2; }
template <SameAs<int> T>
int only_int(T x) { return x; }
int test_concepts() {
    return classify(5) + only_int(3);
}
"#);
    assert!(out.contains("(template Integral {:kind :concept}"), "{out}");
    assert!(
        out.contains("(template SignedInt {:kind :concept}"),
        "{out}"
    );
}

#[test]
fn constexpr_consteval_if_consteval_and_pretty_function() {
    let out = ok(r#"
constexpr int sum_do(int n) {
    int acc = 0;
    int i = 0;
    do {
        switch (i) {
            case 0: acc += 1; break;
            default: acc += i; break;
        }
        i++;
    } while (i < n);
    return acc;
}
constexpr int choose(int x) {
    if consteval {
        return x + 10;
    } else {
        return x + 1;
    }
}
static_assert(sum_do(4) == 7);
static_assert(choose(5) == 15);
const char* fn_name() {
    if ! consteval {
        return __PRETTY_FUNCTION__;
    }
    return "";
}
"#);
    assert!(out.contains("(if-consteval"), "{out}");
    assert!(out.contains("(pretty-function)"), "{out}");
}
