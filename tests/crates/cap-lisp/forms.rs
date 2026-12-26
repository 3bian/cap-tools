// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};

const CASES: [(&str, &str, &str); 36] = [
    ("ns", "", "(ns m2)"),
    ("import", "(import io [print flush])", "(import io print)"),
    ("declare", "(declare f [x i32] i32)", "(declare f [x] i32)"),
    ("defn", "(defn f [x i32] i32 x)", "(defn f [x] i32 x)"),
    (
        "record",
        "(record point [x i32, y i32 {:align 8}])",
        "(record point [x])",
    ),
    ("union", "(union u [a i32, b f32])", "(union u [a])"),
    (
        "enum",
        "(enum color u8 [red 0, green 1])",
        "(enum color () u8 red)",
    ),
    (
        "variant",
        "(variant shape [circle [r f32], square [side f32]])",
        "(variant shape () circle)",
    ),
    ("deftype", "(deftype size usize)", "(deftype size)"),
    ("def", "(def counter i32 0)", "(def counter () i32 0)"),
    (
        "def-const",
        "(def ^:const ten i32 10)",
        "(def ^:const ten 10)",
    ),
    (
        "def-extern",
        "(def ^:extern c/errno i32)",
        "(def ^:extern c/errno i32 0)",
    ),
    (
        "extern",
        "(extern puts [s (ptr char8)] i32)",
        "(extern puts [s] i32)",
    ),
    (
        "defmacro",
        "(defmacro when [condition & body] `(if ~condition (begin ~@body) unit))",
        "(defmacro when [condition &] condition)",
    ),
    (
        "cond-expand",
        "(cond-expand (rv64 (def ^:const w i32 64)) (else (def ^:const w i32 32)))",
        "(cond-expand (else (def ^:const w i32 1)) (rv64 (def ^:const w i32 2)))",
    ),
    (
        "asm-global",
        "(asm-global (.globl f))",
        "(asm-global .globl)",
    ),
    ("asm-text", "(asm-text \"nop\")", "(asm-text nop)"),
    (
        "mmio-import",
        "(mmio-import uart (ptr u32))",
        "(mmio-import uart (ptr u32) ())",
    ),
    ("loc", "(loc \"a.c\" 1 1)", "(loc a.c 1 1)"),
    (
        "declare-record",
        "(declare-record r)",
        "(declare-record (r))",
    ),
    (
        "defalias",
        "(declare f [] unit)\n(defalias g f)",
        "(defalias g (f))",
    ),
    (
        "namespace",
        "(namespace std.__1 {:inline true})",
        "(namespace (std))",
    ),
    (
        "template",
        "(template a.S {:kind :class} [(typename T)] \"struct S {};\")",
        "(template (S))",
    ),
    ("using", "(using a.b.f)", "(using (f))"),
    (
        "using-namespace",
        "(using-namespace a.b)",
        "(using-namespace (a))",
    ),
    (
        "namespace-alias",
        "(namespace-alias x a.b)",
        "(namespace-alias x)",
    ),
    ("reexport", "(reexport io [print])", "(reexport io print)"),
    (
        "static-assert",
        "(static-assert true \"ok\")",
        "(static-assert true 1)",
    ),
    ("declare-type", "(declare-type Fwd)", "(declare-type (Fwd))"),
    (
        "concept",
        "(concept Integral [T] true)",
        "(concept (Integral) [T] true)",
    ),
    (
        "trait",
        "(trait Show [T] (declare show [x T] unit))",
        "(trait (Show) [T])",
    ),
    (
        "impl",
        "(impl {:trait Show} [i32] (defn show [x i32] unit unit))",
        "(impl)",
    ),
    ("vtable", "(vtable Vt [slot0])", "(vtable (Vt) [slot0])"),
    (
        "rtti-info",
        "(rtti-info Ti {:type i32, :name \"int\"})",
        "(rtti-info (Ti) {})",
    ),
    (
        "defmacro-rules",
        "(defmacro-rules id [[(($x :expr)) $x]])",
        "(defmacro-rules (id) [[]])",
    ),
    (
        "asm-section",
        "(asm-section text (.globl f))",
        "(asm-section (a))",
    ),
];

const GENERIC_CASES: [(&str, &str, &str); 41] = [
    (
        "expand",
        "(template a.g {:kind :function} [(typename Args {:pack true})] (defn a.g [args (expand Args)] i32 (a.f (expand args))))",
        "(defn g [x i32] i32 (expand x))",
    ),
    (
        "sizeof-pack",
        "(template a.n {:kind :function} [(typename Args {:pack true})] (defn a.n [args (expand Args)] usize (sizeof-pack Args)))",
        "(defn n [] usize (sizeof-pack i32))",
    ),
    (
        "fold",
        "(template a.all {:kind :function} [(typename Args {:pack true})] (defn a.all [args (expand Args)] bool (fold :aa :right args)))",
        "(defn all [x bool] bool (fold :aa :right x))",
    ),
    (
        "if-constexpr",
        "(template a.z {:kind :function} [(value N i32)] (defn a.z [] i32 (if-constexpr (> N 0) (return 1) (return 0))))",
        "(defn z [] i32 (if-constexpr (> 1 0) 1 0))",
    ),
    (
        "satisfies",
        "(template a.Both {:kind :concept} [(typename T) (typename U)] (and-then (satisfies a.Small T) (satisfies a.Small U)))",
        "(defn s [] bool (satisfies a.Small i32))",
    ),
    (
        "requires",
        "(template a.Callable {:kind :concept} [(typename T)] (requires [v T] (call v) (compound (call v) a.IsBool) (nested (satisfies a.Small T))))",
        "(defn r [] bool (requires [v i32] v))",
    ),
    (
        "member",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (member x put [i32])))",
        "(defn g [x i32] i32 (member x put [i32]))",
    ),
    (
        "member-type",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (local y (member-type T value_type) x)))",
        "(defn g [x i32] i32 (member-type x value_type))",
    ),
    (
        "dependent",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (dependent T size)))",
        "(defn g [x i32] i32 (dependent x size))",
    ),
    (
        "instance",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (call (instance a.f [T]) x)))",
        "(defn g [x i32] i32 (instance a.f [i32]))",
    ),
    (
        "overload",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (call (overload \"f\" a.f a.h) x)))",
        "(defn g [x i32] i32 (overload \"f\" a.f a.h))",
    ),
    (
        "typeof",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (local y (typeof x) x)))",
        "(defn g [x i32] i32 (typeof x))",
    ),
    (
        "call",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (call a.f x)))",
        "(defn g [x i32] i32 (call a.f x))",
    ),
    (
        "local",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (begin (local y T x) (return y))))",
        "(defn g [x i32] i32 (local y i32 x))",
    ),
    (
        "for",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (for (local i int (the int 0)) (lt i (the int 3)) (pre-inc i) (set! x x))))",
        "(defn g [x i32] i32 (for x x x x))",
    ),
    (
        "do-while",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (do-while (set! x x) false)))",
        "(defn g [x i32] i32 (do-while x false))",
    ),
    (
        "add",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (add x x)))",
        "(defn g [x i32] i32 (add x x))",
    ),
    (
        "sub",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (sub x x)))",
        "(defn g [x i32] i32 (sub x x))",
    ),
    (
        "mul",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (mul x x)))",
        "(defn g [x i32] i32 (mul x x))",
    ),
    (
        "neg",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (neg x)))",
        "(defn g [x i32] i32 (neg x))",
    ),
    (
        "pos",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (pos x)))",
        "(defn g [x i32] i32 (pos x))",
    ),
    (
        "shl",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (shl x (the int 1))))",
        "(defn g [x i32] i32 (shl x x))",
    ),
    (
        "shr",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (shr x (the int 1))))",
        "(defn g [x i32] i32 (shr x x))",
    ),
    (
        "and-then",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (and-then x x)))",
        "(defn g [x i32] i32 (and-then x x))",
    ),
    (
        "or-else",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (or-else x x)))",
        "(defn g [x i32] i32 (or-else x x))",
    ),
    (
        "pre-inc",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (pre-inc x)))",
        "(defn g [x i32] i32 (pre-inc x))",
    ),
    (
        "pre-dec",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (pre-dec x)))",
        "(defn g [x i32] i32 (pre-dec x))",
    ),
    (
        "post-inc",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (post-inc x)))",
        "(defn g [x i32] i32 (post-inc x))",
    ),
    (
        "post-dec",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (post-dec x)))",
        "(defn g [x i32] i32 (post-dec x))",
    ),
    (
        "set-op!",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (set-op! add x x)))",
        "(defn g [x i32] i32 (set-op! add x x))",
    ),
    (
        "elvis",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (elvis x x x)))",
        "(defn g [x i32] i32 (elvis x x x))",
    ),
    (
        "designate",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (make T (designate (at (the int 0)) x))))",
        "(defn g [x i32] i32 (designate x))",
    ),
    (
        "compound-literal",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (compound-literal T x)))",
        "(defn g [x i32] i32 (compound-literal i32 x))",
    ),
    (
        "goto",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (begin (goto done) (label done) (return x))))",
        "(defn g [x i32] i32 (goto done))",
    ),
    (
        "label",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T, p (ptr T)] T (begin (label again) (return x))))",
        "(defn g [x i32] i32 (label again))",
    ),
    (
        "pack-index",
        "(template a.g {:kind :function} [(typename Args {:pack true})] (defn a.g [args (expand Args)] i32 (pack-index Args 0)))",
        "(defn g [x i32] i32 (pack-index x 0))",
    ),
    (
        "deduced-type",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T] T (deduced-type T)))",
        "(defn g [x i32] i32 (deduced-type i32))",
    ),
    (
        "concept-and",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T] bool (concept-and true true)))",
        "(defn g [x i32] bool (concept-and true true))",
    ),
    (
        "concept-or",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T] bool (concept-or true false)))",
        "(defn g [x i32] bool (concept-or true false))",
    ),
    (
        "concept-atomic",
        "(template a.g {:kind :function} [(typename T)] (defn a.g [x T] bool (concept-atomic true)))",
        "(defn g [x i32] bool (concept-atomic true))",
    ),
    (
        "const-param-ref",
        "(template a.g {:kind :function} [(int N)] (defn a.g [] i32 (const-param-ref N)))",
        "(defn g [] i32 (const-param-ref N))",
    ),
];

fn module(text: &str) -> String {
    format!("(ns m)\n{text}\n")
}

#[test]
fn every_form_has_cases() {
    let table = std::fs::read_to_string(root().join("tables/language/forms.lisp")).unwrap();
    let forms: Vec<&str> = table
        .lines()
        .filter_map(|l| l.strip_prefix("(form "))
        .map(|l| l.split(' ').next().unwrap())
        .collect();
    let cased: Vec<&str> = CASES.iter().map(|c| c.0).collect();
    assert_eq!(forms, cased);
}

#[test]
fn every_form_is_accepted_in_shape() {
    for (form, accepted, _) in CASES {
        let r = cap_lisp(&["check"], &module(accepted));
        assert_eq!(r.status, 0, "{form}: {}", r.stderr);
    }
}

#[test]
fn every_form_is_rejected_out_of_shape() {
    for (form, _, rejected) in CASES {
        let r = cap_lisp(&["check"], &module(rejected));
        let expected = if form == "ns" { "E001" } else { "E002" };
        assert_eq!(r.status, 1, "{form}");
        assert_eq!(r.codes(), vec![expected], "{form}: {}", r.stderr);
    }
}

#[test]
fn every_generic_head_has_cases() {
    let table = std::fs::read_to_string(root().join("tables/language/forms.lisp")).unwrap();
    let heads: Vec<&str> = table
        .lines()
        .filter(|l| l.starts_with("(expression ") && l.ends_with(" generic)"))
        .map(|l| l.split(' ').nth(1).unwrap())
        .collect();
    let cased: Vec<&str> = GENERIC_CASES.iter().map(|c| c.0).collect();
    assert_eq!(heads, cased);
}

#[test]
fn every_generic_form_is_accepted_in_a_template() {
    for (head, accepted, _) in GENERIC_CASES {
        let r = cap_lisp(&["check"], &module(accepted));
        assert_eq!(r.status, 0, "{head}: {}", r.stderr);
    }
}

#[test]
fn every_generic_form_is_refused_outside_a_template() {
    for (head, _, rejected) in GENERIC_CASES {
        let r = cap_lisp(&["check"], &module(rejected));
        assert_eq!(r.status, 1, "{head}: {}", r.stdout);
        assert_eq!(r.codes(), vec!["E002"], "{head}: {}", r.stderr);
    }
}

#[test]
fn a_binding_carries_a_metadata_map() {
    let r = cap_lisp(
        &["check"],
        &module(
            "(defn f [] i32 (let [^{:mut true, :cpp/range-for true} x (the i32 1), ^{:cpp/binding true} y (the i32 2)] (set! x y) x))",
        ),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cap_lisp(
        &["check"],
        &module("(defn f [] i32 (let [^{:volatile true} x 1] x))"),
    );
    assert_eq!(r.status, 1, "{}", r.stdout);
}

#[test]
fn a_parameter_without_a_type_is_named() {
    let r = cap_lisp(&["check"], &module("(defn f [x] i32 x)"));
    assert_eq!(r.codes(), vec!["E002"]);
    assert!(
        r.stderr.contains("parameter `x` has no type"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_forward_call_is_an_error_at_the_call() {
    let r = cap_lisp(
        &["check"],
        &module("(defn f [x i32] i32 (g x))\n(defn g [x i32] i32 x)"),
    );
    assert_eq!(r.codes(), vec!["E003"]);
    assert!(
        r.stderr.contains("`g` is called before it is declared"),
        "{}",
        r.stderr
    );
    assert!(r.stderr.contains("<stdin>:2:22"), "{}", r.stderr);
    let r = cap_lisp(
        &["check"],
        &module(
            "(declare g [x i32] i32)\n(defn f [x i32, k (fn [i32] i32)] i32 (let [y (g x)] (k (f y k))))\n(defn g [x i32] i32 x)",
        ),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn a_missing_module_form_is_e001() {
    let r = cap_lisp(&["check"], "(defn f [] i32 1)\n");
    assert_eq!(r.codes(), vec!["E001"]);
    let r = cap_lisp(&["check"], "");
    assert_eq!(r.codes(), vec!["E001"]);
}

#[test]
fn errors_in_several_forms_are_all_reported() {
    let r = cap_lisp(
        &["check"],
        &module("(defn f [x] i32 x)\n(defn g [] i32 (h))\n(deftype t)"),
    );
    assert_eq!(r.codes(), vec!["E002", "E003", "E002"], "{}", r.stderr);
}

#[test]
fn checked_output_carries_its_stage_and_is_refused_by_check() {
    let r = cap_lisp(
        &["check"],
        ";; a comment\n(ns m {:inline true})\n(def ^:const ten i32 10)\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout,
        ";; a comment\n(ns m {:inline true, :stage :checked})\n(def ^:const ten i32 10)\n"
    );
    let again = cap_lisp(&["check"], &r.stdout);
    assert_eq!(again.codes(), vec!["E008"]);
    assert!(
        again.stderr.contains("this is checked LISP"),
        "{}",
        again.stderr
    );
}

#[test]
fn assembly_lisp_is_refused_with_e008() {
    let r = cap_lisp(
        &["check"],
        "(.section \".text\")\n(label f)\n(jalr zero ra 0)\n",
    );
    assert_eq!(r.status, 1);
    assert_eq!(r.codes(), vec!["E008"]);
    assert!(r.stderr.contains("this is assembly LISP"), "{}", r.stderr);
    assert_eq!(r.stdout, "");
}

#[test]
fn an_unknown_top_level_form_is_e002() {
    let r = cap_lisp(&["check"], &module("(define x 1)"));
    assert_eq!(r.codes(), vec!["E002"]);
    assert!(
        r.stderr.contains("`define` is not a top-level form"),
        "{}",
        r.stderr
    );
}

#[test]
fn an_unresolved_name_never_passes_in_any_expression() {
    let table = std::fs::read_to_string(root().join("tables/language/forms.lisp")).unwrap();
    let shapes = [
        "zz",
        "x zz",
        "zz x",
        "x x zz",
        "zz x x",
        "x zz x",
        "[zz x] zz",
        "[y zz] y",
    ];
    let mut source = String::from("(ns m)\n");
    let mut lines = Vec::new();
    for name in table
        .lines()
        .filter_map(|l| l.strip_prefix("(expression "))
        .map(|l| l.split(' ').next().unwrap())
    {
        for (i, shape) in shapes.iter().enumerate() {
            let declares = name == "tagbody" || (shape.starts_with("[zz") && name == "let");
            if declares {
                continue;
            }
            source.push_str(&format!(
                "(defn f-{i}-{name} [x i32] i32 ({name} {shape}))\n"
            ));
            lines.push((source.lines().count(), format!("({name} {shape})")));
        }
    }
    let r = cap_lisp(&["check"], &source);
    assert_ne!(r.status, 0);
    for (line, form) in lines {
        assert!(
            r.stderr.contains(&format!("<stdin>:{line}:")),
            "{form} with `zz` undeclared passes check"
        );
    }
    let codes = |body: &str| {
        cap_lisp(
            &["check"],
            &format!("(ns m)\n(defn f [x i32] i32 {body})\n"),
        )
        .codes()
    };
    assert_eq!(codes("(add.trap x zz)"), ["E003"]);
    assert_eq!(codes("(set! x x zz)"), ["E002"]);
    assert_eq!(codes("(tagbody (go zz))"), ["E003"]);
    assert_eq!(codes("(field x zz)"), ["E005"]);
    assert_eq!(codes("(begin (tagbody (go a) a) x)"), Vec::<String>::new());
}

#[test]
fn an_interface_s_values_may_name_what_it_does_not_export() {
    let interface = root().join("tests/crates/cap-lisp/data/private/p.lisp");
    let i = interface.to_str().unwrap();
    let r = cap_lisp(
        &["check", "--interface", i],
        "(ns m)\n(import private [Pick PICK])\n(defn f [] Pick PICK)\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cap_lisp(
        &["check", "--interface", i],
        "(ns m)\n(defn f [] bool (hidden 1))\n",
    );
    assert_eq!(r.codes(), ["E003"], "{}", r.stderr);
}

#[test]
fn an_interface_imports_exactly_the_names_that_are_not_private() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-lisp-private-names");
    std::fs::create_dir_all(&dir).unwrap();
    let interface = dir.join("lib.lisp");
    std::fs::write(
        &interface,
        "(ns lib)\n(declare open [] u32)\n(declare secret {:private true} [] u32)\n\
         (record Shown [x u32])\n(record Hidden {:private true} [x u32])\n",
    )
    .unwrap();
    let i = interface.to_str().unwrap();
    let r = cap_lisp(
        &["check", "--interface", i],
        "(ns m)\n(import lib [open Shown])\n(defn f [s Shown] u32 (add.wrap (open) (field s x)))\n",
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cap_lisp(
        &["check", "--interface", i],
        "(ns m)\n(import lib [secret])\n(defn f [] u32 (secret))\n",
    );
    assert_ne!(r.status, 0, "secret was imported: {}", r.stdout);
}

#[test]
fn old_spellings_are_refused_naming_the_new_ones() {
    for (text, old, new) in [
        ("(defun f [] i32 1)", "defun", "defn"),
        ("(defconst K i32 1)", "defconst", "def ^:const"),
        ("(defglobal G i32 1)", "defglobal", "def"),
    ] {
        let r = cap_lisp(&["check"], &module(text));
        assert_eq!(r.codes(), vec!["E002"], "{old}: {}", r.stderr);
        let want = format!("`{old}` is written `{new}` now");
        assert!(r.stderr.contains(&want), "{want}: {}", r.stderr);
    }
    let r = cap_lisp(&["check"], "(module m)\n");
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
    assert!(
        r.stderr.contains("`module` is written `ns` now"),
        "{}",
        r.stderr
    );
    for old in ["#t", "#f", "#true", "#false"] {
        let r = cap_lisp(&["check"], &module(&format!("(defn f [] bool {old})")));
        assert_eq!(r.codes(), vec!["R007"], "{old}: {}", r.stderr);
        assert!(
            r.stderr.contains("written `true` and `false`"),
            "{}",
            r.stderr
        );
    }
    let r = cap_lisp(&["check"], &module("(defn f [] u32 (len #u8(1 2)))"));
    assert_eq!(r.codes(), vec!["R007"], "{}", r.stderr);
    assert!(r.stderr.contains("(byte-array [...])"), "{}", r.stderr);
}

#[test]
fn def_reads_its_metadata() {
    let r = cap_lisp(
        &["check"],
        &module(
            "(def ^:const K u32 3)\n(def ^{:private true :mut true} G u32 4)\n(def H u32 5)\n(defn g [] u32 (add.wrap K (add.wrap G H)))",
        ),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(def ^:const K u32 3)"), "{}", r.stdout);
    assert!(
        r.stdout
            .contains("(def ^{:private true :mut true} G u32 4)"),
        "{}",
        r.stdout
    );
    assert!(r.stdout.contains("(def H u32 5)"), "{}", r.stdout);
    let r = cap_lisp(&["check"], &module("(def ^:private G u32 4)"));
    assert_eq!(r.status, 0, "{}", r.stderr);
}
