// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod layout;
mod lint;
mod wave4;

#[allow(dead_code)]
#[path = "../../workspace/checks.rs"]
mod checks;
#[allow(dead_code)]
#[path = "../../workspace/scan.rs"]
mod scan;

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Once;

static TOOLS: Once = Once::new();

fn tools() {
    TOOLS.call_once(|| {
        let mut c = Command::new(env!("CARGO"));
        c.args([
            "build",
            "-q",
            "-p",
            "cap-inspect",
            "-p",
            "cap-lisp",
            "-p",
            "cap-query",
            "-p",
            "cap",
        ]);
        let status = c.current_dir(env!("CARGO_MANIFEST_DIR")).status().unwrap();
        assert!(status.success(), "building cap-lint helper binaries failed");
    });
}

fn bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap-lint"))
        .parent()
        .unwrap()
        .to_path_buf()
}

#[path = "../../helpers/scratch.rs"]
mod scratch_hygiene;

pub fn scratch(label: &str) -> PathBuf {
    scratch_hygiene::managed("cap-lint", label)
}

pub fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

pub fn cap(dir: &Path, args: &[&str]) -> Output {
    tools();
    match args.first() {
        Some(&"lint") => Command::new(env!("CARGO_BIN_EXE_cap-lint"))
            .args(&args[1..])
            .current_dir(dir)
            .env_clear()
            .output()
            .unwrap(),
        Some(&"query") => Command::new(bin().join("cap-query"))
            .args(&args[1..])
            .current_dir(dir)
            .env_clear()
            .output()
            .unwrap(),
        _ => Command::new(bin().join("cap"))
            .args(args)
            .current_dir(dir)
            .env_clear()
            .output()
            .unwrap(),
    }
}
