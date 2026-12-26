// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap, elf, mixed, scratch, text};

#[test]
fn builds_mixed_languages() {
    let dir = scratch("mixed");
    mixed(&dir);
    let r = cap(
        &dir,
        &[
            "build", "main.c", "util.rs", "--target", "rv64imac", "--abi", "lp64", "-o", "prog",
        ],
    );
    let err = text(&r.stderr);
    assert_eq!(r.status.code(), Some(0), "{err}");
    assert!(r.stdout.is_empty(), "status lines go to standard error");
    for line in [
        "   Compiling main.c (rv64imac)",
        "   Compiling util.rs (rv64imac)",
        "     Linking prog",
        "    Finished 2 units",
    ] {
        assert!(err.lines().any(|l| l == line), "{line:?} in {err}");
    }
    let prog = std::fs::read(dir.join("prog")).unwrap();
    assert_eq!(
        elf(&prog),
        (true, true, true, false),
        "a static RV64 executable"
    );
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, [".cap-build", "main.c", "prog", "util.rs"]);
    let mut lisp_files: Vec<String> = std::fs::read_dir(dir.join(".cap-build"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    lisp_files.sort();
    assert_eq!(
        lisp_files,
        [
            "prog.1.cap.lisp",
            "prog.1.s.lisp",
            "prog.2.cap.lisp",
            "prog.2.s.lisp",
        ]
    );
    let prog1_lisp = std::fs::read_to_string(dir.join(".cap-build/prog.1.cap.lisp")).unwrap();
    assert!(
        prog1_lisp.lines().any(|l| l.starts_with("  (")),
        "expected indented .cap-build/prog.1.cap.lisp:\n{prog1_lisp}"
    );
    assert!(
        crate::reader::forms(prog1_lisp.as_bytes()).is_ok(),
        "formatted .cap-build/prog.1.cap.lisp must read back cleanly"
    );
}

#[test]
fn builds_lisp_assembly_and_rv32() {
    let dir = scratch("rv32");
    std::fs::write(
        dir.join("main.lisp"),
        "(ns main)\n(defn main [] i32 (return 7))\n",
    )
    .unwrap();
    let r = cap(
        &dir,
        &[
            "build",
            "-q",
            "main.lisp",
            "--target",
            "rv32imac",
            "-o",
            "p32",
        ],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let prog = std::fs::read(dir.join("p32")).unwrap();
    assert_eq!(elf(&prog), (false, true, true, false));
}

#[test]
fn release_runs_the_optimiser_and_only_then() {
    let dir = scratch("release");
    mixed(&dir);
    let plain = cap(&dir, &["build", "-v", "main.c", "util.rs", "-o", "a"]);
    let err = text(&plain.stderr);
    assert_eq!(plain.status.code(), Some(0), "{err}");
    assert!(!err.contains("cap-opt:"), "{err}");
    let release = cap(
        &dir,
        &[
            "build",
            "-v",
            "--release",
            "main.c",
            "util.rs",
            "--target",
            "rv64imac_zba_zbb",
            "-o",
            "c",
        ],
    );
    let err = text(&release.stderr);
    assert_eq!(release.status.code(), Some(0), "{err}");
    assert_eq!(err.matches("cap-opt: source LISP").count(), 2, "{err}");
    assert_eq!(err.matches("cap-opt: assembly LISP").count(), 2, "{err}");
    assert_eq!(
        elf(&std::fs::read(dir.join("c")).unwrap()),
        (true, true, true, false)
    );
    assert!(dir.join(".cap-build/c.1.opt.lisp").is_file());
    assert!(dir.join(".cap-build/c.1.s.opt.lisp").is_file());
}

#[test]
fn build_dir_flag_overrides_lisp_output_directory() {
    let dir = scratch("build-dir");
    mixed(&dir);
    let r = cap(
        &dir,
        &[
            "build",
            "--build-dir",
            "custom-lisp",
            "main.c",
            "util.rs",
            "--target",
            "rv64imac",
            "-o",
            "prog",
        ],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert!(!dir.join(".cap-build").exists());
    let mut lisp_files: Vec<String> = std::fs::read_dir(dir.join("custom-lisp"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    lisp_files.sort();
    assert_eq!(
        lisp_files,
        [
            "prog.1.cap.lisp",
            "prog.1.s.lisp",
            "prog.2.cap.lisp",
            "prog.2.s.lisp",
        ]
    );
    let prog1_lisp = std::fs::read_to_string(dir.join("custom-lisp/prog.1.cap.lisp")).unwrap();
    assert!(
        prog1_lisp.lines().any(|l| l.starts_with("  (")),
        "expected indented custom-lisp/prog.1.cap.lisp:\n{prog1_lisp}"
    );
}

#[test]
fn check_stops_before_assembling() {
    let dir = scratch("check");
    mixed(&dir);
    let r = cap(&dir, &["check", "-v", "main.c", "util.rs"]);
    let err = text(&r.stderr);
    assert_eq!(r.status.code(), Some(0), "{err}");
    assert!(err.contains("    Checking main.c (rv64imac)"), "{err}");
    assert!(err.contains("    Finished 2 units"), "{err}");
    assert_eq!(err.matches("cap-lisp check:").count(), 2, "{err}");
    assert!(
        !err.contains("cap-lisp lower") && !err.contains("Linking"),
        "{err}"
    );
    let mut left: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    left.sort();
    assert_eq!(left, [".cap-build", "main.c", "util.rs"]);
    let mut lisp_files: Vec<String> = std::fs::read_dir(dir.join(".cap-build"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    lisp_files.sort();
    assert_eq!(
        lisp_files,
        [
            "cap-check.1.cap.lisp",
            "cap-check.1.checked.lisp",
            "cap-check.2.cap.lisp",
            "cap-check.2.checked.lisp",
        ]
    );
    let check1_lisp = std::fs::read_to_string(dir.join(".cap-build/cap-check.1.cap.lisp")).unwrap();
    assert!(
        check1_lisp.lines().any(|l| l.starts_with("  (")),
        "expected indented .cap-build/cap-check.1.cap.lisp:\n{check1_lisp}"
    );
}

#[test]
fn check_reports_the_converter_and_cap_lisp() {
    let dir = scratch("check-errors");
    std::fs::write(dir.join("a.c"), "int main(void) { return nope; }\n").unwrap();
    let r = cap(&dir, &["check", "a.c"]);
    let err = text(&r.stderr);
    assert_eq!(r.status.code(), Some(1), "{err}");
    assert!(err.contains("error[") && err.contains("a.c"), "{err}");
    std::fs::write(
        dir.join("b.lisp"),
        "(ns b)\n(defn main [] i32 (return true))\n",
    )
    .unwrap();
    let r = cap(&dir, &["check", "b.lisp"]);
    let err = text(&r.stderr);
    assert_eq!(r.status.code(), Some(1), "{err}");
    assert!(err.contains("error[") && err.contains("b.lisp"), "{err}");
}

#[test]
fn refuses_unknown_extensions_and_missing_inputs() {
    let dir = scratch("refuse");
    let r = cap(&dir, &["build", "notes.txt"]);
    assert_eq!(r.status.code(), Some(2));
    assert!(text(&r.stderr).contains("notes.txt"));
    let r = cap(&dir, &["build"]);
    assert_eq!(r.status.code(), Some(2));
    let r = cap(&dir, &["build", "--target", "rv32emc_xcheriot", "a.lisp"]);
    assert_eq!(r.status.code(), Some(2), "{}", text(&r.stderr));
    for flag in ["--cheri", "--pointers"] {
        let r = cap(&dir, &["build", flag, "y", "a.lisp"]);
        assert_eq!(r.status.code(), Some(2), "{}", text(&r.stderr));
        let e = text(&r.stderr);
        assert!(e.contains("[C001]") && !e.contains("--target"), "{e}");
    }
}

#[test]
fn build_persisted_cap_lisp_reads_back_cleanly() {
    let dir = scratch("build-clojure");
    crate::mixed(&dir);
    let r = cap(
        &dir,
        &[
            "build", "main.c", "util.rs", "--target", "rv64imac", "--abi", "lp64", "-o", "prog",
        ],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    for name in ["prog.1.cap.lisp", "prog.2.cap.lisp"] {
        let path = dir.join(".cap-build").join(name);
        let bytes = std::fs::read(&path).unwrap();
        let src = std::str::from_utf8(&bytes).unwrap();
        assert!(
            !src.contains("#x") && !src.contains("#b") && !src.contains("#\\"),
            "{name}"
        );
        assert!(
            crate::reader::forms(&bytes).is_ok(),
            "{name} must read back cleanly with cap-common"
        );
    }
}
