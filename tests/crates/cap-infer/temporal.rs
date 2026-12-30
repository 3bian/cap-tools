// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{infer, module};

pub const PROVEN: &str = "(defn fill [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 10)))]
    (let [^:mut i (the usize 0)]
      (while (lt i 10)
        (set! (index p i) (the u8 0))
        (set! i (add.trap i 1))))
    (c/free p)))
";

#[test]
fn proven_function_is_proven_both_ways() {
    let r = infer("t-proven", &module(PROVEN), &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert!(r.diagnostics().is_empty(), "{}", r.report);
    assert_eq!((r.functions, r.proven), (1, 1));
}

#[test]
fn use_after_free_on_every_path_is_x001() {
    let src = module(
        "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (c/free p)
    (index p 0)))
",
    );
    let r = infer("t-uaf", &src, &[]);
    assert_eq!(r.count("X001"), 1, "{}", r.report);
    assert_eq!(r.status, 1);
    let r = infer(
        "t-uaf-flags",
        &src,
        &["--ignore-temporal", "--ignore-spatial"],
    );
    assert_eq!(r.count("X001"), 1, "{}", r.report);
    assert_eq!(r.status, 1);
    assert!(r.lines("X001")[0].contains(":level :error"));
}

#[test]
fn double_free_is_x001() {
    let r = infer(
        "t-double",
        &module(
            "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        q p]
    (c/free p)
    (c/free q)))
",
        ),
        &[],
    );
    assert_eq!(r.count("X001"), 1, "{}", r.report);
    assert!(r.report.contains("freed twice"), "{}", r.report);
}

#[test]
fn free_on_one_path_then_use_is_caught() {
    let single = module(
        "(defn f [c bool] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (if c (c/free p))
    (index p 0)))
",
    );
    let r = infer("t-maybe-single", &single, &[]);
    assert_eq!(r.count("X001"), 1, "{}", r.report);

    let aliased = module(
        "(defn f [c bool] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        q (the (ptr u8) (c/malloc (the usize 4)))
        r (if c p q)]
    (c/free p)
    (let [v (index r 0)]
      (c/free q)
      v)))
",
    );
    let warn = infer("t-maybe-warn", &aliased, &[]);
    assert_eq!(warn.status, 0, "{}", warn.report);
    assert_eq!(warn.count("X001"), 0, "{}", warn.report);
    assert_eq!(
        warn.with_reason("W035", "escaping-alias").len(),
        1,
        "{}",
        warn.report
    );
    let strict = infer("t-maybe-strict", &aliased, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert_eq!(
        strict.with_reason("X003", "escaping-alias").len(),
        1,
        "{}",
        strict.report
    );
}

#[test]
fn pointer_kept_by_unknown_function_is_reported() {
    let src = module(
        "(declare register_cb [p (ptr u8)] unit)
(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (register_cb p)
    (c/free p)))
",
    );
    let warn = infer("t-unknown-warn", &src, &[]);
    assert_eq!(warn.status, 0, "{}", warn.report);
    assert_eq!(
        warn.with_reason("W035", "unknown-function").len(),
        1,
        "{}",
        warn.report
    );
    let strict = infer("t-unknown-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert_eq!(
        strict.with_reason("X003", "unknown-function").len(),
        1,
        "{}",
        strict.report
    );
}

#[test]
fn integer_cast_makes_everything_it_pointed_to_unproven() {
    let src = module(
        "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        a (the usize (cast usize p))
        q (the (ptr u8) (cast (ptr u8) a))
        v (index p 0)]
    (c/free p)
    v))
",
    );
    let warn = infer("t-cast-warn", &src, &[]);
    assert_eq!(warn.status, 0, "{}", warn.report);
    assert!(
        !warn.with_reason("W035", "integer-cast").is_empty(),
        "{}",
        warn.report
    );
    let strict = infer("t-cast-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert!(
        !strict.with_reason("X003", "integer-cast").is_empty(),
        "{}",
        strict.report
    );
}

#[test]
fn inline_assembly_with_a_pointer_operand_is_unproven() {
    let src = module(
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (asm [p] (nop))
    (c/free p)))
",
    );
    let warn = infer("t-asm-warn", &src, &[]);
    assert_eq!(warn.status, 0, "{}", warn.report);
    assert!(
        !warn.with_reason("W035", "assembly").is_empty(),
        "{}",
        warn.report
    );
    assert!(
        !warn.with_reason("W036", "assembly").is_empty(),
        "{}",
        warn.report
    );
    let strict = infer("t-asm-strict", &src, &["--strict-safety"]);
    assert_eq!(strict.status, 1, "{}", strict.report);
    assert!(
        !strict.with_reason("X003", "assembly").is_empty(),
        "{}",
        strict.report
    );
    assert!(
        !strict.with_reason("X004", "assembly").is_empty(),
        "{}",
        strict.report
    );
}

#[test]
fn loop_that_allocates_and_frees_each_time_is_proven() {
    let r = infer(
        "t-loop",
        &module(
            "(defn f [n usize] unit
  (let [^:mut i (the usize 0)]
    (while (lt i n)
      (let [p (the (ptr u8) (c/malloc (the usize 8)))]
        (set! (index p 7) (the u8 1))
        (c/free p))
      (set! i (add.trap i 1)))))
",
        ),
        &[],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert!(r.diagnostics().is_empty(), "{}", r.report);
}

#[test]
fn free_inside_a_loop_is_not_proven() {
    let r = infer(
        "t-loop-free",
        &module(
            "(defn f [n usize] unit
  (let [p (the (ptr u8) (c/malloc (the usize 8)))]
    (let [^:mut i (the usize 0)]
      (while (lt i n)
        (c/free p)
        (set! i (add.trap i 1))))))
",
        ),
        &[],
    );
    assert_eq!(r.status, 1, "{}", r.report);
    assert!(r.count("X003") + r.count("X001") > 0, "{}", r.report);
}

#[test]
fn goto_paths_are_followed() {
    let src = module(
        "(defn f [c bool] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        q (the (ptr u8) (c/malloc (the usize 4)))
        r (if c p q)]
    (tagbody
      (if c (go done))
      (c/free p)
      done)
    (let [v (index r 0)]
      (c/free q)
      v)))
",
    );
    let warn = infer("t-tagbody-warn", &src, &[]);
    assert_eq!(
        warn.with_reason("W035", "escaping-alias").len(),
        1,
        "{}",
        warn.report
    );
    assert_eq!(warn.count("X001"), 0, "{}", warn.report);
    let strict = infer("t-tagbody-strict", &src, &["--strict-safety"]);
    assert_eq!(
        strict.with_reason("X003", "escaping-alias").len(),
        1,
        "{}",
        strict.report
    );
}

#[test]
fn hand_written_unsafe_needs_no_flag() {
    let r = infer(
        "t-unsafe",
        &module(
            "(defn f [] u8
  (unsafe {:safety \"checked by hand\"}
    (let [p (the (ptr u8) (c/malloc (the usize 4)))]
      (c/free p)
      (index p 9))))
",
        ),
        &[],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert!(r.diagnostics().is_empty(), "{}", r.report);
}

#[test]
fn deep_nesting_fails_closed() {
    let nested = |depth: usize| {
        let mut body = String::from("(index p 0)");
        for _ in 0..depth {
            body = format!("(if c {body} (the u8 0))");
        }
        module(&format!(
            "(defn f [c bool] u8\n  (let [p (the (ptr u8) (c/malloc (the usize 4)))]\n    {body}))\n"
        ))
    };
    let ok = infer("t-deep-ok", &nested(100), &[]);
    assert!(!ok.report.contains(":code R010,"), "{}", ok.report);
    let deep = infer("t-deep", &nested(400), &[]);
    assert!(deep.report.contains(":code R010,"), "{}", deep.report);
    assert_eq!(deep.status, 1);
}

#[test]
fn large_variable_scope_does_not_hit_r010() {
    let mut bindings = String::new();
    for i in 0..160 {
        bindings.push_str(&format!("v{i} (the i32 {i}) "));
    }
    let src = module(&format!(
        "(defn f [] i32\n  (let [{bindings}]\n    (add.trap v0 v159)))\n"
    ));
    let r = infer("t-many-vars", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert!(!r.report.contains(":code R010,"), "{}", r.report);
}

#[test]
fn a_locals_address_dies_with_its_let() {
    let src = module(
        "(defn f [] u32
  (let [^:mut p (the (ptr u32) (c/malloc (the usize 4)))]
    (let [t (the u32 7)]
      (set! p (addr-of t)))
    (deref p)))
",
    );
    let r = infer("t-temporary", &src, &[]);
    assert_eq!(r.count("X001"), 1, "{}", r.report);
}

#[test]
fn lambda_control_edge_checks_body_and_uaf() {
    let ok = infer(
        "t-lambda-ok",
        &module(
            "(defn f [] unit
  (let [^:mut a (the (array u8 4) (make (array u8 4)))]
    (let [g (lambda [i usize] u8 (if (lt i 4) (index a i) (the u8 0)))]
      unit)))
",
        ),
        &[],
    );
    assert_eq!(ok.status, 0, "{}", ok.report);
    assert!(ok.diagnostics().is_empty(), "{}", ok.report);

    let bad = infer(
        "t-lambda-uaf",
        &module(
            "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (c/free p)
    (let [g (lambda [] u8 (index p 0))]
      unit)))
",
        ),
        &[],
    );
    assert_eq!(bad.count("X001"), 1, "{}", bad.report);
    assert_eq!(bad.status, 1, "{}", bad.report);
}

#[test]
fn try_catch_finally_control_edges() {
    let bad = infer(
        "t-try-uaf",
        &module(
            "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (try
      (begin (c/free p) (throw (the i32 1)))
      (catch [e i32] (index p 0)))))
",
        ),
        &[],
    );
    assert_eq!(bad.count("X001"), 1, "{}", bad.report);
    assert_eq!(bad.status, 1, "{}", bad.report);

    let ok = infer(
        "t-try-ok",
        &module(
            "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (try
      (index p 0)
      (finally (c/free p)))))
",
        ),
        &[],
    );
    assert_eq!(ok.status, 0, "{}", ok.report);
    assert_eq!(ok.count("X001"), 0, "{}", ok.report);
}

#[test]
fn await_control_edge_preserves_temporal_state() {
    let ok = infer(
        "t-await-ok",
        &module(
            "(defn f [fut i32] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (await fut)
    (let [v (index p 0)]
      (c/free p)
      v)))
",
        ),
        &[],
    );
    assert_eq!(ok.status, 0, "{}", ok.report);
    assert!(ok.diagnostics().is_empty(), "{}", ok.report);

    let bad = infer(
        "t-await-uaf",
        &module(
            "(defn f [fut i32] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (c/free p)
    (await fut)
    (index p 0)))
",
        ),
        &[],
    );
    assert_eq!(bad.count("X001"), 1, "{}", bad.report);
    assert_eq!(bad.status, 1, "{}", bad.report);
}
