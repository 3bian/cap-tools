// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{bin, cap, installed, mixed, run_in, scratch, text};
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
fn thin_router_build_equals_the_piped_programs() {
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
fn thin_router_spawns_sibling_tools_and_rejects_missing_siblings() {
    let dir = scratch("thin-router-spawn");
    let tool = installed(&dir, &["cap-opt"]);
    let missing = run_in(&tool.cap, &dir, &["opt", "--help"], &[]);
    assert_eq!(missing.status.code(), Some(2), "{}", text(&missing.stderr));
    let err = text(&missing.stderr);
    assert!(err.contains("C002") && err.contains("cap-opt"), "{err}");

    for sub in [
        "as", "ld", "lisp", "kernel", "policy", "infer", "prove", "fmt", "lint",
    ] {
        let direct = run_in(&bin().join(format!("cap-{sub}")), &dir, &["--help"], &[]);
        let routed = cap(&dir, &[sub, "--help"]);
        assert_eq!(routed.status.code(), direct.status.code(), "cap {sub}");
        assert_eq!(routed.stdout, direct.stdout, "cap {sub} stdout mismatch");
        assert_eq!(routed.stderr, direct.stderr, "cap {sub} stderr mismatch");
    }
}
