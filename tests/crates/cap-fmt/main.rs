// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod fmt;

#[allow(dead_code)]
#[path = "../cap/reader.rs"]
mod reader;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Once;

static TOOLS: Once = Once::new();

pub fn tools() {
    TOOLS.call_once(|| {
        let status = Command::new(env!("CARGO"))
            .args(["build", "-q", "-p", "cap-lisp"])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building cap-lisp failed");
    });
}

pub fn bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap-fmt"))
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn scratch(label: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("cap-fmt-{label}"));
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

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn cap(dir: &Path, args: &[&str]) -> Output {
    let fmt_args = match args.first() {
        Some(&"fmt") => &args[1..],
        _ => args,
    };
    run_in(Path::new(env!("CARGO_BIN_EXE_cap-fmt")), dir, fmt_args, &[])
}
