// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

use cap_common::facts::error::Error;
use cap_common::facts::reader::Reader as Facts;
use cap_common::facts::writer::Writer;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::scratch_dir;

fn bytes(dir: &Path) -> Vec<u8> {
    dir.to_str().unwrap().as_bytes().to_vec()
}

fn writer(system: &mut System, dir: &Path, path: &Path) -> Writer {
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Write)
        .ok()
        .unwrap();
    let output = Output::new(system, file, 4).ok().unwrap();
    Writer::new(system, &bytes(dir), output).ok().unwrap()
}

fn lisp_reader(system: &mut System, path: &Path) -> Reader {
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let input = Input::new(system, file, None, 4).ok().unwrap();
    Reader::new(input, 0, Limits::new())
}

fn facts_of(source: &[u8], unit: u64, label: &str) -> std::path::PathBuf {
    let dir = scratch_dir(label);
    let input = dir.join("in.lisp");
    std::fs::write(&input, source).unwrap();
    let out = dir.join("facts.lisp");
    let mut system = System::new();
    let mut w = writer(&mut system, &dir, &out);
    let mut r = lisp_reader(&mut system, &input);
    let mut nodes = Nodes::new(&mut system, &bytes(&dir), 4).ok().unwrap();
    loop {
        let more = r.run(&mut system, &mut nodes).ok().unwrap();
        w.form(&mut system, &mut nodes, unit, 0).ok().unwrap();
        if !more {
            break;
        }
    }
    let length = r.position.offset;
    let hash = r.digest.finish();
    w.file(&mut system, 0, b"in.lisp", length, hash)
        .ok()
        .unwrap();
    w.finish(&mut system).ok().unwrap();
    out
}

fn check(path: &Path) -> Result<u64, String> {
    let dir = path.parent().unwrap().to_path_buf();
    let mut system = System::new();
    let r = lisp_reader(&mut system, path);
    let nodes = Nodes::new(&mut system, &bytes(&dir), 4).ok().unwrap();
    let mut facts = Facts::new(r, nodes);
    loop {
        match facts.facts(&mut system) {
            Ok(Some(_)) => {}
            Ok(None) => break,
            Err(e) => return Err(e.code().to_string()),
        }
    }
    Ok(facts.rows)
}

fn rows(path: &Path, relation: &str) -> Vec<String> {
    let o = crate::lisp::read(&std::fs::read(path).unwrap());
    assert!(o.errors.is_empty());
    let prefix = format!("(facts {relation} (");
    o.forms
        .iter()
        .filter(|f| f.starts_with(&prefix))
        .map(|f| f[prefix.len()..f.len() - 2].to_string())
        .collect()
}

#[test]
fn facts_for_everything_read_match_their_schemas() {
    let path = facts_of(
        b"; head\n(defn f (x) 'x)\n#| c |# (g \"s\" 1)\n",
        3,
        "facts-read",
    );
    let n = check(&path).unwrap();
    assert!(n > 20, "{n}");
    let nodes = rows(&path, "node");
    assert_eq!(nodes.len(), 12);
    assert_eq!(nodes.len(), rows(&path, "span").len());
    assert_eq!(nodes.len(), rows(&path, "node_origin").len());
    assert_eq!(nodes.len(), rows(&path, "origin").len());
    assert_eq!(rows(&path, "trivia").len(), 11);
    assert_eq!(rows(&path, "file").len(), 1);
    assert!(
        nodes.contains(&"int:3 int:0 int:0 int:0 list defn str:\"\" int:0 int:10".to_string()),
        "{nodes:?}"
    );
    let origins = rows(&path, "origin");
    assert_eq!(
        origins.iter().filter(|o| o.contains(" synthetic ")).count(),
        1
    );
    assert!(
        origins
            .iter()
            .all(|o| o.contains(" file-span ") || o.contains(" synthetic "))
    );
    let file = &rows(&path, "file")[0];
    assert!(file.starts_with("int:0 str:\"in.lisp\" int:41 "), "{file}");
}

#[test]
fn node_containment_is_the_subtree() {
    let path = facts_of(b"(a (b c) (d (e)) f) (g)", 0, "facts-nest");
    let mut table = std::collections::BTreeMap::new();
    for row in rows(&path, "node") {
        let parts: Vec<&str> = row.split(' ').collect();
        let num = |s: &str| s.trim_start_matches("int:").parse::<u64>().unwrap();
        table.insert(num(parts[1]), (num(parts[2]), num(parts[7]), num(parts[8])));
    }
    let descends = |mut d: u64, a: u64| loop {
        if d == a {
            return true;
        }
        let p = table[&d].0;
        if p == d {
            return false;
        }
        d = p;
    };
    for (&a, &(_, apre, apost)) in &table {
        for (&d, &(_, dpre, dpost)) in &table {
            let contained = apre < dpre && dpost < apost;
            assert_eq!(contained, a != d && descends(d, a), "{a} {d}");
        }
    }
}

#[test]
fn writer_refuses_rows_that_do_not_match() {
    let dir = scratch_dir("facts-refuse");
    let mut system = System::new();
    let mut w = writer(&mut system, &dir, &dir.join("f.lisp"));
    assert!(w.row(&mut system, b"no_such_relation") == Err(Error::Unknown));
    w.row(&mut system, b"file").ok().unwrap();
    assert!(w.str(b"x") == Err(Error::Shape), "id is u64");
    w.u64(1).ok().unwrap();
    assert!(w.end(&mut system) == Err(Error::Shape), "row too short");
    w.str(b"p").ok().unwrap();
    w.u64(2).ok().unwrap();
    w.u64(3).ok().unwrap();
    assert!(w.u64(4) == Err(Error::Shape), "row too long");
    w.end(&mut system).ok().unwrap();
    w.row(&mut system, b"trivia").ok().unwrap();
    w.u64(0).ok().unwrap();
    w.u64(0).ok().unwrap();
    assert!(w.sym(b"not a symbol") == Err(Error::Shape));
}

#[test]
fn reader_rejects_bad_streams() {
    let dir = scratch_dir("facts-bad");
    let cases: [(&str, &str); 6] = [
        ("(facts file [1 \"p\" 2 3])", "Q002"),
        ("(relation r [a u64]) (facts r [1 2])", "Q001"),
        ("(relation r [a u64]) (facts r [-1])", "Q001"),
        ("(relation r [a u32]) (facts r [4294967296])", "Q001"),
        ("(relation r [a u64]) (relation r [a str])", "Q002"),
        ("(relation r [a u64] {:key [b]})", "Q001"),
    ];
    for (text, code) in cases {
        let path = dir.join("bad.lisp");
        std::fs::write(&path, text).unwrap();
        assert_eq!(check(&path), Err(code.to_string()), "{text}");
    }
    let path = dir.join("good.lisp");
    std::fs::write(&path, "(relation r [a i64, b bool, c sym, d str] {:key [a]}) (relation r [a i64, b bool, c sym, d str] {:key [a]}) (facts r [-9223372036854775808 true x \"y\"] [5 false y \"\"])").unwrap();
    assert_eq!(check(&path), Ok(2));
}

#[test]
fn units_merge_into_one_stream() {
    let a = facts_of(b"(a b)", 1, "facts-merge-a");
    let b = facts_of(b"(c (d))", 2, "facts-merge-b");
    let dir = scratch_dir("facts-merge");
    let out = dir.join("merged.lisp");
    let mut system = System::new();
    let mut w = writer(&mut system, &dir, &out);
    for path in [&a, &b] {
        let r = lisp_reader(&mut system, path);
        let nodes = Nodes::new(&mut system, &bytes(&dir), 4).ok().unwrap();
        let mut facts = Facts::new(r, nodes);
        w.merge(&mut system, &mut facts).ok().unwrap();
    }
    w.finish(&mut system).ok().unwrap();
    let rows_in = check(&a).unwrap() + check(&b).unwrap();
    assert_eq!(check(&out), Ok(rows_in));
    let text = std::fs::read_to_string(&out).unwrap();
    assert_eq!(text.matches("(relation node ").count(), 1);
    assert_eq!(rows(&out, "node").len(), 3 + 4);
    let c = dir.join("conflict.lisp");
    std::fs::write(&c, "(relation node [unit str])").unwrap();
    let mut w = writer(&mut system, &dir, &dir.join("m2.lisp"));
    let r = lisp_reader(&mut system, &c);
    let nodes = Nodes::new(&mut system, &bytes(&dir), 4).ok().unwrap();
    let mut facts = Facts::new(r, nodes);
    assert!(w.merge(&mut system, &mut facts) == Err(Error::Unknown));
}
