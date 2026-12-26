// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[path = "../helpers/helpers.rs"]
mod helpers;

use std::fs;
use std::time::Instant;

#[test]
fn perf_repeat_trial_compile_latency_and_section_gc_size() {
    let dir = helpers::TempDir::new("perf-gc");
    let src = dir.write(
        "bench.c",
        "int live_fn(int x) { return x * 3 + 1; }\n\
         int dead_fn_1(int x) { return x * 17 + 23; }\n\
         int dead_fn_2(int x) { return x * 31 + 41; }\n\
         int _start(void) { return live_fn(5); }\n",
    );
    let obj = dir.path.join("bench.o");
    let mut compile_us = Vec::new();
    for _ in 0..5 {
        let t0 = Instant::now();
        let (status, _, stderr) = helpers::run_bin(
            "cap-compat",
            &[
                "gcc",
                "-ffunction-sections",
                "-fdata-sections",
                "--ignore-temporal",
                "--ignore-spatial",
                "-c",
                src.to_str().unwrap(),
                "-o",
                obj.to_str().unwrap(),
            ],
        )
        .expect("cap-compat must be built");
        assert_eq!(status, 0, "{stderr}");
        compile_us.push(t0.elapsed().as_micros());
    }
    let median = helpers::median_us(&mut compile_us);
    assert!(
        median > 0,
        "median compile time must be measured across repeat trials"
    );

    let elf_no_gc = dir.path.join("no_gc.elf");
    let elf_gc = dir.path.join("gc.elf");
    let (s1, _, e1) = helpers::run_bin(
        "cap-compat",
        &[
            "ld",
            "-e",
            "_start",
            obj.to_str().unwrap(),
            "-o",
            elf_no_gc.to_str().unwrap(),
        ],
    )
    .expect("cap-compat must be built");
    assert_eq!(s1, 0, "{e1}");
    let (s2, _, e2) = helpers::run_bin(
        "cap-compat",
        &[
            "ld",
            "--gc-sections",
            "-e",
            "_start",
            obj.to_str().unwrap(),
            "-o",
            elf_gc.to_str().unwrap(),
        ],
    )
    .expect("cap-compat must be built");
    assert_eq!(s2, 0, "{e2}");
    let size_no_gc = fs::metadata(&elf_no_gc).unwrap().len();
    let size_gc = fs::metadata(&elf_gc).unwrap().len();
    assert!(
        size_gc <= size_no_gc,
        "--gc-sections ({size_gc} B) must not exceed un-GC'd size ({size_no_gc} B)"
    );
}
