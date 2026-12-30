// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cc, root, scratch};

fn sample(name: &str, dir: &std::path::Path) -> String {
    match name {
        "N" => "16".to_string(),
        "DIR" => dir.to_str().unwrap().to_string(),
        "FILE" => dir.join("sample").to_str().unwrap().to_string(),
        "NAME[=VALUE]" => "A=1".to_string(),
        "NAME" => "A".to_string(),
        "DIALECT" => "c99".to_string(),
        "X.Y.Z" => "14.2.0".to_string(),
        "ISA[-VARIANT]" => "rv64imac".to_string(),
        "ABI" => "lp64".to_string(),
        "MODULE=VER,..." => "zicsr=2.0".to_string(),
        "FMT" => "human".to_string(),
        "VIEW" => "purecap".to_string(),
        _ => name.split('|').next().unwrap().to_string(),
    }
}

fn cases() -> Vec<(String, String, String, Option<String>)> {
    let text = std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/generated/flag.lisp"))
        .unwrap();
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("(case flag \"") else {
            continue;
        };
        let (item, rest) = rest.split_once("\" ").unwrap();
        let rest = rest.trim_end_matches(')');
        let words: Vec<&str> = rest.split(' ').collect();
        let flag = words[1].trim_matches('"').to_string();
        let value = if words.len() > 3 {
            Some(words[3].trim_matches('"').to_string())
        } else {
            None
        };
        out.push((item.to_string(), words[0].to_string(), flag, value));
    }
    assert!(out.len() > 20, "{}", out.len());
    out
}

#[test]
fn flag_cases() {
    let dir = scratch("flags");
    std::fs::write(dir.join("sample"), "").unwrap();
    let mut failures = Vec::new();
    for (item, verb, flag, value) in cases() {
        std::fs::write(dir.join("sample"), "").unwrap();
        let mut args = vec![flag.clone()];
        if let Some(v) = &value {
            args.push(sample(v, &dir));
        }
        let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let r = cc(&args, "int x;\n");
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
    let r = cc(&["--help-lisp"], "");
    let raw = std::fs::read_to_string(root().join("tests/crates/cap-lang-cc/flags.lisp")).unwrap();
    let expected: String = raw
        .lines()
        .skip_while(|l| l.is_empty() || l.starts_with(';'))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    assert_eq!(
        r.stdout, expected,
        "update tests/crates/cap-lang-cc/flags.lisp from `cap-lang-cc --help-lisp`"
    );
}
