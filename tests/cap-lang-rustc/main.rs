// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

mod coverage;
mod edition;
mod errors;
mod export;
mod grammar;
mod import;
mod passes;
mod rust2024_import;
mod rust2024_parse;
mod self_import;

pub fn scratch_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cap-lang-rustc-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub struct Run {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn rustc(dir: &Path, args: &[&str], input: &str) -> Run {
    let temp = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-lang-rustc-temp");
    std::fs::create_dir_all(&temp).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_cap-lang-rustc"))
        .current_dir(dir)
        .arg("--temp-dir")
        .arg(&temp)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let text = input.to_string();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(text.as_bytes());
    });
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).into(),
        stderr: String::from_utf8_lossy(&out.stderr).into(),
    }
}

pub fn convert(dir: &Path, source: &str, extra: &[&str]) -> String {
    let path = write(dir, "input.rs", source);
    let mut args = vec!["parse", path.as_str()];
    args.extend_from_slice(extra);
    let r = rustc(dir, &args, "");
    assert_eq!(r.status, 0, "conversion failed:\n{source}\n{}", r.stderr);
    r.stdout
}

pub fn write(dir: &Path, name: &str, text: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p.to_str().unwrap().to_string()
}

pub fn here() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/cap-lang-rustc")
}
