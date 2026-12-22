// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod branches;
mod combine;
mod kind;
mod pipe;
mod source;
mod trace;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Once;

static TOOLS: Once = Once::new();

pub fn tools() {
    TOOLS.call_once(|| {
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "-q",
                "-p",
                "cap-lisp",
                "-p",
                "cap-as",
                "-p",
                "cap-query",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building the Cap tools failed");
    });
}

pub fn bin(name: &str) -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap-opt"))
        .parent()
        .unwrap()
        .join(name)
}

pub fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cap-opt-{label}-{}", std::process::id()));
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
            .filter_map(|l| {
                let start = l.find("error[")? + 6;
                let end = l[start..].find(']')? + start;
                Some(l[start..end].to_string())
            })
            .collect()
    }
}

pub fn run(program: &Path, dir: &Path, args: &[&str], input: &str) -> Run {
    let mut child = Command::new(program)
        .args(args)
        .arg("--temp-dir")
        .arg(dir)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .or_else(|e| match e.kind() {
            std::io::ErrorKind::BrokenPipe => Ok(()),
            _ => Err(e),
        })
        .unwrap();
    let out = child.wait_with_output().unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}

pub fn opt(dir: &Path, args: &[&str], input: &str) -> Run {
    run(Path::new(env!("CARGO_BIN_EXE_cap-opt")), dir, args, input)
}

pub fn check(dir: &Path, input: &str) -> Run {
    tools();
    run(&bin("cap-lisp"), dir, &["check"], input)
}

pub fn fired(r: &Run) -> u64 {
    let line = r
        .stderr
        .lines()
        .find(|l| l.starts_with("cap-opt: "))
        .unwrap_or_else(|| panic!("no summary line in {}", r.stderr));
    let words: Vec<&str> = line.split(' ').collect();
    words[words.len() - 3].parse().unwrap()
}

pub fn kind(r: &Run) -> String {
    let line = r
        .stderr
        .lines()
        .find(|l| l.starts_with("cap-opt: "))
        .unwrap_or_else(|| panic!("no summary line in {}", r.stderr));
    line.split(' ').nth(1).unwrap().to_string()
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}
