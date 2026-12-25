// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod bootstrap;
mod build;
mod commands;
mod compat;
mod facts;
mod fmt;
mod incremental;
mod inprocess;
mod lint;
mod reader;

#[allow(dead_code)]
#[path = "../workspace/checks.rs"]
mod checks;
#[allow(dead_code)]
#[path = "../workspace/scan.rs"]
mod scan;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Once;

static TOOLS: Once = Once::new();

pub fn tools() {
    TOOLS.call_once(|| {
        let mut c = Command::new(env!("CARGO"));
        c.args(["build", "-q"]);
        for p in [
            "cap-lisp",
            "cap-infer",
            "cap-lang-asm",
            "cap-lang-cc",
            "cap-lang-rustc",
            "cap-as",
            "cap-ld",
            "cap-opt",
            "cap-query",
            "cap-kernel",
            "cap-policy",
            "cap-prove",
            "cap-make",
            "cap-test",
            "cap-compat",
            "cap-riscv",
        ] {
            c.args(["-p", p]);
        }
        let status = c.current_dir(env!("CARGO_MANIFEST_DIR")).status().unwrap();
        assert!(status.success(), "building the Cap programs failed");
    });
}

pub fn bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap"))
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn scratch(label: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cap-{label}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn run_in(program: &Path, dir: &Path, args: &[&str], extra: &[(&str, &str)]) -> Output {
    let mut c = Command::new(program);
    c.args(args).current_dir(dir).env_clear();
    for (k, v) in extra {
        c.env(k, v);
    }
    c.output().unwrap()
}

pub fn cap(dir: &Path, args: &[&str]) -> Output {
    tools();
    run_in(Path::new(env!("CARGO_BIN_EXE_cap")), dir, args, &[])
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub struct Installed {
    pub cap: PathBuf,
    dir: PathBuf,
}

impl Drop for Installed {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub fn installed(dir: &Path, without: &[&str]) -> Installed {
    let tools_dir = dir.join("tools");
    std::fs::create_dir_all(&tools_dir).unwrap();
    let r = cap(dir, &["install", tools_dir.to_str().unwrap()]);
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    for w in without {
        std::fs::remove_file(tools_dir.join(w)).unwrap();
    }
    Installed {
        cap: tools_dir.join("cap"),
        dir: tools_dir,
    }
}

pub fn mixed(dir: &Path) {
    std::fs::write(
        dir.join("main.c"),
        "int add(int a, int b);\nint main(void) { return add(40, 2); }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("util.rs"),
        "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n",
    )
    .unwrap();
}

pub fn elf(bytes: &[u8]) -> (bool, bool, bool, bool) {
    assert_eq!(&bytes[..4], b"\x7fELF");
    let wide = bytes[4] == 2;
    let half = |at: usize| u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize;
    let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let executable = half(16) == 2;
    let riscv = half(18) == 243;
    let (phoff, phentsize, phnum) = if wide {
        (
            u64::from_le_bytes(bytes[32..40].try_into().unwrap()) as usize,
            half(54),
            half(56),
        )
    } else {
        (word(28), half(42), half(44))
    };
    let mut interpreter = false;
    for i in 0..phnum {
        if word(phoff + i * phentsize) == 3 {
            interpreter = true;
        }
    }
    (wide, executable, riscv, interpreter)
}
