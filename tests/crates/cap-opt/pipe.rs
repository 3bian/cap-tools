// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::io::Write;
use std::process::{Command, Stdio};

use crate::{bin, check, scratch, tools};

const PROGRAM: &str = "(ns m)
(declare sink [o (own u32)] unit)
(declare look [r (lease read u32)] unit)
(defn twice [x u32] u32 (add.wrap x x))
;; The use after the return never runs.
(defn f [o (own u32)] unit (cap-free (move o)) (return) (sink o))
;; A constant branch: only the arm that hands the owner on stays.
(defn g [o (own u32)] unit (if (eq (the u32 1) (the u32 2)) (cap-free (move o)) (sink (move o))))
;; An inlined call between a lease and its use.
(defn h [x u32] u32 (let [r (borrow x)] (look r) (twice x)))
";

fn pipe(label: &str, input: &str) -> (i32, String, String, String) {
    tools();
    let dir = scratch(label);
    let mut optimiser = Command::new(env!("CARGO_BIN_EXE_cap-opt"))
        .args(["-v", "--temp-dir"])
        .arg(&dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let between = optimiser.stdout.take().unwrap();
    let checker = Command::new(bin("cap-lisp"))
        .args(["check", "--temp-dir"])
        .arg(&dir)
        .stdin(between)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    optimiser
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .or_else(|e| match e.kind() {
            std::io::ErrorKind::BrokenPipe => Ok(()),
            _ => Err(e),
        })
        .unwrap();
    let o = optimiser.wait_with_output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    let c = checker.wait_with_output().unwrap();
    (
        c.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&c.stdout).into_owned(),
        String::from_utf8_lossy(&c.stderr).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

#[test]
fn optimised_lease_code_passes_the_second_check() {
    let (status, out, err, summary) = pipe("pipe-passes", PROGRAM);
    assert_eq!(status, 0, "{err}");
    assert!(summary.contains("source LISP, 4 rules fired"), "{summary}");
    assert!(
        out.contains("(defn f [o (own u32)] unit (cap-free (move o)) (return))"),
        "{out}"
    );
    assert!(
        out.contains("(defn g [o (own u32)] unit (sink (move o)))"),
        "{out}"
    );
}

#[test]
fn a_planted_lease_bug_is_caught_as_l002() {
    let dir = scratch("pipe-plant");
    let planted = PROGRAM.replace("(return) (sink o)", "(sink o)");
    let r = check(&dir, &planted);
    assert_eq!(r.codes(), vec!["L002"], "{}", r.stderr);
    let (status, _, err, _) = pipe("pipe-plant-real", PROGRAM);
    assert_eq!(status, 0, "{err}");
}

#[test]
fn a_real_use_after_free_still_fails_after_optimisation() {
    let input = "(ns m)\n(declare sink [o (own u32)] unit)\n(defn f [o (own u32)] unit (cap-free (move o)) (if (eq (the u32 1) (the u32 1)) (sink o) (return)))\n";
    let (status, _, err, summary) = pipe("pipe-real-uaf", input);
    assert!(summary.contains("2 rules fired"), "{summary}");
    assert_eq!(status, 1);
    assert!(err.contains("error[L002]"), "{err}");
}

#[test]
fn explicit_dash_flags_stream_stdin_stdout_and_temp_spill() {
    let dir = scratch("pipe-dash");
    let r = crate::opt(&dir, &["--spill", "-", "-o", "-", "-"], PROGRAM);
    assert_eq!(r.status, 0, "{}", r.stderr);
    assert!(
        r.stdout
            .contains("(defn f [o (own u32)] unit (cap-free (move o)) (return))"),
        "{}",
        r.stdout
    );
    assert!(
        r.stdout
            .contains("(defn g [o (own u32)] unit (sink (move o)))"),
        "{}",
        r.stdout
    );
    assert_eq!(
        std::fs::read_dir(&dir).unwrap().count(),
        0,
        "no leaked temp files from --spill -"
    );
}
