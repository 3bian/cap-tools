// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

use crate::{bin, opt, run, scratch, tools};

const CHAIN: &str = "(view chain [origin id] (select [id id] {:from origin}) (select [origin parent] {:from origin, :join [chain]}))";

fn node_with_head(facts: &str, head: &str) -> u64 {
    let needle = format!(" list {head} ");
    let line = facts
        .lines()
        .find(|l| l.starts_with("(facts node [") && l.contains(&needle))
        .unwrap_or_else(|| panic!("no {head} node"));
    line.split_whitespace().nth(3).unwrap().parse().unwrap()
}

fn chain(dir: &Path, facts: &[&str], node: u64) -> Vec<(String, String, u64, u64)> {
    tools();
    let mut args: Vec<String> = facts.iter().map(|f| f.to_string()).collect();
    args.push(CHAIN.to_string());
    args.push(format!(
        "(select [kind name start end] {{:from node_origin, :join [chain origin], :where (eq node {node})}})"
    ));
    let a: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = run(&bin("cap-query"), dir, &a, "");
    assert_eq!(r.status, 0, "{}", r.stderr);
    r.stdout
        .lines()
        .filter(|l| l.trim_start().starts_with('['))
        .map(|l| {
            let w: Vec<&str> = l.trim().trim_matches(['[', ']', ')']).split(' ').collect();
            (
                w[0].to_string(),
                w[1].trim_matches('"').to_string(),
                w[2].parse().unwrap(),
                w[3].parse().unwrap(),
            )
        })
        .collect()
}

fn span(text: &str, part: &str) -> (u64, u64) {
    let s = text.find(part).unwrap_or_else(|| panic!("no {part}")) as u64;
    (s, s + part.len() as u64)
}

#[test]
fn sh1add_traces_to_its_rule_and_both_instructions() {
    let dir = scratch("trace-sh1add");
    let input = "(.section \".text\" {:flags \"ax\"})\n(label f)\n(slli t0 a0 1)\n(add a0 t0 a1)\n(jalr zero ra 0)\n";
    let r = opt(
        &dir,
        &["--target", "rv64imac_zba", "--facts", "opt.facts"],
        input,
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    std::fs::write(dir.join("opt.s.lisp"), &r.stdout).unwrap();
    tools();
    let a = run(
        &bin("cap-as"),
        &dir,
        &[
            "--target",
            "rv64imac_zba",
            "--facts",
            "as.facts",
            "-o",
            "x.o",
            "opt.s.lisp",
        ],
        "",
    );
    assert_eq!(a.status, 0, "{}", a.stderr);
    let as_facts = std::fs::read_to_string(dir.join("as.facts")).unwrap();
    let opt_facts = std::fs::read_to_string(dir.join("opt.facts")).unwrap();
    let node = node_with_head(&as_facts, "sh1add");
    assert!(
        opt_facts.contains(&format!(
            "(facts rule_fired [0 {node} \"shift-add-zba\" combine])"
        )),
        "{opt_facts}"
    );
    let c = chain(&dir, &["opt.facts", "as.facts"], node);
    assert!(
        c.iter().any(|o| o.0 == "rule" && o.1 == "shift-add-zba"),
        "{c:?}"
    );
    for part in ["(slli t0 a0 1)", "(add a0 t0 a1)"] {
        let (s, e) = span(input, part);
        assert!(
            c.iter().any(|o| o.0 == "file-span" && o.2 == s && o.3 == e),
            "{part} not reached: {c:?}"
        );
    }
}

#[test]
fn inlined_nodes_keep_the_callee_and_the_call_site() {
    let dir = scratch("trace-inline");
    let input = "(ns m)\n(defn sq [x u32] u32 (mul.wrap x x))\n(defn f [a u32] u32 (sq a))\n";
    let r = opt(&dir, &["--facts", "opt.facts"], input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    tools();
    let c = run(
        &bin("cap-lisp"),
        &dir,
        &["check", "--facts", "check.facts"],
        &r.stdout,
    );
    assert_eq!(c.status, 0, "{}", c.stderr);
    let check_facts = std::fs::read_to_string(dir.join("check.facts")).unwrap();
    let inlined: u64 = check_facts
        .lines()
        .filter(|l| l.starts_with("(facts node [") && l.contains(" list mul.wrap "))
        .nth(1)
        .unwrap()
        .split_whitespace()
        .nth(3)
        .unwrap()
        .parse()
        .unwrap();
    let origins = chain(&dir, &["opt.facts", "check.facts"], inlined);
    assert!(origins.iter().any(|o| o.0 == "inline"), "{origins:?}");
    let callee = span(input, "(mul.wrap x x)");
    let call = span(input, "(sq a)");
    for (what, (s, e)) in [("callee", callee), ("call site", call)] {
        assert!(
            origins
                .iter()
                .any(|o| o.0 == "file-span" && o.2 == s && o.3 == e),
            "{what} not reached: {origins:?}"
        );
    }
}

#[test]
fn every_rule_that_fires_writes_rule_fired_and_a_rule_origin() {
    let dir = scratch("trace-rules");
    let input = "(ns m)\n(declare poke [x u32] unit)\n(defn f [x u32] u32 (let [k (the u32 1)] (if (eq (the u32 1) (the u32 1)) (begin (poke x) (return x) (poke x)) x) (add.wrap x (mul.wrap (the u32 2) (the u32 3)))))\n";
    let r = opt(&dir, &["--facts", "opt.facts"], input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let facts = std::fs::read_to_string(dir.join("opt.facts")).unwrap();
    for rule in [
        "fold-constant",
        "dead-branch",
        "dead-binding",
        "dead-after-exit",
    ] {
        assert!(
            facts.contains(&format!("\"{rule}\" opt])")),
            "no rule_fired for {rule}:\n{facts}"
        );
        assert!(
            facts.contains(" rule ") && facts.contains(&format!("\"{rule}\"])")),
            "no rule origin for {rule}"
        );
    }
    tools();
    let q = run(
        &bin("cap-query"),
        &dir,
        &["opt.facts", "(select [rule] {:from rule_fired})"],
        "",
    );
    assert_eq!(q.status, 0, "{}", q.stderr);
    for rule in [
        "fold-constant",
        "dead-branch",
        "dead-binding",
        "dead-after-exit",
    ] {
        assert!(q.stdout.contains(&format!("\"{rule}\"")), "{}", q.stdout);
    }
}

fn fired_rows(facts: &str) -> Vec<(u64, String)> {
    facts
        .lines()
        .filter(|l| l.starts_with("(facts rule_fired ["))
        .map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w[3].parse().unwrap(), w[4].trim_matches('"').to_string())
        })
        .collect()
}

fn head_of(facts: &str, id: u64) -> String {
    let needle = format!("(facts node [0 {id} ");
    let line = facts
        .lines()
        .find(|l| l.starts_with(&needle))
        .unwrap_or_else(|| panic!("no node {id} in the reader's facts"));
    line.split_whitespace().nth(7).unwrap().to_string()
}

#[test]
fn rule_fired_names_the_readers_nodes() {
    let dir = scratch("trace-ids");
    let input = "(.section \".text\" {:flags \"ax\"})\n(label f)\n(slli t0 a0 1)\n(add a0 t0 a1)\n(jal zero .L1)\n(label .L1)\n(blt a0 a1 .L2)\n(jal zero .L3)\n(label .L2)\n(xori t1 a2 -1)\n(and a0 a0 t1)\n(label .L3)\n(jalr zero ra 0)\n";
    let r = opt(
        &dir,
        &["--target", "rv64imac_zba_zbb", "--facts", "opt.facts"],
        input,
    );
    assert_eq!(r.status, 0, "{}", r.stderr);
    std::fs::write(dir.join("opt.s.lisp"), &r.stdout).unwrap();
    tools();
    let a = run(
        &bin("cap-as"),
        &dir,
        &[
            "--target",
            "rv64imac_zba_zbb",
            "--facts",
            "as.facts",
            "-o",
            "x.o",
            "opt.s.lisp",
        ],
        "",
    );
    assert_eq!(a.status, 0, "{}", a.stderr);
    let opt_facts = std::fs::read_to_string(dir.join("opt.facts")).unwrap();
    let as_facts = std::fs::read_to_string(dir.join("as.facts")).unwrap();
    let mut seen: Vec<(String, String)> = fired_rows(&opt_facts)
        .into_iter()
        .map(|(id, rule)| (rule, head_of(&as_facts, id)))
        .collect();
    seen.sort();
    let expected = [
        ("and-not-zbb", "andn"),
        ("branch-over-jump", "bge"),
        ("jump-to-next", "label"),
        ("shift-add-zba", "sh1add"),
    ];
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    assert_eq!(seen, expected, "{}", r.stdout);

    let input = "(ns m)\n(declare poke [x u32] unit)\n(defn f [] u32 (add.wrap (the u32 2) (the u32 3)))\n(defn sq [x u32] u32 (mul.wrap x x))\n(defn g [x u32] u32 (let [k (the u32 1)] (poke x) (sq x)))\n";
    let r = opt(&dir, &["--facts", "src.facts"], input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let c = run(
        &bin("cap-lisp"),
        &dir,
        &["check", "--facts", "check.facts"],
        &r.stdout,
    );
    assert_eq!(c.status, 0, "{}", c.stderr);
    let src_facts = std::fs::read_to_string(dir.join("src.facts")).unwrap();
    let check_facts = std::fs::read_to_string(dir.join("check.facts")).unwrap();
    let mut seen: Vec<(String, String)> = fired_rows(&src_facts)
        .into_iter()
        .map(|(id, rule)| (rule, head_of(&check_facts, id)))
        .collect();
    seen.sort();
    let expected = [
        ("dead-binding", "let"),
        ("fold-constant", "the"),
        ("inline", "the"),
    ];
    let expected: Vec<(String, String)> = expected
        .iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
    assert_eq!(seen, expected, "{}", r.stdout);
}
