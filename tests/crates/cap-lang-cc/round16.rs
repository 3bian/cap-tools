// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cc;

fn import(source: &str) -> String {
    import_for(&[], source)
}

fn import_for(target: &[&str], source: &str) -> String {
    let mut args = target.to_vec();
    args.extend_from_slice(&["--language", "c++", "import"]);
    let r = cc(&args, source);
    assert!(r.stdout.starts_with("(ns "), "{source}\n{}", r.stderr);
    r.stdout
}

fn parsed(source: &str) -> String {
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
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
    assert_eq!(
        crate::export::normal(&second),
        crate::export::normal(&first),
        "{out}"
    );
    out
}

#[test]
fn a_flat_functions_range_for_gains_no_block() {
    let out = round_trips(
        "int main() { int a[3] = {1, 2, 3}; int s = 0; for (int x : a) { s += x; } \
         if (s) goto out; s = 1; out: return s; }",
    );
    assert!(out.contains("for (int x : a) {"), "{out}");
    assert!(!out.contains("{\nfor ("), "{out}");
}

#[test]
fn a_constexpr_variable_after_a_function_stays_after_it() {
    let out = round_trips(
        "constexpr int sum(int x) { int s = 0; for (int i = 0; i < x; i++) { s += i; } return s; }\n\
         constexpr int k = sum(4);\nint main() { return k; }",
    );
    let def = out.find("constexpr int sum(int x) {").unwrap();
    let k = out.find("constexpr int k = 6;").unwrap();
    assert!(def < k, "{out}");
}

#[test]
fn sizeof_of_an_array_comes_back_as_sizeof() {
    let out = round_trips(
        "constexpr int one(int x) { return x + 1; }\nint a[one(3)];\n\
         int f(int c) { int n = sizeof(a); return n + c; }\nint main() { return sizeof(a); }",
    );
    assert!(out.contains("return sizeof(int [4]);"), "{out}");
    assert!(out.contains("int n = sizeof(int [4]);"), "{out}");
}

#[test]
fn a_namespace_constant_in_an_array_bound_is_its_value() {
    let lisp = parsed(
        "namespace a { constexpr int N = 2; constexpr int f() { return 1; } }\n\
         namespace b { constexpr int N = 5; constexpr int f() { return 3; } }\n\
         int d[a::N + (1)]; int e[b::N]; int g[a::f()]; int h[b::f()];",
    );
    for want in [
        "(def d (array int 3))",
        "(def e (array int 5))",
        "(def g (array int 1))",
        "(def h (array int 3))",
    ] {
        assert!(lisp.contains(want), "{want}\n{lisp}");
    }
    round_trips(
        "namespace n { constexpr int N = 2; }\nint d[n::N + (1)];\nint g() { return d[0]; }",
    );
}

#[test]
fn a_class_instance_parameter_at_global_scope_is_mangled() {
    let lisp =
        parsed("template <typename T> struct Bx { T v; };\nint h(Bx<int> b) { return b.v; }");
    assert!(lisp.contains("(defn cxx/_Z1h2BxIiE "), "{lisp}");
    let out = round_trips(
        "template <typename T> struct Bx { T v; };\nint h(Bx<int> b) { return b.v; }\n\
         Bx<int> g;\nint z() { return h(g); }",
    );
    assert!(out.contains("int h(Bx<int> b) {"), "{out}");
    assert!(out.contains("Bx<int> g"), "{out}");
}

#[test]
fn operator_new_and_delete_have_contracts_on_every_target() {
    let source = "struct S { int a; };\nint main() { S *p = new S; p->a = 1; int r = p->a; delete p; return r; }";
    let lp64 = import(source);
    assert!(
        lp64.contains("(extern cxx/_Znwm {:abi :c,")
            && lp64.contains(":returns :owned, :result-size (bytes n)} [n u64] (ptr u8))"),
        "{lp64}"
    );
    assert!(
        lp64.contains("(extern cxx/_ZdlPv {:abi :c,")
            && lp64.contains(":nullable [p], :frees [p]} [p (ptr u8)] unit)"),
        "{lp64}"
    );
    for target in ["rv32imac", "rv32emc_xcheriot"] {
        let ilp32 = import_for(&["--target", target], source);
        assert!(
            ilp32.contains("(extern cxx/_Znwj {:abi :c,")
                && ilp32.contains(":returns :owned, :result-size (bytes n)} [n u32] (ptr u8))"),
            "{target}\n{ilp32}"
        );
    }
}

#[test]
fn the_cpp_contract_table_reads_as_contracts() {
    use cap_common::system::system::System;
    let dir = crate::scratch("cpp-contract-table");
    let mut system = System::new();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let mut module = cap_infer::module::Module::new(&mut system, &directory, 8)
        .ok()
        .unwrap();
    let path = crate::root().join("tables/contracts/cpp.lisp");
    let n = module
        .contracts
        .read(
            &mut system,
            path.to_str().unwrap().as_bytes(),
            &mut module.types,
            &directory,
        )
        .ok()
        .unwrap();
    assert_eq!(n, 14);
    let text = std::fs::read_to_string(path).unwrap();
    for line in text.lines().filter(|l| l.starts_with("(extern ")) {
        let name = format!("cxx/{}", line[8..].split(' ').next().unwrap());
        assert!(
            cap_lang_cc::typing::contracts::find(name.as_bytes()).is_some(),
            "{name}"
        );
    }
}

#[test]
fn concept_ids_and_two_argument_traits_are_evaluated() {
    let source = "namespace cn {\ntemplate <typename T>\nconcept IsBool = __is_same(T, bool);\n\
                  template <typename T>\nconcept Small = sizeof(T) <= 4 && !IsBool<T>;\n}\n\
                  static_assert(cn::Small<int>);\nstatic_assert(!cn::Small<bool>);\n\
                  static_assert(!cn::Small<long long>);\nstatic_assert(__is_convertible(int, double));\n\
                  static_assert(!__is_convertible(int *, double));\nconstexpr bool b = cn::IsBool<bool>;\n\
                  int f() { if (cn::Small<char>) return 1; return b ? 2 : 3; }";
    let lisp = parsed(source);
    assert!(
        lisp.contains(
            "(template cn.IsBool {:kind :concept} [(typename T)] (call __is_same T _Bool))"
        ),
        "{lisp}"
    );
    assert!(lisp.contains("(if true (return (the int 1)))"), "{lisp}");
    assert!(
        lisp.contains("(def b {:cpp/constexpr \"constexpr\"} _Bool true)"),
        "{lisp}"
    );
    round_trips(source);
}

#[test]
fn variable_templates_are_generic_forms_and_values() {
    let source = "namespace s {\ntemplate <class T, class U> inline constexpr bool is_same_v = __is_same(T, U);\n\
                  template <class T> constexpr int size_v = sizeof(T) * 2;\n}\n\
                  namespace d {\ntemplate <typename T>\nconcept IsBool = s::is_same_v<T, bool>;\n}\n\
                  static_assert(d::IsBool<bool> && !d::IsBool<int>);\nstatic_assert(s::size_v<int> == 8);\n\
                  int f() { return s::is_same_v<int, int> ? s::size_v<char> : 0; }";
    let lisp = parsed(source);
    for want in [
        "(template s.is_same_v {:kind :variable} [(typename T) (typename U)] (the _Bool (call __is_same T U)))",
        "(template d.IsBool {:kind :concept} [(typename T)] (instance s.is_same_v T _Bool))",
        "(return (if true (the int 2) (the int 0)))",
    ] {
        assert!(lisp.contains(want), "{want}\n{lisp}");
    }
    let out = round_trips(source);
    assert!(
        out.contains("constexpr bool is_same_v = __is_same(T, U);"),
        "{out}"
    );
    assert!(
        out.contains("concept IsBool = s::is_same_v<T, bool>;"),
        "{out}"
    );
}

#[test]
fn requires_clauses_and_constrained_parameters_choose_an_overload() {
    let source = "namespace cn {\ntemplate <typename T>\nconcept Small = sizeof(T) <= 4;\n\
                  template <typename T>\nconcept Big = !Small<T>;\n}\n\
                  template <typename T>\n  requires cn::Small<T>\nint width(T x) { return sizeof(T); }\n\
                  template <typename T>\nint twice(T x) requires(sizeof(T) <= 4) { return 2 * x; }\n\
                  template <cn::Small T>\nint one(T x) { return 1; }\n\
                  template <cn::Big T>\nint one(T x) { return 2; }\n\
                  int f() { return width(3) + twice(4) + one(5) + one(6LL); }";
    let lisp = parsed(source);
    for want in [
        "(template width {:kind :function, :requires (satisfies cn.Small T)} [(typename T)]",
        "(template twice {:kind :function, :trailing-requires (le (sizeof T) (the int 4))} [(typename T)]",
        "(template one {:kind :function} [(typename T {:concept cn.Small})]",
        "(template one {:kind :function} [(typename T {:concept cn.Big})]",
        "(defn cxx/_Z3oneIxEiT_ {:cpp/name \"one\", :cpp/template \"one\"} [x long-long] int (begin\n(return (the int 2))))",
    ] {
        assert!(lisp.contains(want), "{want}\n{lisp}");
    }
    let out = round_trips(source);
    for want in [
        "requires cn::Small<T>\nint width(T x) {",
        "int twice(T x) requires ((sizeof(T) <= 4)) {",
        "template <cn::Big T>",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
    let r = cc(
        &["--language", "c++"],
        "template <typename T> requires (sizeof(T) <= 4) int w(T x) { return 1; }\nint g() { return w(1LL); }",
    );
    assert_ne!(r.status, 0);
    assert!(
        r.stderr
            .contains("whose constraints these arguments satisfy"),
        "{}",
        r.stderr
    );
}
