// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

fn tables() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tables")
}

fn files() -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                if name == "src" || name == "unwind" {
                    continue;
                }
                walk(&entry.path(), &format!("{name}/"), out);
            } else if name.ends_with(".lisp") && name != "support/complex.lisp" {
                out.push(name);
            }
        }
    }
    let mut out = Vec::new();
    walk(&tables().join("runtime"), "", &mut out);
    out.sort();
    out
}

fn forms(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| l.starts_with('('))
        .map(|l| {
            let body = &l[1..];
            let end = body.find([' ', ')']).unwrap_or(body.len());
            (body[..end].to_string(), body[end..].to_string())
        })
        .collect()
}

fn mnemonics(names: &[&str]) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for name in names {
        let text = std::fs::read_to_string(tables().join(name)).unwrap();
        for (head, rest) in forms(&text) {
            if head == "insn" || head == "alias" {
                out.insert(rest.split_whitespace().next().unwrap().to_string());
            }
        }
    }
    out
}

fn isa(file: &str) -> Vec<&'static str> {
    let rv32 = file.contains("rv32") || file.contains("cheriot");
    let mut out = if rv32 {
        vec!["riscv/rv_i.lisp", "riscv/rv_m.lisp", "riscv/rv32_i.lisp"]
    } else {
        vec![
            "riscv/rv_i.lisp",
            "riscv/rv_m.lisp",
            "riscv/rv64_i.lisp",
            "riscv/rv64_m.lisp",
        ]
    };
    let soft = file.contains("soft");
    if file.contains("cheriot") && !soft {
        out.push("cheriot.lisp");
    } else if file.ends_with("-y.lisp") && !soft || file.ends_with("/y.lisp") {
        out.push("rvy.lisp");
        if file.starts_with("bare/") {
            out.push("riscv/rv_zicsr.lisp");
        }
    }
    out
}

const DIRECTIVES: [&str; 13] = [
    "label", ".section", ".globl", ".type", ".size", ".align", ".zero", ".dword", ".word", ".half",
    ".byte", ".asciz", ".local",
];

#[test]
fn runtime_instructions_are_in_their_isa() {
    let files = files();
    assert!(files.len() >= 15, "{files:?}");
    let mut bad = Vec::new();
    for file in &files {
        let known = mnemonics(&isa(file));
        let text = std::fs::read_to_string(tables().join("runtime").join(file)).unwrap();
        let forms = forms(&text);
        let labels: BTreeSet<&str> = forms
            .iter()
            .filter(|(h, _)| h == "label")
            .map(|(_, r)| r.trim().trim_end_matches(')'))
            .collect();
        for (head, rest) in &forms {
            if DIRECTIVES.contains(&head.as_str()) {
                continue;
            }
            if !known.contains(head) {
                bad.push(format!("{file}: `{head}` is not in {:?}", isa(file)));
            }
            let last = rest
                .trim()
                .trim_end_matches(')')
                .rsplit(' ')
                .next()
                .unwrap_or("");
            if last.starts_with(".L") && !labels.contains(last) {
                bad.push(format!("{file}: `{head}` to undefined `{last}`"));
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn runtime_exports_match_the_golden_list() {
    let mut got = BTreeMap::new();
    for file in files() {
        let text = std::fs::read_to_string(tables().join("runtime").join(&file)).unwrap();
        let globals: Vec<String> = forms(&text)
            .into_iter()
            .filter(|(h, _)| h == ".globl")
            .map(|(_, r)| r.trim().trim_end_matches(')').to_string())
            .collect();
        got.insert(file, globals.join(" "));
    }
    let text: String = got.iter().map(|(f, g)| format!("{f}: {g}\n")).collect();
    crate::golden("runtime.exports", &text);
}

#[test]
fn every_flavour_has_the_eleven_calls_and_the_allocator() {
    let calls = [
        "__cap_open",
        "__cap_read",
        "__cap_write",
        "__cap_seek",
        "__cap_close",
        "__cap_remove",
        "__cap_arguments",
        "__cap_exit",
        "__cap_clock",
        "__cap_spawn",
        "__cap_is_terminal",
    ];
    for system in ["system-rv32", "system-rv64", "system-y"] {
        let path = tables().join(format!("runtime/linux-user/{system}.lisp"));
        let text = std::fs::read_to_string(path).unwrap();
        for call in calls {
            assert!(
                text.contains(&format!("(.globl {call})")),
                "{system}: {call}"
            );
        }
    }
    for alloc in [
        "none-rv32",
        "none-rv64",
        "soft-y",
        "soft-cheriot",
        "y",
        "cheriot",
    ] {
        let text =
            std::fs::read_to_string(tables().join(format!("runtime/alloc/{alloc}.lisp"))).unwrap();
        assert!(
            text.contains("(.globl __cap_alloc)") && text.contains("(.globl __cap_free)"),
            "{alloc}"
        );
    }
    for bare in ["start-rv32", "start-rv64", "start-cheriot", "start-y"] {
        let text =
            std::fs::read_to_string(tables().join(format!("runtime/bare/{bare}.lisp"))).unwrap();
        assert!(
            text.contains("(.globl _start)") && text.contains("(.globl tohost)"),
            "{bare}"
        );
        assert!(text.contains("(.globl __cap_exit)"), "{bare}");
    }
}
