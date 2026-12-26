// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::target::target::Target;

use crate::lisp::read;

pub fn cases(file: &str) -> Vec<(String, String, Vec<u8>)> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/crates/cap-common")
        .join(file);
    let text = std::fs::read(path).unwrap();
    let mut out = Vec::new();
    for line in text.split(|b| *b == b'\n') {
        if !line.starts_with(b"(case ") {
            continue;
        }
        let mut at = 0;
        let item = string(line, &mut at);
        let rest = &line[at..];
        let verb_end = rest.iter().skip(1).position(|b| *b == b' ').unwrap() + 1;
        let verb = String::from_utf8_lossy(&rest[1..verb_end]).into_owned();
        at += verb_end;
        let value = string(line, &mut at);
        out.push((String::from_utf8(item).unwrap(), verb, value));
    }
    assert!(!out.is_empty(), "no cases in {file}");
    out
}

fn string(line: &[u8], at: &mut usize) -> Vec<u8> {
    while line[*at] != b'"' {
        *at += 1;
    }
    *at += 1;
    let mut out = Vec::new();
    while line[*at] != b'"' {
        if line[*at] == b'\\' {
            *at += 1;
            match line[*at] {
                b'n' => out.push(b'\n'),
                b't' => out.push(b'\t'),
                b'r' => out.push(b'\r'),
                b'x' => {
                    let end = *at + line[*at..].iter().position(|b| *b == b';').unwrap();
                    let hex = std::str::from_utf8(&line[*at + 1..end]).unwrap();
                    out.push(u8::from_str_radix(hex, 16).unwrap());
                    *at = end;
                }
                b => out.push(b),
            }
        } else {
            out.push(line[*at]);
        }
        *at += 1;
    }
    *at += 1;
    out
}

#[test]
fn reader_grammar_cases() {
    let mut failures = Vec::new();
    for (item, verb, text) in cases("generated/grammar.lisp") {
        let o = read(&text);
        let ok = match verb.as_str() {
            "accept" => o.errors.is_empty(),
            "reject" => !o.errors.is_empty(),
            _ => panic!("unknown verb {verb}"),
        };
        if !ok {
            failures.push(format!(
                "{item} {verb} {:?}: {:?}",
                String::from_utf8_lossy(&text),
                o.errors
            ));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn an_unreadable_profile_table_is_c006() {
    let mut system = System::new();
    let mut t = Target::new();
    t.parse(b"--target", b"rva23u64").ok().unwrap();
    let p = t
        .check(&mut system, b"/nonexistent/cap-coverage")
        .err()
        .unwrap();
    assert_eq!(p.code, b"C006");
}
