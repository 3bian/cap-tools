// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cap_lisp;

fn module(text: &str) -> String {
    format!("(ns m)\n{text}\n")
}

const CHERI: &str = "(cond-expand ((and rv64 cheri) (def ^:const w i32 1)) (else (def ^:const w i32 2) (def ^:const v i32 3)))";

#[test]
fn only_the_else_forms_remain_without_cheri() {
    let r = cap_lisp(&["check", "--target", "rv64imac"], &module(CHERI));
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert_eq!(
        r.stdout,
        "(ns m {:stage :checked})\n(def ^:const w i32 2)\n(def ^:const v i32 3)\n"
    );
}

#[test]
fn the_first_clause_that_holds_is_kept() {
    let source = module(
        "(cond-expand ((and rv32 cheri) (def ^:const w i32 1)) (rv32 (def ^:const w i32 2)) (else (def ^:const w i32 3)))",
    );
    let r = cap_lisp(&["check", "--target", "rv32emc_xcheriot"], &source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout.ends_with("(def ^:const w i32 1)\n"),
        "{}",
        r.stdout
    );
}

#[test]
fn no_clause_and_no_else_is_f001() {
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        &module("(cond-expand (cheri (def ^:const w i32 1)))"),
    );
    assert_eq!(r.codes(), vec!["F001"]);
}

#[test]
fn features_come_from_the_target() {
    for (feature, holds) in [
        ("rv64", true),
        ("m", true),
        ("a", true),
        ("c", true),
        ("soft-caps", true),
        ("cheri", false),
        ("zbb", false),
        ("rv32", false),
    ] {
        let source = module(&format!(
            "(cond-expand ({feature} (def ^:const w i32 1)) (else (def ^:const w i32 0)))"
        ));
        let r = cap_lisp(&["check", "--target", "rv64imac-softcaps"], &source);
        let expected = if holds {
            "(def ^:const w i32 1)"
        } else {
            "(def ^:const w i32 0)"
        };
        assert!(r.stdout.contains(expected), "{feature}: {}", r.stdout);
    }
    let source = module(
        "(cond-expand ((or soft-caps cheri) (def ^:const w i32 1)) (else (def ^:const w i32 0)))",
    );
    let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
    assert!(r.stdout.contains("(def ^:const w i32 0)"), "{}", r.stdout);
    let source =
        module("(cond-expand (rv64 (def ^:const w i32 64)) (rv32 (def ^:const w i32 32)))");
    let r = cap_lisp(&["check", "--target", "rv32imc"], &source);
    assert!(r.stdout.contains("(def ^:const w i32 32)"), "{}", r.stdout);
}

#[test]
fn chosen_forms_are_checked_and_may_nest() {
    let source = module(
        "(cond-expand (rv64 (cond-expand (c (defn f [] i32 (g))) (else (def ^:const x i32 0)))))",
    );
    let r = cap_lisp(&["check", "--target", "rv64imac"], &source);
    assert_eq!(r.codes(), vec!["E003"], "{}", r.stderr);
    let r = cap_lisp(
        &["check"],
        &module("(cond-expand ((maybe rv64) (def ^:const w i32 1)) (else (def ^:const w i32 0)))"),
    );
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
}

const POPCOUNT: &str = "(declare popcount {:requires :zbb} [x u64] u64)";

#[test]
fn an_unguarded_call_needing_a_missing_feature_is_f002() {
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        &module(&format!("{POPCOUNT}\n(defn f [x u64] u64 (popcount x))")),
    );
    assert_eq!(r.codes(), vec!["F002"], "{}", r.stderr);
    assert!(
        r.stderr.contains("(if (feature-present? zbb)"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_guarded_call_or_a_target_with_the_feature_is_accepted() {
    let guarded =
        format!("{POPCOUNT}\n(defn f [x u64] u64 (if (feature-present? zbb) (popcount x) x))");
    let r = cap_lisp(&["check", "--target", "rv64imac"], &module(&guarded));
    assert_eq!(r.status, 0, "{}", r.stderr);
    let wrong =
        format!("{POPCOUNT}\n(defn f [x u64] u64 (if (feature-present? zbb) x (popcount x)))");
    let r = cap_lisp(&["check", "--target", "rv64imac"], &module(&wrong));
    assert_eq!(r.codes(), vec!["F002"]);
    let plain = format!("{POPCOUNT}\n(defn f [x u64] u64 (popcount x))");
    let r = cap_lisp(&["check", "--target", "rv64imac_zbb"], &module(&plain));
    assert_eq!(r.status, 0, "{}", r.stderr);
    let inner =
        format!("{POPCOUNT}\n(defn twice {{:requires :zbb}} [x u64] u64 (popcount (popcount x)))");
    let r = cap_lisp(&["check", "--target", "rv64imac"], &module(&inner));
    assert_eq!(r.status, 0, "{}", r.stderr);
}

#[test]
fn a_clause_of_more_than_256_forms_is_r010() {
    let mut forms = String::new();
    for k in 0..257 {
        forms.push_str(&format!(" (def ^:const c{k} i32 {k})"));
    }
    let r = cap_lisp(&["check"], &module(&format!("(cond-expand (else{forms}))")));
    assert_eq!(r.codes(), vec!["R010"], "{}", r.stderr);
}

#[test]
fn a_version_requirement_compares_with_its_operator() {
    for (requirement, holds) in [
        ("(version p >= \"a97ddb2\")", true),
        ("(version p = \"a97ddb2\")", true),
        ("(version p != \"a97ddb2\")", false),
        ("(version p < \"a97ddb2\")", false),
        ("(version q >= \"0\")", false),
    ] {
        let source = module(&format!(
            "(cond-expand ({requirement} (def ^:const w i32 1)) (else (def ^:const w i32 0)))"
        ));
        let r = cap_lisp(
            &[
                "check",
                "--target",
                "rv64imac",
                "--allow-draft",
                "p=a97ddb2",
            ],
            &source,
        );
        assert_eq!(r.status, 0, "{requirement}: {}", r.stderr);
        let expected = if holds {
            "(def ^:const w i32 1)\n"
        } else {
            "(def ^:const w i32 0)\n"
        };
        assert!(r.stdout.ends_with(expected), "{requirement}: {}", r.stdout);
    }
    let r = cap_lisp(
        &["check", "--target", "rv64imac"],
        &module(
            "(cond-expand ((version p ~ \"1\") (def ^:const w i32 1)) (else (def ^:const w i32 0)))",
        ),
    );
    assert_eq!(r.codes(), vec!["E002"], "{}", r.stderr);
}
