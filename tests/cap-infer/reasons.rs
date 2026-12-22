// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

use cap_common::system::system::System;
use cap_infer::reason::{REASONS, Reason};
use cap_query::query::Query;

use crate::{Run, infer_file, module, scratch_dir, write};

pub fn action_of(line: &str) -> String {
    let rest = line.split(":action ").nth(1).unwrap();
    let end = rest.find(", :fix").unwrap_or(rest.len() - 2);
    rest[..end].to_string()
}

pub fn with_fix(run: &Run, line: &str) -> String {
    if line.contains(":fix [[") {
        return line.to_string();
    }
    let action = action_of(line);
    run.diagnostics()
        .into_iter()
        .find(|l| l.contains(":fix [[") && action_of(l) == action)
        .unwrap_or_else(|| panic!("no fix for {line}"))
}

pub fn apply(dir: &Path, line: &str) {
    let diagnostics = write(dir, "fix.lisp", &format!("{line}\n"));
    let d = dir.to_str().unwrap().to_string();
    let path = diagnostics.to_str().unwrap().to_string();
    std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(move || {
            let mut system = System::new();
            let mut query = Query::new(&mut system, d.as_bytes()).ok().unwrap();
            let n = query.fixes(&mut system, path.as_bytes());
            match &n {
                Ok(k) => assert!(*k > 0, "no edits made"),
                Err(p) => panic!("refused: {}", String::from_utf8_lossy(&p.text[..p.length])),
            }
            let r = query.apply_all(&mut system);
            query.finish(&mut system);
            assert!(r.is_ok(), "the fix was refused");
        })
        .unwrap()
        .join()
        .unwrap();
}

pub fn fix_removes(
    label: &str,
    source: &str,
    code: &str,
    reason: &str,
    action: &str,
    flags: &[&str],
) -> (Run, Run) {
    let dir = scratch_dir(label);
    let input = write(&dir, "input.lisp", &module(source));
    let before = infer_file(&dir, &input, flags, 8);
    let lines = if reason.is_empty() {
        before.lines(code)
    } else {
        before.with_reason(code, reason)
    };
    assert!(
        !lines.is_empty(),
        "{label}: no {code} {reason}\n{}",
        before.report
    );
    let line = &lines[0];
    assert!(
        line.contains(&format!(":action [{action} ")),
        "{label}: {line}"
    );
    apply(&dir, &with_fix(&before, line));
    let after = infer_file(&dir, &input, flags, 8);
    let left = if reason.is_empty() {
        after.lines(code)
    } else {
        after.with_reason(code, reason)
    };
    assert!(
        left.is_empty(),
        "{label}: still there after the fix\n{}\n{}",
        std::fs::read_to_string(&input).unwrap(),
        after.report
    );
    if before.diagnostics().len() == 1 || !label.starts_with("r-hand-built") {
        assert_eq!(
            after.status, 0,
            "{label}: the fix did not prove the region\n{}",
            after.report
        );
    }
    (before, after)
}

#[test]
fn table_matches_the_reasons() {
    let table = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../tables/infer/reasons.lisp"
    ))
    .unwrap();
    let rows: Vec<&str> = table
        .lines()
        .filter(|l| l.starts_with("(reason "))
        .collect();
    assert_eq!(rows.len(), REASONS.len());
    for (i, r) in REASONS.iter().enumerate() {
        let name = std::str::from_utf8(r.name()).unwrap();
        assert!(
            rows[i].starts_with(&format!("(reason {name} {{")),
            "{}",
            rows[i]
        );
        assert!(Reason::find(r.name()) == Some(*r));
        assert!(Reason::from_code(r.code()) == Some(*r));
    }
    let spec = [
        "unknown-function",
        "unknown-allocator",
        "integer-cast",
        "missing-bound",
        "hand-built-container",
        "escaping-alias",
        "assembly",
        "conditional-leak",
        "escaping-owner",
        "allocator-mismatch",
        "longjmp-bypass",
        "unknown-destructor",
    ];
    let names: Vec<&str> = REASONS
        .iter()
        .map(|r| std::str::from_utf8(r.name()).unwrap())
        .collect();
    assert_eq!(names, spec);
}

#[test]
fn every_finding_carries_a_fix() {
    let sources = [
        crate::coverage_cases::X003_UNKNOWN_FUNCTION,
        crate::coverage_cases::X004_MISSING_BOUND,
        crate::coverage_cases::X004_UNKNOWN_ALLOCATOR,
        crate::coverage_cases::X003_INTEGER_CAST,
        crate::coverage_cases::X004_HAND_BUILT,
        crate::coverage_cases::X003_ESCAPING,
        crate::coverage_cases::X003_ASSEMBLY,
        crate::coverage_cases::W030_CONDITIONAL_LEAK,
        crate::coverage_cases::W031_ESCAPING_OWNER,
        crate::coverage_cases::W032_ALLOCATOR_MISMATCH,
        crate::coverage_cases::W033_LONGJMP_BYPASS,
        crate::coverage_cases::W034_UNKNOWN_DESTRUCTOR,
        crate::coverage_cases::X001,
        crate::coverage_cases::X002,
    ];
    for (i, s) in sources.iter().enumerate() {
        let r = crate::infer(&format!("r-fix-{i}"), &module(s), &[]);
        let d = r.diagnostics();
        assert!(!d.is_empty(), "{s}");
        let mut seen: Vec<String> = Vec::new();
        for line in d {
            assert!(line.contains(":action ["), "{line}");
            let action = action_of(&line);
            assert!(line.contains(":fix [[") || seen.contains(&action), "{line}");
            seen.push(action);
        }
    }
}

#[test]
fn unknown_function_fix_is_add_contract() {
    fix_removes(
        "r-unknown-function",
        crate::coverage_cases::X003_UNKNOWN_FUNCTION,
        "X003",
        "unknown-function",
        ":add-contract",
        &["--strict-safety"],
    );
}

#[test]
fn unknown_function_without_a_declaration_gets_one() {
    let (_, after) = fix_removes(
        "r-unknown-undeclared",
        "(defn f [] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (keep p)
    (c/free p)))
",
        "X003",
        "unknown-function",
        ":add-contract",
        &["--strict-safety"],
    );
    assert_eq!(after.status, 0, "{}", after.report);
    assert!(
        after
            .output
            .contains("(extern keep {:abi :c, :retains :none} [p (ptr u8)] unit)\n(defn f"),
        "{}",
        after.output
    );
}

#[test]
fn unknown_allocator_fix_is_add_contract() {
    fix_removes(
        "r-unknown-allocator",
        crate::coverage_cases::X004_UNKNOWN_ALLOCATOR,
        "X004",
        "unknown-allocator",
        ":add-contract",
        &["--strict-safety"],
    );
}

#[test]
fn integer_cast_fix_is_use_uintcap() {
    fix_removes(
        "r-integer-cast",
        crate::coverage_cases::X003_INTEGER_CAST,
        "X003",
        "integer-cast",
        ":use-uintcap",
        &["--strict-safety"],
    );
}

#[test]
fn integer_cast_fix_through_a_variable() {
    fix_removes(
        "r-integer-cast-var",
        "(defn f [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        a (the usize (cast usize p))
        q (the (ptr u8) (cast (ptr u8) a))
        v (index p 0)]
    (c/free p)
    v))
",
        "X003",
        "integer-cast",
        ":use-uintcap",
        &["--strict-safety"],
    );
}

#[test]
fn missing_bound_fix_is_counted_by() {
    let (_, after) = fix_removes(
        "r-missing-bound",
        crate::coverage_cases::X004_MISSING_BOUND,
        "X004",
        "missing-bound",
        ":add-attribute",
        &["--strict-safety"],
    );
    assert_eq!(after.status, 0, "{}", after.report);
}

#[test]
fn missing_bound_fix_is_a_check() {
    let (_, after) = fix_removes(
        "r-missing-check",
        "(defn f [buf (ptr u8) {:counted-by n}, n usize, i usize] u8
  (index buf i))
",
        "X004",
        "missing-bound",
        ":add-check",
        &["--strict-safety"],
    );
    assert_eq!(after.status, 0, "{}", after.report);
    assert!(
        after
            .output
            .contains("(begin (if (ge i n) (trap)) (index buf i))"),
        "{}",
        after.output
    );
}

#[test]
fn hand_built_container_fix_is_add_attribute() {
    let (_, after) = fix_removes(
        "r-hand-built",
        crate::coverage_cases::X004_HAND_BUILT,
        "W020",
        "hand-built-container",
        ":add-attribute",
        &[],
    );
    let left = after.with_reason("W022", "hand-built-container");
    assert_eq!(left.len(), 1, "{}", after.report);
    assert!(left[0].contains(":owned true"), "{}", left[0]);
    let dir = std::path::Path::new(
        left[0]
            .split(":file \"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap(),
    )
    .parent()
    .unwrap()
    .to_path_buf();
    apply(&dir, &with_fix(&after, &left[0]));
    let input = dir.join("input.lisp");
    let done = infer_file(&dir, &input, &[], 8);
    assert_eq!(
        done.status,
        0,
        "{}\n{}",
        std::fs::read_to_string(&input).unwrap(),
        done.report
    );
}

#[test]
fn escaping_alias_fix_is_remove_free() {
    let (_, after) = fix_removes(
        "r-escaping",
        crate::coverage_cases::X003_ESCAPING,
        "W035",
        "escaping-alias",
        ":remove-free",
        &[],
    );
    assert_eq!(after.status, 0, "{}", after.report);
}

#[test]
fn assembly_fix_is_add_contract() {
    let (_, after) = fix_removes(
        "r-assembly",
        crate::coverage_cases::X003_ASSEMBLY,
        "X003",
        "assembly",
        ":add-contract",
        &["--strict-safety"],
    );
    assert_eq!(after.status, 0, "{}", after.report);
}

#[test]
fn use_after_free_fix_is_remove_free() {
    fix_removes(
        "r-x001",
        crate::coverage_cases::X001,
        "X001",
        "",
        ":remove-free",
        &[],
    );
}

#[test]
fn out_of_bounds_fix_enlarges() {
    let (_, after) = fix_removes(
        "r-x002",
        crate::coverage_cases::X002,
        "X002",
        "",
        ":enlarge",
        &[],
    );
    assert_eq!(after.status, 0, "{}", after.report);
}

#[test]
fn mark_unsafe_fix_quiets_the_region() {
    let (_, after) = fix_removes(
        "r-unsafe",
        "(defn f [pp (ptr (ptr u8)) {:counted-by 1}] u8
  (index (index pp 0) 0))
",
        "X004",
        "hand-built-container",
        ":mark-unsafe",
        &["--strict-safety"],
    );
    assert_eq!(after.status, 0, "{}", after.report);
}

#[test]
fn a_whole_report_applies_once() {
    for (label, source) in [
        (
            "r-whole-unknown",
            crate::coverage_cases::X003_UNKNOWN_FUNCTION,
        ),
        ("r-whole-asm", crate::coverage_cases::X003_ASSEMBLY),
    ] {
        let dir = scratch_dir(label);
        let input = write(&dir, "input.lisp", &module(source));
        let before = infer_file(&dir, &input, &["--strict-safety"], 8);
        assert!(before.diagnostics().len() >= 2, "{}", before.report);
        apply(&dir, &before.diagnostics().join("\n"));
        let text = std::fs::read_to_string(&input).unwrap();
        assert_eq!(text.matches(":retains :none").count(), 1, "{text}");
        let after = infer_file(&dir, &input, &["--strict-safety"], 8);
        assert_eq!(after.status, 0, "{text}\n{}", after.report);
    }
}
