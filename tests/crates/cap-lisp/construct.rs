// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap_lisp, root};

const DECLARATIONS: &str = "(record point [x u32, y u32])
(record boxed [f (own u32)])
(declare look [r (lease read u32)] unit)";

fn check(functions: &str) -> crate::Run {
    cap_lisp(
        &["check", "--target", "rv64imac"],
        &format!("(ns m)\n{DECLARATIONS}\n{functions}\n"),
    )
}

fn accepted(functions: &str) -> String {
    let r = check(functions);
    assert_eq!(r.status, 0, "{functions}\n{}", r.stderr);
    r.stdout
}

fn rejected(functions: &str, code: &str, says: &str) {
    let r = check(functions);
    assert_eq!(r.codes(), vec![code], "{functions}\n{}", r.stderr);
    assert!(r.stderr.contains(says), "{functions}\n{}", r.stderr);
}

#[test]
fn make_builds_each_kind_of_value() {
    accepted("(defn a [v u32] point (make point {:y v, :x v}))");
    accepted("(defn a [v u32] (array u32 2) (make (array u32 2) v (the u32 1)))");
    accepted("(defn a [v u32] (tuple u32 bool) (make (tuple u32 bool) v false))");
    accepted("(defn a [v u32] (option u32) (make (option u32) v))");
    accepted("(defn a [] (option u32) (make (option u32)))");
    accepted("(defn a [] boxed (make boxed {:f (cap-alloc u32)}))");
}

#[test]
fn a_record_names_each_field_once() {
    let f = "(defn a [v u32] point";
    accepted(&format!("{f} (make point {{:x v}}))"));
    rejected(
        "(defn a [] boxed (make boxed))",
        "E005",
        "no value for field `f`, whose type cannot be zero",
    );
    rejected(
        &format!("{f} (make point {{:x v, :x v, :y v}}))"),
        "E005",
        "field `x` is given twice",
    );
    rejected(
        &format!("{f} (make point {{:x v, :y v, :z v}}))"),
        "E005",
        "`point` has no field `z`",
    );
    rejected(
        &format!("{f} (make point (x v) (y v)))"),
        "E005",
        "a record is made from a map, (make T {:field value, ...})",
    );
    rejected(
        &format!("{f} (make point {{x v, :y v}}))"),
        "E005",
        "a record's field is a keyword, :field",
    );
    rejected(
        &format!("{f} (make point {{:x v, :y true}}))"),
        "E005",
        "expected u32, found bool",
    );
}

#[test]
fn arrays_tuples_and_options_take_their_count() {
    accepted("(defn a [v u32] (array u32 3) (make (array u32 3) v v))");
    rejected(
        "(defn a [v u32] (array u32 2) (make (array u32 2) v v v))",
        "E005",
        "takes 2 elements; this gives 3",
    );
    rejected(
        "(defn a [] (array (own u32) 2) (make (array (own u32) 2) (cap-alloc u32)))",
        "E005",
        "takes 2 elements; this gives 1",
    );
    rejected(
        "(defn a [v u32] (tuple u32 bool) (make (tuple u32 bool) v v))",
        "E005",
        "expected bool, found u32",
    );
    rejected(
        "(defn a [v u32] (option u32) (make (option u32) v v))",
        "E005",
        "takes one value, or none for empty",
    );
    rejected(
        "(defn a [v u32] u32 (make u32 v))",
        "E005",
        "`u32` is none of these",
    );
}

#[test]
fn if_some_binds_in_one_arm_and_some_tests() {
    let out = accepted("(defn a [o (option u32)] u32 (if-some [x o] x (the u32 0)))");
    assert!(out.contains("(if-some [x o] x (the u32 0))"), "{out}");
    accepted("(defn a [o (option u32)] bool (some? o))");
    let out = accepted(
        "(defn a [o (option (own u32))] bool (some? o))\n\
         (defn b [o (option (own u32))] u32 (if-some [p o] (deref p) (the u32 0)))",
    );
    assert!(out.contains("bool (some? o))"), "{out}");
    assert!(out.contains("(if-some [p (move o)]"), "{out}");
    rejected(
        "(defn a [v u32] u32 (if-some [x v] x (the u32 0)))",
        "E005",
        "`if-some` takes an option",
    );
    rejected(
        "(defn a [v u32] bool (some? v))",
        "E005",
        "`some?` takes an option",
    );
}

#[test]
fn leases_flow_through_constructors() {
    rejected(
        "(defn a [x u32, q (lease read u32)] (option (lease read u32)) (make (option (lease read u32)) (borrow x)))",
        "L005",
        "",
    );
    rejected(
        "(defn a [x u32] unit (let [r (make (option (lease read u32)) (borrow-mut x))] \
         (set! x 2) (if-some [q r] (look q) unit)))",
        "L003",
        "",
    );
    rejected(
        "(defn a [x u32] unit (let [^:mut r (make (option (lease read u32)) (borrow x))] \
         (let [y (the u32 5)] (set! r (make (option (lease read u32)) (borrow y)))) (if-some [q r] (look q) unit)))",
        "L004",
        "",
    );
    accepted(
        "(defn a [x u32] unit (let [r (make (option (lease read u32)) (borrow x))] \
         (if-some [q r] (look q) unit)))",
    );
}

#[test]
fn a_template_binder_in_if_some_is_renamed() {
    let out = accepted(
        "(defmacro or-zero [o] `(if-some [v ~o] v (the u32 0)))\n\
         (defn a [v (option u32)] u32 (or-zero v))",
    );
    assert!(out.contains("(if-some [v~1 v] v~1 (the u32 0))"), "{out}");
}

#[test]
fn constructor_lowerings_match_their_goldens() {
    let path = root().join("tests/crates/cap-lisp/data/construct/construct.lisp");
    let source = std::fs::read_to_string(&path).unwrap();
    for target in ["rv64imac", "rv32imac"] {
        let r = crate::lower::lower_with(&[target], &source);
        assert_eq!(r.status, 0, "{}", r.stderr);
        let golden = path.with_extension(format!("{target}.lowered"));
        crate::bless(&golden, &r.stdout);
        let expected = std::fs::read_to_string(&golden).unwrap_or_default();
        assert_eq!(r.stdout, expected, "{} differs", golden.display());
    }
}

#[test]
fn a_built_in_form_name_cannot_be_declared() {
    for decl in [
        "(declare make [] u32)",
        "(defn field [] u32 (the u32 1))",
        "(def index u32 (the u32 1))",
        "(defmacro some? [x] x)",
    ] {
        rejected(decl, "E002", "is a built-in form");
    }
    accepted("(record make [x u32])");
}

#[test]
fn a_tuple_element_is_a_field_by_number() {
    accepted(
        "(defn a [v u64] u64 (let [^:mut t (make (tuple u8 u64) (the u8 1) v)] \
         (begin (set! (field t 1) (add.wrap (field t 1) (cast u64 (field t 0)))) (field t 1))))",
    );
    rejected(
        "(defn a [t (tuple u8 u64)] u8 (field t 2))",
        "E005",
        "has no element `2`",
    );
    rejected(
        "(defn a [t (tuple u8 u64)] u8 (field t x))",
        "E005",
        "has no element `x`",
    );
    rejected(
        "(declare sink [o (own u32)] unit)\n\
         (defn a [t (tuple (own u32) u32)] u32 (begin (sink (move (field t 0))) (field t 1)))",
        "L001",
        "",
    );
}

#[test]
fn a_union_is_made_from_one_field() {
    let u = "(union u {:repr :c} [f f32, i u32])";
    accepted(&format!(
        "{u}\n(defn a [x f32] u32 (let [r (make u {{:f x}})] (field r i)))"
    ));
    accepted(&format!("{u}\n(defn a [] u (make u))"));
    rejected(
        &format!("{u}\n(defn a [x f32] u (make u {{:f x, :i (the u32 1)}}))"),
        "E005",
        "gives more than one field of a union",
    );
}
