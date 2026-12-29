// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::path::Path;

use cap_common::system::system::System;
use cap_make::cargo::list::List;
use cap_make::cargo::manifest::{Manifest, parse_runner};
use cap_make::cargo::verb::Verb;
use cap_make::cargo::workspace::{Workspace, crate_name, normalise};

use crate::{scratch, write};

#[test]
fn cargo_ebnf_rules_map_one_to_one_to_parse_functions() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let grammar =
        std::fs::read_to_string(root.join("src/cargo/grammar.ebnf")).expect("read grammar.ebnf");
    let parser =
        std::fs::read_to_string(root.join("src/cargo/manifest.rs")).expect("read manifest.rs");

    let mut checked = 0usize;
    for line in grammar.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("(*") {
            continue;
        }
        let Some((lhs, _rhs)) = trimmed.split_once('=') else {
            continue;
        };
        let rule = lhs.trim();
        if rule.is_empty() || rule.as_bytes()[0].is_ascii_uppercase() {
            continue;
        }
        let fn_name = format!("fn parse_{}(", rule.replace('-', "_"));
        assert!(
            parser.contains(&fn_name),
            "missing recursive-descent function `{fn_name}` for EBNF rule `{rule}`"
        );
        checked += 1;
    }
    assert_eq!(checked, 9, "expected 9 non-lexical rules in cargo/grammar.ebnf");
}

#[test]
fn manifest_parses_package_workspace_bins_deps_and_features() {
    let text = br#"
# Comment line
[package]
name = "demo-app"
edition = "2024"
build = false

[lib]
path = "src/custom_lib.rs"

[[bin]]
name = "alpha"
path = "src/alpha.rs"

[[bin]]
name = "beta"

[dependencies]
util = { path = "../util" }

[dependencies.extra]
path = "../extra"

[dev-dependencies]
helper = { path = "../helper" }

[workspace]
members = ["app", "util"]

[features]
default = ["fast"]
fast = ["extra_mode"]
extra_mode = []
"#;
    let mut m = Manifest::new();
    let res = m.parse(text);
    assert!(res.is_ok());
    assert!(m.package);
    assert!(m.workspace);
    assert_eq!(m.name(), b"demo-app");
    assert_eq!(m.edition(), b"2024");
    assert_eq!(m.lib_path(), b"src/custom_lib.rs");
    assert_eq!(m.bin_names.count(), 2);
    assert_eq!(m.bin_names.get(0), b"alpha");
    assert_eq!(m.bin_paths.get(0), b"src/alpha.rs");
    assert_eq!(m.bin_names.get(1), b"beta");
    assert_eq!(m.bin_paths.get(1), b"");
    assert_eq!(m.dependencies.count(), 2);
    assert_eq!(m.dependencies.get(0), b"util");
    assert_eq!(m.dependency_paths.get(0), b"../util");
    assert_eq!(m.dependencies.get(1), b"extra");
    assert_eq!(m.dependency_paths.get(1), b"../extra");
    assert_eq!(m.dev_dependencies.count(), 1);
    assert_eq!(m.dev_dependencies.get(0), b"helper");
    assert_eq!(m.dev_dependency_paths.get(0), b"../helper");
    assert_eq!(m.members.count(), 2);
    assert_eq!(m.members.get(0), b"app");
    assert_eq!(m.members.get(1), b"util");
    assert_eq!(m.features.count(), 3);
    assert_eq!(m.features.get(0), b"default");
    assert_eq!(m.feature_lists.get(0), b"fast");
}

#[test]
fn manifest_refuses_unsupported_toml_and_dependencies() {
    let cases: [(&[u8], &str); 7] = [
        (
            b"[package]\nname = \"x\"\n[dependencies]\nserde = \"1.0\"\n",
            "not a path dependency",
        ),
        (
            b"[package]\nname = \"x\"\n[dependencies]\nfoo = { git = \"https://example.invalid\" }\n",
            "not a path dependency",
        ),
        (
            b"[package]\nname = \"x\"\nbuild = \"build.rs\"\n",
            "build scripts are not supported",
        ),
        (
            b"[package]\nname = \"x\"\n[lib]\nproc-macro = true\n",
            "proc-macro crates are not base Rust",
        ),
        (
            b"[package]\nname = \"x\"\n[build-dependencies]\ncc = { path = \"../cc\" }\n",
            "build dependencies",
        ),
        (
            b"[package]\nname.workspace = true\n",
            "dotted keys",
        ),
        (
            b"[package]\nname = \"\"\"multi\"\"\"\n",
            "multi-line strings",
        ),
    ];
    for (src, expected) in cases {
        let mut m = Manifest::new();
        let err = m.parse(src).expect_err("expected refusal");
        let reason = String::from_utf8_lossy(err.reason());
        assert!(
            reason.contains(expected),
            "expected `{expected}` in `{reason}`"
        );
    }
}

#[test]
fn runner_parses_string_and_array_targets() {
    let cfg = br#"
[target.riscv64gc-unknown-linux-gnu]
runner = "cap-riscv --sbi"

[target.'riscv32imac-unknown-none-elf']
runner = ["cap-riscv", "--target", "rv32imac"]
"#;
    let mut list = List::new();
    assert!(parse_runner(cfg, b"riscv64gc-unknown-linux-gnu", &mut list));
    assert_eq!(list.count(), 2);
    assert_eq!(list.get(0), b"cap-riscv");
    assert_eq!(list.get(1), b"--sbi");

    let mut list2 = List::new();
    assert!(parse_runner(cfg, b"riscv32imac-unknown-none-elf", &mut list2));
    assert_eq!(list2.count(), 3);
    assert_eq!(list2.get(0), b"cap-riscv");
    assert_eq!(list2.get(1), b"--target");
    assert_eq!(list2.get(2), b"rv32imac");
}

#[test]
fn workspace_loads_path_graph_orders_topologically_and_rejects_cycles() {
    let dir = scratch("cargo-graph");
    write(
        &dir,
        &[
            (
                "core_lib/Cargo.toml",
                "[package]\nname = \"core-lib\"\nedition = \"2024\"\n",
            ),
            (
                "mid/Cargo.toml",
                "[package]\nname = \"mid\"\nedition = \"2024\"\n[dependencies]\ncore_lib = { path = \"../core_lib\" }\n",
            ),
            (
                "app/Cargo.toml",
                "[package]\nname = \"app\"\nedition = \"2024\"\n[dependencies]\nmid = { path = \"../mid\" }\n",
            ),
        ],
    );
    let mut system = Box::new(System::new());
    let mut ws = Box::new(Workspace::new());
    let app_dir = dir.join("app");
    let app_idx = ws
        .load_package(&mut system, app_dir.to_str().unwrap().as_bytes())
        .expect("load app");
    ws.select(app_idx);
    ws.load_dependencies(&mut system, false).expect("load deps");
    assert_eq!(ws.package_count(), 3);
    ws.order_package(&mut system, app_idx, false)
        .expect("topological order");
    assert_eq!(ws.ordered_count(), 3);
    assert_eq!(
        ws.package_manifest(ws.ordered_package(0)).name(),
        b"core-lib"
    );
    assert_eq!(ws.package_manifest(ws.ordered_package(1)).name(), b"mid");
    assert_eq!(ws.package_manifest(ws.ordered_package(2)).name(), b"app");
    drop(ws);

    let cyc_dir = scratch("cargo-cycle");
    write(
        &cyc_dir,
        &[
            (
                "a/Cargo.toml",
                "[package]\nname = \"a\"\nedition = \"2024\"\n[dependencies]\nb = { path = \"../b\" }\n",
            ),
            (
                "b/Cargo.toml",
                "[package]\nname = \"b\"\nedition = \"2024\"\n[dependencies]\na = { path = \"../a\" }\n",
            ),
        ],
    );
    let mut ws_cyc = Box::new(Workspace::new());
    let a_dir = cyc_dir.join("a");
    let a_idx = ws_cyc
        .load_package(&mut system, a_dir.to_str().unwrap().as_bytes())
        .expect("load a");
    ws_cyc.select(a_idx);
    ws_cyc.load_dependencies(&mut system, false).expect("deps");
    assert!(ws_cyc.order_package(&mut system, a_idx, false).is_err());
}

#[test]
fn path_normalise_crate_name_and_verb_parse_behave_deterministically() {
    let mut out = [0u8; 4096];
    let n = normalise(b"/tmp/foo/../bar/./baz/", &mut out);
    assert_eq!(&out[..n], b"/tmp/bar/baz");

    let mut cn = [0u8; 256];
    let cl = crate_name(b"my-cool-crate", &mut cn);
    assert_eq!(&cn[..cl], b"my_cool_crate");

    assert!(Verb::parse(b"b") == Some(Verb::Build));
    assert!(Verb::parse(b"build") == Some(Verb::Build));
    assert!(Verb::parse(b"check") == Some(Verb::Check));
    assert!(Verb::parse(b"test") == Some(Verb::Test));
    assert!(Verb::parse(b"nope").is_none());
}
