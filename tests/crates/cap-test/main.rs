// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod ebnf_and_docs;
mod wave5;

use std::path::{Path, PathBuf};
use std::process::Command;

fn data() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/crates/cap-test/data")
}

#[path = "../../helpers/scratch.rs"]
mod scratch_hygiene;

fn scratch_dir(label: &str) -> PathBuf {
    scratch_hygiene::managed("cap-test", label)
}

#[test]
fn passing_test_scratch_is_cleaned_automatically_on_thread_exit() {
    let created = std::thread::spawn(|| {
        let dir = scratch_hygiene::managed("cap-test-hygiene", "auto-clean");
        std::fs::write(dir.join("marker.txt"), b"ok").unwrap();
        assert!(dir.exists());
        dir
    })
    .join()
    .unwrap();
    assert!(
        !created.exists(),
        "passing test scratch dir {} was not cleaned up automatically",
        created.display()
    );
}

struct Run {
    status: i32,
    stdout: String,
    stderr: String,
}

fn cap_test(temp: &Path, args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_cap-test"))
        .arg("--root")
        .arg(data())
        .arg("--temp-dir")
        .arg(temp)
        .args(args)
        .output()
        .unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into(),
        stderr: String::from_utf8_lossy(&out.stderr).into(),
    }
}

fn generate(dir: &Path, coverage: &str) -> Run {
    let out = dir.join("out");
    let _ = std::fs::remove_dir_all(&out);
    std::fs::create_dir_all(&out).unwrap();
    cap_test(dir, &["generate", coverage, out.to_str().unwrap()])
}

fn files(dir: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .map(|p| {
            (
                p.file_name().unwrap().to_string_lossy().into_owned(),
                std::fs::read_to_string(&p).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn every_kind_matches_the_committed_output() {
    let dir = scratch_dir("kinds");
    let r = generate(&dir, "coverage.lisp");
    assert_eq!(r.status, 0, "{}", r.stderr);
    let got = files(&dir.join("out"));
    let want = files(&data().join("expected"));
    let names: Vec<&str> = got.iter().map(|f| f.0.as_str()).collect();
    assert_eq!(
        names,
        [
            "covers.lisp",
            "flag.lisp",
            "grammar.lisp",
            "opcode.lisp",
            "relocation.lisp",
            "rule.lisp"
        ]
    );
    assert!(got == want, "regenerated output differs from data/expected");
    generate(&dir, "coverage.lisp");
    assert!(files(&dir.join("out")) == want);
}

#[test]
fn grammar_cases_accept_and_reject() {
    let text = std::fs::read_to_string(data().join("expected/grammar.lisp")).unwrap();
    assert!(text.contains("(case grammar \"tiny:item/1\" accept \"( a )\")"));
    assert!(text.contains("(case grammar \"tiny:item/1\" reject \"a )\")"));
    assert!(!text.contains("\"tiny:item/3\" reject"));
    assert!(text.contains("(case grammar \"tiny:name/1\" accept \"( a )\")"));
}

#[test]
fn opcode_cases_cover_ranges_and_constraints() {
    let text = std::fs::read_to_string(data().join("expected/opcode.lisp")).unwrap();
    assert!(text.contains("\"rv_i::addi\" operand imm12 min -2048)"));
    assert!(text.contains("\"rv_i::addi\" operand imm12 above 2048)"));
    assert!(text.contains("\"rv_c::c.addi\" operand c_nzimm6 forbidden 0)"));
    assert!(text.contains("\"rv_c::c.jt\" operand c_index_jt max 31)"));
    assert!(text.contains("(case opcode \"rv_i::addi\" roundtrip)"));
    assert!(text.contains("\"rv_f::beq\" operand bimm12 min -4096)"));
    assert!(text.contains("\"rv_f::beq\" operand bimm12 above 4096)"));
    assert!(!text.contains("bimm12hi") && !text.contains("bimm12lo"));
    assert!(text.contains("\"rv_f::fsqrt.s\" operand rm allowed 7)"));
    assert!(text.contains("\"rv_f::fsqrt.s\" operand rm forbidden 5)"));
}

#[test]
fn nested_alternatives_and_bodies_are_items() {
    let text = std::fs::read_to_string(data().join("expected/grammar.lisp")).unwrap();
    assert!(text.contains("(case grammar \"tiny:start/1.1\" accept \"7 7\")"));
    assert!(text.contains("(case grammar \"tiny:name/1.1\" accept \"( a a )\")"));
}

#[test]
fn a_full_list_is_an_error_not_a_truncation() {
    let values: Vec<String> = (0..17).map(|i| format!("v{i}")).collect();
    let r = one(
        "cross",
        &format!("(list form (items a) (cross {}))", values.join(" ")),
    );
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("too many values in (cross"),
        "{}",
        r.stderr
    );
    let nots: Vec<String> = (0..9).map(|i| i.to_string()).collect();
    let dir = scratch_dir("nots");
    std::fs::write(
        dir.join("o.lisp"),
        format!("(operand x {{:bits [4 0], :not [{}]}})", nots.join(" ")),
    )
    .unwrap();
    std::fs::write(dir.join("t.lisp"), "(table t)\n(insn i [x] 0x13 0x7f)\n").unwrap();
    let r = one(
        "nots-entry",
        &format!(
            "(opcodes \"{}\" \"{}\")",
            dir.join("o.lisp").display(),
            dir.join("t.lisp").display()
        ),
    );
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("too many values in :not"), "{}", r.stderr);
}

#[test]
fn an_override_must_name_an_item() {
    let r = one(
        "override",
        "(grammar tiny \"tiny.ebnf\" start (sample letter \"a\") (sample number \"7\") (reject \"tiny:gone/1\" none))",
    );
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("E003") && r.stderr.contains("tiny:gone/1"),
        "{}",
        r.stderr
    );
}

#[test]
fn check_names_every_uncovered_item() {
    let dir = scratch_dir("uncovered");
    let covers = data().join("expected/covers.lisp");
    let r = cap_test(&dir, &["check", "coverage.lisp", covers.to_str().unwrap()]);
    assert_eq!(r.status, 1, "{}", r.stderr);
    for item in [
        "[sample code \"Q002\"]",
        "[sample form \"let\"]",
        "[sample form \"if\"]",
        "[sample operation \"load/plain\"]",
        "[sample operation \"store/cheri\"]",
    ] {
        assert!(r.stdout.contains(item), "missing {item}:\n{}", r.stdout);
    }
    assert!(!r.stdout.contains("Q001"), "{}", r.stdout);
    assert!(!r.stdout.contains("tiny:"), "{}", r.stdout);
    assert_eq!(r.stdout.matches("\n  [").count(), 7, "{}", r.stdout);
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "temporary files left"
    );
}

#[test]
fn check_passes_when_everything_is_covered() {
    let dir = scratch_dir("covered");
    let c = dir.join("c.lisp");
    std::fs::write(
        &c,
        "(coverage sample (grammar tiny \"tiny.ebnf\" start (separator \" \") \
         (sample letter \"a\") (sample number \"7\") (reject \"tiny:item/3\" none)))",
    )
    .unwrap();
    let r = generate(&dir, c.to_str().unwrap());
    assert_eq!(r.status, 0, "{}", r.stderr);
    let covers = dir.join("out/covers.lisp");
    let r = cap_test(
        &dir,
        &["check", c.to_str().unwrap(), covers.to_str().unwrap()],
    );
    assert_eq!(r.status, 0, "{}{}", r.stdout, r.stderr);
}

fn one(label: &str, entry: &str) -> Run {
    let dir = scratch_dir(label);
    let c = dir.join("c.lisp");
    std::fs::write(&c, format!("(coverage sample {entry})")).unwrap();
    generate(&dir, c.to_str().unwrap())
}

#[test]
fn an_entry_with_no_items_fails() {
    let r = one("empty", "(list form (items))");
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("yields no items"), "{}", r.stderr);
}

#[test]
fn an_unknown_operand_names_row_and_operand() {
    let dir = scratch_dir("operand");
    std::fs::write(
        dir.join("t.lisp"),
        "(table t)\n(insn bad [rd nope] 0x13 0x7f)\n",
    )
    .unwrap();
    let r = one(
        "operand-entry",
        &format!(
            "(opcodes \"operands.lisp\" \"{}\")",
            dir.join("t.lisp").display()
        ),
    );
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("t::bad") && r.stderr.contains("nope"),
        "{}",
        r.stderr
    );
}

#[test]
fn a_bad_grammar_or_entry_is_reported() {
    let dir = scratch_dir("bad-grammar");
    std::fs::write(dir.join("g.ebnf"), "a = \"x\" , ;\n").unwrap();
    let r = one(
        "bad-grammar-entry",
        &format!("(grammar g \"{}\" a)", dir.join("g.ebnf").display()),
    );
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("not valid EBNF at byte"), "{}", r.stderr);
    let r = one("bad-start", "(grammar g \"tiny.ebnf\" nowhere)");
    assert_eq!(r.status, 1);
    assert!(
        r.stderr.contains("E003") && r.stderr.contains("nowhere"),
        "{}",
        r.stderr
    );
    let r = one("bad-kind", "(nonsense)");
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("unknown coverage entry"), "{}", r.stderr);
}

#[test]
fn an_underivable_rule_asks_for_a_sample() {
    let r = one("underivable", "(grammar tiny \"tiny.ebnf\" start)");
    assert_eq!(r.status, 1);
    assert!(r.stderr.contains("add (accept"), "{}", r.stderr);
}

#[test]
fn a_bad_command_line_is_status_2() {
    let dir = scratch_dir("usage");
    assert_eq!(cap_test(&dir, &["frobnicate"]).status, 2);
    assert_eq!(cap_test(&dir, &["generate", "only-one"]).status, 2);
    let r = cap_test(&dir, &["--help-lisp"]);
    assert_eq!(r.status, 0);
    assert!(
        r.stdout.contains("(flag \"--root\" value \"DIR\""),
        "{}",
        r.stdout
    );
}

fn ensure_acid_tools() {
    let bin = Path::new(env!("CARGO_BIN_EXE_cap-test")).parent().unwrap();
    let needed = ["cap-lang-rustc", "cap-lang-cc", "cap-lisp", "cap-opt"];
    if needed.iter().all(|name| bin.join(name).exists()) {
        return;
    }
    let status = Command::new(env!("CARGO"))
        .args([
            "build",
            "-q",
            "-p",
            "cap-lang-rustc",
            "-p",
            "cap-lang-cc",
            "-p",
            "cap-lisp",
            "-p",
            "cap-opt",
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .status()
        .unwrap();
    assert!(status.success(), "building acid tools failed");
}

#[test]
fn acid_passes_non_execution_conditions_debug_and_release() {
    ensure_acid_tools();
    let dir = scratch_dir("acid-ok");
    let src = dir.join("sample.rs");
    std::fs::write(
        &src,
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n\
         pub fn sub(a: i32, b: i32) -> i32 {\n    a - b\n}\n",
    )
    .unwrap();
    let manifest = dir.join("acid.lisp");
    std::fs::write(
        &manifest,
        format!(
            "(import sample [\"import\" \"{}\" \"--module\" \"sample\"] [\"--target\" \"rv64imac\"])\n",
            src.display()
        ),
    )
    .unwrap();
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for (label, extra) in [("debug", &[][..]), ("release", &["--release"][..])] {
        let out_dir = dir.join(format!("out-{label}"));
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_cap-test"));
        cmd.arg("--root")
            .arg(&repo_root)
            .arg("--temp-dir")
            .arg(&dir)
            .arg("acid")
            .args(extra)
            .arg(&manifest)
            .arg(&out_dir);
        let res = cmd.output().unwrap();
        let stdout = String::from_utf8_lossy(&res.stdout);
        let stderr = String::from_utf8_lossy(&res.stderr);
        assert_eq!(
            res.status.code(),
            Some(0),
            "acid ({label}) failed:\nstdout:\n{stdout}\nstderr:\n{stderr}"
        );
        assert!(
            stdout.contains("condition 1 (Lc equals L after renaming): pass"),
            "{stdout}"
        );
        assert!(
            stdout.contains("condition 2 (assembly of A, B and C): pass"),
            "{stdout}"
        );
        assert!(stdout.contains("condition 3"), "{stdout}");
        assert!(stdout.contains("condition 4"), "{stdout}");
        assert!(stdout.contains("condition 5"), "{stdout}");
        assert!(stdout.contains("skipped"), "{stdout}");
        assert!(out_dir.join("L/sample.lisp").exists());
        assert!(out_dir.join("Lc/sample.lisp").exists());
        assert!(out_dir.join("Lcpp/sample.lisp").exists());
        assert!(out_dir.join("A/sample.s.lisp").exists());
        assert!(out_dir.join("B/sample.s.lisp").exists());
        assert!(out_dir.join("C/sample.s.lisp").exists());
    }
}

#[test]
fn acid_rejects_stale_explanation_entry() {
    ensure_acid_tools();
    let dir = scratch_dir("acid-stale");
    let fake_root = dir.join("root");
    std::fs::create_dir_all(fake_root.join("tables/acid")).unwrap();
    std::fs::write(
        fake_root.join("tables/acid/explained.lisp"),
        "(explain sample b \"planted stale entry\")\n",
    )
    .unwrap();
    let src = dir.join("sample.rs");
    std::fs::write(&src, "pub fn add(a: i32, b: i32) -> i32 { a + b }\n").unwrap();
    let manifest = dir.join("acid.lisp");
    std::fs::write(
        &manifest,
        format!(
            "(import sample [\"import\" \"{}\" \"--module\" \"sample\"] [\"--target\" \"rv64imac\"])\n",
            src.display()
        ),
    )
    .unwrap();
    let out_dir = dir.join("out");
    let res = Command::new(env!("CARGO_BIN_EXE_cap-test"))
        .arg("--root")
        .arg(&fake_root)
        .arg("--temp-dir")
        .arg(&dir)
        .arg("acid")
        .arg(&manifest)
        .arg(&out_dir)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&res.stdout);
    assert_eq!(
        res.status.code(),
        Some(1),
        "expected stale entry failure:\n{stdout}"
    );
    assert!(
        stdout.contains("stale entries in the explanation list: 1"),
        "{stdout}"
    );
}
