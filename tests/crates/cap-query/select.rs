// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{ok, query, rows, scratch_dir, write};
use std::path::Path;

#[test]
fn bad_statement_names_the_keyword() {
    let dir = scratch_dir("bad");
    let r = query(&dir, &["(select [a] {:form node})"]);
    assert_eq!(r.status, 1, "{}", r.stderr);
    assert!(r.stderr.contains("Q001"), "{}", r.stderr);
    assert!(r.stderr.contains("`:form`"), "{}", r.stderr);
    assert!(r.stderr.contains("expected :from, :join"), "{}", r.stderr);
}

#[test]
fn old_shapes_name_the_new_shape() {
    let dir = scratch_dir("old-shapes");
    for (old, new) in [
        (
            "(select (a) :from node)",
            "(select [columns] {:from relation",
        ),
        (
            "(update node :set ((atom \"x\")) :where (eq id 1))",
            "(update relation {:set {column value}, :where cond})",
        ),
        (
            "(delete :from node :where (eq id 1))",
            "(delete {:from relation, :where cond})",
        ),
        (
            "(insert :into node :after 0 '(x))",
            "(insert {:into relation, :after id} 'datum ...)",
        ),
    ] {
        let r = query(&dir, &[old]);
        assert_eq!(r.status, 1, "{old}: {}", r.stderr);
        assert!(r.stderr.contains("Q001"), "{old}: {}", r.stderr);
        assert!(r.stderr.contains(new), "{old}: {}", r.stderr);
    }
}

#[test]
fn grammar_rejects() {
    let dir = scratch_dir("grammar");
    let cases = [
        "(select a :from node)",
        "(select [a] {:from node, :limit -1})",
        "(select [a] {:from node, :where (frob a)})",
        "(select [a] {:from node, :where (eq a)})",
        "(select [a] {:from node, :where (match form (x))})",
        "(select [a] {:from node, :where (match form '(x ?a ?a))})",
        "(select [a] {:from node, :from file})",
        "(select [a] {:from node, :where})",
        "(select [a] {:from node, :order-by (desc a)})",
        "(select [a] {:where (eq a 1)})",
        "(update node {:set {atom \"x\", atom \"y\"}, :where (eq id 1)})",
        "(insert {:into node, :after 0, :before 1} '(x))",
        "(select [(avg a)] {:from node})",
        "(update node :set ((atom \"x\")))",
        "(insert {:into node, :after 0} (x))",
        "(view v (a))",
        "(frob)",
        "(42)",
    ];
    for c in cases {
        let r = query(&dir, &[c]);
        assert_eq!(r.status, 1, "{c}: {}", r.stderr);
        assert!(r.stderr.contains("Q001"), "{c}: {}", r.stderr);
    }
    let r = query(&dir, &["(select [a] {:from nothing})"]);
    assert!(r.stderr.contains("Q002"), "{}", r.stderr);
}

const FACTS: &str = r#"
(relation file [id u64, path str, length u64, hash u64] {:key [id]})
(relation origin [unit u64, id u64, kind sym, parent u64, file u64
                 start u64, end u64, name str] {:key [unit id]})
(relation node_origin [unit u64, node u64, origin u64, role sym]
                      {:key [unit node origin]})
(facts file [7 "a.c" 100 1] [8 "b.c" 50 2])
(facts origin [0 7 file-span 7 7 10 20 ""] [0 8 file-span 8 8 0 5 ""] [0 9 synthetic 9 0 0 0 "x"])
(facts node_origin [0 1 7 primary] [0 2 8 primary] [0 3 9 primary])
"#;

#[test]
fn join_on_shared_columns() {
    let dir = scratch_dir("join");
    let f = write(&dir, "f.facts", FACTS);
    let out = ok(
        &dir,
        &[
            &f,
            "(select [id path] {:from node_origin, :join [origin file]})",
        ],
    );
    let mut got = rows(&out);
    got.sort();
    assert_eq!(got, vec!["7 \"a.c\"", "8 \"b.c\""], "{out}");
    assert!(
        out.starts_with("(relation result [id u64, path str])\n(facts result"),
        "{out}"
    );
}

#[test]
fn conditions_order_limit_aggregates() {
    let dir = scratch_dir("aggregate");
    let f = write(&dir, "f.facts", FACTS);
    let out = ok(
        &dir,
        &[
            &f,
            "(select [id start] {:from origin, :where (and (ge start 0) (ne kind synthetic)), :order-by [start :desc]})",
        ],
    );
    assert_eq!(rows(&out), vec!["7 10", "8 0"]);
    let out = ok(
        &dir,
        &[
            &f,
            "(select [path] {:from file, :where (contains path \".c\"), :order-by path, :limit 1})",
        ],
    );
    assert_eq!(rows(&out), vec!["\"a.c\""]);
    let out = ok(
        &dir,
        &[
            &f,
            "(select [kind (count id) (max end)] {:from origin, :group-by [kind], :order-by kind})",
        ],
    );
    assert_eq!(rows(&out), vec!["file-span 2 20", "synthetic 1 0"], "{out}");
    let out = ok(
        &dir,
        &[&f, "(select [(count id) (sum length)] {:from file})"],
    );
    assert_eq!(rows(&out), vec!["2 150"]);
    let out = ok(
        &dir,
        &[&f, "(select [(count id)] {:from file, :where (eq id 99)})"],
    );
    assert_eq!(rows(&out), vec!["0"]);
    let r = query(&dir, &[&f, "(select [kind (count id)] {:from origin})"]);
    assert!(
        r.stderr.contains("Q001") && r.stderr.contains("group-by"),
        "{}",
        r.stderr
    );
}

#[test]
fn reachability_terminates_on_cycles() {
    let dir = scratch_dir("reach");
    let f = write(
        &dir,
        "calls.facts",
        "(relation calls [caller sym, callee sym])\n(facts calls [a b] [b c] [c a] [c free] [d e] [e e])\n",
    );
    let out = ok(
        &dir,
        &[
            &f,
            "(view reach [callee] (select [caller] {:from calls, :where (eq callee free)}) (select [caller] {:from calls, :join reach}))",
            "(select [callee] {:from reach, :order-by callee})",
        ],
    );
    assert_eq!(rows(&out), vec!["a", "b", "c"], "{out}");
}

#[test]
fn chain_follows_origins_to_a_span() {
    let dir = scratch_dir("chain");
    let f = write(
        &dir,
        "trace.facts",
        r#"
(relation file [id u64, path str, length u64, hash u64] {:key [id]})
(relation origin [unit u64, id u64, kind sym, parent u64, file u64
                 start u64, end u64, name str] {:key [unit id]})
(relation node_origin [unit u64, node u64, origin u64, role sym]
                      {:key [unit node origin]})
(relation addr_of [unit u64, node u64, offset u64])
(facts file [1 "main.c" 300 9])
(facts origin [0 1 file-span 1 1 120 131 ""] [0 2 inline 1 1 0 0 "call"] [0 3 rule 2 1 0 0 "select"] [0 4 file-span 4 1 5 6 ""])
(facts node_origin [0 5 3 primary] [0 6 4 primary])
(facts addr_of [0 5 420] [0 6 424])
"#,
    );
    let out = ok(
        &dir,
        &[
            &f,
            "(view chain [origin id] (select [id id] {:from origin}) (select [origin parent] {:from origin, :join chain}))",
            "(view files [file path] (select [id path] {:from file}))",
            "(select [kind path start end] {:from addr_of, :join [node_origin chain origin files], :where (and (eq offset 0x1a4) (eq kind file-span))})",
        ],
    );
    assert_eq!(rows(&out), vec!["file-span \"main.c\" 120 131"], "{out}");
}

#[test]
fn pattern_finds_capability_stores() {
    let dir = scratch_dir("pattern");
    let s = write(
        &dir,
        "m.lisp",
        "(ns m)\n; stores\n(defn f [c cap]\n  (cap-store c 1)\n  (cap-store c)\n  (cap-store (g c) 'x)\n  (other c 1))\n",
    );
    let out = ok(
        &dir,
        &[
            "--source",
            &s,
            "(select [id head] {:from node, :where (match form '(cap-store ?c _))})",
        ],
    );
    let got = rows(&out);
    assert_eq!(got.len(), 2, "{out}");
    for r in &got {
        assert!(r.ends_with(" cap-store"), "{out}");
    }
    let out = ok(
        &dir,
        &[
            "--source",
            &s,
            "(select [id] {:from node, :where (and (match form '(cap-store ?c _)) (eq ?c \"(g c)\"))})",
        ],
    );
    assert_eq!(rows(&out).len(), 1, "{out}");
    let r = query(
        &dir,
        &["(select [id] {:from node, :where (match form '(x))})"],
    );
    assert!(r.stderr.contains("Q002"), "{}", r.stderr);
}

#[test]
fn results_are_facts() {
    let dir = scratch_dir("results");
    let f = write(&dir, "f.facts", FACTS);
    let out = ok(&dir, &[&f, "(select [id path] {:from file})"]);
    let r = write(&dir, "r.facts", &out);
    let again = ok(
        &dir,
        &[&r, "(select [path] {:from result, :where (eq id 8)})"],
    );
    assert_eq!(rows(&again), vec!["\"b.c\""]);
}

#[test]
fn join_on_facts_written_by_cap_common() {
    let dir = scratch_dir("join-source");
    let s = write(&dir, "m.lisp", "(a (b c))\n");
    let out = ok(
        &dir,
        &[
            "--source",
            &s,
            "(view spans [id start end] (select [node start end] {:from span}))",
            "(select [id start end] {:from node, :join spans, :where (eq atom \"c\")})",
        ],
    );
    assert_eq!(rows(&out), vec!["4 6 7"], "{out}");
    let out = ok(
        &dir,
        &[
            "--source",
            &s,
            "(view files [file path] (select [id path] {:from file}))",
            "(select [path start] {:from span, :join files, :where (eq node 2)})",
        ],
    );
    assert_eq!(rows(&out).len(), 1, "{out}");
    assert!(rows(&out)[0].ends_with("m.lisp\" 3"), "{out}");
}

#[test]
fn why_is_a_lease_still_live() {
    let dir = scratch_dir("leases");
    let facts = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crates/cap-lisp/data/leases/conflict.facts");
    let facts = facts.to_str().unwrap();
    let error = ok(
        &dir,
        &[
            facts,
            "(select [loan point] {:from lease_error, :where (eq code L003)})",
        ],
    );
    assert_eq!(rows(&error), vec!["1 4"]);
    let live = ok(
        &dir,
        &[
            facts,
            "(view flows [sub] (select [origin] {:from loan_issued_at, :where (eq loan 1)}) (select [sup] {:from subset_base, :join flows}))",
            "(view holders [origin] (select [sub] {:from flows}))",
            "(select [point] {:from region_live_at, :join holders, :order-by point})",
        ],
    );
    assert_eq!(rows(&live), vec!["2", "3", "4", "5", "6", "7"]);
}

#[test]
fn qry_tst_003_cyclic_two_compartment_mutual_callback_bounded_graph() {
    use cap_query::graph::Graph;

    // Two compartments A (0) <-> B (1) with mutual callbacks plus a confused-deputy
    // sink C (2) holding interrupt-disabled privileged authority.
    let mut g = Graph::new(3);
    g.set_node(0, 512, 1, false); // A: 512B stack, 1 trusted frame
    g.set_node(1, 256, 1, false); // B: 256B stack, 1 trusted frame
    g.set_node(2, 128, 1, true); // C: 128B stack, 1 trusted frame, interrupts-disabled
    assert!(g.add_edge(0, 1, 64, 1, false)); // A -> B cross-compartment call
    assert!(g.add_edge(1, 0, 64, 1, false)); // B -> A mutual callback (cycle!)
    assert!(g.add_edge(1, 2, 32, 1, true)); // B -> C confused-deputy call

    let reach = g.reachable(0, 64);
    assert!(
        reach.cycle_detected,
        "must detect A <-> B mutual callback cycle"
    );
    assert!(!reach.fuel_exhausted, "must terminate cleanly within fuel");
    assert!(reach.reached[0] && reach.reached[1] && reach.reached[2]);
    assert!(
        reach.flag_reached,
        "must detect interrupt-disabled sink reachability"
    );

    let fold = g.max_weighted_path(0, 64);
    assert!(
        fold.cycle_detected,
        "weighted path fold must memoize cycle without infinite loop"
    );
    assert!(!fold.fuel_exhausted);
    // Max simple path A -> B -> C: stack = 512 + 64 + 256 + 32 + 128 = 992, frames = 1+1+1+1+1 = 5
    assert_eq!(fold.max_weight, 992);
    assert_eq!(fold.max_secondary, 5);
    assert!(fold.flag_on_path);

    // Exhausting fuel fails deterministically without hanging.
    let starved = g.reachable(0, 1);
    assert!(starved.fuel_exhausted);

    // Task 1.4: Indirect function-pointer / __cheri_callback conservative expansion + fail-closed flag.
    let mut ig = Graph::new(3);
    ig.mark_indirect_call(0);
    ig.mark_callback_target(2);
    ig.set_node(2, 64, 1, true);
    let ireach = ig.reachable(0, 32);
    assert!(ireach.indirect_call_reached);
    assert!(
        ireach.reached[2],
        "indirect call must conservatively reach callback target"
    );
    assert!(ireach.flag_reached);
}

#[test]
fn whole_tree_manifest_queries_reachability_tier_and_callee_blame() {
    let dir = scratch_dir("manifest-query");
    let manifest = write(
        &dir,
        "app.build.lisp",
        "(build-manifest {:version 1 :output \"app\" :units []})\n",
    );
    write(
        &dir,
        "app.facts",
        r#"(relation unsafe_region [unit u64, node u64, function str, ignores sym] {:key [unit node ignores]})
(relation reachability_tier [unit u64, node u64, function str, tier sym] {:key [unit node]})
(relation callee_blame [unit u64, callee str, count u64, tier sym] {:key [unit callee]})
(facts unsafe_region [0 10 "handle_packet" spatial] [0 20 "init_boot" spatial])
(facts reachability_tier [0 10 "handle_packet" attack-surface] [0 20 "init_boot" init-only])
(facts callee_blame [0 "ext_parse" 5 attack-surface] [0 "ext_init" 1 init-only])
"#,
    );

    let out_surface = ok(
        &dir,
        &[
            "--manifest",
            &manifest,
            "(select [function ignores tier] {:from unsafe_region, :join reachability_tier, :where (eq tier attack-surface)})",
        ],
    );
    assert_eq!(
        rows(&out_surface),
        vec!["\"handle_packet\" spatial attack-surface"],
        "{out_surface}"
    );

    let out_blame = ok(
        &dir,
        &[
            "--manifest",
            &manifest,
            "(select [callee count tier] {:from callee_blame, :order-by count})",
        ],
    );
    assert_eq!(
        rows(&out_blame),
        vec!["\"ext_init\" 1 init-only", "\"ext_parse\" 5 attack-surface"],
        "{out_blame}"
    );
}

#[test]
fn query_infer_finding_relation_rows() {
    let dir = scratch_dir("infer-finding-query");
    let facts = write(
        &dir,
        "port.facts",
        r#"(relation infer_finding [unit u64, file str, line u64, function str, domain sym, kind sym, severity sym, verdict sym, enforced_by sym, subject str, detail str, action str] {:key [unit file line function domain kind subject]})
(facts infer_finding
  [0 "port.lisp" 4 "to_int" purecap pointer-to-int-cast warning unproven hardware-cheri "p" "pointer-to-int cast" "use uintptr_t"]
  [0 "port.lisp" 9 "copy_buf" spatial unresolved-cross-tu warning unproven none "sink" "unresolved site" "add contract"])
"#,
    );
    let out = ok(
        &dir,
        &[
            &facts,
            "(select [function domain kind] {:from infer_finding, :where (eq domain purecap)})",
        ],
    );
    assert_eq!(
        rows(&out),
        vec!["\"to_int\" purecap pointer-to-int-cast"],
        "{out}"
    );
}
