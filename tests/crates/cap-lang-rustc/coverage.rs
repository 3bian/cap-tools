// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{here, rustc, scratch_dir, write};

fn cases(file: &str) -> Vec<(String, String, String, Option<String>)> {
    let text = std::fs::read_to_string(here().join(file)).unwrap();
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
fn grammar_cases() {
    let dir = scratch_dir("coverage-grammar");
    let mut failures = Vec::new();
    let took = |r: &crate::Run| {
        r.status == 0 || (r.stderr.contains("[X005]") && !r.stderr.contains("[X006]"))
    };
    for (item, verb, text, _) in cases("generated/grammar.lisp") {
        let path = write(&dir, "case.rs", &text);
        let new = rustc(&dir, &["parse", &path], "");
        let old = rustc(&dir, &["parse", "--edition", "2021", &path], "");
        let ok = match verb.as_str() {
            "accept" => took(&new) || took(&old),
            "reject" => {
                new.status == 1
                    && old.status == 1
                    && new.stderr.contains("[X006]")
                    && old.stderr.contains("[X006]")
            }
            _ => panic!("unknown verb {verb}"),
        };
        if !ok {
            failures.push(format!("{item} {verb} {text:?}: {}", new.stderr));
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
    } else if name == "ISA[-VARIANT]" {
        "rv64imac".to_string()
    } else if name == "ABI" {
        "lp64".to_string()
    } else if name == "MODULE=VER,..." {
        "cap=0.1".to_string()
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
        let r = rustc(&dir, &args, "fn f() {}\n");
        let usage = r.stderr.contains("[C001]") || r.stderr.contains("[C002]");
        let ok = match verb.as_str() {
            "accept" => !usage && r.status == 0,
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
    let r = rustc(&dir, &["--help-lisp"], "");
    let expected: String = std::fs::read_to_string(here().join("flags.lisp"))
        .unwrap()
        .lines()
        .skip_while(|l| l.is_empty() || l.starts_with(';'))
        .map(|l| format!("{l}\n"))
        .collect();
    assert_eq!(
        r.stdout, expected,
        "update tests/crates/cap-lang-rustc/flags.lisp from `cap-lang-rustc --help-lisp`"
    );
}
