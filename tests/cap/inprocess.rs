// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{bin, cap, mixed, run_in, scratch, text};
use cap_common::system::system::System;
use cap_common::window::page::Page;
use std::path::Path;

fn step(dir: &Path, program: &str, args: &[&str]) {
    let r = run_in(&bin().join(program), dir, args, &[]);
    assert_eq!(
        r.status.code(),
        Some(0),
        "{program} {args:?}: {}",
        text(&r.stderr)
    );
}

fn piped(dir: &Path, target: &str, release: bool, out: &str) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tables/runtime");
    let t = ["--temp-dir", ".", "--target", target];
    step(
        dir,
        "cap-lang-cc",
        &[&["import"], &t[..], &["-o", "m.lisp", "main.c"]].concat(),
    );
    step(
        dir,
        "cap-lang-rustc",
        &["import", "--temp-dir", ".", "-o", "u.lisp", "util.rs"],
    );
    for u in ["m", "u"] {
        let mut source = format!("{u}.lisp");
        if release {
            let o = format!("{u}.opt.lisp");
            step(dir, "cap-opt", &[&t[..], &["-o", &o, &source]].concat());
            source = o;
        }
        let mut asm = format!("{u}.s.lisp");
        step(dir, "cap-lisp", &[&t[..], &["-o", &asm, &source]].concat());
        if release {
            let o = format!("{u}.s.opt.lisp");
            step(dir, "cap-opt", &[&t[..], &["-o", &o, &asm]].concat());
            asm = o;
        }
        step(
            dir,
            "cap-as",
            &[&t[..], &["-o", &format!("{u}.o"), &asm]].concat(),
        );
    }
    let parts = [
        "linux-user/start-rv64",
        "linux-user/system-rv64",
        "alloc/none-rv64",
        "support/int128-rv64",
    ];
    for (k, p) in parts.iter().enumerate() {
        let src = root.join(format!("{p}.lisp"));
        step(
            dir,
            "cap-as",
            &[&t[..], &["-o", &format!("rt{k}.o"), src.to_str().unwrap()]].concat(),
        );
    }
    step(
        dir,
        "cap-ld",
        &[
            "--temp-dir",
            ".",
            "-o",
            out,
            "rt0.o",
            "m.o",
            "u.o",
            "rt1.o",
            "rt2.o",
            "rt3.o",
        ],
    );
}

#[test]
fn in_process_build_equals_the_piped_programs() {
    for (label, target, release) in [
        ("plain", "rv64imac", false),
        ("release", "rv64imac_zba_zbb", true),
    ] {
        let dir = scratch(&format!("inprocess-{label}"));
        mixed(&dir);
        let mut args = vec![
            "build", "-q", "main.c", "util.rs", "--target", target, "-o", "prog",
        ];
        if release {
            args.push("--release");
        }
        let r = cap(&dir, &args);
        assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
        piped(&dir, target, release, "piped");
        assert!(
            std::fs::read(dir.join("prog")).unwrap() == std::fs::read(dir.join("piped")).unwrap(),
            "{label}: cap build differs from the piped programs"
        );
    }
}

#[test]
fn a_tool_run_in_process_gives_back_its_pages_and_files() {
    crate::tools();
    let dir = scratch("inprocess-pages");
    std::fs::write(
        dir.join("a.lisp"),
        "(ns a)\n(defn f [] i32 (if true (return 1) (return 2)))\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("bad.lisp"),
        "(ns bad)\n(defn f [] i32 (return true))\n",
    )
    .unwrap();
    std::fs::write(dir.join("c.c"), "int f(void) { return 3; }\n").unwrap();
    std::fs::write(dir.join("r.rs"), "pub fn g() -> i32 {\n    4\n}\n").unwrap();
    let d = dir.to_str().unwrap().to_string();
    let p = |name: &str| format!("{d}/{name}");
    let lines: Vec<(Vec<String>, i32)> = vec![
        (vec!["cap-opt", "-o", &p("o.lisp"), &p("a.lisp")], 0),
        (vec!["cap-opt", "-o", &p("o.lisp"), &p("missing.lisp")], 1),
        (
            vec!["cap-lisp", "-q", "-o", &p("a.s.lisp"), &p("a.lisp")],
            0,
        ),
        (
            vec!["cap-lisp", "-q", "check", "-o", &p("b.out"), &p("bad.lisp")],
            1,
        ),
        (vec!["cap-as", "-q", "-o", &p("a.o"), &p("a.s.lisp")], 0),
        (vec!["cap-as", "-q", "-o", &p("b.o"), &p("bad.lisp")], 1),
        (vec!["cap-ld", "-q", "-r", "-o", &p("ar.o"), &p("a.o")], 0),
        (vec!["cap-ld", "-q", "-o", &p("x"), &p("none.o")], 1),
        (
            vec!["cap-lang-cc", "import", "-q", "-o", &p("c.lisp"), &p("c.c")],
            0,
        ),
        (
            vec![
                "cap-lang-rustc",
                "import",
                "-q",
                "-o",
                &p("r.lisp"),
                &p("r.rs"),
            ],
            0,
        ),
        (
            vec![
                "cap-lang-rustc",
                "import",
                "-q",
                "-o",
                &p("q.lisp"),
                &p("c.c"),
            ],
            1,
        ),
    ]
    .into_iter()
    .map(|(l, s)| (l.into_iter().map(String::from).collect(), s))
    .collect();
    let mut system = System::new();
    let before = Page::in_use();
    let files = system.open_files();
    for (line, want) in &lines {
        let mut words: Vec<&[u8]> = line.iter().map(|w| w.as_bytes()).collect();
        words.insert(1, d.as_bytes());
        words.insert(1, b"--temp-dir");
        let status = cap::tool::call(&mut system, &words).expect("cap links it");
        assert_eq!(status, *want, "{line:?}");
        assert_eq!(Page::in_use(), before, "{line:?}: pages kept");
        assert_eq!(system.open_files(), files, "{line:?}: files left open");
    }
    assert!(std::fs::read(p("o.lisp")).unwrap().starts_with(b"(ns a)"));
}
