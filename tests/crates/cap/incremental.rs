// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{bin, cap, elf, run_in, scratch, text, tools};

#[test]
fn only_checks_matching_functions_and_keeps_signatures() {
    let dir = scratch("only");
    let src = "\
(ns demo)
(defn bad_fn [x i32] i32
  (return true))
(defn good_fn [x i32] i32
  (return (bad_fn x)))
";
    std::fs::write(dir.join("a.lisp"), src).unwrap();

    let full = cap(&dir, &["check", "a.lisp"]);
    assert_eq!(full.status.code(), Some(1), "{}", text(&full.stderr));
    assert!(
        text(&full.stderr).contains("E005"),
        "{}",
        text(&full.stderr)
    );

    let good = cap(&dir, &["check", "--only", "good_", "a.lisp"]);
    assert_eq!(good.status.code(), Some(0), "{}", text(&good.stderr));

    let bad = cap(&dir, &["check", "--only", "bad_", "a.lisp"]);
    assert_eq!(bad.status.code(), Some(1), "{}", text(&bad.stderr));
    assert!(text(&bad.stderr).contains("E005"), "{}", text(&bad.stderr));

    let build_only = cap(&dir, &["build", "--only", "good_", "a.lisp", "-o", "out"]);
    assert_eq!(
        build_only.status.code(),
        Some(2),
        "{}",
        text(&build_only.stderr)
    );
    assert!(
        text(&build_only.stderr).contains("C001") || text(&build_only.stderr).contains("C002"),
        "{}",
        text(&build_only.stderr)
    );

    tools();
    let cap_lisp = bin().join("cap-lisp");
    let lower_only = run_in(
        &cap_lisp,
        &dir,
        &["lower", "--only", "good_", "a.lisp", "-o", "/dev/null"],
        &[],
    );
    assert_eq!(
        lower_only.status.code(),
        Some(2),
        "{}",
        text(&lower_only.stderr)
    );
    assert!(
        text(&lower_only.stderr).contains("C002"),
        "{}",
        text(&lower_only.stderr)
    );
}

#[test]
fn cache_dir_reuses_file_check_and_invalidates_on_edit() {
    let dir = scratch("cache-file-check");
    let cache = dir.join("cache");
    std::fs::write(
        dir.join("util.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
    )
    .unwrap();

    let cstr = cache.to_str().unwrap();
    let r1 = cap(&dir, &["check", "--cache-dir", cstr, "util.rs"]);
    let e1 = text(&r1.stderr);
    assert_eq!(r1.status.code(), Some(0), "{e1}");
    assert!(e1.contains("Checking util.rs"), "{e1}");
    assert!(!e1.contains("Cached util.rs"), "{e1}");

    let r2 = cap(&dir, &["check", "--cache-dir", cstr, "util.rs"]);
    let e2 = text(&r2.stderr);
    assert_eq!(r2.status.code(), Some(0), "{e2}");
    assert!(e2.contains("Cached util.rs"), "{e2}");

    std::fs::write(
        dir.join("util.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    let x: bool = a;\n    b\n}\n",
    )
    .unwrap();
    let r3 = cap(&dir, &["check", "--cache-dir", cstr, "util.rs"]);
    assert_eq!(r3.status.code(), Some(1), "{}", text(&r3.stderr));
}

#[test]
fn cache_dir_only_does_not_poison_full_check() {
    let dir = scratch("cache-only-key");
    let cache = dir.join("cache");
    std::fs::write(
        dir.join("a.lisp"),
        "(ns demo)\n(defn bad_fn [x i32] i32 (return true))\n(defn good_fn [x i32] i32 (return x))\n",
    )
    .unwrap();
    let cstr = cache.to_str().unwrap();

    let r1 = cap(
        &dir,
        &["check", "--cache-dir", cstr, "--only", "good_", "a.lisp"],
    );
    assert_eq!(r1.status.code(), Some(0), "{}", text(&r1.stderr));

    let r2 = cap(&dir, &["check", "--cache-dir", cstr, "a.lisp"]);
    assert_eq!(r2.status.code(), Some(1), "{}", text(&r2.stderr));
    assert!(text(&r2.stderr).contains("E005"), "{}", text(&r2.stderr));
}

#[test]
fn cache_dir_reuses_object_for_file_build() {
    let dir = scratch("cache-file-build");
    let cache = dir.join("cache");
    std::fs::write(
        dir.join("main.lisp"),
        "(ns main)\n(defn main [] i32 (return 42))\n",
    )
    .unwrap();
    let cstr = cache.to_str().unwrap();

    let r1 = cap(
        &dir,
        &["build", "--cache-dir", cstr, "main.lisp", "-o", "p1"],
    );
    let e1 = text(&r1.stderr);
    assert_eq!(r1.status.code(), Some(0), "{e1}");
    assert!(e1.contains("Compiling main.lisp"), "{e1}");
    assert_eq!(
        elf(&std::fs::read(dir.join("p1")).unwrap()),
        (true, true, true, false)
    );

    let r2 = cap(
        &dir,
        &["build", "--cache-dir", cstr, "main.lisp", "-o", "p2"],
    );
    let e2 = text(&r2.stderr);
    assert_eq!(r2.status.code(), Some(0), "{e2}");
    assert!(e2.contains("Cached main.lisp"), "{e2}");
    assert_eq!(
        elf(&std::fs::read(dir.join("p2")).unwrap()),
        (true, true, true, false)
    );
}

#[test]
fn cache_dir_reuses_unchanged_crate_modules_on_body_only_edit() {
    let dir = scratch("cache-crate");
    let src = dir.join("src");
    let cache = dir.join("cache");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("main.rs"),
        "mod helper;\nfn main() -> i32 {\n    helper::add(40, 2)\n}\n",
    )
    .unwrap();
    std::fs::write(
        src.join("helper.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
    )
    .unwrap();

    let cstr = cache.to_str().unwrap();
    let args = [
        "check",
        "--crate-type",
        "bin",
        "--cache-dir",
        cstr,
        "src/main.rs",
    ];

    let r1 = cap(&dir, &args);
    let e1 = text(&r1.stderr);
    assert_eq!(r1.status.code(), Some(0), "{e1}");
    assert!(e1.contains("Checking src/main.rs"), "{e1}");
    assert!(e1.contains("Checking src/helper.rs"), "{e1}");

    let r2 = cap(&dir, &args);
    let e2 = text(&r2.stderr);
    assert_eq!(r2.status.code(), Some(0), "{e2}");
    assert!(e2.contains("Cached src/main.rs"), "{e2}");
    assert!(e2.contains("Cached src/helper.rs"), "{e2}");

    std::fs::write(
        src.join("helper.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b + 1\n}\n",
    )
    .unwrap();
    let r3 = cap(&dir, &args);
    let e3 = text(&r3.stderr);
    assert_eq!(r3.status.code(), Some(0), "{e3}");
    assert!(e3.contains("Checking src/helper.rs"), "{e3}");
    assert!(
        e3.contains("Cached src/main.rs"),
        "unchanged .cpi should keep main.rs cached:\n{e3}"
    );

    std::fs::write(
        src.join("helper.rs"),
        "pub fn add(a: i32, b: i32, c: i32) -> i32 {\n    a + b + c\n}\n",
    )
    .unwrap();
    let r4 = cap(&dir, &args);
    assert_eq!(r4.status.code(), Some(1), "{}", text(&r4.stderr));
}

#[test]
fn watch_reruns_on_file_edit() {
    let dir = scratch("watch");
    let cache = dir.join("cache");
    std::fs::write(
        dir.join("a.lisp"),
        "(ns demo)\n(defn id [x i32] i32 (return x))\n",
    )
    .unwrap();
    tools();

    let mut child = Command::new(env!("CARGO_BIN_EXE_cap"))
        .args([
            "check",
            "--watch",
            "--cache-dir",
            cache.to_str().unwrap(),
            "a.lisp",
        ])
        .current_dir(&dir)
        .env_clear()
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    let stderr = child.stderr.take().unwrap();
    let mut reader = BufReader::new(stderr);
    let mut line = String::new();
    let mut saw_watching = false;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        line.clear();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 {
            break;
        }
        if line.contains("Watching") {
            saw_watching = true;
            break;
        }
    }
    assert!(saw_watching, "expected Watching status line");

    std::fs::write(
        dir.join("a.lisp"),
        "(ns demo)\n(defn id [x i32] i32 (return (add.trap x 1)))\n",
    )
    .unwrap();

    let mut saw_changed = false;
    let mut saw_finished = false;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        line.clear();
        let n = reader.read_line(&mut line).unwrap();
        if n == 0 {
            break;
        }
        if line.contains("Changed") {
            saw_changed = true;
        }
        if saw_changed && line.contains("Finished") {
            saw_finished = true;
            break;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    assert!(saw_changed, "expected Changed status line after edit");
    assert!(saw_finished, "expected Finished status line after re-check");
}
