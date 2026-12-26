// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, root, scratch};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::process::Command;

fn data(name: &str) -> PathBuf {
    root().join("tests/crates/cap-lang-cc/data/cpp").join(name)
}

fn golden(name: &str) -> String {
    let source = std::fs::read_to_string(data(&format!("{name}.cpp"))).unwrap();
    let r = cc(&["--language", "c++"], &source);
    assert_eq!(r.status, 0, "{name}.cpp\n{}", r.stderr);
    let path = data(&format!("{name}.lisp"));
    if std::env::var("CAP_BLESS").is_ok() {
        std::fs::write(&path, &r.stdout).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        r.stdout, expected,
        "tests/crates/cap-lang-cc/data/cpp/{name}.lisp differs"
    );
    r.stdout
}

fn form<'a>(text: &'a str, from: &str) -> &'a str {
    let start = text
        .find(from)
        .unwrap_or_else(|| panic!("no {from} in\n{text}"));
    let rest = &text[start..];
    let (mut depth, mut string, mut escape) = (0, false, false);
    for (i, c) in rest.char_indices() {
        match c {
            _ if escape => escape = false,
            '\\' if string => escape = true,
            '"' => string = !string,
            '(' if !string => depth += 1,
            ')' if !string => {
                depth -= 1;
                if depth == 0 {
                    return &rest[..=i];
                }
            }
            _ => {}
        }
    }
    rest
}

const CLASS: &str = "class A { public: int x; };\nint f(A a) { return a.x; }\n";

#[test]
fn plain_cap_lang_cc_rejects_a_class_and_the_flag_accepts_it() {
    let r = cc(&[], CLASS);
    assert_eq!(r.codes(), ["X005"], "{}", r.stderr);
    let r = cc(&["import"], CLASS);
    assert_eq!(r.codes(), ["X005"], "{}", r.stderr);
    assert!(r.stderr.contains("`class`"), "{}", r.stderr);
    let r = cc(&["--language", "c++"], CLASS);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.starts_with("(ns stdin {:language :c++})\n"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("(record A [x int])"), "{}", r.stdout);
    let r = cc(&["-std=c++23"], CLASS);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cc(&["--language", "c", "-std=c++23"], CLASS);
    assert_eq!(r.codes(), ["C002"], "{}", r.stderr);
    let r = cc(&["--language", "c++", "-std=gnu11"], CLASS);
    assert_eq!(r.codes(), ["C002"], "{}", r.stderr);
    let r = cc(&["--language", "pascal"], CLASS);
    assert_eq!(r.codes(), ["C002"], "{}", r.stderr);
}

#[test]
fn run_as_cap_lang_cxx_it_converts_cxx_and_says_so() {
    let dir = scratch("cpp-run-name");
    let link = dir.join("cap-lang-c++");
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_cap-lang-cc"), &link).unwrap();
    let source = dir.join("a.cpp");
    std::fs::write(&source, CLASS).unwrap();
    let out = Command::new(&link)
        .arg(&source)
        .arg("--temp-dir")
        .arg(&dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.starts_with("(ns a {:language :c++})\n"), "{stdout}");
    let help = Command::new(&link).arg("--help").output().unwrap();
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(help.contains("Usage: cap-lang-c++ "), "{help}");
    assert!(help.contains("Convert C++"), "{help}");
    let help = Command::new(env!("CARGO_BIN_EXE_cap-lang-cc"))
        .arg("--help")
        .output()
        .unwrap();
    let help = String::from_utf8_lossy(&help.stdout);
    assert!(help.contains("Usage: cap-lang-cc "), "{help}");
    assert!(help.contains("--language"), "{help}");
}

#[test]
fn cxx23_is_the_starting_dialect() {
    let r = cc(
        &["-E", "--language", "c++"],
        "__cplusplus __STDC_VERSION__\n",
    );
    assert_eq!(r.stdout.trim(), "202302L __STDC_VERSION__", "{}", r.stderr);
    let r = cc(&["-E", "-std=gnu++23"], "__cplusplus __GNUC__\n");
    assert!(r.stdout.starts_with("202302L "), "{}", r.stdout);
    let r = cc(
        &["--language", "c++"],
        "int f() { auto g = [](int x) { return x; }; return g(1); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("{:cpp/lambda true}"), "{}", r.stdout);
}

#[test]
fn c_still_reads_cxx_keywords_as_names() {
    let r = cc(
        &[],
        "int new = 1, class = 2;\nint this(int delete) { return new + class + delete; }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(defn this [delete int] int"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(def class int (the int 2))"),
        "{}",
        r.stdout
    );
}

#[test]
fn objects_are_destroyed_in_reverse_order() {
    let out = golden("order");
    let main = form(&out, "(defn main ");
    assert!(!main.contains("(call cxx/_ZN5NoisyD1Ev"), "{main}");
    assert!(out.contains(":destructor cxx/_ZN5NoisyD1Ev"), "{out}");
    assert!(
        main.contains("(local a Noisy)\n(call cxx/_ZN5NoisyC1EPKc (addr-of a) \"a\")"),
        "{main}"
    );
}

#[test]
fn a_return_inside_a_statement_writes_no_destructor_calls() {
    let r = cc(
        &["--language", "c++"],
        "extern \"C\" int puts(const char *s);\n\
         struct Noisy { Noisy(const char *n) : name(n) {} ~Noisy() { puts(name); } const char *name; };\n\
         void f(int c) {\n    Noisy a(\"a\");\n    if (c) return;\n}\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let f = form(&r.stdout, "(defn cxx/_Z1fi");
    assert!(!f.contains("_ZN5NoisyD1Ev"), "{f}");
    assert!(!f.contains("__cap_result"), "{f}");
}

const NOISY: &str = "extern \"C\" int puts(const char *s);\n\
struct Noisy { Noisy(const char *n) : name(n) {} ~Noisy() { puts(name); } const char *name; };\n";

#[test]
fn a_jump_out_of_a_block_with_an_object_is_covered() {
    let src = format!(
        "{NOISY}void f(int n) {{\n    while (n) {{\n        Noisy a(\"a\");\n        if (n == 2) break;\n        if (n == 3) continue;\n        n = n - 1;\n    }}\n}}\n"
    );
    let r = cc(&["--language", "c++"], &src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(call cxx/_ZN5NoisyD1Ev (addr-of a))"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_local_returned_by_value_is_moved() {
    let src = format!("{NOISY}Noisy make() {{\n    Noisy n(\"n\");\n    return n;\n}}\n");
    let r = cc(&["--language", "c++"], &src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(return (move n))"), "{}", r.stdout);
}

#[test]
fn std_move_of_an_object_with_a_destructor_is_a_write_lease() {
    let src = format!("{NOISY}void f() {{\n    Noisy a(\"a\");\n    Noisy b = std::move(a);\n}}\n");
    let r = cc(&["--language", "c++"], &src);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(borrow-mut a)"), "{}", r.stdout);
    assert!(!r.stdout.contains("(move a)"), "{}", r.stdout);
}

#[test]
fn bases_and_fields_are_made_in_order_and_unmade_in_reverse() {
    let out = golden("members");
    let ctor = form(&out, "(defn cxx/_ZN5WholeC1Ev");
    let base = ctor.find("_ZN4BaseC1Ei").unwrap();
    let first = ctor.find("\"first\"").unwrap();
    let second = ctor.find("\"second\"").unwrap();
    assert!(base < first && first < second, "{ctor}");
    let dtor = form(&out, "(defn cxx/_ZN5WholeD1Ev");
    let body = dtor.find("\"whole\"").unwrap();
    let second = dtor.find("second)))").unwrap();
    let first = dtor.find("first)))").unwrap();
    let base = dtor.find("_ZN4BaseD1Ev").unwrap();
    assert!(body < second && second < first && first < base, "{dtor}");
    assert!(
        out.contains("(defn cxx/_Z4bumpR5Whole {:cpp/name \"bump\"} [w (lease write Whole)] void"),
        "{out}"
    );
    assert!(
        out.contains("(call cxx/_Z4bumpR5Whole (borrow-mut w))"),
        "{out}"
    );
    assert!(
        out.contains("(local inner Part)\n(call cxx/_ZN4PartC1EPKc (addr-of inner) \"inner\"))"),
        "{out}"
    );
}

#[test]
fn a_base_pointer_runs_the_derived_method() {
    let out = golden("dispatch");
    let table = form(&out, "(def ^:const cxx/_ZTV6Square");
    assert!(table.contains(":name (cast (ptr (fn [this (ptr (const Shape))] (ptr (const char)))) cxx/_ZNK6Square4nameEv)"), "{table}");
    assert!(
        table.contains(
            ":sides (cast (ptr (fn [this (ptr (const Shape))] int)) cxx/_ZNK6Square5sidesEv)"
        ),
        "{table}"
    );
    assert!(out.contains("(set! (field (field (deref this) __base) __vptr) (cast (ptr vtable.Shape) (addr-of (field cxx/_ZTV6Square __slots))))"), "{out}");
    assert!(
        out.contains("(call puts (call (field (deref (field (deref p) __vptr)) name) p))"),
        "{out}"
    );
    assert!(
        out.contains(
            "(call (field (deref (field (deref __cap_delete.3) __vptr)) __deleting) __cap_delete.3)"
        ),
        "{out}"
    );
    let declare = out.find("(declare cxx/_ZNK6Square4nameEv").unwrap();
    let vtable = out.find("(def ^:const cxx/_ZTV6Square").unwrap();
    assert!(declare < vtable, "{out}");
}

#[test]
fn two_instantiations_are_two_mangled_functions() {
    let out = golden("max");
    for name in ["cxx/_Z3maxIiET_S0_S0_", "cxx/_Z3maxIlET_S0_S0_"] {
        assert_eq!(out.matches(&format!("(defn {name} ")).count(), 1, "{out}");
        assert_eq!(
            out.matches(&format!("(declare {name} ")).count(),
            1,
            "{out}"
        );
    }
    assert!(
        out.contains("(defn cxx/_Z3maxIlET_S0_S0_ {:cpp/name \"max\", :cpp/template \"max\"} [a long, b long] long"),
        "{out}"
    );
    let declare = out.find("(declare cxx/_Z3maxIiET_S0_S0_").unwrap();
    let main = out.find("(defn main").unwrap();
    let defun = out.find("(defn cxx/_Z3maxIiET_S0_S0_").unwrap();
    assert!(declare < main && main < defun, "{out}");
}

#[test]
fn instances_are_template_origins() {
    let dir = scratch("cpp-template-facts");
    let source = data("max.cpp");
    let facts = dir.join("max.facts");
    let r = cc(
        &[
            "--language",
            "c++",
            "--facts",
            facts.to_str().unwrap(),
            source.to_str().unwrap(),
        ],
        "",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let text = std::fs::read_to_string(&facts).unwrap();
    let rows: Vec<&str> = text.lines().filter(|l| l.contains(" template ")).collect();
    assert_eq!(rows.len(), 2, "{text}");
    assert!(rows[0].ends_with("\"cxx/_Z3maxIiET_S0_S0_\"])"), "{text}");
    assert!(rows[1].ends_with("\"cxx/_Z3maxIlET_S0_S0_\"])"), "{text}");
    let end = std::fs::read_to_string(&source)
        .unwrap()
        .find("}\n")
        .unwrap()
        + 1;
    assert!(rows[0].contains(&format!(" 0 {end} ")), "{} {end}", rows[0]);
}

#[test]
fn unique_ptr_is_own_and_std_move_is_move() {
    let out = golden("move");
    assert!(out.contains("[b (own Box)] int"), "{out}");
    assert!(out.contains("(local p (own Box) (begin (local __cap_new.1 (own Box) (cap-alloc Box)) (move __cap_new.1)))"), "{out}");
    assert!(out.contains("(move p)"), "{out}");
    assert!(
        out.contains("(return (add (field (deref p) value) r))"),
        "{out}"
    );
    assert!(
        out.contains("_Z3useSt10unique_ptrI3BoxSt14default_deleteIS0_EE"),
        "{out}"
    );
}

#[test]
fn throw_is_x005_naming_exceptions() {
    let r = cc(
        &["--language", "c++"],
        "int check(int x) {\n    if (x < 0)\n        throw x;\n    return x;\n}\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(throw x)"), "{}", r.stdout);
}

#[test]
fn the_rest_of_cxx_is_x005_naming_it() {
    let cases = [
        (
            "struct A { template <> void f(); };",
            "explicit specialisations inside a class",
        ),
        (
            "template <typename T> T f(T x) { return x; }\ntemplate <> int f(int x) { return x; }",
            "deduce their template arguments",
        ),
        (
            "template <typename T> T id(T x) { return x; }\nint f() { int (*p)(int) = id; return p(1); }",
            "template argument deduction outside a call",
        ),
        (
            "int f(int &x);\nint f(long x);\nint g() { long y = 1; return f(y); }",
            "differ in which parameters are references",
        ),
        ("int f() { int y = n::x; return y; }", "qualified names"),
        ("int f() { return n::x; }", "qualified names"),
        ("int g(int); int f() { return g(n::x); }", "qualified names"),
        ("int f(int c) { return c ? 1 : n::x; }", "qualified names"),
    ];
    let mut failed = Vec::new();
    for (source, what) in cases {
        let r = cc(&["--language", "c++"], &format!("{source}\n"));
        let first = r.stderr.lines().next().unwrap_or("");
        if !(first.starts_with("error[X005]") && first.contains(what)) {
            failed.push(format!(
                "{source}\n  gave {first}\n  wanted X005 naming {what}"
            ));
        }
    }
    for source in [
        "int f() { auto g = []() { return 1; }; return 0; }",
        "struct A { static int n; };",
        "template <int N> int f() { return N; }",
        "struct A { A(int); A(long); };",
        "int f() { constexpr int n = 1; return n; }",
        "struct A { ~A(); }; int f() { for (A a; ; ) {} return 0; }",
        "struct A { ~A(); }; int f() { while (1) { A a; break; } return 0; }",
        "int& f(int& x) { return x; }",
        "int f() { struct L { int x; } l; return 0; }",
        "int f() { try { return 1; } catch (...) { return 2; } }",
        "int f() { co_return 1; }",
        "int f() { co_await g(); }",
        "int f() { co_yield 1; }",
        "struct A { int x; }; int f() { std::shared_ptr<A> p; return 0; }",
        "struct A { int x; }; int f() { auto p = std::make_shared<A>(); return 0; }",
        "struct A { int x; }; int f(A *a) { return a->*0; }",
        "struct A { int x; }; int f(A a) { return a.*0; }",
        "struct A { int x; }; int A::*p;",
        "struct A { int x; }; int f() { int A::*p = 0; return 0; }",
        "int f() { using T = int; T x = 1; return x; }",
        "void f(int &&x);",
        "struct A { template <typename T> T f(T x); };\ntemplate <typename T> T A::f(T x) { return x; }",
        "struct A {}; struct B {}; struct C : public A, public B {};",
        "struct A {}; struct B : virtual A {};",
        "int f() { return typeid(int).hash_code(); }",
        "struct A { A(); ~A(); }; A a;",
        "int f() { int x(1); return x; }",
        "struct A { int x; }; int f() { return A(1).x; }",
        "extern \"C++\" int f();",
        "struct A { A() = default; };",
        "struct A { ~A() = delete; };",
        "struct A { virtual ~A() = 0; };",
        "struct A { int f() = delete; };",
        "struct S { int& r; };",
        "struct P { int x; }; struct A : P { A() : P() {} };",
    ] {
        let r = cc(&["--language", "c++"], &format!("{source}\n"));
        if r.status != 0 {
            failed.push(format!("{source}\n  gave {}\n  wanted it read", r.stderr));
        }
    }
    for source in [
        "int f(int c) { return c ? n::x : 1; }",
        "void f() { n::x(); }",
        "int f(int c) { switch (c) { case n::x: return 1; } return 0; }",
    ] {
        let r = cc(&["--language", "c++"], &format!("{source}\n"));
        if r.status == 0 || !r.stderr.starts_with("error[X00") {
            failed.push(format!(
                "{source}\n  gave {}\n  wanted it rejected",
                r.stderr
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn extern_c_names_keep_their_spelling() {
    let r = cc(
        &["--language", "c++"],
        "extern \"C\" int puts(const char *s);\nextern \"C\" {\nint g(int x);\nint h(int x) { return g(x); }\n}\nint k(int x) { return h(x); }\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(declare puts {:extern true} [s (ptr (const char))] int)"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("(declare g [x int] int)"), "{}", r.stdout);
    assert!(r.stdout.contains("(defn h [x int] int"), "{}", r.stdout);
    assert!(
        r.stdout.contains(
            "(defn cxx/_Z1ki {:cpp/name \"k\"} [x int] int (begin\n(return (call h x))))"
        ),
        "{}",
        r.stdout
    );
}

fn productions(path: &str) -> BTreeSet<String> {
    let text = std::fs::read_to_string(root().join(path)).unwrap();
    text.lines()
        .filter_map(|l| {
            let (name, _) = l.split_once('=')?;
            let name = name.trim_end();
            let ok = !name.is_empty()
                && !l.starts_with(' ')
                && name.chars().all(|c| c.is_ascii_lowercase() || c == '_');
            ok.then(|| name.to_string())
        })
        .collect()
}

#[test]
fn every_cxx_production_is_a_function_and_every_function_a_production() {
    let grammar = productions("crates/cap-lang-cc/src/cpp/grammar.ebnf");
    let mut functions = BTreeSet::new();
    for file in [
        "classes",
        "declarations",
        "expressions",
        "statements",
        "templates",
        "unit",
        "namespaces",
        "overloads",
        "outside",
        "evaluate",
    ] {
        let path = root().join(format!("crates/cap-lang-cc/src/cpp/{file}.rs"));
        for line in std::fs::read_to_string(path).unwrap().lines() {
            if let Some(rest) = line.strip_prefix("    pub fn ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| *c == '_' || c.is_ascii_alphanumeric())
                    .collect();
                functions.insert(name);
            }
        }
    }
    let missing: Vec<_> = grammar.difference(&functions).collect();
    let extra: Vec<_> = functions.difference(&grammar).collect();
    assert!(
        missing.is_empty(),
        "productions without a function: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "functions without a production: {extra:?}"
    );
    assert!(grammar.len() >= 20, "{}", grammar.len());
}

fn grammar_cases() -> Vec<(String, bool, String)> {
    let text =
        std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/cpp/generated/grammar.lisp"))
            .unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("(case grammar \"") else {
            continue;
        };
        let (item, rest) = rest.split_once("\" ").unwrap();
        let (verb, rest) = rest.split_once(' ').unwrap();
        let quoted = rest.strip_suffix(')').unwrap();
        let body = &quoted[1..quoted.len() - 1];
        let text = body.replace("\\\"", "\"").replace("\\\\", "\\");
        out.push((item.to_string(), verb == "accept", text));
    }
    assert!(out.len() > 100, "{}", out.len());
    out
}

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

fn read_back(system: &mut System, nodes: &mut Nodes, dir: &std::path::Path, text: &str) -> bool {
    let path = dir.join("output.lisp");
    std::fs::write(&path, text).unwrap();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let window = Input::new(system, file, None, 16).ok().unwrap();
    let mut reader = Reader::new(window, 0, Limits::new());
    nodes.clear(0);
    let ok = reader.file(system, nodes).is_ok();
    system.close(file);
    ok
}

fn cpp_grammar_source(item: &str, text: &str) -> String {
    let prelude = "struct B { int b; B() : b(0) {} };";
    let (prod, alt) = item
        .strip_prefix("cpp:")
        .unwrap_or(item)
        .split_once('/')
        .unwrap_or((item, ""));
    match prod {
        "template_parameter" if alt == "1.3" || alt == "1.4" => {
            format!("template < {text} > int f ( ) ;\n")
        }
        "default_argument" => format!("template < class U = {text} > int f ( ) ;\n"),
        "class_template" if alt == "1.6" => format!("{prelude}\n{text}\n"),
        "class_template" if alt == "1.3" => {
            format!("template < class U = int > class B ;\ntemplate < > {text}\n")
        }
        "class_template" => format!("template < class U > {text}\n"),
        "specialisation_pattern" => {
            format!("template < class U = int > struct S ;\ntemplate < > struct S {text} {{ }} ;\n")
        }
        "qualified_declarator" => match alt {
            "1.1" => format!("namespace B {{ struct B {{ B ( ) ; }} ; }}\n{text} ( ) {{ }}\n"),
            "1.2" => format!("{text}\n"),
            "1.4" => format!("struct B {{ ~ B ( ) ; }} ;\n{text} ( ) {{ }}\n"),
            "1.5" => format!(
                "struct B {{ int operator + ( int ) ; }} ;\nint {text} ( int x ) {{ return x ; }}\n"
            ),
            _ => format!("struct B {{ B ( ) ; }} ;\n{text} ( ) {{ }}\n"),
        },
        "function_specialisation" => format!(
            "template < class U = int > int B ( ) {{ return 0 ; }}\ntemplate < class U = int > int B ( int ) {{ return 0 ; }}\ntemplate < > {text}\n"
        ),
        "template_arguments" => match alt {
            "1.2" => format!(
                "template < class U = int , class V = int > struct S {{ }} ;\nS {text} x ;\n"
            ),
            _ => format!("template < class U = int > struct S {{ }} ;\nS {text} x ;\n"),
        },
        "template_id" => format!("template < class U = int > struct B {{ }} ;\n{text} x ;\n"),
        "namespace_definition" => {
            if text.ends_with('{') {
                format!("{text} }}\n")
            } else {
                format!("{text}\n")
            }
        }
        "namespace_alias" => format!("namespace B {{ }}\nnamespace M {text}\n"),
        "qualified_namespace" => {
            format!("namespace B {{ namespace B {{ }} }}\nnamespace M = {text} ;\n")
        }
        "using_declaration" => match alt {
            "1.1" | "1.4" => format!("namespace B {{ int B ; }}\n{text}\n"),
            "1.2" | "1.3" => format!("{text}\n"),
            _ => format!("int B ;\nnamespace N {{ {text} }}\n"),
        },
        "using_directive" => format!("namespace B {{ }}\nusing {text} ;\n"),
        "alias_declaration" => format!("using A {text} ;\n"),
        "nested_name_specifier" => {
            format!(
                "namespace N {{ int x ; }}\nnamespace B {{ int x ; }}\nint f ( ) {{ return {text} x ; }}\n"
            )
        }
        "operator_name" => match alt {
            "1.4" | "1.5" | "1.7" => format!("void * {text} ( unsigned long n ) ;\n"),
            "1.6" => format!("void {text} ( void * p ) ;\n"),
            "1.8" => format!("{prelude}\nstruct C {{ {text} ( ) {{ B b ; return b ; }} }} ;\n"),
            "1.9" => format!("{prelude}\nstruct C {{ {text} ( ) {{ return 0 ; }} }} ;\n"),
            _ => format!("struct C {{ int {text} ( int x ) {{ return x ; }} }} ;\n"),
        },
        "qualified_id" => match alt {
            "1.2" => format!(
                "struct C {{ int v ; }} ;\nint operator + ( C a , C b ) {{ return a . v + b . v ; }}\nint f ( C a , C b ) {{ return {text} ( a , b ) ; }}\n"
            ),
            _ => format!("int B = 1 ;\nint f ( ) {{ return {text} ; }}\n"),
        },
        "decltype_specifier" => format!("{text} f ( ) {{ return 1 ; }}\n"),
        "constexpr_specifier" => match alt {
            "3" => format!("{text} int x = 1 ;\n"),
            _ => format!("{text} int f ( ) {{ return 1 ; }}\n"),
        },
        "static_assertion" => format!("{text}\n"),
        "if_constexpr" => format!("void f ( ) {{ if {text} }}\n"),
        "trait_call" => format!("int x = {text} ;\n"),
        _ => format!("{prelude}\n{text}\n"),
    }
}

#[test]
fn generated_cxx_sentences_are_accepted_and_rejected() {
    let dir = scratch("cpp-read-back");
    let mut system = System::new();
    let directory = dir.to_str().unwrap().as_bytes().to_vec();
    let mut nodes = Nodes::new(&mut system, &directory, 16).ok().unwrap();
    let mut failures = Vec::new();
    for (item, accept, text) in grammar_cases() {
        let source = cpp_grammar_source(&item, &text);
        let r = cc(&["--language", "c++"], &source);
        let ok = if accept {
            r.status == 0
                && read_back(&mut system, &mut nodes, &dir, &r.stdout)
                && cc(&["type"], &r.stdout).status == 0
        } else {
            r.status == 1 && r.codes() == ["X006"]
        };
        if !ok {
            failures.push(format!(
                "{item} {} `{text}`: {}",
                if accept { "accept" } else { "reject" },
                r.stderr
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn typed(name: &str) -> String {
    let plain = std::fs::read_to_string(data(&format!("{name}.lisp"))).unwrap();
    let r = cc(&["type"], &plain);
    assert_eq!(r.status, 0, "{name}.lisp\n{}", r.stderr);
    let path = data(&format!("typed/{name}.lisp"));
    if std::env::var("CAP_BLESS").is_ok() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &r.stdout).unwrap();
    }
    let expected = std::fs::read_to_string(&path).unwrap();
    assert_eq!(
        r.stdout, expected,
        "tests/crates/cap-lang-cc/data/cpp/typed/{name}.lisp differs"
    );
    r.stdout
}

#[test]
fn the_type_pass_takes_what_cxx_import_writes() {
    for name in ["order", "members", "dispatch", "max", "move"] {
        typed(name);
    }
    let out = typed("move");
    assert!(out.contains("[b (own Box)] i32"), "{out}");
    assert!(out.contains("(the (own Box) (cap-alloc Box))"), "{out}");
    assert!(out.contains("(move p)"), "{out}");
    assert!(out.contains("(field (deref p) value)"), "{out}");
    let out = typed("dispatch");
    assert!(
        out.contains(
            "(record Square {:repr :c, :base Shape, :destructor cxx/_ZN6SquareD1Ev} [__base Shape])"
        ),
        "{out}"
    );
    assert!(out.contains("[s (lease read Shape)] i32"), "{out}");
    assert!(out.contains("(addr-of (deref s))"), "{out}");
    assert!(out.contains("(borrow (deref p))"), "{out}");
    assert!(
        out.contains(
            "(make vtable.Shape {:__destructor cxx/_ZN5ShapeD1Ev, :__deleting cxx/_ZN5ShapeD0Ev"
        ),
        "{out}"
    );
    let out = typed("members");
    assert!(out.contains("(borrow-mut w)"), "{out}");
    assert!(out.contains("[w (lease write Whole)] unit"), "{out}");
}

#[test]
fn import_with_the_cxx_flag_gets_past_the_type_pass() {
    let r = cc(&["--language", "c++", "import"], CLASS);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let source = std::fs::read_to_string(data("move.cpp")).unwrap();
    let r = cc(&["--language", "c++", "import"], &source);
    assert!(!r.stderr.contains("X005"), "{}", r.stderr);
    assert!(r.stdout.contains("(move p)"), "{}", r.stdout);
}

#[test]
fn a_derived_object_given_for_its_base_is_its_base_field() {
    let source = "struct A { int a; };\nstruct M : A { int m; };\nstruct D : M { int d; };\n\
        int byref(const A& x) { return x.a; }\nint byptr(A* p) { return p->a; }\n\
        int byval(A x) { return x.a; }\nint run(D& r) { return byref(r); }\n\
        int main() { D d; d.a = 1; A* p = &d; D* q = &d; A* p2 = q; A s = d;\n\
        return byref(d) + byptr(q) + byval(d) + run(d) + p->a + p2->a + s.a; }\n";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = &r.stdout;
    for expected in [
        "(local p (ptr A) (addr-of (field (field d __base) __base)))",
        "(local q (ptr D) (addr-of d))",
        "(local p2 (ptr A) (addr-of (field (field (deref q) __base) __base)))",
        "(local s A (field (field d __base) __base))",
        "(call cxx/_Z5byrefRK1A (borrow (field (field d __base) __base)))",
        "(call cxx/_Z5byptrP1A (addr-of (field (field (deref q) __base) __base)))",
        "(call cxx/_Z5byval1A (field (field d __base) __base))",
        "(borrow (field (field (deref r) __base) __base))",
        "(call cxx/_Z3runR1D (borrow-mut d))",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
    let t = cc(&["type"], out);
    assert_eq!(t.status, 0, "{}", t.stderr);
    assert!(!t.stdout.contains("(cast (ptr A)"), "{}", t.stdout);
}

#[test]
fn single_colons_where_c_stops_stay_x006() {
    for source in [
        "int f() { int y = 1 : 2; return y; }",
        "int f(int c) { return c ? 1 : : 2; }",
    ] {
        let r = cc(&["--language", "c++"], source);
        assert_eq!(r.codes(), ["X006"], "{source}\n{}", r.stderr);
    }
}

#[test]
fn an_enum_or_union_tag_names_its_type_alone() {
    let source = "enum E { A, B2 };\nunion U { int i; float f; };\nE e = A;\n\
        int f(E x, U u) { E y = x; U v = u; enum E z = y; return y + z + v.i; }\n";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(def e enum.E A)"), "{}", r.stdout);
    assert!(
        r.stdout
            .contains("(defn cxx/_Z1f1E1U {:cpp/name \"f\"} [x enum.E, u union.U] int"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("(local v union.U u)"), "{}", r.stdout);
    assert_eq!(cc(&["type"], &r.stdout).status, 0);
    let r = cc(&[], "enum E { A };\nE e;\n");
    assert_eq!(r.codes(), ["X006"], "{}", r.stderr);
}

#[test]
fn this_is_one_object_and_a_constructor_initializes_it() {
    let out = golden("members");
    assert!(
        out.contains("(defn cxx/_ZN4PartC1EPKc {:cpp/in-class true} [this (ptr Part) {:initializes true, :counted-by 1}, n (ptr (const char))] void"),
        "{out}"
    );
    assert!(
        out.contains("(defn cxx/_ZNK5Whole3getEv {:cpp/in-class true} [this (ptr (const Whole)) {:counted-by 1}] int"),
        "{out}"
    );
    let typed = typed("members");
    assert!(
        typed.contains("[this (ptr Part) {:initializes true, :counted-by 1}, n (ptr char) {:cpp/const [1]}] unit"),
        "{typed}"
    );
    assert!(
        typed.contains("[this (ptr Part) {:counted-by 1}] unit"),
        "{typed}"
    );
}

#[test]
fn a_reference_to_a_non_class_is_a_lease_too() {
    let source = "static void swap(long &a, long &b) { long t = a; a = b; b = t; }\n\
        static long larger(const long &a, const long &b) { return a > b ? a : b; }\n\
        long f(long x, long y) { swap(x, y); long& r = x; const long& c = y; r = 2;\n\
        return larger(c, 0); }\n";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = &r.stdout;
    for expected in [
        "(local t long (deref a))",
        "(set! (deref a) (deref b))",
        "(return (if (gt (deref a) (deref b)) (deref a) (deref b)))",
        "(local r (lease write long) (borrow-mut x))",
        "(local c (lease read long) (borrow y))",
        "(set! (deref r) (the int 2))",
        "(borrow (the int 0))",
    ] {
        assert!(out.contains(expected), "{expected}\n{out}");
    }
    let t = cc(&["type"], out);
    assert_eq!(t.status, 0, "{}", t.stderr);
    assert!(
        t.stdout
            .contains("(let [^:mut __cap_ref.1 (the i64 0)] (cxx/_Z6largerRKlS0_ (borrow (deref c)) (borrow __cap_ref.1)))"),
        "{}",
        t.stdout
    );
}

#[test]
fn an_integer_type_keeps_its_cxx_spelling_on_each_target() {
    let source = "static void swap(long &a, long &b) { long t = a; a = b; b = t; }\n\
        static void swap2(long long &a, long long &b) { long long t = a; a = b; b = t; }\n\
        static long f(long *p, int k) { return p[k]; }\n\
        static long long g(long long x) { return x; }\n\
        static unsigned long u(unsigned long x, unsigned y) { return x + y; }\n\
        extern \"C\" unsigned long long run() {\n\
        long xs[2] = {5, 1}; swap(xs[0], xs[1]);\n\
        long long ys[2] = {1, 2}; swap2(ys[0], ys[1]);\n\
        long l = 3; int i = 1;\n\
        return f(xs, i) + f(&l, 0) + g(7) + g(l + i)\n\
        + u(9, 1) + xs[0] + ys[0]; }\n";
    for target in ["rv32imac", "rv64imac"] {
        let r = cc(&["--language", "c++", "--target", target, "import"], source);
        assert!(r.stdout.starts_with("(ns "), "{target}\n{}", r.stderr);
        let lisp = r.stdout;
        let r = cc(&["--target", target, "export"], &lisp);
        assert_eq!(r.status, 0, "{target}\n{lisp}\n{}", r.stderr);
        let out = r.stdout;
        for want in [
            "static void swap(long& a, long& b)",
            "static void swap2(long long& a, long long& b)",
            "long xs[2] = { 5L, 1L };",
            "long long ys[2] = { 1LL, 2LL };",
            "long l = 3;",
            "static unsigned long u(unsigned long x, unsigned y)",
            "static long f(long* p, int k)",
            "static long long g(long long x)",
            "extern \"C\" unsigned long long run(void)",
        ] {
            assert!(out.contains(want), "{target}: {want}\n{out}");
        }
        let back = cc(&["--language", "c++", "--target", target, "import"], &out);
        assert_eq!(
            crate::export::normal(&back.stdout),
            crate::export::normal(&lisp),
            "{target}\n{out}\n{}",
            back.stderr
        );
    }
}

fn import(c: &str) -> String {
    let r = cc(&["--language", "c++", "import"], c);
    assert!(r.stdout.starts_with("(ns "), "{c}\n{}", r.stderr);
    r.stdout
}

fn export(lisp: &str) -> String {
    let r = cc(&["export"], lisp);
    assert_eq!(r.status, 0, "{lisp}\n{}", r.stderr);
    r.stdout
}

#[test]
fn cxx_export_writes_cxx_that_imports_to_the_same_lisp() {
    let source = "extern \"C\" int putchar(int c);\n\
        static void swap(long &a, long &b) { long t = a; a = b; b = t; }\n\
        long times(const long &x, int k, const long &y) { return x * k + y; }\n\
        int first(unsigned char c, const char *s, const char *t) { return c + s[0] + t[0]; }\n\
        void bump(int &n, const int &by) { auto old = n; int &r = n; r = old + by; }\n\
        extern \"C\" unsigned long long run() { long a = 1, b = 2; swap(a, b);\n\
        int n = 1; bump(n, 2); const int &c = n; bump(n, c);\n\
        return times(a, 2, 0) + first(1, \"x\", \"y\") + n; }\n";
    let lisp = import(source);
    let out = export(&lisp);
    for want in [
        "static void swap(long& a, long& b)",
        "long times(long const& x, int k, long const& y)",
        "int first(unsigned char c, char const* s, char const* t)",
        "extern \"C\" unsigned long long run(void)",
        "auto old = n;",
        "int & r = n;",
        "int const& c = n;",
        "swap(a, b)",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
    assert_eq!(
        crate::export::normal(&import(&out)),
        crate::export::normal(&lisp),
        "{out}"
    );
    for name in ["order", "members", "dispatch", "max", "move"] {
        let lisp = import(&std::fs::read_to_string(data(&format!("{name}.cpp"))).unwrap());
        let r = cc(&["export"], &lisp);
        assert_eq!(r.status, 0, "{name}\n{}", r.stderr);
        assert_eq!(
            crate::export::normal(&import(&r.stdout)),
            crate::export::normal(&lisp),
            "{name}\n{}",
            r.stdout
        );
    }
    let out = export(&import(
        &std::fs::read_to_string(data("dispatch.cpp")).unwrap(),
    ));
    for want in [
        "struct Square : Shape {",
        "virtual ~Shape() {",
        "virtual char const *name() const = 0;",
        "Shape *p = new Square;",
        "(p)->name()",
        "((&s))->sides()",
        "delete p;",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
    let out = export(&import(
        &std::fs::read_to_string(data("members.cpp")).unwrap(),
    ));
    for want in [
        "Whole() : Base(1), first(\"first\")",
        "int get() const {",
        "this->twice(1)",
        "Whole w;",
        "return (w.get() - 4);",
    ] {
        assert!(out.contains(want), "{want}\n{out}");
    }
    assert!(!out.contains("return 0;"), "{out}");
    let out = export(&import(&std::fs::read_to_string(data("max.cpp")).unwrap()));
    assert!(
        out.contains("template <typename T>\nT max(T a, T b) {"),
        "{out}"
    );
    assert!(out.contains("max<long>(3L, 4L)"), "{out}");
    let out = export(&import(&std::fs::read_to_string(data("move.cpp")).unwrap()));
    assert!(
        out.contains("std::unique_ptr<Box> p = std::make_unique<Box>();"),
        "{out}"
    );
    assert!(out.contains("use(std::move(p))"), "{out}");
}

#[test]
fn an_owned_scalar_exports_with_its_value_and_the_headers() {
    let out = export(&import(
        "int f() { std::unique_ptr<int> q = std::make_unique<int>(5); return *q; }\n",
    ));
    assert!(
        out.contains(
            "#if __has_include(<memory>)\n#include <memory>\n#include <utility>\n#endif\n"
        ),
        "{out}"
    );
    import(&out);
    assert!(
        out.contains("std::unique_ptr<int> q = std::make_unique<int>(5);"),
        "{out}"
    );
}

#[test]
fn excluded_cpp23_categories_diagnose_x005_cleanly() {
    let cases: &[(&str, &str, &str)] = &[
        (
            "non-C/C++ language linkage",
            "extern \"Fortran\" void f();\n",
            "language linkages other than \"C\" and \"C++\"",
        ),
        (
            "unsupported unheadered std:: type",
            "std::vector<int> v;\n",
            "`std::vector`",
        ),
        (
            "unsupported unheadered std:: expression",
            "int f() { int a = 1, b = 2; std::swap(a, b); return a; }\n",
            "`std::swap`",
        ),
        (
            "unsupported std::unique_ptr member",
            "struct Box { int v; };\nint f(std::unique_ptr<Box> p) { return p.release() != nullptr; }\n",
            "`std::unique_ptr::release`",
        ),
        (
            "parenthesised new(T)",
            "int *f() { return new (int); }\n",
            "parenthesised `new (T)`",
        ),
        (
            "bare non-static member function reference",
            "struct S { int m() { return 1; } };\nint f(S s) { auto p = s.m; return 0; }\n",
            "pointers to member functions",
        ),
        (
            "CTAD in a template signature",
            "template <class T> struct Box { T v; };\ntemplate <class U> int f(Box b) { return 0; }\n",
            "class template argument deduction",
        ),
        (
            "explicit specialisation inside class",
            "struct A { template <> void f(); };\n",
            "explicit specialisations inside a class",
        ),
        (
            "nested template headers inside class",
            "struct A { template <class T> template <class U> void f(); };\n",
            "member class templates and nested templates",
        ),
        (
            "explicit args to variadic function template",
            "template <typename... Ts> int count(Ts... xs) { return sizeof...(xs); }\nint f() { return count<int>(1, 2); }\n",
            "explicit arguments to a variadic function template",
        ),
        (
            "variadic variable template",
            "template <typename... Ts> int var = 0;\n",
            "a variadic variable template",
        ),
        (
            "empty unary fold over arithmetic operator",
            "template <typename... Ts> int sum(Ts... xs) { return (... + xs); }\nint f() { return sum(); }\n",
            "empty fold",
        ),
        (
            "free overloads differing in reference parameters",
            "int f(int &x);\nint f(long x);\nint g() { long y = 1; return f(y); }\n",
            "differ in which parameters are references",
        ),
        (
            "address of overloaded function",
            "int f(int x) { return x; }\nint f(long x) { return (int)x; }\nint g() { int (*p)(int) = f; return p(1); }\n",
            "the address of overloaded function",
        ),
        (
            "structured binding without `=`",
            "struct P { int a; int b; };\nint f(P p) { auto [x, y](p); return x + y; }\n",
            "initialized other than by `=`",
        ),
        (
            "structured binding field count mismatch",
            "struct P { int a; int b; };\nint f(P p) { auto [x] = p; return x; }\n",
            "not its class's own fields",
        ),
        (
            "lambda capturing uncopyable class by copy",
            "struct Box { int v; };\nstruct Own { std::unique_ptr<Box> p; ~Own() {} };\nint f() { Own o; auto g = [o]() { return 0; }; return g(); }\n",
            "capturing an object that cannot be copied by copy",
        ),
        (
            "unknown qualified class template member",
            "template <class T> struct S { T x; };\nint f() { return S<int>::missing; }\n",
            "other than a known member of class",
        ),
    ];

    let mut failed = Vec::new();
    for (label, source, expected) in cases {
        let r = cc(&["--language", "c++"], source);
        let first = r.stderr.lines().next().unwrap_or("");
        if r.status == 0 || !first.starts_with("error[X005]") || !first.contains(expected) {
            failed.push(format!(
                "[{label}]\n  status: {}\n  got:    {first}\n  want:   error[X005] containing `{expected}`",
                r.status
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn ref_qualified_member_overloads_mangle_and_resolve() {
    let source = "\
template <class T>
struct Opt {
    T val;
    const T& value() const& { return val; }
    T& value() & { return val; }
    T&& value() && { return static_cast<T&&>(val); }
    const T&& value() const&& { return static_cast<const T&&>(val); }
};

int use_opt(Opt<int>& o, const Opt<int>& co) {
    return o.value() + co.value();
}
";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("_ZNR3OptIiE5valueEv"),
        "expected & ref-qualified mangling:\n{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("_ZNKR3OptIiE5valueEv"),
        "expected const& ref-qualified mangling:\n{}",
        r.stdout
    );
}

#[test]
fn class_with_more_than_eight_bases_does_not_overflow_virtual_base_mask() {
    let source = "\
struct B0 { int f0; };
struct B1 { int f1; };
struct B2 { int f2; };
struct B3 { int f3; };
struct B4 { int f4; };
struct B5 { int f5; };
struct B6 { int f6; };
struct B7 { int f7; };
struct B8 { int f8; };
struct B9 { int f9; };
struct Many : B0, B1, B2, B3, B4, B5, B6, B7, B8, B9 {};
int read_last(const Many& m) { return m.f9; }
";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn templated_field_and_base_ctor_initializers_instantiate() {
    let source = "\
struct Tag {};
template <class T, int I>
struct Elem {
    T val;
    Elem(Tag) : val() {}
    template <class U>
    Elem(U u) : val(u) {}
    T get() const { return val; }
};
template <class T1, class T2>
struct Pair : Elem<T1, 0>, Elem<T2, 1> {
    typedef Elem<T1, 0> Base1;
    typedef Elem<T2, 1> Base2;
    template <class U1, class U2>
    Pair(U1 a, U2 b) : Base1(a), Base2(b) {}
    T1 first() const { return Base1::get(); }
};
template <class T, class D>
struct Holder {
    Pair<T*, D> ptr_;
    template <bool Dummy = true>
    Holder(T* p, D d) : ptr_(p, d) {}
    T* get() const { return ptr_.first(); }
};
struct Del {};
int* wrap(int* p) {
    Del d;
    Holder<int, Del> h(p, d);
    return h.get();
}
";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        !r.stdout.contains("(zero-init Pair<"),
        "expected templated Pair ctor to be called rather than zero-init:\n{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("(set! (field (deref this) val) u)"),
        "expected Elem templated ctor to initialize val from u:\n{}",
        r.stdout
    );
}

#[test]
fn default_initialized_global_sentinel_uses_static_self_init() {
    let source = "\
struct Cell {
    Cell *prev;
    Cell *next;
    Cell() { this->reset(); }
    void reset() { prev = next = this; }
};
template <class T>
struct Sentinel {
    T sentinel = {};
};
Sentinel<Cell> global_list;
";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(addr-of global_list)"),
        "expected static self-init pointing to global_list:\n{}",
        r.stdout
    );
}

#[test]
fn consteval_string_view_default_arg_folds_global_initializer() {
    let source = "\
namespace std {
struct string_view {
    const char *p;
    unsigned long n;
    constexpr string_view(const char *s) : p(s), n(0) {}
    constexpr const char *data() const { return p; }
    constexpr unsigned long length() const { return n; }
};
}
namespace {
consteval unsigned long long approx_year(std::string_view date = \"Jan  1 2024\") {
    unsigned long long year = 0;
    const char *start = date.data() + date.length() - 4;
    for (int i = 0; i < 4; i++) {
        year = year * 10 + (start[i] - '0');
    }
    year -= 1900;
    return year * 365 * 24 * 60 * 60;
}
static_assert(approx_year(\" 2024\") == 124ULL * 365 * 24 * 60 * 60);
struct Ts { unsigned int secs; unsigned int frac; };
Ts current_time = { static_cast<unsigned int>(approx_year()), 0 };
}
";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("3910464000"),
        "expected consteval call to fold to 3910464000:\n{}",
        r.stdout
    );
    assert!(
        !r.stdout.contains("__cap_dyn_init_array_"),
        "expected pure static initializer with no .init_array:\n{}",
        r.stdout
    );
}

#[test]
fn static_local_with_destructor_uses_once_guard() {
    let source = "\
struct Table {
    int count;
    Table() : count(1) {}
    ~Table() { count = 0; }
};
Table &singleton() {
    static Table inst;
    return inst;
}
";
    let r = cc(&["--language", "c++"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("__cap_guard_"),
        "expected static local with destructor to be guarded by __cap_guard_:\n{}",
        r.stdout
    );
    assert!(
        r.stdout.contains("__cap_static_"),
        "expected static local with destructor to be hoisted to __cap_static_:\n{}",
        r.stdout
    );
}

#[test]
fn const_ref_binding_different_scalar_width_materializes_converted_rvalue() {
    let source = "\
template <class T>
const T &pick_min(const T &a, const T &b) {
    return b < a ? b : a;
}
unsigned long f(int x, unsigned short y) {
    return pick_min<unsigned long>(x, y);
}
";
    let parsed = cc(&["--language", "c++"], source);
    assert_eq!(parsed.status, 0, "{}", parsed.stderr);
    let r = cc(&["type"], &parsed.stdout);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let out = r.stdout;
    assert!(
        !out.contains("(cast (lease read "),
        "const ref binding across different scalar types must convert before borrowing, not cast the lease:\n{out}"
    );
    assert!(
        out.contains("(borrow (cast u64 y))") || out.contains("(borrow (cast usize y))"),
        "expected converted temporary borrow for uint16_t -> const unsigned long &:\n{out}"
    );
}
