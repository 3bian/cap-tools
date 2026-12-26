// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod binutils;
mod flags;
mod gcc;
mod ld;
mod rust;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Once;

static TOOLS: Once = Once::new();

pub fn tools() {
    TOOLS.call_once(|| {
        let status = Command::new(env!("CARGO"))
            .args([
                "build",
                "-q",
                "-p",
                "cap-lang-cc",
                "-p",
                "cap-lang-asm",
                "-p",
                "cap-lisp",
                "-p",
                "cap-opt",
                "-p",
                "cap-as",
                "-p",
                "cap-ld",
                "-p",
                "cap-riscv",
            ])
            .current_dir(env!("CARGO_MANIFEST_DIR"))
            .status()
            .unwrap();
        assert!(status.success(), "building the Cap tools failed");
    });
}

pub fn bin() -> PathBuf {
    Path::new(env!("CARGO_BIN_EXE_cap-compat"))
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn scratch(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("cap-compat-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    for name in [
        "gcc",
        "cc",
        "g++",
        "c++",
        "clang",
        "clang++",
        "as",
        "ld",
        "ld.bfd",
        "ld.lld",
        "ar",
        "llvm-ar",
        "ranlib",
        "llvm-ranlib",
        "nm",
        "llvm-nm",
        "objcopy",
        "llvm-objcopy",
        "objdump",
        "llvm-objdump",
        "readelf",
        "llvm-readelf",
        "strip",
        "llvm-strip",
        "rustc",
        "cargo",
        "foo",
    ] {
        std::os::unix::fs::symlink(
            env!("CARGO_BIN_EXE_cap-compat"),
            dir.join("bin").join(format!("cap-compat-{name}")),
        )
        .unwrap();
    }
    dir
}

pub struct Run {
    pub status: i32,
    pub stdout: String,
    pub stderr: String,
}

pub fn compat(dir: &Path, name: &str, args: &[&str]) -> Run {
    tools();
    let out = Command::new(dir.join("bin").join(format!("cap-compat-{name}")))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    }
}

pub fn cap(dir: &Path, program: &str, args: &[&str]) -> Run {
    tools();
    let out = Command::new(bin().join(program))
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    }
}

pub fn files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
        .filter(|n| n != "bin")
        .collect();
    names.sort();
    names
}

pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

pub fn compat_input(dir: &Path, name: &str, args: &[&str], input: &str) -> Run {
    use std::io::Write;
    tools();
    let mut child = Command::new(dir.join("bin").join(format!("cap-compat-{name}")))
        .args(args)
        .current_dir(dir)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    let out = child.wait_with_output().unwrap();
    Run {
        status: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    }
}
