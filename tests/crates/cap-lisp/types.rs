// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};

fn module(text: &str) -> String {
    format!("(ns m)\n{text}\n")
}

const FLAVOURS: [&[&str]; 4] = [
    &["--target", "rv64imac-softcaps"],
    &["--target", "rv64imacy"],
    &["--target", "rv32emc_xcheriot"],
    &["--target", "rv64imac"],
];

fn check(flags: &[&str], source: &str) -> crate::Run {
    let mut args = vec!["check"];
    args.extend_from_slice(flags);
    cap_lisp(&args, source)
}

#[test]
fn every_golden_layout_matches() {
    let dir = root().join("tests/crates/cap-lisp/data/layout");
    let mut count = 0;
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    names.sort();
    for path in names {
        if path.extension().and_then(|e| e.to_str()) != Some("lisp") {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        let flags: Vec<&str> = source
            .lines()
            .next()
            .unwrap()
            .trim_start_matches(";; ")
            .split_whitespace()
            .collect();
        let r = check(&flags, &source);
        assert_eq!(r.status, 0, "{}: {}", path.display(), r.stderr);
        crate::bless(&path.with_extension("checked"), &r.stdout);
        let expected = std::fs::read_to_string(path.with_extension("checked")).unwrap();
        assert_eq!(
            r.stdout,
            expected,
            "{} differs from its .checked golden",
            path.display()
        );
        count += 1;
    }
    assert_eq!(count, 8);
}

#[test]
fn there_is_no_int_or_long() {
    for word in ["int", "long"] {
        let r = check(&[], &module(&format!("(defn f [x {word}] unit unit)")));
        assert_eq!(r.codes(), vec!["E004"], "{}", r.stderr);
        assert!(
            r.stderr.contains("is not a Cap type; use a fixed width"),
            "{}",
            r.stderr
        );
    }
    let r = check(
        &[],
        &module("(declare f [x i32] widget)\n(deftype t (frob u8))"),
    );
    assert_eq!(r.codes(), vec!["E004", "E004"], "{}", r.stderr);
}

#[test]
fn a_capability_field_at_offset_1_of_a_packed_record_is_rejected() {
    let source = module("(record r {:repr :c, :packed 1} [tag u8, c (cap u8)])");
    let r = check(FLAVOURS[3], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    for flags in &FLAVOURS[..3] {
        let r = check(flags, &source);
        assert_eq!(r.codes(), vec!["E006"], "{flags:?}: {}", r.stderr);
        assert!(
            r.stderr.contains("holds a capability but is at offset 1"),
            "{}",
            r.stderr
        );
    }
    for (flags, offset) in FLAVOURS.iter().zip([16, 16, 8, 8]) {
        let r = check(flags, &module("(record r {:repr :c} [tag u8, c (cap u8)])"));
        assert_eq!(r.status, 0, "{}", r.stderr);
        assert!(
            r.stdout
                .contains(&format!("c (cap u8) {{:offset {offset}}}")),
            "{flags:?}: {}",
            r.stdout
        );
    }
}

#[test]
fn layouts_that_cannot_be_are_e006() {
    for (source, what) in [
        ("(record r [s r])", "holds the record itself"),
        (
            "(record r [x u8 {:bits 9}])",
            "at most the width of its type",
        ),
        ("(record r [x f32 {:bits 3}])", "only an integer field"),
        ("(record r [c uintcap {:bits 3}])", "may not be a bit-field"),
        ("(record r {:align 3} [x u8])", "power of two"),
        ("(record u8 [x u8])", "is a built-in type"),
        ("(record r [o (opaque thing)])", "unknown size"),
        ("(record r {:packed 2} [a u8, b (own u8)])", "capability"),
    ] {
        let r = check(FLAVOURS[0], &module(source));
        assert_eq!(r.codes(), vec!["E006"], "{source}: {}", r.stderr);
        assert!(r.stderr.contains(what), "{source}: {}", r.stderr);
    }
    let r = check(&[], &module("(record node [v u32, next (ptr node)])"));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn values_must_have_the_type_expected() {
    let decls = "(declare g [a u8, b bool] u16)\n";
    for (body, what) in [
        ("(def ^:const c u8 256)", "does not fit u8"),
        ("(def ^:const c i8 -129)", "does not fit i8"),
        (
            "(def ^:const c bool 1)",
            "expected bool, found an integer number",
        ),
        ("(defn f [x u32] unit (g x true))", "expected u8, found u32"),
        (
            "(defn f [] unit (g 1))",
            "`g` takes 2 arguments; this call passes 1",
        ),
        (
            "(defn f [x u8] unit (if x unit unit))",
            "expected bool, found u8",
        ),
        ("(defn f [x u8] u32 (return x))", "expected u32, found u8"),
        (
            "(defn f [x u8, y u16] unit (set! x y))",
            "expected u8, found u16",
        ),
        (
            "(defn f [x u8, y u16] u8 (add.wrap x y))",
            "expected u8, found u16",
        ),
        ("(defn f [x u8] u16 (the u16 x))", "expected u16, found u8"),
        ("(defn f [b bool] bool (lt b b))", "needs numbers, not bool"),
        (
            "(defn f [x u8] u16 (let [y (the u16 x)] y))",
            "expected u16, found u8",
        ),
    ] {
        let r = check(&[], &module(&format!("{decls}{body}")));
        let codes = r.codes();
        assert!(
            !codes.is_empty() && codes.iter().all(|c| c == "E005"),
            "{body}: {}",
            r.stderr
        );
        assert!(r.stderr.contains(what), "{body}: {}", r.stderr);
    }
    let good = "(defn f [x u8, y u16] u16 (let [z (add.wrap (cast u16 x) y), w (the u16 7)] (if (lt z w) (g 1 true) (add.wrap z 1))))";
    let r = check(&[], &module(&format!("{decls}{good}")));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn checked_output_has_every_let_type_written() {
    let source = "(record p {:repr :c} [x i32, y i32])\n(declare build [] p)\n(defn f [a (array u8 4)] i32 (let [v (build), b (index a 0), s (field v y)] (let [^:mut t (add.wrap s 1)] t)))";
    let r = check(&[], &module(source));
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(r.stdout.contains("(let [v (the p (build)) b (the u8 (index a 0)) s (the i32 (field v y))] (let [^:mut t (the i32 (add.wrap s 1))] t))"), "{}", r.stdout);
    let r = check(&[], &module("(defn f [] unit (let [n 3] unit))"));
    assert_eq!(r.codes(), vec!["E004"]);
    assert!(r.stderr.contains("(the TYPE value)"), "{}", r.stderr);
    let r = check(
        &[],
        &module("(record p [x i32])\n(defn f [v p] i32 (field v z))"),
    );
    assert_eq!(r.codes(), vec!["E005"]);
}

#[test]
fn a_number_on_the_left_must_fit_the_other_operand() {
    for body in ["(add.wrap 300 x)", "(eq 1 true)", "(lt -1 x)"] {
        let r = check(
            &[],
            &module(&format!("(defn f [x u8] unit (begin {body} unit))")),
        );
        assert_eq!(r.codes(), vec!["E005"], "{body}: {}", r.stderr);
    }
    let r = check(&[], &module("(defn f [x u8] u8 (add.wrap 255 x))"));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn more_than_64_parameters_is_r010() {
    let params: String = (0..65).map(|i| format!(" p{i} u8,")).collect();
    let r = check(&[], &module(&format!("(declare f [{params}] unit)")));
    assert_eq!(r.codes(), vec!["R010"], "{}", r.stderr);
}

#[test]
fn a_typed_literal_is_the_t_n() {
    let r = check(
        &[],
        &module(
            "(defn h [] u32 (let [x #u32 7] (add.wrap x #u32 1)))\n(defn d [] f64 (let [v #f64 2.5] v))",
        ),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("(let [x #u32 7] (add.wrap x #u32 1))"),
        "{}",
        r.stdout
    );
    let r = check(&[], &module("(defn g [] u8 #u8 300)"));
    assert_eq!(r.codes(), vec!["E005"]);
    assert!(r.stderr.contains("does not fit u8"), "{}", r.stderr);
    let r = check(&[], &module("(defn j [x u32] u32 (add.wrap x #u8 1))"));
    assert_eq!(r.codes(), vec!["E005"]);
    assert!(r.stderr.contains("expected u32, found u8"), "{}", r.stderr);
}

#[test]
fn an_array_length_is_a_constant_expression_evaluated_in_place() {
    let with = |length: &str, seen: &str| {
        check(
            &[],
            &format!(
                "(ns al {{:edition 2024}})\n\
                 (def ^:const N usize 128)\n\
                 (def ^:const W u64 260)\n\
                 (record R [a (array u64 {length})])\n\
                 (defn f [r (lease read R)] u64 (index (the (array u64 {seen}) (field r a)) 0))\n"
            ),
        )
    };
    for length in [
        "(div.trap N 64)",
        "(div N 64)",
        "(rem.trap 130 N)",
        "(shr N 6)",
        "(cast usize (div.trap W 130))",
        "(add.wrap (div.trap N 128) (rem.trap N 127))",
    ] {
        let r = with(length, "2");
        assert_eq!(r.status, 0, "{length}: {}", r.stderr);
        assert_eq!(with(length, "3").codes(), ["E005"], "{length}");
    }
    for length in [
        "(div.trap N 0)",
        "(cast u8 W)",
        "(shr N 64)",
        "(div.trap N x)",
    ] {
        let r = with(length, "2");
        assert_ne!(r.status, 0, "{length}");
        assert_eq!(r.codes()[0], "E004", "{length}: {}", r.stderr);
    }
}

#[test]
fn an_imported_constant_cast_is_a_length_through_an_interface_importing_it_last() {
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("lazy-constants");
    std::fs::create_dir_all(&dir).unwrap();
    let k = dir.join("k.cpi");
    let m = dir.join("mNB.cpi");
    std::fs::write(
        &k,
        "(ns k {:edition 2024})\n\
         (def ^:const NAME u64 260)\n\
         (def ^:const NB usize (cast usize NAME))\n",
    )
    .unwrap();
    std::fs::write(
        &m,
        "(ns mNB {:edition 2024})\n\
         (record L [s (array u8 NB)])\n\
         (import k [NB])\n",
    )
    .unwrap();
    let run = |seen: &str| {
        cap_lisp(
            &[
                "check",
                "--interface",
                m.to_str().unwrap(),
                "--interface",
                k.to_str().unwrap(),
            ],
            &format!(
                "(ns uNB {{:edition 2024}})\n\
                 (import mNB [L])\n\
                 (defn f [r (lease read L)] u8 (index (the (array u8 {seen}) (field r s)) 0))\n"
            ),
        )
    };
    let r = run("260");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(run("259").codes(), ["E005"]);
}

#[test]
fn a_field_or_case_named_twice_is_e002() {
    for (form, name) in [
        ("(record R [a u8, b u32, a u64])", "a"),
        ("(record R [a u8 {:bits 2}, b u8, a u8 {:bits 3}])", "a"),
        ("(union U [a u8, a u32])", "a"),
        ("(enum E u8 [A 1, B 2, A 3])", "A"),
        ("(variant V [A [x u8], B [], A [y u32]])", "A"),
        ("(variant V [A [x u8, y u8, x u32]])", "x"),
    ] {
        let r = check(&[], &module(form));
        assert_eq!(r.codes(), ["E002"], "{form}: {}", r.stderr);
        assert!(
            r.stderr.contains(&format!("`{name}` is named twice")),
            "{form}: {}",
            r.stderr
        );
    }
    let r = check(
        &[],
        &module(
            "(record R [a u8, b u32])\n(record S [a u8])\n(enum E u8 [a 1, b 2])\n\
             (variant V [A [A u8, a u8], B [a u32]])",
        ),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn complete_language_types_check_cleanly() {
    let src = "(record Foo [x i32])\n\
               (declare-type Fwd)\n\
               (defn f [\
                 a f16, b bf16, c f128, d (complex f64), e char16, g nullptr-t,\
                 h (jmp-buf), j (va-list), k (member-ptr Foo i32), l (rref i32),\
                 m (dyn Display), n (coro-handle Foo), o (own Foo {:destructor drop_foo})\
               ] unit unit)";
    let r = check(&[], &module(src));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn clojure_syntax_module_checks_and_lowers_cleanly() {
    let src = "\
(ns clj_demo)
(def ^:const MASK u64 0xff)
(def ^:const MAX64 u64 #u64 18446744073709551615N)
(def ^:const BITS u32 2r1010)
(def ^:const OCT u32 8r17)
#_(defn skipped-fn [] u32 999)
(defn use-literals [x u32] i32
  (let [a #u32 0,
        b #i32 -5,
        c #u64 18446744073709551615N,
        d #f64 2.5,
        ch (the u8 \\a),
        nl (the u8 \\newline),
        msg \"hi\\u000a\\u001b\"]
    (let [sum (add.wrap (add.wrap x a) (add.wrap BITS OCT))]
      (if (eq c MAX64)
        (add.wrap b (cast i32 (add.wrap sum (cast u32 (add.wrap ch nl)))))
        (cast i32 d)))))
";
    let chk = check(&["--target", "rv64imafd"], src);
    assert_eq!(chk.status, 0, "check failed:\n{}", chk.stderr);
    assert!(
        chk.stdout
            .contains("(let [a #u32 0 b #i32 -5 c #u64 18446744073709551615N d #f64 2.5"),
        "checked output should keep typed tagged literals without extra (the ...):\n{}",
        chk.stdout
    );
    let low = cap_lisp(&["--target", "rv64imafd"], src);
    assert_eq!(low.status, 0, "lower failed:\n{}", low.stderr);
    assert!(low.stdout.contains("use-literals"), "{}", low.stdout);

    let bad_range = check(&[], &module("(defn g [] u8 #u8 300)"));
    assert_eq!(bad_range.codes(), vec!["E005"]);
    assert!(
        bad_range.stderr.contains("does not fit u8"),
        "{}",
        bad_range.stderr
    );
    let bad_ty = check(&[], &module("(defn j [x u32] u32 (add.wrap x #u8 1))"));
    assert_eq!(bad_ty.codes(), vec!["E005"]);
    assert!(
        bad_ty.stderr.contains("expected u32, found u8"),
        "{}",
        bad_ty.stderr
    );
}
