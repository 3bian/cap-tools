// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::scratch;

fn tables() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tables")
}

const OUTPUTS: [&str; 11] = [
    "soft/soft-y.lisp",
    "soft/soft-cheriot.lisp",
    "alloc/soft-y.lisp",
    "alloc/soft-cheriot.lisp",
    "alloc/none-rv64.lisp",
    "alloc/none-rv32.lisp",
    "support/int64-rv32.lisp",
    "support/int64-rv32e.lisp",
    "support/int64-cheriot.lisp",
    "support/int128-rv32.lisp",
    "support/int128-rv64.lisp",
];

#[test]
fn the_run_time_is_cap_lisp_s_output_from_its_sources() {
    let bin = Path::new(env!("CARGO_BIN_EXE_cap-ld")).parent().unwrap();
    for tool in ["cap-test", "cap-lisp", "cap-opt"] {
        assert!(
            bin.join(tool).is_file(),
            "no {tool} beside {}: build it first, with the same CARGO_TARGET_DIR (cargo build -p {tool})",
            bin.display()
        );
    }
    let dir = scratch("runtime-sources");
    let runtime = dir.join("runtime");
    for sub in ["src", "soft", "alloc", "support"] {
        std::fs::create_dir_all(runtime.join(sub)).unwrap();
    }
    for entry in std::fs::read_dir(tables().join("runtime/src")).unwrap() {
        let path = entry.unwrap().path();
        std::fs::copy(&path, runtime.join("src").join(path.file_name().unwrap())).unwrap();
    }
    let out = Command::new(bin.join("cap-test"))
        .args(["runtime", dir.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "cap-test runtime failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    for name in OUTPUTS {
        let fresh = std::fs::read(runtime.join(name)).unwrap();
        let kept = std::fs::read(tables().join("runtime").join(name)).unwrap();
        assert!(
            fresh == kept,
            "tables/runtime/{name} is not what `cap-test runtime` writes"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_run_time_file_says_it_came_from_gcc() {
    let mut stack = vec![tables().join("runtime")];
    while let Some(d) = stack.pop() {
        for entry in std::fs::read_dir(&d).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains("GCC") && !text.contains("Generated from"),
                    "{} names GCC's output",
                    path.display()
                );
            }
        }
    }
}
