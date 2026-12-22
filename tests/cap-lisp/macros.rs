// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cap_lisp;

fn module(text: &str) -> String {
    format!("(ns m)\n(declare f [x i32] unit)\n{text}\n")
}

const WHEN: &str = "(defmacro when [condition & body] `(if ~condition (begin ~@body) unit))";

#[test]
fn when_expands() {
    let r = cap_lisp(
        &["check"],
        &module(&format!("{WHEN}\n(defn g [c bool] unit (when c (f 1)))")),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(defn g [c bool] unit (if c (begin (f 1)) unit))"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_template_binding_does_not_capture_the_callers_name() {
    let swap = "(defmacro swap [a b] `(let [tmp ~a] (set! ~a ~b) (set! ~b tmp)))";
    let r = cap_lisp(
        &["check"],
        &module(&format!(
            "{swap}\n(defn g [x i32, tmp i32] unit (swap x tmp))"
        )),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(let [tmp~1 (the i32 x)] (set! x tmp) (set! tmp tmp~1))"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_free_name_the_call_site_shadows_is_m003() {
    let m = "(defmacro call-f [a] `(f ~a))";
    let r = cap_lisp(
        &["check"],
        &module(&format!("{m}\n(defn g [f i32] unit (call-f f))")),
    );
    assert_eq!(r.codes(), vec!["M003"], "{}", r.stderr);
}

#[test]
fn unsafe_written_in_a_template_is_m004() {
    let m = "(defmacro sneaky [a] `(unsafe {:safety \"test\"} ~a))";
    let r = cap_lisp(
        &["check"],
        &module(&format!("{m}\n(defn g [x i32] unit (sneaky x))")),
    );
    assert_eq!(r.codes(), vec!["M004"]);
    let m = "(defmacro wrap [a] `(begin ~a))";
    let r = cap_lisp(
        &["check"],
        &module(&format!(
            "{m}\n(defn g [x i32] unit (wrap (unsafe {{:safety \"ok\"}} x)))"
        )),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn template_errors_are_m002_and_m005() {
    let r = cap_lisp(&["check"], &module("(defmacro m [a] (f ~a))"));
    assert_eq!(r.codes(), vec!["M002"]);
    let r = cap_lisp(&["check"], &module("(defmacro m [a b] `(f ~@a))"));
    assert_eq!(r.codes(), vec!["M002"]);
    let r = cap_lisp(&["check"], &module("(defmacro m [a] `(f ~b))"));
    assert_eq!(r.codes(), vec!["M005"]);
}

#[test]
fn a_call_matching_no_rule_is_m001() {
    let m = "(defmacro two [a b] `(f ~a))";
    let r = cap_lisp(
        &["check"],
        &module(&format!(
            "{m}\n(defn g [] unit (two 1))\n(defn h [] unit (two 1 2 3))"
        )),
    );
    assert_eq!(r.codes(), vec!["M001", "M001"]);
    assert!(
        r.stderr
            .contains("`two` takes 2 arguments; this call passes 1"),
        "{}",
        r.stderr
    );
}

#[test]
fn an_error_inside_nested_expansions_lists_each_site() {
    let inner = "(defmacro inner [a] `(missing ~a))";
    let outer = "(defmacro outer [a] `(begin (inner ~a)))";
    let r = cap_lisp(
        &["check"],
        &module(&format!(
            "{inner}\n{outer}\n(defn g [x i32] unit (outer x))"
        )),
    );
    assert_eq!(r.codes(), vec!["E003"], "{}", r.stderr);
    assert!(
        r.stderr.contains("in `inner` expanded at 4:29"),
        "{}",
        r.stderr
    );
    assert!(
        r.stderr.contains("in `outer` expanded at 5:22"),
        "{}",
        r.stderr
    );
}

fn chain(depth: usize) -> String {
    let mut s = String::new();
    for k in (1..=depth).rev() {
        let next = if k == depth {
            "f".to_string()
        } else {
            format!("m{}", k + 1)
        };
        s.push_str(&format!("(defmacro m{k} [a] `({next} ~a))\n"));
    }
    s.push_str("(defn g [x i32] unit (m1 x))");
    s
}

#[test]
fn expansion_depth_is_limited_at_128() {
    for depth in [127, 128] {
        let r = cap_lisp(&["check"], &module(&chain(depth)));
        assert_eq!(r.status, 0, "{depth}: {}", r.stderr);
        assert!(r.stdout.contains("unit (f x))"), "{depth}");
    }
    let r = cap_lisp(&["check"], &module(&chain(129)));
    assert_eq!(r.codes(), vec!["R010"], "{}", r.stderr);
    assert!(r.stderr.contains("nested deeper than 128"), "{}", r.stderr);
}

#[test]
fn expansion_state_is_reset_for_each_form() {
    let mut source = chain(100);
    source.push_str("\n(defn h [x i32] unit (m1 x))");
    let r = cap_lisp(&["check"], &module(&source));
    assert_eq!(r.status, 0, "{}", r.stderr);
    let source =
        format!("{WHEN}\n(defn g [c bool] unit (when c (f 1)))\n(defn  h []  unit   (missing))");
    let r = cap_lisp(&["check"], &module(&source));
    assert_eq!(r.codes(), vec!["E003"]);
    assert!(!r.stderr.contains("expanded at"), "{}", r.stderr);
    assert!(
        r.stdout.contains("(defn  h []  unit   (missing))"),
        "{}",
        r.stdout
    );
}

#[test]
fn a_macro_defined_inside_cond_expand_is_defined() {
    let source = "(cond-expand (else (defmacro twice [a] `(begin ~a ~a))))\n(defn g [x i32] unit (twice (f x)))";
    let r = cap_lisp(&["check"], &module(source));
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.contains("unit (begin (f x) (f x)))"),
        "{}",
        r.stdout
    );
}

fn expanded(definitions: &str, function: &str) -> String {
    let r = cap_lisp(&["check"], &module(&format!("{definitions}\n{function}")));
    assert_eq!(r.status, 0, "{}", r.stderr);
    r.stdout.lines().last().unwrap().to_string()
}

#[test]
fn an_auto_gensym_is_fresh_for_each_expansion() {
    let m = "(defmacro double [e] `(let [t# ~e] (add.wrap t# t#)))";
    let out = expanded(
        m,
        "(defn g [t u32] u32 (add.wrap (double t) (double (add.wrap t 1))))",
    );
    assert!(
        out.contains("(let [t#~1 (the u32 t)] (add.wrap t#~1 t#~1))"),
        "{out}"
    );
    assert!(
        out.contains("(let [t#~2 (the u32 (add.wrap t 1))] (add.wrap t#~2 t#~2))"),
        "{out}"
    );
}

#[test]
fn a_gensym_name_is_not_a_free_name_of_the_caller() {
    let m = "(defmacro unbound [] `(add.wrap t# 1))";
    let r = cap_lisp(
        &["check"],
        &module(&format!("{m}\n(defn g [t# u32] u32 (unbound))")),
    );
    assert_eq!(r.codes(), vec!["E003"], "{}", r.stderr);
}

#[test]
fn unquote_splicing_and_rest_parameters() {
    let all = "(defmacro all [first & rest] `(begin ~first ~@rest))";
    assert!(expanded(all, "(defn g [a u32] u32 (all a a a))").ends_with("u32 (begin a a a))"));
    assert!(expanded(all, "(defn g [a u32] u32 (all a))").ends_with("u32 (begin a))"));
}

#[test]
fn syntax_rules_is_refused_naming_defmacro() {
    let r = cap_lisp(
        &["check"],
        &module("(defmacro m (syntax-rules [] ((_ a) a)))"),
    );
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
    assert!(r.stderr.contains("`syntax-rules` is gone"), "{}", r.stderr);
    assert!(r.stderr.contains("(defmacro name [params]"), "{}", r.stderr);
}

#[test]
fn old_rest_marker_is_refused_naming_the_new_one() {
    let r = cap_lisp(
        &["check"],
        &module("(defmacro m [a &body rest] `(begin ~a ~@rest))"),
    );
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
    assert!(
        r.stderr.contains("`&body` is written `&` now"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_rest_parameter_needs_a_name() {
    let r = cap_lisp(&["check"], &module("(defmacro m [a &] a)"));
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
}

#[test]
fn runaway_recursion_is_r010() {
    let forever = "(defmacro forever [x] `(forever ~x))";
    let r = cap_lisp(
        &["check"],
        &module(&format!("{forever}\n(defn g [] unit (forever 1))")),
    );
    assert_eq!(r.codes(), vec!["R010"], "{}", r.stderr);
}

#[test]
fn macros_cannot_write_unsafe_but_may_pass_it_through() {
    let sneaky = "(defmacro sneaky [a] `(unsafe {:safety \"test\"} ~a))";
    let r = cap_lisp(
        &["check"],
        &module(&format!("{sneaky}\n(defn g [] unit (sneaky (f 1)))")),
    );
    assert_eq!(r.codes(), vec!["M004"], "{}", r.stderr);
    let wrap = "(defmacro wrap [& a] `(begin ~@a))";
    let r = cap_lisp(
        &["check"],
        &module(&format!(
            "{wrap}\n(defn g [] unit (wrap (unsafe {{:safety \"test\"}} (f 1))))"
        )),
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn defmacro_rules_expands_patterns_and_blocks_unsafe() {
    let m = "(defmacro-rules inc2 [[(($x :expr)) (add.wrap $x 2)] [(($x :expr) ($y :expr)) (add.wrap $x $y)]])";
    let out = expanded(m, "(defn g [a u32] u32 (inc2 a))");
    assert!(out.contains("(add.wrap a 2)"), "{out}");
    let bad = "(defmacro-rules bad_rule [[(($x :expr)) (unsafe {:safety \"no\"} $x)]])";
    let r = cap_lisp(&["check"], &module(bad));
    assert_eq!(r.codes(), vec!["M004"], "{}", r.stderr);
}
