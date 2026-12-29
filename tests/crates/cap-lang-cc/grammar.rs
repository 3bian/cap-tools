// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, lisp, root};
use std::collections::BTreeSet;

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

fn functions(files: &[&str], private: bool) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for file in files {
        let text = std::fs::read_to_string(root().join(file)).unwrap();
        for line in text.lines() {
            let rest = line.strip_prefix("    pub fn ").or_else(|| {
                if private {
                    line.strip_prefix("    fn ")
                        .or_else(|| line.strip_prefix("    pub(super) fn "))
                        .or_else(|| line.strip_prefix("    pub(crate) fn "))
                } else {
                    None
                }
            });
            if let Some(rest) = rest {
                let name: String = rest
                    .chars()
                    .take_while(|c| *c == '_' || c.is_ascii_alphanumeric())
                    .collect();
                out.insert(name);
            }
        }
    }
    out
}

const LEVELS: [&str; 4] = [
    "crates/cap-lang-cc/src/parse/parser/expressions.rs",
    "crates/cap-lang-cc/src/parse/parser/declarations.rs",
    "crates/cap-lang-cc/src/parse/parser/statements.rs",
    "crates/cap-lang-cc/src/parse/parser/unit.rs",
];

#[test]
fn every_production_is_a_function_and_every_function_a_production() {
    let grammar = productions("crates/cap-lang-cc/src/parse/grammar.ebnf");
    let parser = functions(&LEVELS, false);
    let missing: Vec<_> = grammar.difference(&parser).collect();
    let extra: Vec<_> = parser.difference(&grammar).collect();
    assert!(
        missing.is_empty(),
        "productions without a function: {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "functions without a production: {extra:?}"
    );
    assert!(grammar.len() > 80, "{}", grammar.len());
}

#[test]
fn every_preprocessing_production_is_a_function() {
    let grammar = productions("crates/cap-lang-cc/src/preprocess/grammar.ebnf");
    let functions = functions(
        &[
            "crates/cap-lang-cc/src/lex/lexer.rs",
            "crates/cap-lang-cc/src/preprocess/preprocessor.rs",
            "crates/cap-lang-cc/src/preprocess/preprocessor/directives.rs",
            "crates/cap-lang-cc/src/preprocess/preprocessor/expansion.rs",
            "crates/cap-lang-cc/src/preprocess/preprocessor/pragmas.rs",
            "crates/cap-lang-cc/src/preprocess/condition.rs",
        ],
        true,
    );
    let missing: Vec<_> = grammar
        .difference(&functions)
        .filter(|n| *n != "new_line" || !functions.contains("new_line"))
        .collect();
    assert!(
        missing.is_empty(),
        "productions without a function: {missing:?}"
    );
}

fn cases() -> Vec<(String, bool, String)> {
    let text =
        std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/generated/grammar.lisp"))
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
    assert!(out.len() > 400, "{}", out.len());
    out
}

#[test]
fn generated_sentences_are_accepted_and_rejected() {
    let mut failures = Vec::new();
    for (item, accept, text) in cases() {
        let source = format!("typedef int T;\n{text}\n");
        let r = cc(&[], &source);
        let ok = if accept {
            r.status == 0 && crate::output::read_back(&r.stdout).is_ok()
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

#[test]
fn declarators_read_inside_out() {
    assert_eq!(
        lisp(&[], "int (*(*fp)(int))[3];"),
        "(def fp (ptr (fn [_ int] (ptr (array int (the int 3))))))"
    );
    assert_eq!(
        lisp(&[], "int *a[3];"),
        "(def a (array (ptr int) (the int 3)))"
    );
    assert_eq!(
        lisp(&[], "int (*a)[3];"),
        "(def a (ptr (array int (the int 3))))"
    );
    assert_eq!(
        lisp(&[], "int a[2][3];"),
        "(def a (array (array int (the int 3)) (the int 2)))"
    );
    assert_eq!(
        lisp(&[], "char *const *volatile p;"),
        "(def p (volatile (ptr (const (ptr char)))))"
    );
    assert_eq!(
        lisp(&[], "void (*signal(int sig, void (*f)(int)))(int);"),
        "(declare signal [sig int, f (ptr (fn [_ int] void))] (ptr (fn [_ int] void)))"
    );
    assert_eq!(lisp(&[], "int f(void);"), "(declare f [] int)");
    assert_eq!(
        lisp(&[], "int f();"),
        "(declare f {:unprototyped true} [] int)"
    );
    assert_eq!(
        lisp(&[], "static int f();"),
        "(declare f {:static true, :unprototyped true} [] int)"
    );
    assert_eq!(
        lisp(&[], "int printf(const char *, ...);"),
        "(declare printf [_ (ptr (const char)), ...] int)"
    );
}

#[test]
fn typedef_names_settle_the_three_ambiguities() {
    assert_eq!(
        lisp(&[], "typedef int T; void f(void) { T * x; }"),
        "(deftype T int)\n(defn f [] void (begin\n(local x (ptr T))))"
    );
    assert_eq!(
        lisp(&[], "int T, x; void f(void) { T * x; }"),
        "(def T int)\n(def x int)\n(defn f [] void (begin\n(mul T x)))"
    );
    assert_eq!(
        lisp(&[], "typedef int T; int y = (T)1;"),
        "(deftype T int)\n(def y int (cast T (the int 1)))"
    );
    let r = cc(&[], "int T; int y = (T)1;");
    assert_eq!(r.codes(), ["X006"], "{}", r.stderr);
    assert_eq!(
        lisp(
            &[],
            "typedef int T; void f(void) { { int T; T * 2; } T * p; }"
        ),
        "(deftype T int)\n(defn f [] void (begin\n(begin\n(local T int)\n(mul T (the int 2)))\n(local p (ptr T))))"
    );
}

#[test]
fn a_syntax_error_is_x006_with_its_place() {
    let r = cc(&[], "int x = ;\n");
    assert_eq!(r.status, 1);
    assert_eq!(r.codes(), ["X006"]);
    assert!(r.stderr.contains("<stdin>:1:9"), "{}", r.stderr);
    let r = cc(&[], "int f( {\n");
    assert_eq!(r.codes(), ["X006"]);
    let r = cc(&[], "x y;\n");
    assert_eq!(r.codes(), ["X006"]);
    assert!(r.stderr.contains("unknown type name `x`"), "{}", r.stderr);
}

#[test]
fn another_language_is_x005() {
    let r = cc(&[], "class C { };\n");
    assert_eq!(r.codes(), ["X005"], "{}", r.stderr);
}

#[test]
fn the_keyword_table_is_sorted() {
    let t = &cap_lang_cc::lex::keyword::TABLE;
    let mut i = 1;
    while i < t.len() {
        assert!(t[i - 1].0 < t[i].0, "{:?}", String::from_utf8_lossy(t[i].0));
        i += 1;
    }
}

#[test]
fn gnu_extensions() {
    let cases = [
        (
            "int x = ({ int y = 1; y; });",
            "(def x int (begin\n(local y int (the int 1))\ny))",
        ),
        (
            "int a; typeof(a) b; __typeof__(int *) c;",
            "(def a int)\n(def b (typeof a))\n(def c (ptr int))",
        ),
        (
            "void f(void) { __auto_type x = 1; }",
            "(defn f [] void (begin\n(local x __auto_type (the int 1))))",
        ),
        (
            "int x __attribute__((unused, aligned(8), section(\".data\")));",
            "(def x {:unused true, :aligned (the int 8), :section \".data\"} int)",
        ),
        (
            "int f(const char *, ...) __attribute__((format(printf, 1, 2)));",
            "(declare f {:format [printf (the int 1) (the int 2)]} [_ (ptr (const char)), ...] int)",
        ),
        (
            "void f(void) { asm goto (\"j %l0\" : : : : out); out: ; }",
            "(defn f [] void (begin\n(asm {:goto true} \"j %l0\" [] [] [] [out])\n(label out (begin))))",
        ),
        ("int x asm(\"real_x\");", "(def x {:asm \"real_x\"} int)"),
        (
            "__extension__ typedef long long ll;",
            "(deftype ll long-long)",
        ),
        (
            "void f(int x) { switch (x) { case 1 ... 3: ; } }",
            "(defn f [x int] void (begin\n(switch x (begin\n(case-range (the int 1) (the int 3) (begin))))))",
        ),
        (
            "int a[4] = { [0 ... 3] = 1 };",
            "(def a (array int (the int 4)) [(designate [(at (the int 0) (the int 3))] (the int 1))])",
        ),
        (
            "void f(void) { __label__ l; void *p = &&l; goto *p; l: ; }",
            "(defn f [] void (begin\n(local-label l)\n(local p (ptr void) (label-address l))\n(goto-indirect p)\n(label l (begin))))",
        ),
        (
            "int a, b; int c = a ?: b;",
            "(def a int)\n(def b int)\n(def c int (elvis a b))",
        ),
        ("unsigned __int128 x;", "(def x unsigned-__int128)"),
        (
            "struct s { int a[2]; }; int o = __builtin_offsetof(struct s, a[1]);",
            "(record struct.s [a (array int (the int 2))])\n(def o int (offsetof struct.s a (at (the int 1))))",
        ),
        (
            "int t = __builtin_types_compatible_p(int, long);",
            "(def t int (types-compatible? int long))",
        ),
        (
            "void f(__builtin_va_list ap) { int x = __builtin_va_arg(ap, int); }",
            "(defn f [ap __builtin_va_list] void (begin\n(local x int (va-arg ap int))))",
        ),
        (
            "int g = _Generic(1, int: 2, default: 3);",
            "(def g int (generic (the int 1) [int (the int 2)] [:default (the int 3)]))",
        ),
    ];
    for (source, expected) in cases {
        assert_eq!(lisp(&[], source), expected, "{source}");
    }
}

#[test]
fn every_operator_has_its_form() {
    let binary = [
        ("*", "mul"),
        ("/", "div"),
        ("%", "rem"),
        ("+", "add"),
        ("-", "sub"),
        ("<<", "shl"),
        (">>", "shr"),
        ("<", "lt"),
        (">", "gt"),
        ("<=", "le"),
        (">=", "ge"),
        ("==", "eq"),
        ("!=", "ne"),
        ("&", "and"),
        ("^", "xor"),
        ("|", "or"),
        ("&&", "and-then"),
        ("||", "or-else"),
    ];
    for (op, form) in binary {
        assert_eq!(
            lisp(&[], &format!("int a, b, c = a {op} b;")),
            format!("(def a int)\n(def b int)\n(def c int ({form} a b))"),
            "{op}"
        );
    }
    let assign = [
        ("*=", "mul"),
        ("/=", "div"),
        ("%=", "rem"),
        ("+=", "add"),
        ("-=", "sub"),
        ("<<=", "shl"),
        (">>=", "shr"),
        ("&=", "and"),
        ("^=", "xor"),
        ("|=", "or"),
    ];
    for (op, form) in assign {
        assert_eq!(
            lisp(&[], &format!("void f(int a) {{ a {op} 1; }}")),
            format!("(defn f [a int] void (begin\n(set-op! {form} a (the int 1))))"),
            "{op}"
        );
    }
    let unary = [
        ("-", "(neg a)"),
        ("+", "(pos a)"),
        ("~", "(not a)"),
        ("!", "(eq a (the int 0))"),
        ("*", "(deref a)"),
        ("&", "(addr-of a)"),
        ("++", "(pre-inc a)"),
        ("--", "(pre-dec a)"),
    ];
    for (op, form) in unary {
        assert_eq!(
            lisp(&[], &format!("void f(int *a) {{ {op}a; }}")),
            format!("(defn f [a (ptr int)] void (begin\n{form}))"),
            "{op}"
        );
    }
}
