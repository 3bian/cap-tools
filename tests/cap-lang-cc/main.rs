// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod c99;
mod control;
mod cpp;
mod cpp_core;
mod cpp_effects;
mod cpp_oop;
mod cpp_templates;
mod dialects;
mod evaluate;
mod export;
mod flags;
mod gnu;
mod grammar;
mod laws;
mod memory;
mod names;
mod output;
mod preprocess;
mod round10;
mod round11;
mod round12;
mod round13;
mod round14;
mod round15;
mod round16;
mod round17;
mod round18;
mod round19;
mod round20;
mod round21;
mod round22;
mod round23;
mod round24;
mod round25;
mod round26;
mod round8;
mod round9;
mod rtos;
mod templates;
mod typing;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

pub fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("cap-lang-cc")
        .join(name);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub struct Run {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

impl Run {
    pub fn codes(&self) -> Vec<String> {
        self.stderr
            .lines()
            .filter_map(|l| l.strip_prefix("error["))
            .map(|l| l[..4].to_string())
            .collect()
    }
}

pub fn cc(args: &[&str], input: &str) -> Run {
    let temp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-lang-cc-temp");
    std::fs::create_dir_all(&temp).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_cap-lang-cc"))
        .args(args)
        .arg("--temp-dir")
        .arg(&temp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    if let Err(e) = child.stdin.take().unwrap().write_all(input.as_bytes()) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    let out = child.wait_with_output().unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

pub fn lisp(args: &[&str], source: &str) -> String {
    let r = cc(args, source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
    assert!(
        r.stdout.starts_with("(ns stdin {:language :c})\n"),
        "{}",
        r.stdout
    );
    r.stdout
        .lines()
        .skip(1)
        .filter(|l| !l.starts_with("(loc "))
        .collect::<Vec<_>>()
        .join("\n")
}

pub fn expand(args: &[&str], source: &str) -> String {
    let mut all = vec!["-E"];
    all.extend_from_slice(args);
    let r = cc(&all, source);
    assert_eq!(r.status, 0, "{source}\n{}", r.stderr);
    r.stdout
}
