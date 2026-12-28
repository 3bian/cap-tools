// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use cap_common::facts::reader::Reader as Facts;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::cap_lisp;

const SOURCE: &str = "(ns m)
(defmacro twice [e] `(add.wrap ~e ~e))
(def base u32 (the u32 3))
(defn leaf [x u32] u32 (twice (add.wrap x base)))
(defn middle [y u32] u32 (let [z (the u32 (leaf y))] (add.wrap z (leaf z))))
(defn top [] u32 (middle (the u32 1)))
";

fn scratch(label: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("facts-{label}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn facts_of(args: &[&str], input: &str, label: &str) -> PathBuf {
    let path = scratch(label).join("out.facts");
    let mut all: Vec<&str> = args.to_vec();
    let p = path.to_str().unwrap().to_string();
    all.push("--facts");
    all.push(&p);
    let r = cap_lisp(&all, input);
    assert_eq!(r.status, 0, "{}", r.stderr);
    path
}

fn read_back(path: &Path) -> u64 {
    let dir = path.parent().unwrap().to_str().unwrap().as_bytes().to_vec();
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let input = Input::new(&mut system, file, None, 4).ok().unwrap();
    let nodes = Nodes::new(&mut system, &dir, 4).ok().unwrap();
    let mut facts = Facts::new(Reader::new(input, 0, Limits::new()), nodes);
    loop {
        match facts.facts(&mut system) {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(e) => panic!("{}: {}", path.display(), e.code()),
        }
    }
    facts.rows
}

fn rows(path: &Path, relation: &str) -> Vec<String> {
    let prefix = format!("(facts {relation} [");
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|l| l.starts_with(&prefix))
        .map(|l| l[prefix.len()..l.len() - 2].to_string())
        .collect()
}

fn field(row: &str, i: usize) -> u64 {
    row.split(' ').nth(i).unwrap().parse().unwrap()
}

fn check_stream(path: &Path) -> HashMap<u64, usize> {
    assert!(read_back(path) > 0);
    let nodes: Vec<u64> = rows(path, "node").iter().map(|r| field(r, 1)).collect();
    let unique: HashSet<u64> = nodes.iter().copied().collect();
    assert_eq!(unique.len(), nodes.len(), "a node id twice");
    let origins: HashSet<u64> = rows(path, "node_origin")
        .iter()
        .map(|r| field(r, 1))
        .collect();
    let lacking: Vec<&u64> = nodes.iter().filter(|n| !origins.contains(n)).collect();
    assert!(lacking.is_empty(), "nodes without an origin: {lacking:?}");
    let ids: HashSet<u64> = rows(path, "origin").iter().map(|r| field(r, 1)).collect();
    for r in rows(path, "origin") {
        assert!(ids.contains(&field(&r, 3)), "origin parent missing: {r}");
    }
    for relation in ["def", "ref", "type_of"] {
        let keys: Vec<u64> = rows(path, relation).iter().map(|r| field(r, 1)).collect();
        let set: HashSet<u64> = keys.iter().copied().collect();
        assert_eq!(set.len(), keys.len(), "{relation}: a node twice");
        for k in &keys {
            assert!(
                unique.contains(k),
                "{relation} names node {k}, which is not a node"
            );
        }
    }
    for r in rows(path, "lease_point") {
        assert!(
            unique.contains(&field(&r, 2)),
            "lease_point names no node: {r}"
        );
    }
    let defs: HashSet<u64> = rows(path, "def").iter().map(|r| field(r, 1)).collect();
    for r in rows(path, "ref") {
        let def: u64 = r.rsplit(' ').next().unwrap().parse().unwrap();
        assert!(def == 0 || defs.contains(&def), "ref names no def: {r}");
    }
    let calls: Vec<u64> = rows(path, "calls")
        .iter()
        .map(|r| r.rsplit(' ').next().unwrap().parse().unwrap())
        .collect();
    assert_eq!(calls.iter().collect::<HashSet<_>>().len(), calls.len());
    for k in &calls {
        assert!(unique.contains(k), "calls names node {k}");
    }
    let mut stages = HashMap::new();
    for n in nodes {
        *stages.entry(n >> 40).or_insert(0) += 1;
    }
    stages
}

fn call_graph(path: &Path, stage: u64) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = rows(path, "calls")
        .iter()
        .filter(|r| r.rsplit(' ').next().unwrap().parse::<u64>().unwrap() >> 40 == stage)
        .map(|r| {
            let parts: Vec<&str> = r.split('"').collect();
            (parts[1].to_string(), parts[3].to_string())
        })
        .collect();
    v.sort();
    v
}

#[test]
fn every_node_in_every_pass_has_an_origin() {
    let all = facts_of(&["--target", "rv64imac"], SOURCE, "all");
    let stages = check_stream(&all);
    assert_eq!(stages.len(), 3, "{stages:?}");
    assert_eq!(rows(&all, "file").len(), 3);
    let checked = cap_lisp(&["check"], SOURCE).stdout;
    let lowered = cap_lisp(&["lower", "--target", "rv64imac"], &checked).stdout;
    for (pass, input, stage) in [
        ("check", SOURCE, 0),
        ("lower", &checked, 1),
        ("emit", &lowered, 2),
    ] {
        let one = facts_of(&[pass, "--target", "rv64imac"], input, pass);
        let s = check_stream(&one);
        assert_eq!(s.len(), 1, "{pass}: {s:?}");
        assert_eq!(s[&stage], stages[&stage], "{pass}");
    }
}

#[test]
fn call_graph_has_each_direct_call() {
    let path = facts_of(&["check"], SOURCE, "calls");
    let want = |pairs: &[(&str, &str)]| -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    };
    assert_eq!(
        call_graph(&path, 0),
        want(&[("middle", "leaf"), ("middle", "leaf"), ("top", "middle")])
    );
    let all = facts_of(&["--target", "rv64imac"], SOURCE, "calls-all");
    assert_eq!(call_graph(&all, 2), call_graph(&path, 0));
}

#[test]
fn names_and_types_are_facts() {
    let path = facts_of(&["check"], SOURCE, "names");
    let defs = rows(&path, "def");
    for want in [
        "\"base\" def \"\"",
        "\"leaf\" function \"\"",
        "\"x\" param \"leaf\"",
        "\"z\" local \"middle\"",
    ] {
        assert!(defs.iter().any(|d| d.ends_with(want)), "{want}: {defs:#?}");
    }
    let z: u64 = field(defs.iter().find(|d| d.contains("\"z\"")).unwrap(), 1);
    let refs = rows(&path, "ref");
    assert!(
        refs.iter()
            .any(|r| r.ends_with(&format!("\"z\" local {z}"))),
        "{refs:#?}"
    );
    assert!(
        refs.iter().any(|r| r.ends_with("\"base\" global 0")),
        "{refs:#?}"
    );
    let types = rows(&path, "type_of");
    assert!(types.iter().any(|t| t.ends_with("\"u32\"")), "{types:#?}");
    let all = facts_of(&["--target", "rv64imac"], SOURCE, "names-all");
    assert_eq!(
        rows(&all, "lease_point").len(),
        rows(&path, "lease_point").len()
    );
}

#[test]
fn without_facts_loc_lines_name_source_lines() {
    let source = "(ns m)\n(loc \"a.c\" 3 1)\n(defn f [x i32] i32\n  \
                  (begin (loc \"a.c\" 4 5) (let [y (the i32 (add.wrap x (the i32 1)))] \
                  (loc \"a.c\" 5 5) (mul.wrap y y))))\n";
    let r = cap_lisp(&["--target", "rv64imac"], source);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let lines: Vec<&str> = r.stdout.lines().collect();
    let at = |l: &str| {
        lines
            .iter()
            .position(|x| *x == l)
            .unwrap_or_else(|| panic!("{l}: {lines:#?}"))
    };
    let (four, five) = (at("(.loc \"a.c\" 4 5)"), at("(.loc \"a.c\" 5 5)"));
    at("(.loc \"a.c\" 3 1)");
    let add = lines
        .iter()
        .position(|l| l.starts_with("(addw ") || l.starts_with("(addiw "))
        .unwrap();
    let mul = lines.iter().position(|l| l.starts_with("(mulw ")).unwrap();
    assert!(four < add && add < five && five < mul, "{lines:#?}");
}

#[test]
fn each_compilation_is_its_own_unit() {
    let a = facts_of(&["--unit", "1", "--target", "rv64imac"], SOURCE, "unit-a");
    let b = facts_of(&["--unit", "2", "--target", "rv64imac"], SOURCE, "unit-b");
    for (path, unit) in [(&a, 1), (&b, 2)] {
        check_stream(path);
        for relation in ["node", "def", "ref", "calls", "type_of", "lease_point"] {
            for r in rows(path, relation) {
                assert_eq!(field(&r, 0), unit, "{relation}: {r}");
            }
        }
    }
    let ids = |p: &Path| -> HashSet<u64> { rows(p, "file").iter().map(|r| field(r, 0)).collect() };
    assert_eq!(ids(&a).len(), 3);
    assert!(ids(&a).is_disjoint(&ids(&b)));
    let r = cap_lisp(&["check", "--unit", "x"], SOURCE);
    assert_eq!(r.codes(), ["C002"]);
}
