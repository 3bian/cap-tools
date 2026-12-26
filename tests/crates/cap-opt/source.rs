// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{check, fired, opt, scratch};

fn optimise(label: &str, functions: &str) -> (String, u64) {
    let dir = scratch(label);
    let input = format!("(ns m)\n(declare poke [x u32] unit)\n{functions}\n");
    let before = check(&dir, &input);
    assert_eq!(
        before.status, 0,
        "the test's input fails check:\n{}",
        before.stderr
    );
    let r = opt(&dir, &["-v"], &input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let after = check(&dir, &r.stdout);
    assert_eq!(after.status, 0, "{}\n{}", r.stdout, after.stderr);
    let body = r
        .stdout
        .strip_prefix("(ns m)\n(declare poke [x u32] unit)\n")
        .unwrap()
        .trim_end()
        .to_string();
    (body, fired(&r))
}

#[test]
fn folds_typed_arithmetic() {
    let cases = [
        ("(add.wrap (the u8 200) (the u8 100))", "(the u8 44)"),
        ("(sub.wrap (the u16 1) (the u16 2))", "(the u16 65535)"),
        ("(mul.wrap #u32 5 7)", "(the u32 35)"),
        ("(add.sat (the u8 200) (the u8 100))", "(the u8 255)"),
        ("(add.trap (the i32 -5) (the i32 3))", "(the i32 -2)"),
        ("(xor (the u8 15) (the u8 255))", "(the u8 240)"),
        ("(add.wrap 2 3)", "5"),
    ];
    for (expression, folded) in cases {
        let ty = if folded.starts_with("(the ") {
            folded.split(' ').nth(1).unwrap()
        } else {
            "u32"
        };
        let (out, n) = optimise("fold", &format!("(defn f [] {ty} {expression})"));
        assert_eq!(out, format!("(defn f [] {ty} {folded})"), "{expression}");
        assert_eq!(n, 1);
    }
}

#[test]
fn folds_comparisons_and_not() {
    let (out, _) = optimise(
        "fold-compare",
        "(defn f [] bool (lt (the i8 -1) (the i8 0)))\n(defn g [] bool (not false))\n(defn h [] bool (eq 3 120))",
    );
    assert_eq!(
        out,
        "(defn f [] bool true)\n(defn g [] bool true)\n(defn h [] bool false)"
    );
}

#[test]
fn does_not_fold_what_must_trap_or_is_unknown() {
    let kept = [
        "(defn f [] u8 (add.trap (the u8 200) (the u8 100)))",
        "(defn f [] u32 (add.wrap 100 100))",
        "(defn f [] u32 (div (the u32 6) (the u32 0)))",
        "(defn f [x u32] u32 (add.wrap x (the u32 1)))",
    ];
    for k in kept {
        let (out, n) = optimise("fold-kept", k);
        assert_eq!(out, k);
        assert_eq!(n, 0, "{k}");
    }
}

#[test]
fn removes_dead_branches() {
    let (out, n) = optimise(
        "dead-branch",
        "(defn f [a u32] u32 (if (eq (the u32 1) (the u32 2)) (the u32 7) (add.wrap a (the u32 1))))\n(defn g [a u32] unit (if false (poke a)) (while (eq 1 2) (poke a)) (poke a))",
    );
    assert_eq!(
        out,
        "(defn f [a u32] u32 (add.wrap a (the u32 1)))\n(defn g [a u32] unit (poke a))"
    );
    assert_eq!(n, 5);
}

#[test]
fn removes_code_after_an_exit_but_keeps_loc() {
    let (out, n) = optimise(
        "dead-after-exit",
        "(defn f [x u32] u32 (begin (poke x) (return x) (poke x) (loc \"a.c\" 3 1) (poke x)))",
    );
    assert_eq!(
        out,
        "(defn f [x u32] u32 (begin (poke x) (return x) (loc \"a.c\" 3 1)))"
    );
    assert_eq!(n, 2);
}

#[test]
fn removes_unused_literal_bindings() {
    let (out, n) = optimise(
        "dead-binding",
        "(defn f [a u32] u32 (let [k (the u32 7), j (the u32 8), b a] (add.wrap b j)))",
    );
    assert_eq!(
        out,
        "(defn f [a u32] u32 (let [j (the u32 8) b a] (add.wrap b j)))"
    );
    assert_eq!(n, 1);
}

#[test]
fn inlines_a_leaf_function() {
    let (out, n) = optimise(
        "inline",
        "(defn sq [x u32] u32 (mul.wrap x x))\n(defn f [x u32] u32 (add.wrap (sq (add.wrap x (the u32 1))) x))",
    );
    assert_eq!(
        out,
        "(defn sq [x u32] u32 (mul.wrap x x))\n(defn f [x u32] u32 (add.wrap (the u32 (let [x-inline1 (the u32 (add.wrap x (the u32 1)))] (mul.wrap x-inline1 x-inline1))) x))"
    );
    assert_eq!(n, 1);
}

#[test]
fn inlining_keeps_argument_order() {
    let (out, _) = optimise(
        "inline-order",
        "(defn diff [a u32, b u32] u32 (sub.wrap a b))\n(declare g [] u32)\n(declare h [] u32)\n(defn f [] u32 (diff (g) (h)))",
    );
    assert!(
        out.ends_with("(defn f [] u32 (the u32 (let [a-inline1 (the u32 (g)) b-inline2 (the u32 (h))] (sub.wrap a-inline1 b-inline2))))"),
        "{out}"
    );
}

#[test]
fn does_not_inline_what_it_should_not() {
    let kept = [
        "(defn two [x u32] u32 (poke x) x)\n(defn f [x u32] u32 (two x))",
        "(defn wr [r (lease write u32)] u32 (the u32 1))\n(defn f [x u32] u32 (wr (borrow-mut x)))",
        "(defn sq {:inline :always} [x u32] u32 (mul.wrap x x))\n(defn f [x u32] u32 (sq x))",
        "(defn sq {:inline :never} [x u32] u32 (mul.wrap x x))\n(defn f [x u32] u32 (sq x))",
        "(declare sq [x u32] u32)\n(defn f [x u32] u32 (sq x))\n(defn sq [x u32] u32 (mul.wrap x x))",
        "(def k u32 3)\n(defn scale [x u32] u32 (mul.wrap x k))\n(defn f [x u32] u32 (scale x))",
    ];
    for k in kept {
        let (out, n) = optimise("inline-kept", k);
        assert_eq!(out, k);
        assert_eq!(n, 0, "{k}");
    }
}

#[test]
fn leaves_macros_and_unsafe_alone() {
    let kept = "(defmacro twice [e] (add.wrap e e))\n(defn f [] u32 (twice (add.wrap (the u32 1) (the u32 2))))\n(defn g [] u32 (unsafe {:ignore [temporal]} (add.wrap (the u32 1) (the u32 2))))";
    let dir = scratch("macros");
    let input = format!("(ns m)\n{kept}\n");
    let r = opt(&dir, &["-v"], &input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(r.stdout, input);
    assert_eq!(fired(&r), 0);
}

#[test]
fn keeps_what_gives_a_body_its_value() {
    let kept = [
        "(declare h [x u32] u32)\n(defn g [x u32] unit (h x) (while false (poke x)))",
        "(declare h [x u32] u32)\n(defn g [x u32] unit (h x) (if false (poke x)))",
        "(declare h [x u32] u32)\n(defn g [x u32] unit (if true (h x)))",
    ];
    for k in kept {
        let (out, n) = optimise("tail", k);
        assert_eq!(out, k);
        assert_eq!(n, 0, "{k}");
    }
}

#[test]
fn a_case_after_an_exit_stays() {
    let dir = scratch("barrier");
    let input = "(ns m)\n(declare poke [x u32] unit)\n(defn f [x u32] unit (switch x (begin (case 1) (poke x) (break) (poke x) (case 2) (poke x) (break) (default) (poke x))))\n";
    let r = opt(&dir, &["-v"], input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(fired(&r), 1);
    assert_eq!(
        r.stdout,
        "(ns m)\n(declare poke [x u32] unit)\n(defn f [x u32] unit (switch x (begin (case 1) (poke x) (break) (case 2) (poke x) (break) (default) (poke x))))\n"
    );
}

#[test]
fn preserves_traps_volatile_and_atomic_observables() {
    let trap_bindings = "(defn f [] u8 (let [dead (add.trap (the u8 200) (the u8 100)), dead2 (sub.trap (the u8 0) (the u8 1)), dead3 (mul.trap (the u8 20) (the u8 20))] (the u8 0)))";
    let (out, n) = optimise("keep-traps", trap_bindings);
    assert_eq!(out, trap_bindings);
    assert_eq!(n, 0);

    let vol = "(defn inc [v u32] u32 (add.wrap v (the u32 1)))\n\
               (defn touch-vol [r (lease write (volatile u32))] u32 (vreset! r (the u32 1)) (let [unused (deref (deref r))] (vswap! r inc)))";
    let (out, n) = optimise("keep-volatile", vol);
    assert_eq!(out, vol);
    assert_eq!(n, 0);

    let atom = "(defn inc [v u32] u32 (add.wrap v (the u32 1)))\n\
                (defn touch-atom [a (lease read (atom u32))] bool (let [unused (deref (deref a))] (reset! a (the u32 1)) (swap! a inc) (compare-and-set! a (the u32 2) (the u32 3))))";
    let (out, n) = optimise("keep-atom", atom);
    assert_eq!(out, atom);
    assert_eq!(n, 0);

    let inline_obs = "(defn combine [x u32, y u32] u32 (sub.wrap x y))\n\
                      (defn f [v (lease read (volatile u32)), a (lease read (atom u32))] u32 (combine (deref (deref v)) (deref (deref a))))";
    let (out, n) = optimise("inline-obs-order", inline_obs);
    assert_eq!(n, 1);
    let pos_v = out.find("(deref (deref v))").expect("volatile read kept");
    let pos_a = out.find("(deref (deref a))").expect("atomic read kept");
    assert!(
        pos_v < pos_a,
        "volatile read must precede atomic read:\n{out}"
    );
    assert_eq!(out.matches("(deref (deref v))").count(), 1, "{out}");
    assert_eq!(out.matches("(deref (deref a))").count(), 1, "{out}");
}

#[test]
fn tst_004_dce_positive_and_negative_markers() {
    // Positive DCE marker: dead branch under constant `false` must be eliminated.
    let dce_pos = "(declare dead_marker [] u32)\n\
                   (defn f [x u32] u32 (if false (dead_marker) (add.wrap x (the u32 1))))";
    let (out_pos, fired_pos) = optimise("tst-004-dce-pos", dce_pos);
    assert!(fired_pos >= 1, "expected DCE to fire:\n{out_pos}");
    assert!(
        !out_pos.contains("(dead_marker)"),
        "TST-004: unreachable dead_marker call survived DCE:\n{out_pos}"
    );

    // Negative DCE marker: live observable call under runtime condition must survive.
    let dce_neg = "(declare live_marker [] u32)\n\
                   (defn f [x u32] u32 (if (gt x (the u32 0)) (live_marker) (the u32 0)))";
    let (out_neg, _) = optimise("tst-004-dce-neg", dce_neg);
    assert!(
        out_neg.contains("(live_marker)"),
        "TST-004: reachable live_marker call was wrongly eliminated:\n{out_neg}"
    );
}

#[test]
fn algebraic_identities_fold_div_by_one_and_zero_identities() {
    let src = "(defn f [x i32] i32 (div.trap (add.wrap (mul.wrap x (the i32 1)) (the i32 0)) (the i32 1)))";
    let (out, n) = optimise("alg-id", src);
    assert!(n >= 3, "expected 3 identity folds, got {n}:\n{out}");
    assert_eq!(out, "(defn f [x i32] i32 x)");
}
