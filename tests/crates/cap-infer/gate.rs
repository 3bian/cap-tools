// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_infer::finding::Finding;
use cap_infer::gate::Gate;
use cap_infer::ignore::Ignore;
use cap_infer::reason::{Reason, Wrong};
use cap_infer::safety::Safety;
use cap_infer::text::Name;
use cap_infer::verdict::Verdict;

use crate::coverage_cases::*;
use crate::{infer, infer_file, module, scratch_dir, write};

pub fn reads(text: &str) -> bool {
    let dir = scratch_dir("reads");
    let path = write(&dir, "r.lisp", text);
    let mut system = System::new();
    let file = system
        .open(path.to_str().unwrap().as_bytes(), Access::Read)
        .ok()
        .unwrap();
    let input = Input::new(&mut system, file, None, 2).ok().unwrap();
    let mut reader = Reader::new(input, 0, Limits::new());
    let mut nodes = Nodes::new(&mut system, dir.to_str().unwrap().as_bytes(), 2)
        .ok()
        .unwrap();
    let r = reader.file(&mut system, &mut nodes);
    nodes.finish(&mut system);
    reader.input.finish();
    system.close(file);
    r.is_ok()
}

fn ignore(temporal: bool, spatial: bool, raii: bool) -> Ignore {
    let mut i = Ignore::new();
    if temporal {
        assert!(i.parse(b"--ignore-temporal"));
    }
    if spatial {
        assert!(i.parse(b"--ignore-spatial"));
    }
    if raii {
        assert!(i.parse(b"--ignore-raii"));
    }
    i
}

fn finding(safety: Safety, verdict: Verdict) -> Finding {
    let span = cap_common::lisp::span::Span::new(0, cap_common::lisp::position::Position::new(), 0);
    let subject = Name::from(b"p").unwrap();
    match verdict {
        Verdict::Violation => {
            let wrong = match safety {
                Safety::Spatial => Wrong::OutOfBounds,
                Safety::Temporal | Safety::Raii => Wrong::UsedAfterFree,
            };
            Finding::violation(safety, wrong, span, subject)
        }
        _ => {
            let reason = match safety {
                Safety::Raii => Reason::ConditionalLeak,
                _ => Reason::MissingBound,
            };
            Finding::unproven(safety, reason, span, subject)
        }
    }
}

#[test]
fn gate_codes_and_levels() {
    let strict_cases = [
        (Safety::Temporal, Verdict::Violation, "X001"),
        (Safety::Spatial, Verdict::Violation, "X002"),
        (Safety::Temporal, Verdict::Unproven, "X003"),
        (Safety::Spatial, Verdict::Unproven, "X004"),
    ];
    let default_cases = [
        (
            Safety::Temporal,
            Verdict::Violation,
            "X001",
            Severity::Error,
        ),
        (Safety::Spatial, Verdict::Violation, "X002", Severity::Error),
        (
            Safety::Temporal,
            Verdict::Unproven,
            "W035",
            Severity::Warning,
        ),
        (
            Safety::Spatial,
            Verdict::Unproven,
            "W036",
            Severity::Warning,
        ),
        (Safety::Raii, Verdict::Unproven, "W030", Severity::Warning),
    ];
    for t in [false, true] {
        for s in [false, true] {
            for r in [false, true] {
                let default_gate = Gate::new(ignore(t, s, r));
                for (safety, verdict, code, expected_level) in default_cases {
                    let (c, level) = default_gate.code(&finding(safety, verdict));
                    assert_eq!(c, code.as_bytes());
                    assert!(level == expected_level, "default {code} {t} {s} {r}");
                }
                let strict_gate = Gate::strict(ignore(t, s, r));
                for (safety, verdict, code) in strict_cases {
                    let (c, level) = strict_gate.code(&finding(safety, verdict));
                    assert_eq!(c, code.as_bytes());
                    let warning = verdict == Verdict::Unproven
                        && match safety {
                            Safety::Temporal => t,
                            Safety::Spatial => s,
                            Safety::Raii => r,
                        };
                    assert!(
                        level
                            == if warning {
                                Severity::Warning
                            } else {
                                Severity::Error
                            },
                        "strict {code} {t} {s} {r}"
                    );
                }
                let (rc, rlevel) = strict_gate.code(&finding(Safety::Raii, Verdict::Unproven));
                if r {
                    assert_eq!(rc, b"W030");
                    assert!(rlevel == Severity::Warning);
                } else {
                    assert_eq!(rc, b"X003");
                    assert!(rlevel == Severity::Error);
                }
            }
        }
    }
}

#[test]
fn ignored_region_stays_visible() {
    let src = module(&format!(
        "{X003_ESCAPING}{}",
        X003_INTEGER_CAST.replace("(defn f ", "(defn g ")
    ));
    let r = infer("g-ignore", &src, &["--strict-safety", "--ignore-temporal"]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert!(r.count("X003") >= 2, "{}", r.report);
    for l in r.lines("X003") {
        assert!(l.contains(":level :warning"), "{l}");
    }
    assert_eq!(
        r.output
            .matches("(unsafe {:ignore :temporal, :safety \"imported with --ignore-temporal: ")
            .count(),
        2,
        "{}",
        r.output
    );
    assert!(reads(&r.output), "{}", r.output);
    let regions: Vec<&str> = r
        .facts
        .lines()
        .filter(|l| l.starts_with("(facts unsafe_region "))
        .collect();
    assert_eq!(regions.len(), 2, "{}", r.facts);
    assert!(regions[0].contains(" \"f\" temporal])"), "{}", regions[0]);
    assert!(regions[1].contains(" \"g\" temporal])"), "{}", regions[1]);
    let r = infer("g-no-ignore", &src, &["--strict-safety"]);
    assert_eq!(r.status, 1);
    assert!(!r.output.contains("(unsafe"), "{}", r.output);
    assert!(!r.facts.contains("unsafe_region ["), "{}", r.facts);
    let r = infer(
        "g-wrong-flag",
        &src,
        &["--strict-safety", "--ignore-spatial"],
    );
    assert_eq!(r.status, 1);
    assert!(!r.output.contains("(unsafe"), "{}", r.output);
}

#[test]
fn both_flags_wrap_once_naming_both() {
    let both_one_stmt = "(defn f [a usize] u8
  (let [p (the (ptr u8) (cast (ptr u8) a))]
    (index p 0)))
";
    let r = infer(
        "g-both-stmt",
        &module(both_one_stmt),
        &["--strict-safety", "--ignore-temporal", "--ignore-spatial"],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.output.matches("(unsafe ").count(), 1, "{}", r.output);
    assert!(
        r.output.contains("(unsafe {:ignore [:spatial :temporal], :safety \"imported with --ignore-temporal and --ignore-spatial: "),
        "{}",
        r.output
    );
    assert!(reads(&r.output), "{}", r.output);
    let r = infer(
        "g-both",
        &module(X003_UNKNOWN_FUNCTION),
        &[
            "--strict-safety",
            "--ignore-temporal",
            "--ignore-spatial",
            "--ignore-raii",
        ],
    );
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.output.matches("(unsafe ").count(), 2, "{}", r.output);
    assert!(reads(&r.output), "{}", r.output);
    assert_eq!(
        r.facts.matches("(facts unsafe_region [").count(),
        3,
        "{}",
        r.facts
    );
}

#[test]
fn a_violation_is_not_wrapped() {
    let src = module(
        "(defn f [c bool] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        q (the (ptr u8) (c/malloc (the usize 4)))
        s (the (ptr u8) (c/malloc (the usize 4)))
        r (if c q s)]
    (c/free q)
    (index r 0)
    (c/free s)
    (c/free p)
    (index p 0)))
",
    );
    let r = infer(
        "g-violation",
        &src,
        &["--strict-safety", "--ignore-temporal"],
    );
    assert_eq!(r.count("X001"), 1, "{}", r.report);
    assert_eq!(r.count("X003"), 1, "{}", r.report);
    assert_eq!(r.status, 1);
    assert!(!r.output.contains("(unsafe"), "{}", r.output);
    assert!(
        r.facts.contains("\"f\" temporal violation none])"),
        "{}",
        r.facts
    );
}

#[test]
fn a_violation_of_the_other_kind_is_not_wrapped() {
    let src = module(
        "(defn f [c bool] unit
  (let [p (the (ptr u8) (c/malloc (the usize 4)))
        q (the (ptr u8) (c/malloc (the usize 4)))
        r (if c p q)]
    (c/free p)
    (set! (index r 4) (the u8 0))
    (c/free q)))
",
    );
    let r = infer("g-cross", &src, &["--strict-safety", "--ignore-temporal"]);
    assert_eq!(r.count("X002"), 1, "{}", r.report);
    assert_eq!(r.count("X003"), 1, "{}", r.report);
    assert_eq!(r.status, 1);
    assert!(!r.output.contains("(unsafe"), "{}", r.output);
    assert!(!r.facts.contains("unsafe_region ["), "{}", r.facts);
}

#[test]
fn a_verdict_per_region_and_kind() {
    let src = module(&format!(
        "{}{}{}",
        crate::temporal::PROVEN,
        X004_MISSING_BOUND.replace("(defn f ", "(defn g "),
        X001.replace("(defn f ", "(defn h ")
    ));
    let r = infer("g-verdicts", &src, &[]);
    let rows: Vec<&str> = r
        .facts
        .lines()
        .filter(|l| l.starts_with("(facts verdict "))
        .collect();
    assert_eq!(rows.len(), 9, "{}", r.facts);
    let expect = [
        "\"fill\" temporal proven none])",
        "\"fill\" spatial proven none])",
        "\"fill\" raii proven none])",
        "\"g\" temporal proven none])",
        "\"g\" spatial unproven missing-bound])",
        "\"g\" raii proven none])",
        "\"h\" temporal violation none])",
        "\"h\" spatial proven none])",
        "\"h\" raii proven none])",
    ];
    for (row, e) in rows.iter().zip(expect) {
        assert!(row.ends_with(e), "{row} / {e}");
    }
    assert!(r.facts.contains("(relation verdict [unit u64, node u64, function str, kind sym, verdict sym, reason sym]"), "{}", r.facts);
}

#[test]
fn summary_agrees_with_the_findings() {
    let sources = [
        crate::temporal::PROVEN,
        crate::temporal::PROVEN,
        crate::temporal::PROVEN,
        X003_ESCAPING,
        X003_INTEGER_CAST,
        X004_MISSING_BOUND,
        X004_UNKNOWN_ALLOCATOR,
        X003_UNKNOWN_FUNCTION,
        X001,
        X002,
    ];
    let mut forms = String::new();
    for (i, s) in sources.iter().enumerate() {
        let s = s
            .replace("(defn f ", &format!("(defn f{i} "))
            .replace("(defn fill ", &format!("(defn f{i} "));
        let s = if forms.contains("(declare register_cb") {
            s.replace("(declare register_cb [p (ptr u8)] unit)\n", "")
        } else {
            s
        };
        forms.push_str(&s);
    }
    let r = infer("g-summary", &module(&forms), &["--strict-safety"]);
    assert!(!r.report.contains("(summary "), "{}", r.report);
    let verdicts: Vec<&str> = r
        .facts
        .lines()
        .filter(|l| l.starts_with("(facts verdict "))
        .collect();
    assert_eq!(verdicts.len(), 30);
    let unproven = |kind: &str| {
        verdicts
            .iter()
            .filter(|l| l.contains(&format!(" {kind} unproven ")))
            .count() as u64
    };
    assert_eq!(unproven("temporal"), r.temporal_unproven);
    assert_eq!(unproven("spatial"), r.spatial_unproven);
    assert_eq!(unproven("raii"), r.raii_unproven);
    assert_eq!((r.count("X001") + r.count("X002")) as u64, r.violations);
    assert!(r.count("X003") as u64 >= r.temporal_unproven);
    assert!(r.count("X004") as u64 >= r.spatial_unproven);
    assert_eq!(r.functions, 10);
    assert_eq!(r.proven, 3);
}

#[test]
fn nothing_is_written_when_nothing_is_found() {
    let r = infer("g-empty", &module(""), &[]);
    assert_eq!(r.report, "");
    assert_eq!(r.functions, 0);
    assert_eq!(r.proven, 0);
    assert_eq!(r.violations, 0);
    assert_eq!(r.status, 0);
}

#[test]
fn cheri_target_is_still_gated() {
    let dir = scratch_dir("g-cheri");
    let input = write(&dir, "input.lisp", &module(X004_MISSING_BOUND));
    let plain = infer_file(&dir, &input, &["--strict-safety"], 8);
    let cheri = infer_file(&dir, &input, &["--strict-safety"], 16);
    assert_eq!(cheri.status, 1, "{}", cheri.report);
    assert_eq!(cheri.count("X004"), 1);
    assert_eq!(cheri.report, plain.report);
    let allowed = infer_file(&dir, &input, &["--strict-safety", "--ignore-spatial"], 16);
    assert_eq!(allowed.status, 0, "{}", allowed.report);
}

#[test]
fn hand_written_unsafe_passes_through_unchanged() {
    let src = module(
        "(defn f [buf (ptr u8)] u8
  (unsafe {:safety \"the caller passes 4 bytes\"} (index buf 3)))
",
    );
    let r = infer("g-hand", &src, &[]);
    assert_eq!(r.status, 0, "{}", r.report);
    assert_eq!(r.output, src);
}

#[test]
fn unsafe_ignore_callee_cannot_discharge_proven_caller_without_contract() {
    let no_contract = module(
        "(defn helper [p (ptr u8)] u8
  (unsafe {:ignore :spatial, :safety \"imported with --ignore-spatial: missing bound\"}
    (index p 100)))
(defn caller [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (let [v (the u8 (helper p))]
      (c/free p)
      v)))
",
    );
    let dir = scratch_dir("g-blame-boundary");
    let sig = dir.join("blame.sig");
    let sig_s = sig.to_str().unwrap();
    let r = crate::infer_in(
        &dir,
        "blame.lisp",
        &no_contract,
        &["--strict-safety", "--emit-signatures", sig_s],
    );
    assert_eq!(
        r.status, 1,
        "caller of unsafe callee without contract must fail:\n{}",
        r.report
    );
    assert!(
        !r.with_reason("X003", "unknown-function").is_empty()
            || !r.with_reason("X004", "unknown-function").is_empty(),
        "expected unknown-function diagnostic on caller:\n{}",
        r.report
    );
    assert!(
        !r.signatures.contains("extern helper "),
        "unsafe callee without explicit contract must get no signature:\n{}",
        r.signatures
    );

    let with_contract_bad = module(
        "(defn helper {:reads [p (bytes 101)], :retains :none} [p (ptr u8)] u8
  (unsafe {:ignore :spatial, :safety \"caller provides >= 101 bytes\"}
    (index p 100)))
(defn caller [] u8
  (let [p (the (ptr u8) (c/malloc (the usize 4)))]
    (let [v (the u8 (helper p))]
      (c/free p)
      v)))
",
    );
    let bad = infer(
        "g-blame-contract-bad",
        &with_contract_bad,
        &["--strict-safety"],
    );
    assert_eq!(bad.status, 1, "{}", bad.report);
    assert_eq!(bad.count("X002"), 1, "{}", bad.report);

    let with_contract_ok = with_contract_bad.replace("(the usize 4)", "(the usize 128)");
    let ok = infer(
        "g-blame-contract-ok",
        &with_contract_ok,
        &["--strict-safety"],
    );
    assert_eq!(ok.status, 0, "{}", ok.report);
    assert!(ok.diagnostics().is_empty(), "{}", ok.report);
}

#[test]
fn codes_appear_only_in_the_gate() {
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                out.push(path);
            }
        }
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
    let mut files = Vec::new();
    walk(root, &mut files);
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let rel = path.strip_prefix(root).unwrap().to_str().unwrap();
        for code in ["X001", "X002", "X003", "X004"] {
            assert!(
                rel == "gate.rs" || rel.starts_with("gate/") || !text.contains(code),
                "{code} in {rel}"
            );
        }
    }
}
