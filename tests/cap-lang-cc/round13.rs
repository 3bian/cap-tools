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

fn typed(source: &str) -> String {
    let p = parsed(source);
    let r = cc(&["type"], &p);
    assert_eq!(r.status, 0, "{p}\n{}", r.stderr);
    r.stdout
}

fn exported(lisp: &str) -> String {
    let r = cc(&["export"], lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

fn round_trips(source: &str) -> String {
    let first = import(source);
    let out = exported(&first);
    let second = import(&out);
    let strip = |s: &str| {
        s.lines()
            .filter(|l| !l.starts_with("(loc ") && !l.contains("(loc \"") && *l != "(begin")
            .count()
    };
    assert!(strip(&first) <= strip(&second), "{first}\n---\n{second}");
    out
}

const ARRAY_FOR: &str = "int main() { int a[3] = {1, 2, 3}; int s = 0; for (int x : a) { s += x; } for (int y : a) s = s + y; return s; }\n";

const PAIR: &str =
    "struct P { int a; int b; };\nint main() { P p = {1, 2}; auto [x, y] = p; return x + y; }\n";

const PACKS: &str = "template <typename... Args> int count(Args... args) { return sizeof...(Args); }\n\
template <typename... Args> int sum(Args... args) { return (... + args); }\n\
template <typename... Args> int all(Args... args) { return (args && ...); }\n\
int main() { return count(1, 2) + sum(1, 2) + all(1, 2); }\n";

#[test]
fn a_range_for_is_marked_by_a_key_through_the_type_pass() {
    let p = parsed(ARRAY_FOR);
    assert!(
        p.contains("(local __cap_range_1 {:cpp/range-for true} "),
        "{p}"
    );
    let t = typed(ARRAY_FOR);
    assert!(
        t.contains("(let [^{:mut true, :cpp/range-for true} __cap_range_1 "),
        "{t}"
    );
    let out = exported(&t);
    assert!(out.contains("for (int x : a) {"), "{out}");
    assert!(out.contains("for (int y : a) (s = (s + y));"), "{out}");
}

#[test]
fn a_range_for_body_keeps_its_first_token() {
    let p = parsed(ARRAY_FOR);
    assert!(p.contains("(set-op! add s x)"), "{p}");
    assert!(p.contains("(set! s (add s y))"), "{p}");
}

#[test]
fn a_structured_binding_is_marked_by_a_key() {
    let lisp = import(PAIR);
    assert!(
        lisp.contains("(let [^{:mut true, :cpp/binding true} __cap_bind_1 "),
        "{lisp}"
    );
    let out = exported(&lisp);
    assert!(out.contains("auto [x, y] = p;"), "{out}");
}

#[test]
fn a_pack_template_has_a_generic_body() {
    let p = parsed(PACKS);
    assert!(
        p.contains("(template count {:kind :function} [(typename Args {:pack true})]"),
        "{p}"
    );
    assert!(p.contains("[args (expand Args)] int"), "{p}");
    assert!(p.contains("(return (sizeof-pack Args))"), "{p}");
    assert!(p.contains("(return (fold :pl :left args))"), "{p}");
    assert!(p.contains("(return (fold :aa :right args))"), "{p}");
    assert!(!p.contains(":uncovered"), "{p}");
}

#[test]
fn an_expansion_among_arguments_is_expand() {
    let p = parsed(
        "int add(int a, int b) { return a + b; }\n\
         template <typename... Args> int fwd(Args... args) { return add(args...); }\n\
         int main() { return fwd(1, 2); }\n",
    );
    assert!(p.contains("(expand args)"), "{p}");
}

#[test]
fn a_pack_template_exports_with_its_instances_implied() {
    let out = round_trips(PACKS);
    assert!(
        out.contains("template <typename ... Args>\nint count(Args ...args) {"),
        "{out}"
    );
    assert!(out.contains("return sizeof...(Args);"), "{out}");
    assert!(out.contains("return (... + args);"), "{out}");
    assert!(out.contains("return (args && ...);"), "{out}");
    assert!(
        out.contains("return ((count(1, 2) + sum(1, 2)) + all(1, 2));"),
        "{out}"
    );
}

#[test]
fn a_value_parameter_is_a_name_in_the_generic_body() {
    let p = parsed("template <int N> int get() { return N; }\nint main() { return 0; }\n");
    assert!(
        p.contains("(template get {:kind :function} [(value N int)]"),
        "{p}"
    );
    assert!(p.contains("(return N)"), "{p}");
}

#[test]
fn a_forward_declaration_imports() {
    import("int f(int);\nint g() { return f(1); }\nint f(int x) { return x; }\n");
    import("template <typename T> T id(T x) { return x; }\nint g() { return id(1); }\n");
}

#[test]
fn true_and_false_import() {
    import("bool f(bool a) { return a; }\nint main() { return f(true); }\n");
    import("int main() { bool b = false; return b; }\n");
}
