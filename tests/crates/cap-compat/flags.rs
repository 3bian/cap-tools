// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{compat, root, scratch};
use cap_compat::flags::Flag;
use cap_compat::style::Style;
use std::path::Path;

fn tables() -> [(&'static str, &'static [Flag]); 7] {
    [
        ("gcc", &cap_compat::gcc::options::FLAGS),
        ("as", &cap_compat::assembler::options::FLAGS),
        ("ld", &cap_compat::ld::options::FLAGS),
        ("nm", &cap_compat::nm::options::FLAGS),
        ("objcopy", &cap_compat::objcopy::options::FLAGS),
        ("rustc", &cap_compat::rustc::options::FLAGS),
        ("cargo", &cap_compat::cargo::options::FLAGS),
    ]
}

fn listed(tool: &str) -> Vec<String> {
    let text =
        std::fs::read_to_string(root().join(format!("tests/crates/cap-compat/flags/{tool}.lisp")))
            .unwrap();
    text.lines()
        .filter_map(|l| l.strip_prefix("(flag \""))
        .map(|l| l.split('"').next().unwrap().to_string())
        .collect()
}

#[test]
fn each_flag_list_is_its_programs_table() {
    for (tool, table) in tables() {
        let names: Vec<String> = table
            .iter()
            .map(|f| String::from_utf8_lossy(f.name).into_owned())
            .collect();
        assert_eq!(
            listed(tool),
            names,
            "update tests/crates/cap-compat/flags/{tool}.lisp from its FLAGS, then regenerate"
        );
    }
}

fn sample(name: &str, dir: &Path) -> String {
    match name {
        "FILE" => "out".to_string(),
        "DIR" | "TEMP" => dir.to_str().unwrap().to_string(),
        "NAME[=VALUE]" => "A=1".to_string(),
        "NAME" => "A".to_string(),
        "LEVEL" => "2".to_string(),
        "DIALECT" => "gnu11".to_string(),
        "ISA" => "rv64imac".to_string(),
        "ABI" => "lp64".to_string(),
        "CPU" => "cheriot".to_string(),
        "WARNING" => "all".to_string(),
        "LANGUAGE" => "c".to_string(),
        "TARGET" => "x.o".to_string(),
        "X.Y.Z" => "13.2.0".to_string(),
        "LIBRARY" => "h".to_string(),
        "SCRIPT" => "link.ld".to_string(),
        "SYMBOL" => "_start".to_string(),
        "ADDRESS" => "0x80000000".to_string(),
        "SECTION=ADDRESS" => ".data=0x80100000".to_string(),
        "KEYWORD" => "noexecstack".to_string(),
        "SYMBOL=VALUE" => "extra=0x10".to_string(),
        "EMULATION" => "elf64lriscv".to_string(),
        "FORMAT" => "binary".to_string(),
        "STYLE" => "none".to_string(),
        "BFDNAME" => "binary".to_string(),
        "SECTION" => ".text".to_string(),
        "OPTION" => "opt-level=2".to_string(),
        "NAME=PATH" => "x=libx.rlib".to_string(),
        "SPEC" => "foo".to_string(),
        "TRIPLE" => "riscv64imac-unknown-none-elf".to_string(),
        "LINT" => "warnings".to_string(),
        "PACKAGE" => "x".to_string(),
        "BIN" => "x".to_string(),
        "FEATURES" => "f".to_string(),
        "MANIFEST" => "Cargo.toml".to_string(),
        "JOBS" => "2".to_string(),
        "PROG" => "ld".to_string(),
        "LINKARG" => "-EL".to_string(),
        "ISASPEC" => "20191213".to_string(),
        "PRIVSPEC" => "1.12".to_string(),
        "HASHSTYLE" => "gnu".to_string(),
        "BYTE" => "0".to_string(),
        "PADADDR" => "0x1000".to_string(),
        "PRINTKIND" => "cfg".to_string(),
        "FROM=TO" => "a=b".to_string(),
        "CODE" => "E0463".to_string(),
        "KEY=VALUE" => "net.offline=true".to_string(),
        "KEY" => "name".to_string(),
        "BOUNDS" => "subobject-safe".to_string(),
        "PREFIX" => "__pi_".to_string(),
        "PARAM" => "asan-stack=1".to_string(),
        "LLVMOPT" => "--no-cap-table-relocs".to_string(),
        "MODE" => "safe".to_string(),
        "VIEW" => "purecap".to_string(),
        _ if name.contains('|') => name.split('|').next().unwrap().to_string(),
        _ => panic!("no sample for {name}"),
    }
}

fn cases(tool: &str) -> Vec<(String, String, Option<String>)> {
    let text = std::fs::read_to_string(root().join("tests/crates/cap-compat/generated/flag.lisp"))
        .unwrap();
    let prefix = format!("(case flag \"cap-compat-{tool} ");
    let mut out = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix(&prefix) else {
            continue;
        };
        let (_, rest) = rest.split_once("\" ").unwrap();
        let words: Vec<&str> = rest.trim_end_matches(')').split(' ').collect();
        let value = (words.len() > 3).then(|| words[3].trim_matches('"').to_string());
        out.push((
            words[0].to_string(),
            words[1].trim_matches('"').to_string(),
            value,
        ));
    }
    out
}

fn words(table: &[Flag], flag: &str, value: &Option<String>, dir: &Path) -> Vec<String> {
    let Some(v) = value else {
        return vec![flag.to_string()];
    };
    let v = sample(v, dir);
    let f = table.iter().find(|f| f.name == flag.as_bytes()).unwrap();
    if f.style == Style::Joined {
        vec![format!("{flag}{v}")]
    } else {
        vec![flag.to_string(), v]
    }
}

fn project(label: &str) -> std::path::PathBuf {
    let dir = scratch(label);
    std::fs::write(dir.join("x.c"), "int x;\nint main(void) { return 0; }\n").unwrap();
    std::fs::write(dir.join("out"), "").unwrap();
    std::fs::write(
        dir.join("x.s"),
        "\t.text\n\t.globl _start\n_start:\n\tret\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("link.ld"),
        "SECTIONS { . = 0x80000000; .text : { *(.text) } }\n",
    )
    .unwrap();
    let r = compat(&dir, "as", &["-o", "x.o", "x.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "ld", &["-o", "prog", "x.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    std::fs::write(dir.join("h.s"), "\t.text\n\t.globl h\nh:\n\tret\n").unwrap();
    let r = compat(&dir, "as", &["-o", "h.o", "h.s"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    let r = compat(&dir, "ar", &["rcs", "libh.a", "h.o"]);
    assert_eq!(r.status, 0, "{}", r.stderr);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"x\"\nedition = \"2024\"\n\n[features]\nf = []\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/main.rs"), "fn main() {}\n").unwrap();
    dir
}

fn around(tool: &str, flag: &[String]) -> Vec<String> {
    let f = flag[0].as_str();
    let mut args: Vec<String> = Vec::new();
    match tool {
        "gcc" => {
            args.push("--print".into());
            let link = [
                "-L",
                "-l",
                "-nostdlib",
                "-nostartfiles",
                "-nodefaultlibs",
                "-static",
                "-shared",
                "-pie",
                "-no-pie",
                "-rdynamic",
                "-s",
                "-r",
                "-T",
                "-e",
                "-u",
                "-Xlinker",
            ];
            if f == "-dM" || f == "-P" || f == "-M" || f == "-MM" {
                args.push("-E".into());
            } else if !link.contains(&f) && f != "-c" && f != "-S" && f != "-E" {
                args.push("-c".into());
            }
            args.extend(flag.iter().cloned());
            if f != "-" {
                args.push("x.c".into());
            }
        }
        "as" => {
            args.push("--print".into());
            args.extend(flag.iter().cloned());
            if f != "--" {
                args.push("x.s".into());
            }
        }
        "ld" => {
            args.push("--print".into());
            if f == "-shared" || f == "--shared" {
                args.push("-Bsymbolic".into());
            }
            if f == "-l" {
                args.push("-L.".into());
            }
            args.extend(flag.iter().cloned());
            args.push("x.o".into());
        }
        "nm" => {
            args.extend(flag.iter().cloned());
            args.push("x.o".into());
        }
        "objcopy" => {
            if f != "-O" && !f.starts_with("--output-target=") {
                args.push("-O".into());
                args.push("binary".into());
            }
            args.extend(flag.iter().cloned());
            args.push("prog".into());
            args.push("prog.copy".into());
        }
        "rustc" => {
            args.push("--print".into());
            if !f.starts_with("--edition") {
                args.push("--edition".into());
                args.push("2024".into());
            }
            args.extend(flag.iter().cloned());
            args.push("src/main.rs".into());
        }
        "cargo" => {
            args.push("--print".into());
            args.push("build".into());
            args.extend(flag.iter().cloned());
        }
        _ => unreachable!(),
    }
    args
}

#[test]
fn every_flag_is_accepted_and_an_unknown_one_refused() {
    let dir = project("flags");
    let mut failures = Vec::new();
    let mut count = 0;
    for (tool, table) in tables() {
        let cases = cases(tool);
        assert!(!cases.is_empty(), "no cases for {tool}");
        for (verb, flag, value) in cases {
            count += 1;
            let flag_words = words(table, &flag, &value, &dir);
            let args = around(tool, &flag_words);
            let args: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            let r = if flag == "-" || flag == "--" {
                crate::compat_input(&dir, tool, &args, "int y;\n")
            } else {
                compat(&dir, tool, &args)
            };
            let ok = match verb.as_str() {
                "accept" => r.status == 0,
                "reject" => r.status == 1 && r.stderr.contains("--cap-no-such-flag"),
                _ => panic!("unknown verb {verb}"),
            };
            if !ok {
                failures.push(format!(
                    "cap-compat-{tool} {verb} {args:?}: status {}: {}",
                    r.status, r.stderr
                ));
            }
        }
    }
    assert!(count > 120, "{count} cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn every_ar_letter() {
    let dir = project("ar-letters");
    std::fs::copy(dir.join("x.o"), dir.join("y.o")).unwrap();
    std::fs::copy(dir.join("x.o"), dir.join("z.o")).unwrap();
    let run = |args: &[&str]| {
        let r = compat(&dir, "ar", args);
        assert_eq!(r.status, 0, "ar {args:?}: {}", r.stderr);
        r.stdout
    };
    let names = |archive: &str| run(&["t", archive]);
    run(&["rcsD", "a.a", "x.o", "y.o"]);
    assert_eq!(names("a.a"), "x.o\ny.o\n");
    run(&["qS", "a.a", "z.o"]);
    assert_eq!(names("a.a"), "x.o\ny.o\nz.o\n");
    run(&["d", "a.a", "y.o"]);
    assert_eq!(names("a.a"), "x.o\nz.o\n");
    run(&["mb", "x.o", "a.a", "z.o"]);
    assert_eq!(names("a.a"), "z.o\nx.o\n");
    run(&["ma", "x.o", "a.a", "z.o"]);
    assert_eq!(names("a.a"), "x.o\nz.o\n");
    run(&["mi", "x.o", "a.a", "z.o"]);
    assert_eq!(names("a.a"), "z.o\nx.o\n");
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::copy(dir.join("x.o"), dir.join("sub/w.o")).unwrap();
    run(&["cPrT", "thin.a", "sub/w.o"]);
    assert_eq!(names("thin.a"), "sub/w.o\n");
    assert!(
        std::fs::read(dir.join("thin.a"))
            .unwrap()
            .starts_with(b"!<thin>\n")
    );
    run(&["s", "a.a"]);
    assert!(run(&["--version"]).starts_with("GNU ar"), "--version");
}
