// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{query, scratch_dir};

fn cases(file: &str) -> Vec<(String, String, String, Option<String>)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crates/cap-query")
        .join(file);
    let text = std::fs::read_to_string(path).unwrap();
    let mut out = Vec::new();
    for line in text.lines().filter(|l| l.starts_with("(case ")) {
        let mut at = 0;
        let item = string(line, &mut at);
        let rest = &line[at..];
        let verb = rest.split_whitespace().next().unwrap().to_string();
        let text = string(line, &mut at);
        let value = if line[at..].starts_with(" value ") {
            Some(string(line, &mut at))
        } else {
            None
        };
        out.push((item, verb, text, value));
    }
    assert!(!out.is_empty(), "no cases in {file}");
    out
}

fn string(line: &str, at: &mut usize) -> String {
    let b = line.as_bytes();
    while b[*at] != b'"' {
        *at += 1;
    }
    *at += 1;
    let mut out = Vec::new();
    while b[*at] != b'"' {
        if b[*at] == b'\\' {
            *at += 1;
            out.push(match b[*at] {
                b'n' => b'\n',
                b't' => b'\t',
                b'r' => b'\r',
                c => c,
            });
        } else {
            out.push(b[*at]);
        }
        *at += 1;
    }
    *at += 1;
    String::from_utf8(out).unwrap()
}

#[test]
fn statement_grammar_cases() {
    let dir = scratch_dir("coverage-grammar");
    let source = crate::write(&dir, "s.lisp", "(a (b c))\n");
    let mut failures = Vec::new();
    for (item, verb, text, _) in cases("generated/grammar.lisp") {
        let r = query(&dir, &["--dry-run", "--source", &source, &text]);
        let syntax = r.stderr.contains("[Q001]") || r.stderr.contains("[R0");
        let ok = match verb.as_str() {
            "accept" => r.status == 0,
            "reject" => r.status == 1 && syntax,
            _ => panic!("unknown verb {verb}"),
        };
        if !ok {
            failures.push(format!("{item} {verb} {text:?}: {}", r.stderr));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn sample(name: &str) -> String {
    if let Some((first, _)) = name.split_once('|') {
        first.to_string()
    } else if name == "N" {
        "16".to_string()
    } else if name == "DIR" {
        ".".to_string()
    } else {
        "sample".to_string()
    }
}

#[test]
fn flag_cases() {
    let dir = scratch_dir("coverage-flags");
    std::fs::write(dir.join("sample"), "").unwrap();
    let mut failures = Vec::new();
    for (item, verb, flag, value) in cases("generated/flag.lisp") {
        let mut args = vec![flag.clone()];
        if let Some(v) = &value {
            args.push(sample(v));
        }
        let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let r = query(&dir, &args);
        let usage = r.stderr.contains("[C001]") || r.stderr.contains("[C002]");
        let ok = match verb.as_str() {
            "accept" => !usage && r.status != 2,
            "reject" => r.status == 2 && r.stderr.contains("[C001]"),
            _ => panic!("unknown verb {verb}"),
        };
        if !ok {
            failures.push(format!("{item} {verb} {args:?}: {}", r.stderr));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn flags_file_matches_the_program() {
    let dir = scratch_dir("coverage-help");
    let r = query(&dir, &["--help-lisp"]);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crates/cap-query/flags.lisp");
    let expected: String = std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .skip_while(|l| l.is_empty() || l.starts_with(';'))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(
        r.stdout, expected,
        "update tests/crates/cap-query/flags.lisp from `cap-query --help-lisp`"
    );
}
