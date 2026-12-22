// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod examples;
mod project;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub fn scratch(name: &str) -> PathBuf {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("cap-make-{}-{}-{}", std::process::id(), name, n));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn write(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, text).unwrap();
    }
}

pub fn run(dir: &Path, args: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_cap-make"))
        .args(args)
        .arg("--color")
        .arg("never")
        .current_dir(dir)
        .output()
        .unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

pub const HELLO: &str = r#"
(project hello-safe-compartment
  {:board sail})

(board sail
  {:cpu "cheriot"
   :memory {:code {:origin #x80000000, :size #x40000}
            :data {:origin #x80040000, :size #x40000}}
   :interrupts [{:name uart, :number 3, :priority 2}]
   :run {:options ["--core" "sail"]}})

(compartment uart  {:sources ["uart.lisp"]})
(compartment hello {:sources ["hello.lisp"]})

(firmware hello_safe_compartment
  {:compartments [hello uart]
   :threads [{:name hello, :compartment hello, :entry entry,
              :priority 1, :stack-size 1024, :trusted-stack-frames 2}]})
"#;
