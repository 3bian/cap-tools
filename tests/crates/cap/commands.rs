// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap, installed, run_in, scratch, text};
use cap_common::language::{EXTENSIONS, Language};

#[test]
fn explain_describes_a_code() {
    let dir = scratch("explain");
    let r = cap(&dir, &["explain", "L002"]);
    let out = text(&r.stdout);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert!(out.starts_with("L002: use after free\n\n"), "{out}");
    assert!(out.len() > 40, "{out}");
    let r = cap(&dir, &["explain", "Z999"]);
    assert_eq!(r.status.code(), Some(2));
    assert!(text(&r.stderr).contains("Z999"));
}

#[test]
fn runs_an_external_subcommand_beside_cap() {
    let dir = scratch("external");
    let tool = crate::installed(&dir, &[]);
    let foo = dir.join("tools").join("cap-foo");
    std::fs::write(&foo, "#!/bin/sh\necho \"foo: $# [$1] [$2]\"\nexit 3\n").unwrap();
    let mut p = std::fs::metadata(&foo).unwrap().permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut p, 0o755);
    std::fs::set_permissions(&foo, p).unwrap();
    let r = run_in(&tool.cap, &dir, &["foo", "a b", "--help"], &[]);
    assert_eq!(text(&r.stdout), "foo: 2 [a b] [--help]\n");
    assert_eq!(r.status.code(), Some(3), "its exit status is cap's");
    let r = run_in(&tool.cap, &dir, &["bar"], &[]);
    assert_eq!(r.status.code(), Some(2));
    assert!(text(&r.stderr).contains("cap-bar"));
}

#[test]
fn install_makes_every_name_and_each_runs_as_its_job() {
    let dir = scratch("install");
    let _tools = crate::installed(&dir, &[]);
    let t = dir.join("tools");
    let mut names = vec![
        "cap",
        "cap-fmt",
        "cap-lint",
        "cap-lisp",
        "cap-lang-cc",
        "cap-lang-c++",
        "cap-lang-rustc",
        "cap-cc",
        "cap-c++",
        "cap-rustc",
        "cap-as",
        "cap-as-riscv",
        "cap-as-riscv-y",
        "cap-as-riscv-cheriot",
        "cap-ld",
        "cap-opt",
        "cap-query",
        "cap-test",
        "cap-compat",
        "cap-infer",
        "cap-kernel",
        "cap-policy",
        "cap-prove",
        "cap-make",
        "cap-lang-asm",
        "cap-riscv",
        "cap-riscv-bridge",
    ];
    let compat: Vec<String> = [
        "gcc",
        "cc",
        "g++",
        "c++",
        "clang",
        "clang++",
        "as",
        "ld",
        "ld.lld",
        "ld.bfd",
        "ar",
        "llvm-ar",
        "ranlib",
        "llvm-ranlib",
        "nm",
        "llvm-nm",
        "objcopy",
        "llvm-objcopy",
        "objdump",
        "llvm-objdump",
        "readelf",
        "llvm-readelf",
        "strip",
        "llvm-strip",
        "rustc",
        "cargo",
    ]
    .iter()
    .map(|n| format!("cap-compat-{n}"))
    .collect();
    names.extend(compat.iter().map(|s| s.as_str()));
    names.push("include");
    let mut found: Vec<String> = std::fs::read_dir(&t)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    found.sort();
    let mut wanted: Vec<String> = names.iter().map(|s| s.to_string()).collect();
    wanted.sort();
    assert_eq!(found, wanted);
    assert!(t.join("include/cheriintrin.h").is_file());
    assert!(t.join("include/cheri_init_globals_bw.h").is_file());
    #[cfg(unix)]
    {
        assert!(
            !std::fs::symlink_metadata(t.join("cap"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(
            !std::fs::symlink_metadata(t.join("cap-as"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(
            !std::fs::symlink_metadata(t.join("cap-compat"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(
            !std::fs::symlink_metadata(t.join("cap-lang-cc"))
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_link(t.join("cap-lang-c++")).unwrap(),
            std::path::Path::new("cap-lang-cc")
        );
        for alias in ["cap-as-riscv", "cap-as-riscv-y", "cap-as-riscv-cheriot"] {
            assert_eq!(
                std::fs::read_link(t.join(alias)).unwrap(),
                std::path::Path::new("cap-as")
            );
        }
        for alias in ["cap-cc", "cap-c++", "cap-rustc"] {
            assert_eq!(
                std::fs::read_link(t.join(alias)).unwrap(),
                std::path::Path::new("cap-compat")
            );
        }
        for alias in &compat {
            assert_eq!(
                std::fs::read_link(t.join(alias)).unwrap(),
                std::path::Path::new("cap-compat")
            );
        }
    }
    let c = run_in(&t.join("cap-lang-c++"), &dir, &["--help"], &[]);
    let out = text(&c.stdout);
    assert_eq!(c.status.code(), Some(0));
    assert!(out.contains("Usage: cap-lang-c++ "), "{out}");
    assert!(out.contains("Convert C++"), "{out}");
    let y = run_in(&t.join("cap-as-riscv-y"), &dir, &["--help"], &[]);
    assert_eq!(y.status.code(), Some(0));
    assert!(text(&y.stdout).contains("Usage: cap-as "));
    std::fs::write(dir.join("f.s.lisp"), "(label f)\n(add a0 a0 a1)\n(ret)\n").unwrap();
    let flags = ["--target", "rv64imac", "--allow-draft", "y=0.9.10"];
    let mut a: Vec<&str> = flags.to_vec();
    a.extend(["-o", "y.o", "f.s.lisp"]);
    let r = run_in(&t.join("cap-as-riscv-y"), &dir, &a, &[]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let mut b: Vec<&str> = flags.to_vec();
    b[1] = "rv64imacy";
    b.extend(["-o", "z.o", "f.s.lisp"]);
    let r = run_in(&t.join("cap-as"), &dir, &b, &[]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert!(std::fs::read(dir.join("y.o")).unwrap() == std::fs::read(dir.join("z.o")).unwrap());
    let r = run_in(
        &t.join("cap-as-riscv-y"),
        &dir,
        &["--target", "rv32emc_xcheriot", "f.s.lisp"],
        &[],
    );
    assert_eq!(r.status.code(), Some(2));
    let g = run_in(&t.join("cap-compat-g++"), &dir, &["--version"], &[]);
    let out = text(&g.stdout);
    assert_eq!(g.status.code(), Some(0));
    assert!(out.starts_with("g++ (Cap cap-compat-g++) "), "{out}");
    let before = std::fs::read(t.join("cap-as")).unwrap();
    let r = run_in(&t.join("cap"), &dir, &["install", t.to_str().unwrap()], &[]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert!(std::fs::read(t.join("cap-as")).unwrap() == before);
    assert!(std::fs::read(t.join("cap-as-riscv-y")).unwrap() == before);
}

#[test]
fn every_help_fits_one_screen_and_reads_back() {
    let dir = scratch("help");
    let mut screens = vec![vec!["--help"], vec!["help"]];
    for c in [
        "build", "check", "convert", "lint", "policy", "query", "test", "fmt", "targets",
        "explain", "help", "version", "install",
    ] {
        screens.push(vec!["help", c]);
        screens.push(vec![c, "--help"]);
    }
    for args in &screens {
        if args[0] == "query" || args[0] == "test" {
            continue;
        }
        let r = cap(&dir, args);
        let out = text(&r.stdout);
        assert_eq!(r.status.code(), Some(0), "{args:?}");
        let limit = if args.contains(&"build") || args.contains(&"check") {
            36
        } else {
            30
        };
        assert!(out.lines().count() <= limit, "{args:?}: {out}");
        assert!(out.lines().all(|l| l.len() <= 80), "{args:?}: {out}");
        assert!(out.contains("\nUsage: cap"), "{args:?}: {out}");
    }
    let main = text(&cap(&dir, &["--help"]).stdout);
    assert!(main.contains("Workflow:\n"), "{main}");
    assert!(main.contains("Tools:"), "{main}");
    assert!(main.contains("Utilities:\n"), "{main}");
    let infer_help = text(&cap(&dir, &["help", "infer"]).stdout);
    assert!(infer_help.contains("cap-infer --help"), "{infer_help}");
    for (e, _) in EXTENSIONS.iter() {
        let e = std::str::from_utf8(e).unwrap();
        assert!(main.contains(&format!(" {e} ")), "{e} in {main}");
    }
    let r = cap(&dir, &["--help-lisp"]);
    let o = crate::reader::forms(&r.stdout).unwrap();
    let has = |a: &str, b: &str| {
        o.iter()
            .any(|f| f.contains(&format!(" {a}\n")) && f.contains(&format!(" {b}\n")))
    };
    assert!(has("command", "build"), "{o:?}");
    assert!(has("command", "policy"), "{o:?}");
    assert!(has("flag", "--release"), "{o:?}");
    assert!(has("flag", "--to"), "{o:?}");
    let opt = crate::run_in(&crate::bin().join("cap-opt"), &dir, &["--help-lisp"], &[]);
    assert!(crate::reader::forms(&opt.stdout).unwrap().len() > 5);
    let opt = crate::run_in(&crate::bin().join("cap-opt"), &dir, &["--help"], &[]);
    let out = text(&opt.stdout);
    assert!(
        out.lines().count() <= 24 && out.lines().all(|l| l.len() <= 80),
        "{out}"
    );
    let r = cap(&dir, &["build", "--help-lisp"]);
    assert!(crate::reader::forms(&r.stdout).unwrap().len() > 15);
}

#[test]
fn version_is_the_workspace_version() {
    let manifest =
        std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.toml")).unwrap();
    let line = manifest
        .lines()
        .find(|l| l.starts_with("version = "))
        .unwrap();
    let version = std::str::from_utf8(cap::VERSION).unwrap();
    assert_eq!(line, format!("version = \"{version}\""));
    let dir = scratch("version");
    for args in [["version"], ["--version"]] {
        let r = cap(&dir, &args);
        assert_eq!(text(&r.stdout), format!("cap {version}\n"));
    }
}

#[test]
fn extensions_map_to_converters() {
    let cases = [
        ("a.c", Language::C, Some("cap-lang-cc"), ""),
        ("a.cpp", Language::Cpp, Some("cap-lang-cc"), "c++"),
        ("a.C", Language::Cpp, Some("cap-lang-cc"), "c++"),
        ("a.c++", Language::Cpp, Some("cap-lang-cc"), "c++"),
        ("a.rs", Language::Rust, Some("cap-lang-rustc"), ""),
        ("a.lisp", Language::Lisp, None, ""),
        ("a.cap", Language::Lisp, None, ""),
        ("a.s.lisp", Language::Assembly, None, ""),
        ("a.s", Language::Gnu, Some("cap-lang-asm"), ""),
        ("lib.a", Language::Object, None, ""),
    ];
    for (path, language, program, dialect) in cases {
        let l = Language::parse(path.as_bytes()).unwrap();
        assert!(l == language, "{path}");
        match (l.converter(), program) {
            (Some(c), Some(p)) => {
                assert_eq!(c.program, p.as_bytes(), "{path}");
                assert_eq!(c.dialect, dialect.as_bytes(), "{path}");
            }
            (None, None) => {}
            _ => panic!("{path}"),
        }
    }
    assert!(Language::parse(b"notes.txt").is_none());
    assert!(Language::parse(b".c").is_none());
}

#[test]
fn convert_runs_the_converters() {
    let dir = scratch("convert");
    crate::mixed(&dir);
    let r = cap(
        &dir,
        &["convert", "--to", "lisp", "util.rs", "-o", "util.lisp"],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let lisp = text(&std::fs::read(dir.join("util.lisp")).unwrap());
    assert!(lisp.contains("(defn add"), "{lisp}");
    let r = cap(&dir, &["convert", "--to", "rust", "util.lisp"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert!(text(&r.stdout).contains("pub fn add(a: i32, b: i32) -> i32"));
    let r = cap(&dir, &["convert", "-q", "--to", "c++", "main.c"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    assert!(text(&r.stdout).contains("return add(40, 2);"));
    assert!(!dir.join("main.c.convert.lisp").exists());
    let r = cap(&dir, &["convert", "--to", "lisp", "util.lisp"]);
    assert_eq!(r.status.code(), Some(2));
    let r = cap(&dir, &["convert", "util.rs"]);
    assert_eq!(r.status.code(), Some(2));
}

#[test]
fn query_and_test_pass_their_arguments_on() {
    let dir = scratch("passing");
    let r = cap(&dir, &["query", "--help"]);
    assert!(text(&r.stdout).contains("Usage: cap-query "));
    let r = cap(&dir, &["test", "--help"]);
    assert!(text(&r.stdout).contains("Usage: cap-test "));
    let r = cap(&dir, &["test", "frobnicate"]);
    assert_ne!(r.status.code(), Some(0));
}

#[test]
fn every_cap_binary_has_consistent_cargo_style_cli() {
    let dir = scratch("all-clis");
    crate::tools();
    let bin = crate::bin();
    let version = std::str::from_utf8(cap::VERSION).unwrap();
    let binaries = [
        "cap",
        "cap-as",
        "cap-compat",
        "cap-fmt",
        "cap-infer",
        "cap-kernel",
        "cap-lang-asm",
        "cap-lang-cc",
        "cap-lang-rustc",
        "cap-ld",
        "cap-lint",
        "cap-lisp",
        "cap-make",
        "cap-opt",
        "cap-policy",
        "cap-prove",
        "cap-query",
        "cap-riscv",
        "cap-riscv-bridge",
        "cap-test",
    ];
    for name in binaries {
        let exe = bin.join(name);
        for flag in ["--help", "-h"] {
            let r = run_in(&exe, &dir, &[flag], &[]);
            assert_eq!(
                r.status.code(),
                Some(0),
                "{name} {flag}: {}",
                text(&r.stderr)
            );
            let out = text(&r.stdout);
            assert!(
                out.contains(&format!("Usage: {name}")),
                "{name} {flag} missing Cargo-style Usage:\n{out}"
            );
            assert!(
                out.contains("Options:") || out.contains("Common options:"),
                "{name} {flag} missing Options section:\n{out}"
            );
            if name != "cap-riscv-bridge" {
                assert!(
                    out.lines().all(|l| l.len() <= 80),
                    "{name} {flag} exceeds 80 columns:\n{out}"
                );
            }
        }
        for flag in ["--version", "-V"] {
            let r = run_in(&exe, &dir, &[flag], &[]);
            assert_eq!(
                r.status.code(),
                Some(0),
                "{name} {flag}: {}",
                text(&r.stderr)
            );
            let out = text(&r.stdout);
            assert_eq!(
                out,
                format!("{name} {version}\n"),
                "{name} {flag} version mismatch"
            );
        }
        if name != "cap-riscv" && name != "cap-riscv-bridge" {
            let r = run_in(&exe, &dir, &["--help-lisp"], &[]);
            assert_eq!(
                r.status.code(),
                Some(0),
                "{name} --help-lisp: {}",
                text(&r.stderr)
            );
            assert!(
                !crate::reader::forms(&r.stdout).unwrap().is_empty(),
                "{name} --help-lisp returned no LISP forms"
            );
        }
    }
    for sub in [
        "opt", "as", "ld", "lisp", "kernel", "compat", "policy", "fmt", "lint",
    ] {
        let r = cap(&dir, &[sub, "--help"]);
        assert_eq!(
            r.status.code(),
            Some(0),
            "cap {sub} --help: {}",
            text(&r.stderr)
        );
        assert!(
            text(&r.stdout).contains(&format!("Usage: cap-{sub}")),
            "cap {sub} --help:\n{}",
            text(&r.stdout)
        );
    }
    for sub in [
        "prove",
        "validate",
        "validate-opt",
        "validate-equiv",
        "upgrade",
    ] {
        let r = run_in(&bin.join("cap-prove"), &dir, &[sub, "--help"], &[]);
        assert_eq!(r.status.code(), Some(0), "cap-prove {sub} --help");
        assert!(text(&r.stdout).contains(&format!("Usage: cap-prove {sub} ")));
        let r2 = run_in(&bin.join("cap-prove"), &dir, &["help", sub], &[]);
        assert_eq!(r2.status.code(), Some(0), "cap-prove help {sub}");
        assert_eq!(r.stdout, r2.stdout);
    }
    let bad = run_in(&bin.join("cap-lang-asm"), &dir, &["--no-such-flag"], &[]);
    assert_eq!(bad.status.code(), Some(2));
    assert!(text(&bad.stderr).contains("C001"));
}

fn target_lines(help: &str) -> Vec<String> {
    let names = [
        "--target ",
        "--abi ",
        "--code-model ",
        "--allow-draft ",
        "--environment ",
    ];
    help.lines()
        .filter(|l| names.iter().any(|n| l.trim_start().starts_with(n)))
        .map(|l| l.to_string())
        .collect()
}

#[test]
fn every_program_shows_the_target_flags_identically() {
    let dir = scratch("target-help");
    let tool = installed(&dir, &[]);
    let t = &tool.dir;
    let with: [(&str, &[&str]); 10] = [
        ("cap-lisp", &["--help"]),
        ("cap", &["build", "--help"]),
        ("cap", &["convert", "--help"]),
        ("cap-opt", &["--help"]),
        ("cap-as", &["--help"]),
        ("cap-as-riscv", &["--help"]),
        ("cap-as-riscv-y", &["--help"]),
        ("cap-as-riscv-cheriot", &["--help"]),
        ("cap-lang-cc", &["--help"]),
        ("cap-lang-rustc", &["--help"]),
    ];
    let without: [(&str, &[&str]); 4] = [
        ("cap-ld", &["--help"]),
        ("cap-query", &["--help"]),
        ("cap-test", &["--help"]),
        ("cap", &["--help"]),
    ];
    let first = text(&run_in(&t.join("cap-lisp"), &dir, &["--help"], &[]).stdout);
    let reference = target_lines(&first);
    assert_eq!(reference.len(), 5, "{first}");
    let mut programs: Vec<(&str, &[&str])> = with.to_vec();
    programs.push(("cap-lang-c++", &["--help"]));
    for (name, args) in programs {
        let r = run_in(&t.join(name), &dir, args, &[]);
        assert_eq!(r.status.code(), Some(0), "{name} {args:?}");
        let help = text(&r.stdout);
        assert_eq!(target_lines(&help), reference, "{name} {args:?}:\n{help}");
        let at = help.find(reference[0].as_str()).unwrap();
        assert!(
            help[at..].starts_with(&reference.join("\n")),
            "{name} {args:?}:\n{help}"
        );
        assert!(
            !help.contains("--cheri") && !help.contains("--pointers"),
            "{name}"
        );
    }
    for (name, args) in without {
        let r = run_in(&t.join(name), &dir, args, &[]);
        let help = text(&r.stdout) + &text(&r.stderr);
        assert!(target_lines(&help).is_empty(), "{name} {args:?}:\n{help}");
        assert!(
            !help.contains("--cheri") && !help.contains("--pointers"),
            "{name}"
        );
    }
}

#[test]
fn cap_targets_lists_each_row_with_its_emulator() {
    let dir = scratch("targets");
    let r = cap(&dir, &["targets"]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let out = text(&r.stdout);
    for (name, format, checked, pointers, emulator) in [
        ("rv64imac", "none", "erased", "plain", "qemu-riscv64"),
        ("rv64imacy", "y", "hardware", "purecap", "cap-riscv"),
        ("rv64imacy-hybrid", "y", "hardware", "hybrid", "cap-riscv"),
        (
            "rv32emc_xcheriot",
            "cheriot",
            "hardware",
            "purecap",
            "cap-riscv",
        ),
        (
            "rv64imac-softcaps",
            "y",
            "software",
            "purecap",
            "qemu-riscv64",
        ),
        (
            "rv64imac-softcaps-hybrid",
            "y",
            "software",
            "hybrid",
            "qemu-riscv64",
        ),
        (
            "rv32imac-softcaps",
            "cheriot",
            "software",
            "purecap",
            "qemu-riscv32",
        ),
    ] {
        let line = out
            .lines()
            .find(|l| l.split_whitespace().next() == Some(name))
            .unwrap_or_else(|| panic!("{name} in {out}"));
        let words: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(
            &words[1..5],
            &[format, checked, pointers, emulator],
            "{line}"
        );
    }
    assert!(
        out.contains("Any ISA string or profile may replace the base"),
        "{out}"
    );
    assert!(out.lines().all(|l| l.len() <= 80), "{out}");
}
