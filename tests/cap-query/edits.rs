// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{ok, query, rows, scratch_dir, write};

const SOURCE: &str = "(ns m)\n\n; old-name is called twice\n(defn f []\n  (old-name 1)   ; keep this comment\n  (debug-print \"old-name\")\n  (old-name (raw-load u8 p)))\n";

#[test]
fn rename_keeps_every_other_byte() {
    let dir = scratch_dir("rename");
    let s = write(&dir, "m.lisp", SOURCE);
    ok(
        &dir,
        &[
            "--source",
            &s,
            "(update node {:set {atom \"new-name\"}, :where (and (eq kind symbol) (eq atom \"old-name\"))})",
        ],
    );
    let after = std::fs::read_to_string(&s).unwrap();
    assert_eq!(after, SOURCE.replace("(old-name", "(new-name"));
}

#[test]
fn wrap_with_a_pattern() {
    let dir = scratch_dir("wrap");
    let s = write(
        &dir,
        "m.lisp",
        "(f (raw-load u8 p) ; c\n   (raw-load u16 (raw-load u32 q)))\n",
    );
    ok(
        &dir,
        &[
            "--source",
            &s,
            "(update node {:set {form '(checked-load ?t ?p)}, :where (match form '(raw-load ?t ?p))})",
        ],
    );
    let after = std::fs::read_to_string(&s).unwrap();
    assert_eq!(
        after,
        "(f (checked-load u8 p) ; c\n   (checked-load u16 (checked-load u32 q)))\n"
    );
}

#[test]
fn insert_after_the_header_and_inside_lists() {
    let dir = scratch_dir("insert");
    let s = write(&dir, "m.lisp", "(ns m)\n(defn f [] (g))\n");
    ok(
        &dir,
        &[
            "--source",
            &s,
            "(insert {:into node, :after 0} '(import mem [copy-caps]))",
        ],
    );
    assert_eq!(
        std::fs::read_to_string(&s).unwrap(),
        "(ns m)\n(import mem [copy-caps])\n(defn f [] (g))\n"
    );
    let s = write(&dir, "n.lisp", "(a)\n(b c)\n");
    ok(
        &dir,
        &[
            "--source",
            &s,
            "(insert {:into node, :last-in 2} 'd) (insert {:into node, :first-in 0} 'z)",
        ],
    );
    assert_eq!(std::fs::read_to_string(&s).unwrap(), "(z a)\n(b c d)\n");
}

#[test]
fn dry_run_lists_and_changes_nothing() {
    let dir = scratch_dir("dry");
    let s = write(&dir, "m.lisp", SOURCE);
    let out = ok(
        &dir,
        &[
            "--dry-run",
            "--source",
            &s,
            "(delete {:from node, :where (match form '(debug-print _))})",
        ],
    );
    assert!(out.starts_with("(relation node [unit u64, id u64"), "{out}");
    let got = rows(&out);
    assert_eq!(got.len(), 1, "{out}");
    assert!(got[0].contains(" list debug-print "), "{out}");
    assert_eq!(std::fs::read_to_string(&s).unwrap(), SOURCE);
    ok(
        &dir,
        &[
            "--source",
            &s,
            "(delete {:from node, :where (match form '(debug-print _))})",
        ],
    );
    assert_eq!(
        std::fs::read_to_string(&s).unwrap(),
        SOURCE.replace("  (debug-print \"old-name\")\n", "")
    );
}

#[test]
fn derived_relations_are_read_only() {
    let dir = scratch_dir("readonly");
    let r = query(&dir, &["(delete {:from insn, :where (eq address 0)})"]);
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("Q003") && r.stderr.contains("`insn` is read-only"),
        "{}",
        r.stderr
    );
    let s = write(&dir, "m.lisp", SOURCE);
    let r = query(
        &dir,
        &[
            "--source",
            &s,
            "(update node {:set {kind list}, :where (eq id 1)})",
        ],
    );
    assert!(r.stderr.contains("Q003"), "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&s).unwrap(), SOURCE);
}

#[test]
fn an_edit_that_breaks_the_file_is_refused() {
    let dir = scratch_dir("breaks");
    let s = write(&dir, "m.lisp", "(a b)\n");
    let r = query(
        &dir,
        &[
            "--source",
            &s,
            "(update node {:set {atom \"x)\"}, :where (eq atom \"b\")})",
        ],
    );
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("Q004"), "{}", r.stderr);
    assert_eq!(std::fs::read_to_string(&s).unwrap(), "(a b)\n");
}

#[test]
fn edits_renumber_and_get_edit_origins() {
    let dir = scratch_dir("origins");
    let s = write(&dir, "m.lisp", "(f (raw-load u8 p))\n(g)\n");
    let facts = dir.join("after.facts");
    let facts = facts.to_str().unwrap();
    ok(
        &dir,
        &[
            "--source",
            &s,
            "--facts",
            facts,
            "(update node {:set {form '(checked-load ?t ?p wide)}, :where (match form '(raw-load ?t ?p))})",
        ],
    );
    let out = ok(
        &dir,
        &[
            facts,
            "(select [id atom] {:from node, :where (eq kind symbol), :order-by id})",
        ],
    );
    assert_eq!(
        rows(&out),
        vec![
            "1 \"f\"",
            "3 \"checked-load\"",
            "4 \"u8\"",
            "5 \"p\"",
            "6 \"wide\"",
            "8 \"g\""
        ],
        "{out}"
    );
    let out = ok(
        &dir,
        &[
            facts,
            "(view edits [origin] (select [id] {:from origin, :where (eq kind edit)}))",
            "(select [node] {:from node_origin, :join edits, :order-by node})",
        ],
    );
    assert_eq!(rows(&out), vec!["2", "3", "4", "5", "6"], "{out}");
    let out = ok(
        &dir,
        &[
            facts,
            "(select [name] {:from origin, :where (eq kind edit)})",
        ],
    );
    assert!(out.contains("checked-load"), "{out}");
}

#[test]
fn a_failing_file_stops_every_write() {
    let dir = scratch_dir("atomic");
    let a = write(&dir, "a.lisp", "(f (raw-load u8 p))\n");
    let b = write(&dir, "b.lisp", "(raw-load u8 p)\n");
    let r = query(
        &dir,
        &[
            "--source",
            &a,
            "--source",
            &b,
            "(update node {:set {form '(checked-load ?t ?p)}, :where (match form '(raw-load ?t ?p))})",
            "(update node {:set {atom \"q)\"}, :where (and (eq unit 1) (eq atom \"p\"))})",
        ],
    );
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.stderr.contains("Q004"), "{}", r.stderr);
    assert_eq!(
        std::fs::read_to_string(&a).unwrap(),
        "(f (raw-load u8 p))\n"
    );
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "(raw-load u8 p)\n");
}
