// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::run;
use std::path::PathBuf;

const PROJECTS: &[&str] = &[
    "examples/hello-world",
    "examples/hello-compartment",
    "examples/hello-safe-compartment",
    "examples/temporal-safety",
    "examples/sealing",
    "examples/producer-consumer",
    "examples/error-handling",
    "examples/memory-safety",
    "examples/javascript",
    "examples/audit",
    "benchmarks/allocation",
    "benchmarks/compartment-call",
    "benchmarks/interrupt-latency",
    "benchmarks/interrupt-latency-ext",
    "benchmarks/stack-usage",
    "exercises/compartmentalisation",
    "tests",
    "tests/extra/hardware-revoker-irqs",
    "tests/extra/keep-ticking",
    "tests/extra/regress-double-ref-shared",
    "tests/extra/regress-thread-exit-irq",
];

const BOARDS: &[&str] = &[
    "ibex-arty-a7-100",
    "ibex-safe-simulator",
    "kudu-safe-simulator",
    "sail",
    "sail-ibex",
    "sonata",
    "sonata-0.2",
    "sonata-1.0",
    "sonata-1.1",
    "sonata-1.3",
    "sonata-prerelease",
    "sonata-simulator",
];

fn cheriot_examples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/cheriot-rtos")
}

fn zephyr_examples() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/zephyr")
}

#[test]
fn every_converted_project_checks() {
    let mut failed = Vec::new();
    for name in PROJECTS {
        let dir = cheriot_examples().join(name);
        assert!(
            dir.join("project.lisp").is_file(),
            "{name}/project.lisp is missing"
        );
        let (status, _, err) = run(&dir, &["check", "project.lisp"]);
        if status != 0 {
            failed.push(format!("{name}: {err}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

#[test]
fn cheriot_workspace_checks() {
    let dir = cheriot_examples();
    let (status, _, err) = run(&dir, &["check", "workspace.lisp"]);
    assert_eq!(status, 0, "{err}");
}

#[test]
fn every_cheriot_board_and_sram_overlay_checks() {
    let dir = cheriot_examples().join("examples/hello-world");
    let mut failed = Vec::new();
    for board in BOARDS {
        let file = format!("../../sdk/boards/{board}.lisp");
        let (status, _, err) = run(&dir, &["check", "--board", &file, "project.lisp"]);
        if status != 0 {
            failed.push(format!("{board}: {err}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));

    let (status, out, err) = run(
        &dir,
        &[
            "configuration",
            "--board",
            "../../sdk/boards/sonata-1.1.lisp",
            "--overlay",
            "../../sdk/boards/sonata-1.x-sram-mixin.lisp",
            "project.lisp",
        ],
    );
    assert_eq!(status, 0, "{err}");
    assert!(out.contains(":origin 1052672"), "{out}");
    assert!(!out.contains(":data {:origin"), "{out}");
}

#[test]
fn zephyr_workspace_checks_and_plans() {
    let dir = zephyr_examples();
    let (status, _, err) = run(&dir, &["check", "workspace.lisp"]);
    assert_eq!(status, 0, "{err}");
    let (status, out, err) = run(&dir, &["plan", "samples/hello-world/project.lisp"]);
    assert_eq!(status, 0, "{err}");
    assert!(out.contains("\"generate.kconfig\""), "{out}");
    assert!(out.contains("\"generate.dts\""), "{out}");
    assert!(out.contains("\"generate.version\""), "{out}");
    assert!(out.contains("\"generate.strerror\""), "{out}");
    assert!(out.contains("\"generate.syscalls\""), "{out}");
    assert!(out.contains("\"generate.offsets\""), "{out}");
    assert!(out.contains("\"generate.isr_tables\""), "{out}");
    assert!(out.contains("\"link.elf.zephyr_hello_world\""), "{out}");
    assert!(out.contains("\"--allow-draft\" \"y=0.9.10\""), "{out}");
}
