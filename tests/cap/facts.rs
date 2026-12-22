// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{bin, cap, mixed, scratch, text};
use std::path::Path;
use std::process::Command;

const BUILD: [&str; 10] = [
    "build", "main.c", "util.rs", "--target", "rv64imac", "-o", "prog", "--facts", "f.lisp", "-q",
];

#[test]
fn repeat_build_elsewhere_with_extra_environment_is_identical() {
    let a = scratch("repeat-a");
    let b = scratch("repeat-b").join("deeper").join("still");
    std::fs::create_dir_all(&b).unwrap();
    mixed(&a);
    mixed(&b);
    let r = cap(&a, &BUILD);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    crate::tools();
    let r = crate::run_in(
        Path::new(env!("CARGO_BIN_EXE_cap")),
        &b,
        &BUILD,
        &[
            ("CC", "gcc"),
            ("CFLAGS", "-O3 -march=rv32gc"),
            ("RUSTFLAGS", "-C opt-level=3"),
            ("TMPDIR", "/nonexistent"),
            ("SOURCE_DATE_EPOCH", "1"),
            ("HOME", "/nonexistent"),
        ],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    for f in ["prog", "f.lisp"] {
        assert!(
            std::fs::read(a.join(f)).unwrap() == std::fs::read(b.join(f)).unwrap(),
            "{f} differs"
        );
    }
}

#[test]
fn quiet_success_prints_nothing() {
    let dir = scratch("quiet");
    mixed(&dir);
    let r = cap(&dir, &["build", "-q", "main.c", "util.rs", "-o", "prog"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert!(r.stdout.is_empty(), "{}", text(&r.stdout));
    assert!(r.stderr.is_empty(), "{}", text(&r.stderr));
    let r = cap(&dir, &["check", "-q", "main.c", "util.rs"]);
    assert_eq!(r.status.code(), Some(0));
    assert!(r.stdout.is_empty() && r.stderr.is_empty());
}

fn only_string(out: &str) -> String {
    let start = out.find('"').expect(out) + 1;
    let end = out.rfind('"').expect(out);
    out[start..end].replace("\\\"", "\"").replace("\\\\", "\\")
}

#[test]
fn reproducing_from_facts() {
    let dir = scratch("reproduce");
    mixed(&dir);
    let args = [
        "build", "main.c", "util.rs", "--target", "rv64imac", "-o", "my prog", "--facts", "f.lisp",
        "-q",
    ];
    let r = cap(&dir, &args);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let q = cap(
        &dir,
        &[
            "query",
            "f.lisp",
            "(select [id tool version command] {:from compilation, :where (eq id 0)})",
        ],
    );
    let out = text(&q.stdout);
    assert_eq!(q.status.code(), Some(0), "{}", text(&q.stderr));
    assert!(out.contains("[0 cap \"0.1.0\" "), "{out}");
    let line = only_string(&out[out.find("\"0.1.0\"").unwrap() + 7..]);
    assert_eq!(
        line,
        "cap build main.c util.rs --target rv64imac -o 'my prog' --facts f.lisp -q"
    );
    let t = cap(
        &dir,
        &["query", "f.lisp", "(select [target] {:from compilation})"],
    );
    assert!(
        text(&t.stdout).contains(":isa \\\"rv64imac\\\" :abi :lp64"),
        "{}",
        text(&t.stdout)
    );
    let first = std::fs::read(dir.join("my prog")).unwrap();
    let first_facts = std::fs::read(dir.join("f.lisp")).unwrap();
    std::fs::remove_file(dir.join("my prog")).unwrap();
    std::fs::remove_file(dir.join("f.lisp")).unwrap();
    let again = Command::new("/bin/sh")
        .arg("-c")
        .arg(&line)
        .current_dir(&dir)
        .env_clear()
        .env("PATH", bin())
        .output()
        .unwrap();
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    assert!(std::fs::read(dir.join("my prog")).unwrap() == first);
    assert!(std::fs::read(dir.join("f.lisp")).unwrap() == first_facts);
}

#[test]
fn facts_hold_every_unit() {
    let dir = scratch("units");
    mixed(&dir);
    let r = cap(&dir, &BUILD);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let q = cap(
        &dir,
        &[
            "query",
            "f.lisp",
            "(select [id path] {:from file, :where (eq id 1)})",
        ],
    );
    assert_eq!(q.status.code(), Some(0), "{}", text(&q.stderr));
    let facts = text(&std::fs::read(dir.join("f.lisp")).unwrap());
    assert!(facts.contains("\".cap-build/prog.1.cap.lisp\""), "{facts}");
    assert!(facts.contains("\".cap-build/prog.2.cap.lisp\""), "{facts}");
    assert!(dir.join(".cap-build/prog.1.cap.lisp").is_file());
    assert!(dir.join(".cap-build/prog.2.cap.lisp").is_file());
    assert_eq!(facts.matches("(facts compilation ").count(), 3);
}
