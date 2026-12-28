// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;

use crate::{cap, scratch, text};

#[test]
fn pattern_variable_shadowing_constant_in_match_and_contract_warns_w005() {
    let dir = scratch("lint-shadow-const");
    let bad = dir.join("shadow.lisp");
    fs::write(
        &bad,
        br#"(ns demo)
(def ^:const MAX_LEN u32 (the u32 64))
(defn check_len {:pre [(let [max_len (the u32 10)] (lt max_len MAX_LEN))]} [x u32] u32
  (match x
    [max_len max_len]))
"#,
    )
    .unwrap();

    let out = cap(&dir, &["lint", bad.to_str().unwrap()]);
    let combined = format!("{}{}", text(&out.stdout), text(&out.stderr));
    assert!(
        combined.contains("W005"),
        "expected W005 shadowing warning:\n{combined}"
    );
    assert!(
        combined.contains("max_len") && combined.contains("MAX_LEN"),
        "diagnostic must identify shadowed constant MAX_LEN and binding max_len:\n{combined}"
    );
}

#[test]
fn misleading_contract_clauses_warn_w014_while_clean_contracts_stay_quiet() {
    let dir = scratch("lint-misleading-contract");
    let bad = dir.join("misleading.lisp");
    fs::write(
        &bad,
        br#"(ns demo)
(defn vacuous {:requires [(ge x 0)], :post [true (= x x)]} [x u32] u32
  x)
"#,
    )
    .unwrap();
    let r_bad = cap(&dir, &["lint", bad.to_str().unwrap()]);
    let out_bad = format!("{}{}", text(&r_bad.stdout), text(&r_bad.stderr));
    assert!(
        out_bad.contains("W014"),
        "misleading contract forms must warn W014:\n{out_bad}"
    );
    assert!(out_bad.contains(":requires"), "{out_bad}");
    assert!(out_bad.contains("tautological"), "{out_bad}");
    assert!(out_bad.contains("reflexive"), "{out_bad}");

    let clean = dir.join("clean.lisp");
    fs::write(
        &clean,
        br#"(ns demo)
(def ^:const LIMIT u32 (the u32 100))
(defn inc {:pre [(lt x LIMIT)], :post [(gt result x)]} [x u32] u32
  (add.trap x (the u32 1)))
"#,
    )
    .unwrap();
    let r_clean = cap(&dir, &["lint", clean.to_str().unwrap()]);
    let out_clean = format!("{}{}", text(&r_clean.stdout), text(&r_clean.stderr));
    assert!(
        !out_clean.contains("W005") && !out_clean.contains("W014"),
        "clean contract must not trigger shadowing or misleading-contract warnings:\n{out_clean}"
    );
}
