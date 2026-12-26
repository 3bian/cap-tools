// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use crate::root;

fn used(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line
            .strip_prefix("(insn ")
            .or_else(|| line.strip_prefix("(alias "))
        else {
            continue;
        };
        let (name, rest) = rest.split_once(' ').unwrap();
        let list = &rest[1..rest.find(']').unwrap()];
        for o in list.split_whitespace() {
            out.push((name.to_string(), o.to_string()));
        }
    }
    out
}

pub fn check(root: &Path) -> Vec<String> {
    let operands = fs::read_to_string(root.join("tables/operands.lisp")).unwrap();
    let mut defined = BTreeSet::new();
    let mut parts = Vec::new();
    for line in operands.lines() {
        if let Some(rest) = line.strip_prefix("(operand ") {
            let name = rest.split_whitespace().next().unwrap().to_string();
            if let Some(p) = rest.split(":part-of ").nth(1) {
                let end = p.find([',', '}']).unwrap();
                parts.push((name.clone(), p[..end].to_string()));
            }
            assert!(defined.insert(name.clone()), "{name} is defined twice");
        }
    }
    let mut files: Vec<_> = fs::read_dir(root.join("tables/riscv"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "lisp"))
        .collect();
    files.push(root.join("tables/cheriot.lisp"));
    files.push(root.join("tables/rvy.lisp"));
    files.sort();
    let mut problems = Vec::new();
    for file in &files {
        for (row, o) in used(&fs::read_to_string(file).unwrap()) {
            if !defined.contains(&o) {
                problems.push(format!(
                    "{}: row {row} uses undefined operand {o}",
                    file.display()
                ));
            }
        }
    }
    for (name, whole) in parts {
        if !defined.contains(&whole) {
            problems.push(format!("operand {name} is part of undefined {whole}"));
        }
    }
    problems
}

#[test]
fn every_operand_resolves() {
    let problems = check(&root());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn an_unknown_operand_is_named() {
    let dir = std::env::temp_dir().join(format!("cap-as-operands-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("tables/riscv")).unwrap();
    for f in ["operands.lisp", "cheriot.lisp", "rvy.lisp"] {
        fs::copy(root().join("tables").join(f), dir.join("tables").join(f)).unwrap();
    }
    fs::write(
        dir.join("tables/riscv/rv_x.lisp"),
        "(table rv_x)\n(insn odd [rd nowhere] 0x13 0x7f)\n",
    )
    .unwrap();
    let problems = check(&dir);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(
        problems[0].contains("row odd uses undefined operand nowhere"),
        "{problems:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn every_operand_is_well_formed() {
    use cap_common::system::system::System;
    let mut system = System::new();
    let set = crate::helpers::load(&mut system, None).ok().unwrap();
    let mut problems = Vec::new();
    let mut unused = 0;
    for o in 0..set.operand_count {
        let op = &set.operands[o];
        let name = String::from_utf8_lossy(op.name.get()).into_owned();
        let whole = op.bits.count == 0;
        let mut used = false;
        for r in 0..set.row_count {
            let row = &set.rows[r];
            for k in 0..row.operand_count {
                let u = row.operands[k] as usize;
                let part = &set.operands[u];
                if u != o && part.part_of != op.name {
                    continue;
                }
                used = true;
                let width = if row.wide { 32 } else { 16 };
                let mask = part.bits.mask();
                let row_name = String::from_utf8_lossy(row.name.get());
                if mask & row.mask != 0 {
                    problems.push(format!("{name}: row {row_name} fixes some of its bits"));
                }
                if width < 32 && mask >> width != 0 {
                    problems.push(format!("{name}: row {row_name} is 16-bit"));
                }
            }
        }
        if !used {
            unused += 1;
        }
        if whole && op.width == 0 {
            problems.push(format!("{name}: no width"));
        }
        let (lo, hi) = op.limits();
        if lo > hi {
            problems.push(format!("{name}: empty range"));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
    assert_eq!((set.operand_count, unused), (170, 22));
}
