// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Once;

static TOOLS: Once = Once::new();

fn release_tools_enabled() -> bool {
    std::env::var_os("CAP_TEST_RELEASE_TOOLS").is_some_and(|v| v == "1" || v == "true")
}

pub fn tools() {
    TOOLS.call_once(|| {
        let mut c = Command::new(env!("CARGO"));
        c.args(["build", "-q"]);
        if release_tools_enabled() {
            c.arg("--release");
            c.args(["-p", "cap"]);
        }
        for p in [
            "cap-fmt",
            "cap-lint",
            "cap-inspect",
            "cap-lsp",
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
    let debug_dir = Path::new(env!("CARGO_BIN_EXE_cap")).parent().unwrap();
    if release_tools_enabled() {
        if let Some(target_dir) = debug_dir.parent() {
            let release_dir = target_dir.join("release");
            if release_dir.join("cap").exists() {
                return release_dir;
            }
        }
    }
    debug_dir.to_path_buf()
}

#[path = "../../helpers/scratch.rs"]
mod scratch_hygiene;

pub fn scratch(label: &str) -> PathBuf {
    scratch_hygiene::managed("cap", label)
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
    let program = if release_tools_enabled() {
        bin().join("cap")
    } else {
        PathBuf::from(env!("CARGO_BIN_EXE_cap"))
    };
    run_in(&program, dir, args, &[])
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub struct Installed {
    pub cap: PathBuf,
    pub dir: PathBuf,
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
