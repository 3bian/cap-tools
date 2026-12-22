// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cap_lisp;
use crate::lower::lower_with;

fn long(stem: char, last: char) -> String {
    format!("{}{last}", stem.to_string().repeat(259))
}

fn body(text: &str, name: &str) -> String {
    let start = format!("(function {name} ");
    let mut out = String::new();
    for line in text.lines().skip_while(|l| !l.starts_with(&start)) {
        out.push_str(line);
        out.push('\n');
        if line.starts_with("(end-function") {
            break;
        }
    }
    assert!(!out.is_empty(), "no function {name}");
    out
}

#[test]
fn names_equal_in_their_first_259_bytes_stay_two_names() {
    let (fa, fb) = (long('f', 'a'), long('f', 'b'));
    let (ga, gb) = (long('G', 'a'), long('G', 'b'));
    let (ta, tb) = (long('T', 'a'), long('T', 'b'));
    let (ra, rb) = (long('r', 'a'), long('r', 'b'));
    let (ca, cb) = (
        format!("{}a", "c".repeat(257)),
        format!("{}b", "c".repeat(257)),
    );
    let source = format!(
        "(ns m)\n\
         (defn {fa} [] u32 1)\n\
         (defn {fb} [] u32 2)\n\
         (def {ga} u32 3)\n\
         (def {gb} u32 4)\n\
         (record R [{ra} u32, {rb} u64])\n\
         (enum E u8 [{ca} 5, {cb} 6])\n\
         (record {ta} [a u8])\n\
         (record {tb} [a u8, b u32])\n\
         (defn t [p (ptr {tb})] u32 (field (deref p) b))\n\
         (defn f [] u32 (add.wrap ({fa}) ({fb})))\n\
         (defn g [] u32 (begin (set! {ga} 7) (set! {gb} 8) (add.wrap {ga} {gb})))\n\
         (defn h [r (ptr R)] u64 (add.wrap (cast u64 (field (deref r) {ra})) (field (deref r) {rb})))\n\
         (defn k [] u8 (add.wrap (cast u8 E.{ca}) (cast u8 E.{cb})))\n"
    );
    let r = lower_with(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let (xa, xb) = (long('x', 'a'), long('x', 'b'));
    let r2 = lower_with(
        &["rv64imac"],
        &format!(
            "(ns m)\n(enum F u8 [{xa} 1, {xb} 2])\n(record S [{xa} u8, {xb} u32])\n\
             (defn s [p (ptr S)] u32 (add.wrap (cast u32 (field (deref p) {xa})) (field (deref p) {xb})))\n"
        ),
    );
    assert_eq!(r2.status, 0, "{}", r2.stderr);
    let s2 = body(&r2.stdout, "s");
    assert!(s2.contains(" 0)") && s2.contains(" 4)"), "{s2}");
    let f = body(&r.stdout, "f");
    assert!(
        f.contains(&format!("(call {fa} ")) && f.contains(&format!("(call {fb} ")),
        "{f}"
    );
    let g = body(&r.stdout, "g");
    assert!(
        g.contains(&format!("(global {ga})")) && g.contains(&format!("(global {gb})")),
        "{g}"
    );
    let h = body(&r.stdout, "h");
    assert!(h.contains(" 0)") && h.contains(" 8)"), "{h}");
    let t = body(&r.stdout, "t");
    assert!(t.contains(" 4)"), "{t}");
    let k = body(&r.stdout, "k");
    assert!(k.contains(" 5)") && k.contains(" 6)"), "{k}");
    let e = cap_lisp(&["emit"], &r.stdout);
    assert_eq!(e.status, 0, "{}", e.stderr);
    for name in [&fa, &fb, &ga, &gb] {
        assert!(e.stdout.contains(&format!("(label {name})")), "{name}");
    }
}

#[test]
fn the_lease_check_keeps_long_globals_apart() {
    let (ga, gb) = (long('G', 'a'), long('G', 'b'));
    let source = format!(
        "(ns m)\n(def {ga} u32 1)\n(def {gb} u32 2)\n\
         (defn g [] u32 (let [p (borrow-mut {ga})] (begin (set! {gb} 3) (set! (deref p) 4) {gb})))\n"
    );
    let r = cap_lisp(&["check"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cap_lisp(
        &["check"],
        &source.replace(&format!("(set! {gb} 3)"), &format!("(set! {ga} 3)")),
    );
    assert!(r.codes().iter().any(|c| c.starts_with('L')), "{}", r.stderr);
}

#[test]
fn imported_names_of_260_bytes_stay_two_names() {
    let (fa, fb) = (long('f', 'a'), long('f', 'b'));
    let (la, lb) = (long('l', 'a'), long('l', 'b'));
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("long-names");
    std::fs::create_dir_all(&dir).unwrap();
    let lib = dir.join("lib.lisp");
    std::fs::write(
        &lib,
        format!("(ns lib)\n(declare {fa} [] u32)\n(declare {fb} [] u32)\n"),
    )
    .unwrap();
    let i = lib.to_str().unwrap();
    for (import, ca, cb) in [
        (format!("(import lib [{fa} {fb}])"), &fa, &fb),
        (
            format!("(import lib [{fa} :as {la} {fb} :as {lb}])"),
            &la,
            &lb,
        ),
        (format!("(import lib :as l [{fa} {fb}])"), &fa, &fb),
    ] {
        let source = format!("(ns m)\n{import}\n(defn f [] u32 (add.wrap ({ca}) ({cb})))\n");
        let checked = cap_lisp(&["check", "--interface", i], &source);
        assert_eq!(checked.status, 0, "{import}: {}", checked.stderr);
        let r = cap_lisp(&["lower", "--interface", i], &checked.stdout);
        assert_eq!(r.status, 0, "{import}: {}", r.stderr);
        let f = body(&r.stdout, "f");
        assert!(
            f.contains(&format!("(call {fa} ")) && f.contains(&format!("(call {fb} ")),
            "{import}: {f}"
        );
    }
}

#[test]
fn a_long_name_in_a_message_is_an_error_not_a_crash() {
    let n = long('n', 'x');
    for source in [
        format!("(ns m)\n(defn f [] u32 ({n}))\n"),
        format!("(ns m)\n(defn f [] u32 {n})\n"),
        format!("(ns m)\n(defn f [] {n} 1)\n"),
        format!("(ns m)\n(record R [a u32])\n(defn f [r R] u32 (field r {n}))\n"),
    ] {
        let r = cap_lisp(&["check"], &source);
        assert_eq!(r.status, 1, "{}", r.stderr);
        assert!(!r.codes().is_empty(), "{}", r.stderr);
    }
}

#[test]
fn locals_hold_64_bytes() {
    let (a, b) = (
        format!("{}a", "x".repeat(63)),
        format!("{}b", "x".repeat(63)),
    );
    let source = format!(
        "(ns m)\n(defn f [{a} u32 {b} u32] u32 (let [{a}2 (add.wrap {a} 1)] (add.wrap {a}2 {b})))\n"
    );
    let r = cap_lisp(&["check"], &source);
    assert_eq!(r.codes()[0], "R010", "{}", r.stderr);
    assert!(r.stderr.contains("at most 64 bytes"), "{}", r.stderr);
    let source = source.replace(&format!("{a}2"), &format!("{}c", "x".repeat(63)));
    let r = lower_with(&["rv64imac"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let e = cap_lisp(&["emit"], &r.stdout);
    assert_eq!(e.status, 0, "{}", e.stderr);
}

fn nested(depth: usize) -> String {
    let mut e = "x".to_string();
    for _ in 0..depth {
        e = format!("(add.wrap 1 {e})");
    }
    format!("(ns m)\n(defn f [x u32] u32 {e})\n")
}

#[test]
fn nesting_is_bounded_r010_never_a_crash() {
    let r = lower_with(&["rv64imac"], &nested(511));
    assert_eq!(r.status, 0, "{}", r.stderr);
    let e = cap_lisp(&["emit"], &r.stdout);
    assert_eq!(e.status, 0, "{}", e.stderr);
    let r = cap_lisp(&["check"], &nested(512));
    assert_eq!(r.codes(), ["R010"], "{}", r.stderr);
    assert!(r.stderr.contains("deeper than 512"), "{}", r.stderr);
    let checked = cap_lisp(&["check"], &nested(511)).stdout;
    let deeper = checked.replacen("(add.wrap 1 x)", "(add.wrap 1 (add.wrap 1 x))", 1);
    assert_ne!(checked, deeper);
    let r = cap_lisp(&["lower"], &deeper);
    assert_eq!(r.codes(), ["R010"], "{}", r.stderr);
    let lowered = lower_with(&["rv64imac"], "(ns m)\n(defn g [] u32 2)\n").stdout;
    let r = cap_lisp(
        &["emit"],
        &format!("{lowered}{}x{}\n", "(".repeat(513), ")".repeat(513)),
    );
    assert!(r.codes().contains(&"R010".to_string()), "{}", r.stderr);
    let mut b = "x".to_string();
    for i in 0..200 {
        b = format!("(if (lt x {i}) (let [y{i} (add.wrap x 1)] {b}) x)");
    }
    let r = cap_lisp(&[], &format!("(ns m)\n(defn f [x u32] u32 {b})\n"));
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = cap_lisp(&[], &nested(200));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn nesting_grown_by_macros_is_r010() {
    let mut template = "~v".to_string();
    for _ in 0..40 {
        template = format!("(add.wrap 1 {template})");
    }
    let source = nested(500).replace(
        "(ns m)\n",
        &format!("(ns m)\n(defmacro deep [v] `{template})\n"),
    );
    let source = source.replacen("(add.wrap 1 x)", "(deep x)", 1);
    let r = cap_lisp(&["check"], &source);
    assert_eq!(r.codes(), ["R010"], "{}", r.stderr);
    assert!(r.stderr.contains("after macro expansion"), "{}", r.stderr);
}
