// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod capability;
mod conditional;
mod construct;
mod control;
mod coverage;
mod coverage_cases;
mod effects;
mod emit;
mod facts;
mod forced;
mod forms;
mod generics;
mod leases;
mod lower;
mod macros;
mod memory;
mod memory_ops;
mod names;
mod rules;
mod selection;
mod types;
mod wave3;

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub fn bless(path: &Path, actual: &str) {
    if std::env::var_os("CAP_BLESS").is_some() {
        std::fs::write(path, actual).unwrap();
    }
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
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

pub fn cap_lisp(args: &[&str], input: &str) -> Run {
    let temp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-lisp");
    std::fs::create_dir_all(&temp).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_cap-lisp"))
        .args(args)
        .arg("--temp-dir")
        .arg(&temp)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let bytes = input.as_bytes().to_vec();
    let writer = std::thread::spawn(move || {
        stdin
            .write_all(&bytes)
            .or_else(|e| match e.kind() {
                std::io::ErrorKind::BrokenPipe => Ok(()),
                _ => Err(e),
            })
            .unwrap();
    });
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
    }
}
