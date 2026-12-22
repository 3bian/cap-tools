// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{fired, kind, opt, scratch};

const SOURCE: &str =
    ";; folded\n(ns m)\n; a comment\n(defn f [] u32 (add.wrap (the u32 2) (the u32 3)))\n";

#[test]
fn source_is_detected_and_folded() {
    let dir = scratch("kind-source");
    let r = opt(&dir, &["-v"], SOURCE);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(kind(&r), "source");
    assert_eq!(fired(&r), 1);
    assert_eq!(
        r.stdout,
        ";; folded\n(ns m)\n; a comment\n(defn f [] u32 (the u32 5))\n"
    );
}

#[test]
fn checked_lisp_is_copied_unchanged() {
    let dir = scratch("kind-checked");
    let input = SOURCE.replace("(ns m)", "(ns m {:stage :checked})");
    let r = opt(&dir, &["-v"], &input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(kind(&r), "checked");
    assert_eq!(fired(&r), 0);
    assert_eq!(r.stdout, input);
}

#[test]
fn lowered_lisp_is_copied_unchanged() {
    let dir = scratch("kind-lowered");
    for module in ["(ns m {:stage :lowered})", "(ns m {:stage :lowered})"] {
        let input = format!(
            "{module}\n(function f {{}})\n(result int 4)\n(li %1 1)\n(jal zero .Lf.1)\n(label .Lf.1)\n(return %1)\n(end-function f)\n"
        );
        let r = opt(&dir, &["-v"], &input);
        assert_eq!(r.status, 0, "{}", r.stderr);
        assert_eq!(kind(&r), "lowered");
        assert_eq!(r.stdout, input);
    }
}

#[test]
fn assembly_gets_only_assembly_transformations() {
    let dir = scratch("kind-assembly");
    let input = "(.section \".text\" {:flags \"ax\"})\n(label f)\n(if true a0 a1)\n(add.wrap a0 a0 a1)\n(jal zero .L1)\n(label .L1)\n(jalr zero ra 0)\n";
    let r = opt(&dir, &["-v"], input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(kind(&r), "assembly");
    assert_eq!(fired(&r), 1);
    assert_eq!(
        r.stdout,
        "(.section \".text\" {:flags \"ax\"})\n(label f)\n(if true a0 a1)\n(add.wrap a0 a0 a1)\n(label .L1)\n(jalr zero ra 0)\n"
    );
}

#[test]
fn unchanged_input_is_copied_byte_for_byte() {
    let dir = scratch("kind-identity");
    let source = "  ;; leading\n(ns m)\n\n#| block |#\n(declare g [x u32] u32)   ; trailing\n(defn f [x u32] u32 (g x))\n\n;; end\n";
    let r = opt(&dir, &[], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(r.stdout, source);
    let assembly = "; header\n(label f)\n  (add a0 a0 a1) ; sum\n(jalr zero ra 0)\n; end\n";
    let r = opt(&dir, &[], assembly);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(r.stdout, assembly);
}

#[test]
fn empty_input_gives_empty_output() {
    let dir = scratch("kind-empty");
    let r = opt(&dir, &[], "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(r.stdout, "");
}
