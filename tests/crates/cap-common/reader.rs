// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;

use crate::lisp::{error, forms, read, read_with};

fn one(input: &str) -> String {
    let f = forms(input.as_bytes());
    assert_eq!(f.len(), 1, "{input:?} gave {f:?}");
    f[0].clone()
}

#[test]
fn nested_list() {
    assert_eq!(
        one("(a (b \"c\") (byte-array [1 2]))"),
        "(a (b str:\"c\") u8:[1, 2])"
    );
}

#[test]
fn quote_forms() {
    assert_eq!(one("'x"), "(quote x)");
    assert_eq!(one("`x"), "(quasiquote x)");
    assert_eq!(one("~x"), "(unquote x)");
    assert_eq!(one("~@x"), "(unquote-splicing x)");
    assert_eq!(one("' x"), "(quote x)");
    assert_eq!(one("'#_y x"), "(quote x)");
    assert_eq!(one("'(a ~b)"), "(quote (a (unquote b)))");
    assert_eq!(one(",x"), "x");
}

#[test]
fn files_of_several_forms() {
    assert_eq!(forms(b"a b\n(c)"), vec!["a", "b", "(c)"]);
    assert!(forms(b"").is_empty());
    assert!(forms(b"  ; only a comment\n").is_empty());
}

#[test]
fn space_and_comments() {
    assert_eq!(one("(a #_ (b c) d)"), "(a d)");
    assert_eq!(one("(a #_#_b c d)"), "(a d)");
    assert_eq!(one("(a ; comment\n\tb\r\n)"), "(a b)");
    assert_eq!(one("(#_(byte-array [1]) a)"), "(a)");
    assert_eq!(one("(a #_\"s\" b)"), "(a b)");
}

#[test]
fn strings() {
    assert_eq!(one("\"\\x41;\""), "str:\"A\"");
    assert_eq!(
        one("\"\\a\\b\\t\\n\\r\\\"\\\\\""),
        "str:\"\\u{7}\\u{8}\\t\\n\\r\\\"\\\\\""
    );
    assert_eq!(one("\"\\x3bb;\""), "str:\"\u{03bb}\"");
    assert_eq!(one("\"line\nbreak\""), "str:\"line\\nbreak\"");
    assert_eq!(one("\"h\u{00e9}llo\""), "str:\"h\u{00e9}llo\"");
    assert_eq!(error(b"\"\\q\""), "R005");
    assert_eq!(error(b"\"\\x;\""), "R005");
    assert_eq!(error(b"\"\\xd800;\""), "R005");
    assert_eq!(error(b"\"\\x110000;\""), "R005");
    assert_eq!(error(b"\"\\xg;\""), "R005");
    assert_eq!(error(b"\"a\\\n b\""), "R005");
}

#[test]
fn byte_arrays() {
    assert_eq!(one("(byte-array [])"), "u8:[]");
    assert_eq!(
        one("(byte-array [0 255 0xff 2r1 ; c\n 7])"),
        "u8:[0, 255, 255, 1, 7]"
    );
    assert_eq!(one("(byte-array [1, 2,3])"), "u8:[1, 2, 3]");
    assert_eq!(error(b"(byte-array [256])"), "R012");
    assert_eq!(error(b"(byte-array [-1])"), "R012");
    assert_eq!(error(b"(byte-array [a])"), "R006");
    assert_eq!(error(b"(byte-array [1.5])"), "R006");
    assert_eq!(error(b"(byte-array [(1)])"), "R006");
    assert_eq!(error(b"(byte-array [1"), "R002");
    assert_eq!(error(b"(byte-array 1 2)"), "R006");
    assert_eq!(error(b"(byte-array (1 2))"), "R006");
    assert_eq!(error(b"(byte-array [1] 2)"), "R006");
    assert_eq!(error(b"(byte-array)"), "R006");
    assert_eq!(one("(byte a)"), "(byte a)");
    assert_eq!(one("(b)"), "(b)");
    assert_eq!(one("(byte-arrays [1])"), "(byte-arrays (int:1))");
    assert_eq!(error(b"#u8(1 2)"), "R007");
    assert_eq!(error(b"#u8()"), "R007");
    assert_eq!(error(b"#u(1)"), "R007");
    assert_eq!(error(b"#u16(1)"), "R007");
    assert_eq!(error(b"#unless"), "R007");
}

#[test]
fn old_booleans_are_refused() {
    for t in ["#t", "#f", "#true", "#false", "(a #t)"] {
        assert_eq!(error(t.as_bytes()), "R007", "{t}");
    }
    assert_eq!(one("(a true false)"), "(a true false)");
}

#[test]
fn metadata() {
    assert_eq!(one("^:const x"), "(meta :const x)");
    assert_eq!(one("^{:mut true} x"), "(meta (:mut true) x)");
    assert_eq!(
        one("(def ^:const N u32 1)"),
        "(def (meta :const N) u32 int:1)"
    );
    assert_eq!(error(b"^"), "R009");
    assert_eq!(error(b"^:const"), "R009");
    assert_eq!(error(b"(a ^:const)"), "R009");
}

#[test]
fn auto_gensym_names_are_symbols() {
    assert_eq!(one("x#"), "x#");
    assert_eq!(one("(g [x# 1] x#)"), "(g (x# int:1) x#)");
}

#[test]
fn numbers() {
    assert_eq!(one("42"), "int:42");
    assert_eq!(one("-7"), "int:-7");
    assert_eq!(one("+7"), "int:7");
    assert_eq!(one("-0"), "int:0");
    assert_eq!(one("0x1f"), "int:31");
    assert_eq!(one("0xFF"), "int:255");
    assert_eq!(one("-2r101"), "int:-5");
    assert_eq!(one("8r17"), "int:15");
    assert_eq!(one("10"), "int:10");
    assert_eq!(one("1.5"), "dec:1.5");
    assert_eq!(one("1."), "dec:1.");
    assert_eq!(one("-2.5e-3"), "dec:-2.5e-3");
    assert_eq!(one("1e10"), "dec:1e10");
    assert_eq!(
        one("340282366920938463463374607431768211455"),
        "int:340282366920938463463374607431768211455"
    );
    assert_eq!(error(b"340282366920938463463374607431768211456"), "R010");
}

#[test]
fn bad_tokens() {
    for t in [
        "42u9", "1.5u8", "1+", "1E5", "1e", "1.5.2", "#x", "#xg", "#b2", "#e1", "#i1", "#X1f",
        "#B1", "@x", "|a|", "1/2", "1+2i",
    ] {
        assert_eq!(error(t.as_bytes()), "R006", "{t}");
    }
}

#[test]
fn r7rs_numbers_are_not_symbols() {
    for t in [
        ".5",
        "+.5",
        "-.5",
        "+inf.0",
        "-inf.0",
        "+nan.0",
        "-nan.0",
        "+i",
        "-i",
        "+I",
        "+INF.0",
        "+inf.0i",
        "-nan.0-2i",
        "+inf.0@1",
    ] {
        assert_eq!(error(t.as_bytes()), "R006", "{t}");
    }
}

#[test]
fn booleans_and_characters() {
    assert_eq!(one("true"), "true");
    assert_eq!(one("false"), "false");
    assert_eq!(one("\\("), "char:40");
    assert_eq!(one("\\a"), "char:97");
    assert_eq!(one("\\x"), "char:120");
    assert_eq!(one("\\u0041"), "char:65");
    assert_eq!(one("\\space"), "char:32");
    assert_eq!(one("\\newline"), "char:10");
    assert_eq!(one("\\tab"), "char:9");
    assert_eq!(one("\\u0000"), "char:0");
    assert_eq!(one("\\ "), "char:32");
    assert_eq!(one("(\\) a)"), "(char:41 a)");
    assert_eq!(error(b"\\alarm"), "R006");
    assert_eq!(error(b"\\ud800"), "R006");
    assert_eq!(error("\\\u{00e9}".as_bytes()), "R011");
    assert_eq!(error(b"\\"), "R006");
    assert_eq!(error(b"#tru"), "R007");
}

#[test]
fn legacy_r7rs_forms_are_rejected() {
    for bad in [
        "#b101", "#b-101", "#o17", "#d10", "#x1f", "#xFF", "10u32", "-3i8", "255u8", "2.5f64",
        "1.5f16", "2.25bf16", "3.14f128",
    ] {
        assert_eq!(error(bad.as_bytes()), "R006", "{bad}");
    }
    for bad in [
        "#| block |#",
        "#| open",
        "#;(skip)",
        "#;a",
        "#\\a",
        "#\\space",
        "#\\x41",
    ] {
        assert_eq!(error(bad.as_bytes()), "R007", "{bad}");
    }
}

#[test]
fn symbols() {
    for t in [
        "+",
        "-",
        "...",
        "->x",
        "a.b",
        "x@y",
        "!$%&*/:<=>?^_~",
        "+a",
        "-@",
        "+.a",
        "..",
        ".a",
        "a1",
        "<=?",
    ] {
        assert_eq!(one(t), t, "{t}");
    }
    assert_eq!(one(":from"), ":from");
    assert_eq!(forms(b"Add add"), vec!["Add", "add"]);
}

#[test]
fn excluded_features() {
    assert_eq!(error(b"(a . b)"), "R008");
    assert_eq!(error(b"."), "R008");
    assert_eq!(error(b"#(1 2)"), "R007");
    assert_eq!(error(b"#0=(a)"), "R007");
    assert_eq!(error(b"#!fold-case"), "R007");
    assert_eq!(error(b"|quoted symbol|"), "R006");
}

#[test]
fn every_error_code() {
    let cases: [(&[u8], &str, bool); 12] = [
        (b")", "R001", false),
        (b"(a b", "R002", true),
        (b"\"abc", "R003", true),
        (b"\"\\q\"", "R005", false),
        (b"42u9", "R006", false),
        (b"#(1)", "R007", false),
        (b"(a . b)", "R008", false),
        (b"(a ')", "R009", false),
        (b"(byte-array [300])", "R012", false),
        (b"(a\0)", "R011", false),
        (b"(byte-array [-5])", "R012", false),
        (b"[a)", "R013", false),
    ];
    for (input, code, incomplete) in cases {
        let o = read(input);
        assert!(!o.errors.is_empty(), "{input:?}");
        assert_eq!(o.errors[0].0, code, "{input:?}");
        assert_eq!(o.errors[0].3, incomplete, "{input:?}");
    }
    assert_eq!(error(b"#_"), "R009");
    assert_eq!(error(b"(#_)"), "R009");
    assert_eq!(error(b"'"), "R009");
}

#[test]
fn bad_encoding() {
    assert_eq!(error(b"ab\xC3cd"), "R011");
    assert_eq!(error(b"\xEF\xBB\xBF(a)"), "R011");
    assert_eq!(error(b"\"\xC3\""), "R011");
    assert_eq!(error(b"\"\xC0\x80\""), "R011");
    assert_eq!(error(b"\"\xED\xA0\x80\""), "R011");
    assert_eq!(error(b"\"\xF4\x90\x80\x80\""), "R011");
    assert_eq!(error(b"; \xFF\n"), "R011");
    assert!(forms("; \u{00fc}n\u{00ef}code \u{2713}\na".as_bytes()) == vec!["a"]);
}

#[test]
fn recovery_reports_later_errors() {
    let o = read(b"(a . b)\n(good)\n(\"\\q\")\n(also good)\n");
    let codes: Vec<&str> = o.errors.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(codes, vec!["R008", "R005"]);
    assert_eq!(o.forms, vec!["(good)", "(also good)"]);
    assert_eq!((o.errors[0].1, o.errors[1].1), (1, 3));
}

#[test]
fn token_limit() {
    for (n, ok) in [(1023, true), (1024, true), (1025, false)] {
        let o = read("a".repeat(n).as_bytes());
        assert_eq!(o.errors.is_empty(), ok, "{n}");
        if !ok {
            assert_eq!(o.errors[0].0, "R010");
        }
    }
}

#[test]
fn string_limit() {
    let limit = Limits::new().string as usize;
    for (n, ok) in [(limit - 1, true), (limit, true), (limit + 1, false)] {
        let input = format!("\"{}\"", "s".repeat(n));
        let o = read(input.as_bytes());
        assert_eq!(o.errors.is_empty(), ok, "{n}");
        if !ok {
            assert_eq!(o.errors[0].0, "R010");
        }
    }
}

#[test]
fn nesting_limit() {
    let limit = Limits::new().nesting as usize;
    for (n, ok) in [(limit - 1, true), (limit, true), (limit + 1, false)] {
        let input = format!("{}{}", "(".repeat(n), ")".repeat(n));
        let o = read(input.as_bytes());
        assert_eq!(o.errors.is_empty(), ok, "{n}");
        if !ok {
            assert_eq!(o.errors[0].0, "R010");
        }
    }
    let mut limits = Limits::new();
    limits.nesting = 3;
    assert!(read_with(b"''x", limits).errors.is_empty());
    assert!(read_with(b"(''x)", limits).errors.is_empty());
    assert_eq!(read_with(b"((''x))", limits).errors[0].0, "R010");
}

#[test]
fn node_limit() {
    let mut limits = Limits::new();
    limits.nodes = 10;
    for (n, ok) in [(8, true), (9, true), (10, false)] {
        let input = format!("({})", vec!["a"; n].join(" "));
        let o = read_with(input.as_bytes(), limits);
        assert_eq!(o.errors.is_empty(), ok, "{n}");
        if !ok {
            assert_eq!(o.errors[0].0, "R010");
        }
    }
    let o = read_with(
        b"(a b c d e f g h i) (a b c d e f g h i) (#_(1 2 3 4 5 6 7 8 9) a)",
        limits,
    );
    assert!(o.errors.is_empty());
}

#[test]
fn limits_defaults_and_minimums() {
    let d = Limits::new();
    let m = Limits::minimum();
    assert_eq!(
        (d.token, d.string, d.nesting, d.nodes, d.expansion),
        (1024, 1 << 20, 1024, 16_777_216, 128)
    );
    assert_eq!(
        (m.token, m.string, m.nesting, m.nodes, m.expansion),
        (1024, 65_536, 256, 1_048_576, 128)
    );
}

#[test]
fn ids_are_pre_order_across_the_file() {
    let o = read(b"(a (b c) d) 'e (f #_(skipped x) g)");
    assert_eq!(
        o.ids,
        vec![vec![0, 1, 2, 3, 4, 5], vec![6, 7, 8], vec![9, 10, 11]]
    );
}

#[test]
fn positions() {
    let o = read(b"\n  (a\n   b)");
    assert!(o.errors.is_empty());
    let o = read(b"(a\n  \"x");
    assert_eq!((o.errors[0].1, o.errors[0].2), (2, 5));
}

#[test]
fn trivia_records() {
    let o = read(b"; c\n(a #_x c) ");
    let kinds: Vec<(&str, u64, u64)> = o.trivia.iter().map(|t| (t.0.as_str(), t.1, t.2)).collect();
    assert_eq!(
        kinds,
        vec![
            ("line", 0, 3),
            ("space", 3, 1),
            ("space", 6, 1),
            ("skip", 7, 3),
            ("space", 10, 1),
            ("space", 13, 1),
        ]
    );
}

#[test]
fn unedited_round_trip_corners() {
    for input in [
        "",
        "; only\n",
        "  (a)  ",
        "(a)",
        "(a)\n",
        "(a)\r\n(b)\r\n",
        "; x\n(a ; c\n b) ; tail",
        "'x `(a ~b ~@c) (byte-array [ 1 2 ]) ^:k x \"s\\x41;\" \\( true 1.5",
        "[a, b] {:k #u32 1 :j #i8 -3} (f #f64 2.5)",
    ] {
        let o = read(input.as_bytes());
        assert!(o.errors.is_empty(), "{input:?}");
        assert_eq!(String::from_utf8(o.source).unwrap(), input);
    }
}

#[test]
fn printed_trees_read_back_the_same() {
    let input = "(a (b \"c\\n\\x7f;\" (byte-array [1 2])) 'x `(y ~z ~@w) \\( \\space 0x1f -2 1.5e3 true [p, q] {:k #u8 7})";
    let o = read(input.as_bytes());
    assert!(o.errors.is_empty());
    let again = read(&o.printed);
    assert!(again.errors.is_empty());
    assert_eq!(again.forms, o.forms);
}

fn data(folder: &str) -> Vec<std::path::PathBuf> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crates/cap-common/data/reader")
        .join(folder);
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "lisp"))
        .collect();
    files.sort();
    files
}

#[test]
fn accept_files_read_as_their_trees() {
    let files = data("accept");
    assert!(files.len() >= 15);
    for path in files {
        let input = std::fs::read(&path).unwrap();
        let expected = std::fs::read_to_string(path.with_extension("tree")).unwrap();
        let o = read(&input);
        assert!(o.errors.is_empty(), "{path:?}: {:?}", o.errors);
        assert_eq!(o.forms.join("\n") + "\n", expected, "{path:?}");
        assert_eq!(o.source, input, "{path:?} round trip");
    }
}

#[test]
fn reject_files_give_their_codes() {
    let files = data("reject");
    let mut codes: Vec<String> = Vec::new();
    for path in &files {
        let name = path.file_name().unwrap().to_str().unwrap();
        let code = &name[..4];
        let o = read(&std::fs::read(path).unwrap());
        assert!(!o.errors.is_empty(), "{name}");
        assert_eq!(o.errors[0].0, code, "{name}");
        codes.push(code.to_string());
    }
    codes.dedup();
    assert_eq!(
        codes.len(),
        11,
        "every active reader code has a reject file"
    );
}

struct Random(u64);

impl Random {
    fn next(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

const ATOMS: [&str; 16] = [
    "a",
    "+",
    "...",
    "->x",
    ":key",
    "42",
    "-7",
    "0x1f",
    "1.5e3",
    "true",
    "false",
    "\\(",
    "\\space",
    "\"s\\n\\x41;\"",
    "\"\u{03bb}\"",
    "(byte-array [1 0xff])",
];
const SPACE: [&str; 6] = [", ", "\n", "\t", "\r\n", " ; c \u{2713}\n", " #_(skip me) "];

fn generate(r: &mut Random, depth: u32, out: &mut String) {
    match r.next(if depth > 4 { 2 } else { 5 }) {
        0 | 1 => out.push_str(ATOMS[r.next(16) as usize]),
        2 => {
            out.push_str(["'", "`", "~", "~@"][r.next(4) as usize]);
            generate(r, depth + 1, out);
        }
        _ => {
            let (open, close) = [('(', ')'), ('[', ']'), ('{', '}')][r.next(3) as usize];
            out.push(open);
            let n = r.next(5);
            let mut i = 0;
            while i < n {
                if i > 0 || r.next(3) == 0 {
                    out.push_str(SPACE[r.next(6) as usize]);
                }
                generate(r, depth + 1, out);
                i += 1;
            }
            out.push(close);
        }
    }
}

pub fn fuzz_input(n: u64) -> String {
    let mut r = Random(0x9E37_79B9_7F4A_7C15 ^ (n.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1));
    let mut text = String::new();
    let forms = 1 + r.next(4);
    let mut f = 0;
    while f < forms {
        text.push_str(SPACE[r.next(6) as usize]);
        generate(&mut r, 0, &mut text);
        f += 1;
    }
    if r.next(2) == 0 {
        text.push('\n');
    }
    text
}

#[test]
fn fuzz_corpus_round_trips() {
    let mut case = 0;
    while case < 300 {
        let text = fuzz_input(case);
        let o = read(text.as_bytes());
        assert!(o.errors.is_empty(), "{text:?}: {:?}", o.errors);
        assert_eq!(String::from_utf8(o.source.clone()).unwrap(), text);
        let again = read(&o.printed);
        assert!(
            again.errors.is_empty(),
            "{:?}",
            String::from_utf8_lossy(&o.printed)
        );
        assert_eq!(again.forms, o.forms, "{text:?}");
        case += 1;
    }
}

#[test]
fn mutated_inputs_never_panic_and_accepted_ones_round_trip() {
    let mut r = Random(12345);
    let seed = "(a (b \"c\\x41;\" (byte-array [1 2])) 'x `(y ~z ~@w) [v, #u8 1] {:k 2} \\( ; l\n #_(s) 1.5 0x1f)\n";
    let mut case = 0;
    while case < 300 {
        let mut bytes = seed.as_bytes().to_vec();
        let edits = 1 + r.next(4);
        let mut e = 0;
        while e < edits {
            let at = r.next(bytes.len() as u64) as usize;
            match r.next(3) {
                0 => {
                    bytes.remove(at);
                }
                1 => bytes.insert(at, b"()\"#;|\\'.@ax0\n\xc3"[r.next(15) as usize]),
                _ => bytes[at] = b"()\"#;|\\'.@ax0\n"[r.next(14) as usize],
            }
            e += 1;
        }
        let o = read(&bytes);
        if o.errors.is_empty() {
            assert_eq!(o.source, bytes);
            let again = read(&o.printed);
            assert!(
                again.errors.is_empty(),
                "{:?}",
                String::from_utf8_lossy(&o.printed)
            );
            assert_eq!(again.forms, o.forms);
        }
        case += 1;
    }
}

#[test]
fn ids_of_abbreviations_and_skipped_data() {
    assert_eq!(read(b"(a 'b #_(c) d)").ids, vec![vec![0, 1, 2, 3, 4, 5]]);
}

#[test]
fn vectors_maps_and_commas_read_as_lists() {
    assert_eq!(one("[a b]"), "(a b)");
    assert_eq!(one("{:k 1, :j 2}"), "(:k int:1 :j int:2)");
    assert_eq!(one("(f [x u32, y u32] {})"), "(f (x u32 y u32) ())");
    assert_eq!(error(b"[a)"), "R013");
    assert_eq!(error(b"(a}"), "R013");
    assert_eq!(error(b"]"), "R001");
    assert_eq!(error(b"{a"), "R002");
    assert_eq!(error(b"[a ~]"), "R009");
}

#[test]
fn typed_numbers_read_as_their_number() {
    assert_eq!(one("#u32 1"), "int:1");
    assert_eq!(one("#i8 -3"), "int:-3");
    assert_eq!(one("#u8 255"), "int:255");
    assert_eq!(one("#f64 2.5"), "dec:#f64 2.5");
    assert_eq!(one("#f32 1"), "int:1");
    assert_eq!(one("rva23u64"), "rva23u64");
    assert_eq!(one("u32"), "u32");
    assert_eq!(
        error(b"#u128 340282366920938463463374607431768211456"),
        "R010"
    );
    for t in ["#u32 2.5", "#i8 1.5", "1u33", "1u32", "#x1fu8"] {
        assert_eq!(error(t.as_bytes()), "R006", "{t}");
    }
}

#[test]
fn new_punctuation_prints_back_exactly() {
    for input in [
        "[a, b] {:k #u32 1 :j #i8 -3} (f #f64 2.5)",
        "(defmacro tw [] [e] `(add.wrap ~e ~@e))",
        "{}",
        "[]",
    ] {
        let o = read(input.as_bytes());
        assert!(o.errors.is_empty(), "{input:?}");
        assert_eq!(String::from_utf8(o.source.clone()).unwrap(), input);
        let printed = String::from_utf8(o.printed.clone()).unwrap();
        let again = read(&o.printed);
        assert!(again.errors.is_empty(), "{printed:?}");
        assert_eq!(again.forms, o.forms, "{printed:?}");
        assert_eq!(
            printed.matches('[').count() + printed.matches('{').count(),
            input.matches('[').count() + input.matches('{').count(),
            "{printed:?}"
        );
    }
}

#[test]
fn extended_float_suffixes_and_complete_type_tables() {
    use cap_common::lisp::forms::{is_built_in_type, is_head, is_type_constructor};
    for input in ["#f16 1.5", "#bf16 2.25", "#f128 3.14"] {
        let o = read(input.as_bytes());
        assert!(o.errors.is_empty(), "{input:?}: {:?}", o.errors);
    }
    for ty in ["f16", "bf16", "f128", "char16", "nullptr-t"] {
        assert!(is_built_in_type(ty.as_bytes()), "{ty}");
    }
    for ctor in [
        "complex",
        "vla",
        "fam",
        "rref",
        "member-ptr",
        "dyn",
        "future",
        "generator",
    ] {
        assert!(is_type_constructor(ctor.as_bytes()), "{ctor}");
    }
    for head in [
        "trait",
        "impl",
        "concept",
        "defmacro-rules",
        "asm-section",
        "try",
        "throw",
        "co-await",
        "async-block",
        "lambda",
        "vla-alloc",
    ] {
        assert!(is_head(head.as_bytes()), "{head}");
    }
}

#[test]
fn clojure_radix_and_bigint_integers() {
    assert_eq!(one("0x0"), "int:0");
    assert_eq!(one("0x1f"), "int:31");
    assert_eq!(one("0XFF"), "int:255");
    assert_eq!(one("-0x10"), "int:-16");
    assert_eq!(one("+0x0aN"), "int:10");
    assert_eq!(one("0xffffffffffffffffN"), "int:18446744073709551615");
    assert_eq!(one("2r101"), "int:5");
    assert_eq!(one("-2r101"), "int:-5");
    assert_eq!(one("2R1111N"), "int:15");
    assert_eq!(one("8r17"), "int:15");
    assert_eq!(one("-8r77N"), "int:-63");
    assert_eq!(one("16r1f"), "int:31");
    assert_eq!(one("-16RFFN"), "int:-255");
    assert_eq!(one("18446744073709551615N"), "int:18446744073709551615");
    assert_eq!(one("-10N"), "int:-10");
    assert_eq!(one("-0N"), "int:0");
    assert_eq!(
        one("340282366920938463463374607431768211455N"),
        "int:340282366920938463463374607431768211455"
    );
    assert_eq!(error(b"340282366920938463463374607431768211456N"), "R010");
    assert_eq!(error(b"0x100000000000000000000000000000000"), "R010");
    assert_eq!(one("N"), "N");
    assert_eq!(one("+N"), "+N");
    assert_eq!(one("-N"), "-N");
    for bad in [
        "0x", "0xN", "0xG", "0x-1", "2r", "2r2", "8r8", "16rG", "0x10u32",
    ] {
        assert_eq!(error(bad.as_bytes()), "R006", "{bad}");
    }
}

#[test]
fn clojure_characters_discard_and_unicode_string_escapes() {
    assert_eq!(one("\\a"), "char:97");
    assert_eq!(one("\\("), "char:40");
    assert_eq!(one("(\\) a)"), "(char:41 a)");
    assert_eq!(one("(\\  a)"), "(char:32 a)");
    assert_eq!(one("(\\; a)"), "(char:59 a)");
    assert_eq!(one("(\\\\ a)"), "(char:92 a)");
    assert_eq!(one("(\\\" a)"), "(char:34 a)");
    assert_eq!(one("\\u"), "char:117");
    assert_eq!(one("\\space"), "char:32");
    assert_eq!(one("\\newline"), "char:10");
    assert_eq!(one("\\tab"), "char:9");
    assert_eq!(one("\\return"), "char:13");
    assert_eq!(one("\\formfeed"), "char:12");
    assert_eq!(one("\\backspace"), "char:8");
    assert_eq!(one("\\u0041"), "char:65");
    assert_eq!(one("\\u0000"), "char:0");
    assert_eq!(one("\\u03bb"), "char:955");
    assert_eq!(error(b"\\"), "R006");
    assert_eq!(error(b"\\alarm"), "R006");
    assert_eq!(error(b"\\u123"), "R006");
    assert_eq!(error(b"\\u12345"), "R006");
    assert_eq!(error(b"\\ud800"), "R006");
    assert_eq!(error(b"\\uDFFF"), "R006");
    assert_eq!(error(b"\\u00zz"), "R006");
    assert_eq!(error("\\\u{00e9}".as_bytes()), "R011");

    assert_eq!(one("(a #_ (b c) d)"), "(a d)");
    assert_eq!(one("(a #_#_b c d)"), "(a d)");
    assert_eq!(one("'#_y x"), "(quote x)");
    assert_eq!(error(b"#_"), "R009");
    assert_eq!(error(b"(#_)"), "R009");

    assert_eq!(
        one("\"\\u001b\\u0041\\u03bb\\f\""),
        "str:\"\\u{1b}A\u{03bb}\\u{c}\""
    );
    assert_eq!(error(b"\"\\u123\""), "R005");
    assert_eq!(error(b"\"\\ud800\""), "R005");
    assert_eq!(error(b"\"\\uDFFF\""), "R005");
    assert_eq!(error(b"\"\\u00zz\""), "R005");
}

#[test]
fn clojure_tagged_typed_numbers_and_old_bytes_guard() {
    use cap_common::lisp::atom::Atom;

    assert_eq!(one("#u8 39"), "int:39");
    assert_eq!(one("#u32 0"), "int:0");
    assert_eq!(one("#i32 -5"), "int:-5");
    assert_eq!(one("#u32 0x10"), "int:16");
    assert_eq!(one("#i32 -2r101"), "int:-5");
    assert_eq!(
        one("#u64 18446744073709551615N"),
        "int:18446744073709551615"
    );
    assert_eq!(
        one("#i128 -170141183460469231731687303715884105728N"),
        "int:-170141183460469231731687303715884105728"
    );
    assert_eq!(one("#f64 2.5"), "dec:#f64 2.5");
    assert_eq!(one("#f32 -1.25e-2"), "dec:#f32 -1.25e-2");
    assert_eq!(one("#bf16 2.25"), "dec:#bf16 2.25");
    assert_eq!(one("#f32 1"), "int:1");

    assert_eq!(Atom::suffix(b"0u32"), Some(&b"u32"[..]));
    assert_eq!(Atom::suffix(b"#u32 0"), Some(&b"u32"[..]));
    assert_eq!(Atom::suffix(b"#f64 2.5"), Some(&b"f64"[..]));
    assert_eq!(Atom::suffix(b"#bf16 2.25"), Some(&b"bf16"[..]));
    assert_eq!(Atom::number_part(b"2.5f64"), b"2.5");
    assert_eq!(Atom::number_part(b"#f64 2.5"), b"2.5");
    assert_eq!(Atom::number_part(b"2.5"), b"2.5");

    assert_eq!(error(b"#u8(1 2)"), "R007");
    assert_eq!(error(b"#u8()"), "R007");
    assert_eq!(error(b"#u16(1)"), "R007");
    assert_eq!(error(b"#u32 2.5"), "R006");
    assert_eq!(error(b"#u32 abc"), "R006");
    assert_eq!(error(b"#u32"), "R009");
    assert_eq!(error(b"(#u32)"), "R009");
    assert_eq!(
        error(b"#u128 340282366920938463463374607431768211456N"),
        "R010"
    );

    let input = "(f #u8 39 #u32 0 #i32 -5 #u64 18446744073709551615N #f64 2.5 0x1f 2r101 \\a \\space \\u001b \"\\u000a\" #_(ignored))";
    let o = read(input.as_bytes());
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(String::from_utf8(o.source).unwrap(), input);
    let again = read(&o.printed);
    assert!(again.errors.is_empty(), "{:?}", again.errors);
    assert_eq!(again.forms, o.forms);
}
