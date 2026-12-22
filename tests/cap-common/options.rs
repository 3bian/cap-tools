// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::child::spawn_child;
use crate::{pattern, scratch_dir};

#[test]
fn help_fits_one_screen() {
    for flag in ["--help", "-h"] {
        let c = spawn_child(&["args", flag], b"", 0);
        assert_eq!(c.status, 0);
        let text = String::from_utf8(c.stdout).unwrap();
        assert!(
            text.starts_with("Reads its input twice.\n\nUsage: cap-example [OPTIONS] INPUT\n"),
            "{text}"
        );
        assert!(text.contains("\nArguments:\n"), "{text}");
        assert!(text.contains("\nOptions:\n"), "{text}");
        assert!(text.contains("\nCommon options:\n"), "{text}");
        assert!(text.lines().count() <= 24, "{text}");
        for line in text.lines() {
            assert!(line.len() <= 80, "{line:?}");
        }
        assert!(text.contains("--window-pages"));
    }
    for flag in ["--version", "-V"] {
        let c = spawn_child(&["args", flag], b"", 0);
        assert_eq!(c.status, 0);
        assert_eq!(String::from_utf8(c.stdout).unwrap(), "cap-example 0.1.0\n");
    }
}

#[test]
fn help_lisp_reads_back() {
    let c = spawn_child(&["args", "--help-lisp"], b"", 0);
    assert_eq!(c.status, 0);
    let o = crate::lisp::read(&c.stdout);
    assert!(o.errors.is_empty(), "{:?}", o.errors);
    assert_eq!(
        o.forms[0],
        "(program cap-example str:\"Reads its input twice.\")"
    );
    assert!(o.forms.contains(
        &"(flag str:\"-o\" value str:\"FILE\" str:\"write the output to FILE\")".to_string()
    ));
    assert!(o.forms.contains(
        &"(position str:\"INPUT\" str:\"input file (default: standard input)\")".to_string()
    ));
    assert!(
        o.forms
            .iter()
            .any(|f| f.starts_with("(flag str:\"--spill\" value"))
    );
    assert!(
        o.forms
            .iter()
            .any(|f| f.starts_with("(flag str:\"-q\" nothing"))
    );
    assert_eq!(o.forms.len(), 1 + 2 + 12);
}

#[test]
fn unknown_flag_exits_2_with_c001() {
    let c = spawn_child(&["args", "--frobnicate"], b"", 0);
    assert_eq!(c.status, 2);
    let err = String::from_utf8(c.stderr).unwrap();
    assert!(
        err.starts_with("error[C001]: unknown flag: --frobnicate"),
        "{err}"
    );
    let c = spawn_child(&["args", "--message-format", "lisp", "--nope=1"], b"", 0);
    assert_eq!(c.status, 2);
    assert_eq!(
        String::from_utf8(c.stderr).unwrap(),
        "(diagnostic {:level :error, :code C001, :message \"unknown flag: --nope\"})\n"
    );
}

#[test]
fn bad_values_exit_2_with_c002() {
    for args in [
        vec!["args", "--window-pages", "3"],
        vec!["args", "--window-pages", "1"],
        vec!["args", "--window-pages=x"],
        vec!["args", "--window-pages", "2048"],
        vec!["args", "--color", "sometimes"],
        vec!["args", "--message-format", "json"],
        vec!["args", "-o"],
        vec!["args", "-q=1"],
    ] {
        let c = spawn_child(&args, b"", 0);
        assert_eq!(c.status, 2, "{args:?}");
        assert!(
            String::from_utf8_lossy(&c.stderr).contains("C002"),
            "{args:?}"
        );
    }
}

#[test]
fn flags_values_and_positionals() {
    let c = spawn_child(
        &["args", "-o", "x", "--window-pages=4", "-q", "--", "-"],
        b"abc",
        0,
    );
    assert_eq!(c.status, 0, "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(c.stdout, b"3\n");
}

#[test]
fn spill_lets_a_pipe_be_read_twice() {
    let input = pattern(1 << 20);
    let dir = scratch_dir("spill-flag");
    let spill = dir.join("s.tmp");
    let c = spawn_child(
        &[
            "args",
            "--window-pages",
            "2",
            "--spill",
            spill.to_str().unwrap(),
        ],
        &input,
        4096,
    );
    assert_eq!(c.status, 0, "{}", String::from_utf8_lossy(&c.stderr));
    assert_eq!(c.stdout, format!("{}\n", input.len()).as_bytes());
    let c = spawn_child(&["args", "--window-pages", "2"], &input, 4096);
    assert_eq!(c.status, 1);
    let err = String::from_utf8(c.stderr).unwrap();
    assert!(err.starts_with("error[C003]: input needs --spill"), "{err}");
}
