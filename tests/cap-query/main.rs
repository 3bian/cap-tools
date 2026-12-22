// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::process::Command;

mod coverage;
mod edits;
mod fixes;
mod index;
mod select;

pub fn scratch_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cap-query-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub struct Run {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn query(dir: &Path, args: &[&str]) -> Run {
    let out = Command::new(env!("CARGO_BIN_EXE_cap-query"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into(),
        stderr: String::from_utf8_lossy(&out.stderr).into(),
    }
}

pub fn ok(dir: &Path, args: &[&str]) -> String {
    let r = query(dir, args);
    assert_eq!(r.status, 0, "cap-query {args:?} failed:\n{}", r.stderr);
    r.stdout
}

pub fn rows(out: &str) -> Vec<String> {
    out.lines()
        .filter(|l| l.starts_with("  ["))
        .map(|l| {
            let l = l.trim();
            let l = l.strip_suffix(')').unwrap_or(l);
            let l = l.strip_suffix(']').unwrap_or(l);
            l.strip_prefix('[').unwrap_or(l).to_string()
        })
        .collect()
}

pub fn write(dir: &Path, name: &str, text: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_str().unwrap().to_string()
}
