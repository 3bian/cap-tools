// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::fs;
use std::path::Path;

use crate::root;

fn blocks(text: &str, from: &str, to: Option<&str>) -> Vec<Vec<String>> {
    let start = text.find(from).unwrap();
    let end = match to {
        Some(t) => text.find(t).unwrap(),
        None => text.len(),
    };
    let mut out = Vec::new();
    let mut current: Option<Vec<String>> = None;
    for line in text[start..end].lines() {
        if line == "```lisp" {
            current = Some(Vec::new());
        } else if line.starts_with("```") {
            if let Some(b) = current.take() {
                out.push(b);
            }
        } else if let Some(b) = current.as_mut() {
            b.push(line.to_string());
        }
    }
    out
}

fn data(path: &Path) -> Vec<String> {
    fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with(';'))
        .map(|l| l.to_string())
        .collect()
}

pub fn compare(annex: &str, root: &Path) -> Vec<String> {
    let mut problems = Vec::new();
    let mut names = Vec::new();
    for block in blocks(annex, "## O.2", Some("## O.3")) {
        let name = block[0].split_whitespace().nth(1).unwrap().to_string();
        let file = root.join("tables/riscv").join(format!("{name}.lisp"));
        if data(&file) != block {
            problems.push(format!("tables/riscv/{name}.lisp differs from Annex O.2"));
        }
        names.push(format!("{name}.lisp"));
    }
    let mut files: Vec<String> = fs::read_dir(root.join("tables/riscv"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.ends_with(".lisp"))
        .collect();
    files.sort();
    names.sort();
    if files != names {
        problems.push(format!(
            "tables/riscv/ has other tables than Annex O.2: {files:?}"
        ));
    }
    for (from, to, file) in [
        ("## O.3", Some("## O.4"), "tables/cheriot.lisp"),
        ("## O.4", None, "tables/rvy.lisp"),
    ] {
        let rows: Vec<String> = blocks(annex, from, to).concat();
        if data(&root.join(file)) != rows {
            problems.push(format!("{file} differs from Annex {}", &from[3..]));
        }
    }
    problems
}

#[test]
fn tables_hold_the_annex_rows() {
    let Ok(annex) = fs::read_to_string(root().join("docs/annex-o.md")) else {
        return;
    };
    let problems = compare(&annex, &root());
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn a_changed_row_is_found() {
    let Ok(annex) = fs::read_to_string(root().join("docs/annex-o.md")) else {
        return;
    };
    for (from, to, table) in [
        (
            "(insn addi [rd rs1 imm12] #x00000013",
            "(insn addi [rd rs1 imm12] #x00000093",
            "tables/riscv/rv_i.lisp",
        ),
        ("(table xcheriot", "(table xcheriot2", "tables/cheriot.lisp"),
        ("(modified rvy [auipc", "(modified rvy [", "tables/rvy.lisp"),
    ] {
        assert!(annex.contains(from), "{from}");
        let problems = compare(&annex.replacen(from, to, 1), &root());
        assert!(
            problems.iter().any(|p| p.contains(table)),
            "{table}: {problems:?}"
        );
    }
}

#[test]
fn summary_holds_the_annex_counts() {
    let Ok(annex) = std::fs::read_to_string(root().join("docs/annex-o.md")) else {
        return;
    };
    let o1 = &annex[annex.find("## O.1").unwrap()..annex.find("## O.2").unwrap()];
    let mut expected = Vec::new();
    for line in o1.lines() {
        let cells: Vec<&str> = line.split('|').map(|c| c.trim()).collect();
        if cells.len() == 7 && cells[4].parse::<u32>().is_ok() {
            expected.push(format!("(count {} {} {})", cells[1], cells[4], cells[5]));
        }
    }
    let summary = std::fs::read_to_string(root().join("tables/summary.lisp")).unwrap();
    let found: Vec<String> = summary
        .lines()
        .filter(|l| l.starts_with('('))
        .map(|l| l.to_string())
        .collect();
    assert_eq!(found, expected);
}
