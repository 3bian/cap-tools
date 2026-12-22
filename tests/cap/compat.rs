// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::{cap, installed, run_in, scratch, text};

#[test]
fn compat_gcc_matches_cap_build() {
    let dir = scratch("compat-vs-build");
    std::fs::write(
        dir.join("main.c"),
        "int add(int a, int b) { return a + b; }\nvoid _start(void) { for (;;) { } }\n",
    )
    .unwrap();
    let tools = installed(&dir, &[]);
    let t = tools.cap.parent().unwrap().to_path_buf();
    let r = cap(
        &dir,
        &[
            "build",
            "-q",
            "main.c",
            "--target",
            "rv64imac",
            "--abi",
            "lp64",
            "--environment",
            "freestanding",
            "-o",
            "by-cap",
        ],
    );
    assert_eq!(r.status.code(), Some(0), "{}", text(&r.stderr));
    let g = run_in(
        &t.join("cap-compat-gcc"),
        &dir,
        &[
            "-march=rv64imac",
            "-mabi=lp64",
            "-ffreestanding",
            "-nostdlib",
            "-o",
            "by-gcc",
            "main.c",
        ],
        &[],
    );
    assert_eq!(g.status.code(), Some(0), "{}", text(&g.stderr));
    let a = std::fs::read(dir.join("by-cap")).unwrap();
    let b = std::fs::read(dir.join("by-gcc")).unwrap();
    assert!(a == b, "cap build and cap-compat-gcc programs differ");
}
