// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_lisp::emit::rules::{FILES, Rules};

fn directory(name: &str) -> String {
    let d = std::env::temp_dir().join(format!("cap-lisp-rules-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.to_str().unwrap().to_string()
}

fn target(system: &mut System, dir: &str, flags: &[(&str, &str)]) -> Target {
    let mut t = Target::new();
    for (flag, value) in flags {
        assert!(matches!(
            t.parse(flag.as_bytes(), value.as_bytes()),
            Ok(true)
        ));
    }
    assert!(t.check(system, dir.as_bytes()).is_ok());
    t
}

fn read(
    name: &str,
    flags: &[(&str, &str)],
    files: &[(&'static [u8], &[u8])],
    ops: &[&str],
) -> (Option<String>, Vec<String>) {
    let dir = directory(name);
    let mut system = System::new();
    let t = target(&mut system, &dir, flags);
    let mut rules = Rules::new(&mut system, dir.as_bytes()).ok().unwrap();
    let bad = rules
        .read_sources(&mut system, dir.as_bytes(), files, &t)
        .ok()
        .unwrap()
        .map(|b| String::from_utf8_lossy(&b.message[..b.length]).into_owned());
    let mut firsts = Vec::new();
    for op in ops {
        let r = rules.first(&mut system, op.as_bytes()).ok().unwrap();
        firsts.push(if r == u32::MAX {
            "-".to_string()
        } else {
            let rule = rules.rule(&mut system, r).ok().unwrap();
            String::from_utf8_lossy(rule.name.get()).into_owned()
        });
    }
    rules.finish(&mut system);
    let _ = std::fs::remove_dir_all(&dir);
    (bad, firsts)
}

fn with(file: &str, text: &[u8]) -> Vec<(&'static [u8], Vec<u8>)> {
    FILES
        .iter()
        .map(|(n, t)| {
            (
                *n,
                if *n == file.as_bytes() {
                    text.to_vec()
                } else {
                    t.to_vec()
                },
            )
        })
        .collect()
}

fn borrowed<'a>(files: &'a [(&'static [u8], Vec<u8>)]) -> Vec<(&'static [u8], &'a [u8])> {
    files.iter().map(|(n, t)| (*n, t.as_slice())).collect()
}

const VECTOR_KEY: &str = "add/i32/scalable/unmasked";

#[test]
fn the_built_in_tables_are_valid_and_chained_by_priority() {
    let ops = ["mul.wrap", VECTOR_KEY, "combine/slli", "combine/xori"];
    let (bad, firsts) = read("plain", &[("--target", "rv64iac")], &FILES, &ops);
    assert_eq!(bad, None);
    assert_eq!(firsts, ["mul-wrap", "add-i32-scalar", "-", "-"]);
    let (bad, firsts) = read("full", &[("--target", "rv64gcv_zba_zbb")], &FILES, &ops);
    assert_eq!(bad, None);
    assert_eq!(
        firsts,
        ["mul-wrap-m", "add-i32-v", "shift-add-zba", "and-not-zbb"]
    );
    for flags in [
        &[("--target", "rv32emc")][..],
        &[("--target", "rv64imacy")][..],
        &[("--target", "rv32emc_xcheriot")][..],
    ] {
        assert_eq!(read("other", flags, &FILES, &[]).0, None, "{flags:?}");
    }
}

#[test]
fn deleting_a_base_rule_fails_naming_the_operation() {
    let files: Vec<(&'static [u8], Vec<u8>)> = FILES
        .iter()
        .map(|(n, t)| {
            let text = std::str::from_utf8(t).unwrap();
            let mut kept = String::new();
            let mut form = String::new();
            let mut depth = 0i32;
            let mut in_string = false;
            let mut escape = false;
            for line in text.lines() {
                if depth == 0 && !line.trim_start().starts_with('(') {
                    kept.push_str(line);
                    kept.push('\n');
                    continue;
                }
                form.push_str(line);
                form.push('\n');
                for ch in line.chars() {
                    if in_string {
                        if escape {
                            escape = false;
                        } else if ch == '\\' {
                            escape = true;
                        } else if ch == '"' {
                            in_string = false;
                        }
                    } else if ch == ';' {
                        break;
                    } else if ch == '"' {
                        in_string = true;
                    } else if ch == '(' {
                        depth += 1;
                    } else if ch == ')' {
                        depth -= 1;
                    }
                }
                if depth == 0 {
                    if !(form.contains(":match (mul.wrap ") && !form.contains(":requires")) {
                        kept.push_str(&form);
                    }
                    form.clear();
                }
            }
            kept.push_str(&form);
            (*n, kept.into_bytes())
        })
        .collect();
    let (bad, _) = read("base", &[("--target", "rv64imac")], &borrowed(&files), &[]);
    assert_eq!(
        bad.as_deref(),
        Some("operation mul.wrap has no rule without :requires")
    );
}

#[test]
fn every_vector_key_ends_with_a_scalar_loop() {
    let text = std::str::from_utf8(FILES[5].1).unwrap();
    let kept = text.replace(
        "(vector-row sub-i32-scalar {:priority 0,",
        "(vector-row sub-i32-scalar {:priority 0, :requires zbb,",
    );
    let files = with("vector/integer.lisp", kept.as_bytes());
    let (bad, _) = read(
        "vector",
        &[("--target", "rv64imac")],
        &borrowed(&files),
        &[],
    );
    assert_eq!(
        bad.as_deref(),
        Some("vector key sub/i32/scalable/unmasked has no scalar-loop row without :requires")
    );
}

#[test]
fn malformed_rows_are_refused() {
    let cases = [
        (
            "combine/bitmanip.lisp",
            "(combine-rule c {:priority 1, :requires (and zba (not zbb)), :match (slli ?t ?x 1), :emit (sh1add ?d ?x ?y)})",
            "rule c: a rule may not require a feature's absence",
        ),
        (
            "vector/integer.lisp",
            "(vector-row v {:priority 1, :key [add i8 scalable unmasked], :emit [(vsetvli ?t ?n e8) (scalar-loop ?i ?n (store ?d ?i 0))]})",
            "rule v: vsetvli comes from :vtype, not :emit",
        ),
        (
            "vector/integer.lisp",
            "(vector-row v {:priority 1, :key [add i8 scalable], :emit (scalar-loop ?i ?n (store ?d ?i 0))})",
            "rule v: :key is [OPERATION ELEMENT SHAPE masked|unmasked]",
        ),
        (
            "combine/bitmanip.lisp",
            "(combine-rule c {:priority 1, :emit (sh1add ?d ?x ?y)})",
            "rule c needs :match and :emit",
        ),
        (
            "combine/bitmanip.lisp",
            "(combine-rule c {:priority 1, :requires zba, :match (slli ?t ?x 1), :type xlen, :emit (sh1add ?d ?x ?y)})",
            "rule c: unknown part :type",
        ),
    ];
    for (file, row, message) in cases {
        let original = FILES.iter().find(|f| f.0 == file.as_bytes()).unwrap().1;
        let mut text = original.to_vec();
        text.extend_from_slice(b"\n");
        text.extend_from_slice(row.as_bytes());
        text.extend_from_slice(b"\n");
        let files = with(file, &text);
        let (bad, _) = read("bad", &[("--target", "rv64imac")], &borrowed(&files), &[]);
        assert_eq!(bad.as_deref(), Some(message), "{row}");
    }
}
