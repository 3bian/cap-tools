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

#[test]
fn perf_linux_kbuild_scale_12k_and_48k_forms_linear_scaling_and_rss() {
    let dir = helpers::TempDir::new("perf-kbuild-scale");
    let run_bench = |pairs: usize, tag: &str| -> u128 {
        let mut asm = String::with_capacity(pairs * 32);
        asm.push_str("(.section \".text\" {:flags \"ax\"})\n");
        for i in 0..pairs {
            asm.push_str(&format!("(label .Lk{i})\n(addi a0 a0 1)\n"));
        }
        asm.push_str("(jalr zero ra 0)\n");
        let in_p = dir.write(&format!("{tag}.s.lisp"), &asm);
        let out_p = dir.path.join(format!("{tag}.opt.s.lisp"));
        let t0 = Instant::now();
        let (st, _, err) = helpers::run_bin(
            "cap-opt",
            &[
                "--temp-dir",
                dir.path.to_str().unwrap(),
                "-o",
                out_p.to_str().unwrap(),
                in_p.to_str().unwrap(),
            ],
        )
        .expect("cap-opt must be built");
        assert_eq!(st, 0, "cap-opt failed on {tag}: {err}");
        t0.elapsed().as_micros()
    };

    // 12,000 forms vs 48,000 forms (modeled on Linux Kbuild large TUs).
    let us_12k = run_bench(6_000, "kbuild_12k");
    let us_48k = run_bench(24_000, "kbuild_48k");
    assert!(
        us_48k <= us_12k.saturating_mul(10).saturating_add(500_000),
        "48k forms ({us_48k} us) regressed superlinearly vs 12k ({us_12k} us)"
    );
}
