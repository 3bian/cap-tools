// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};

use super::assemble::{folder, run};
use super::root;

fn runtime() -> PathBuf {
    root().join("tables/runtime")
}

fn files() -> Vec<String> {
    fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let entry = entry.unwrap();
            let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
            if entry.file_type().unwrap().is_dir() {
                if name == "src" || name == "unwind" {
                    continue;
                }
                walk(&entry.path(), &format!("{name}/"), out);
            } else if name.ends_with(".lisp") && name != "support/complex.lisp" {
                out.push(name);
            }
        }
    }
    let mut out = Vec::new();
    walk(&runtime(), "", &mut out);
    out.sort();
    out
}

pub fn target(file: &str) -> Vec<&'static str> {
    let soft = file.contains("soft");
    if file.contains("cheriot") && !soft {
        return vec!["--target", "rv32emc_xcheriot"];
    }
    if (file.ends_with("-y.lisp") || file.ends_with("/y.lisp")) && !soft {
        let base = if file.starts_with("bare/") {
            "rv64imac_zicsr_zyhybrid_y"
        } else {
            "rv64imacy"
        };
        return vec!["--target", base, "--allow-draft", "y=0.9.10"];
    }
    if file.contains("rv32") || file.contains("cheriot") {
        vec!["--target", "rv32imac"]
    } else {
        vec!["--target", "rv64imac"]
    }
}

fn golden(name: &str, actual: &str) {
    let path = root().join("tests/crates/cap-as/data/runtime").join(name);
    if std::env::var_os("CAP_BLESS").is_some() {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, actual).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{}: missing; run with CAP_BLESS=1", path.display()));
    assert!(
        want == actual,
        "{} differs from cap-as's output; rerun with CAP_BLESS=1 and review the diff",
        path.display()
    );
}

#[test]
fn every_runtime_file_assembles_for_its_flavour() {
    let dir = folder("runtime");
    let files = files();
    assert!(files.len() >= 18, "{files:?}");
    let mut problems = Vec::new();
    for file in &files {
        let flags = target(file);
        let mut args = flags.clone();
        let path = runtime().join(file);
        args.push(path.to_str().unwrap());
        let r = run(&dir, &args, b"");
        if r.status != 0 {
            problems.push(format!("{file} ({flags:?}):\n{}", r.stderr));
            continue;
        }
        let object = dir.join("runtime.o");
        std::fs::write(&object, &r.stdout).unwrap();
        let mut args = flags.clone();
        args.push("--disassemble");
        args.push(object.to_str().unwrap());
        let d = run(&dir, &args, b"");
        if d.status != 0 {
            problems.push(format!("{file}: disassembly failed:\n{}", d.stderr));
            continue;
        }
        let text = String::from_utf8(d.stdout).unwrap();
        let again = dir.join("again.lisp");
        std::fs::write(&again, &text).unwrap();
        let mut args = flags.clone();
        args.push(again.to_str().unwrap());
        let a = run(&dir, &args, b"");
        if a.status != 0 || a.stdout != r.stdout {
            problems.push(format!(
                "{file}: the disassembly does not assemble to the same object"
            ));
        }
        if file.contains("start-") {
            golden(&file.replace('/', "-"), &text);
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}
