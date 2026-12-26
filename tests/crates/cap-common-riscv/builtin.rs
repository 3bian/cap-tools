// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use std::process::Command;

use cap_common::system::system::System;
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::tables::set::Set;
use cap_common_riscv::tables::{RISCV, Tables};

use super::helpers::{scratch, target};
use super::root;

const MARK: &str = "cap-common-riscv-child";

#[test]
fn every_table_file_is_built_in() {
    let mut files: Vec<String> = std::fs::read_dir(root().join("tables/riscv"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".lisp"))
        .map(|n| n.trim_end_matches(".lisp").to_string())
        .collect();
    files.sort();
    let built: Vec<String> = RISCV
        .iter()
        .map(|(n, _)| String::from_utf8(n.to_vec()).unwrap())
        .collect();
    assert_eq!(built, files);
    for (name, bytes) in RISCV.iter() {
        let n = String::from_utf8(name.to_vec()).unwrap();
        let on_disk = std::fs::read(root().join(format!("tables/riscv/{n}.lisp"))).unwrap();
        assert!(*bytes == on_disk.as_slice(), "{n}");
    }
}

#[test]
fn child() {
    let args: Vec<String> = std::env::args().collect();
    let Some(at) = args.iter().position(|a| a == MARK) else {
        return;
    };
    let word = u32::from_str_radix(&args[at + 1], 16).unwrap();
    let mut system = System::new();
    let mut set = Box::new(Set::new());
    if let Err(p) = Tables::load(&mut system, &scratch(), Flavour::Plain, &mut set) {
        panic!("{}", String::from_utf8_lossy(p.text()));
    }
    let t = target(&mut system, &[("--target", "rv64gc")]);
    set.select(&t).ok().unwrap();
    set.validate().ok().unwrap();
    let r = set.decode(word, true).unwrap();
    println!(
        "decoded {}",
        String::from_utf8_lossy(set.rows[r].name.get())
    );
}

#[test]
fn decodes_add_from_an_empty_directory() {
    let empty = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-common-riscv-empty");
    let _ = std::fs::remove_dir_all(&empty);
    std::fs::create_dir_all(&empty).unwrap();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "builtin::child",
            "--nocapture",
            "--test-threads=1",
            "--",
            MARK,
            "00b50533",
        ])
        .current_dir(&empty)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success(),
        "{stdout}{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("decoded add\n"), "{stdout}");
    assert_eq!(std::fs::read_dir(&empty).unwrap().count(), 0);
}

#[test]
fn constraints_pick_c_jr_over_c_mv() {
    let mut system = System::new();
    let mut set = Box::new(Set::new());
    let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("cap-common-riscv-tables");
    std::fs::create_dir_all(&dir).unwrap();
    Tables::load(
        &mut system,
        dir.to_str().unwrap().as_bytes(),
        Flavour::Plain,
        &mut set,
    )
    .ok()
    .unwrap();
    let t = target(&mut system, &[("--target", "rv64ic")]);
    set.select(&t).ok().unwrap();
    set.validate().ok().unwrap();
    let jr = set.decode(0x8082, false).unwrap();
    assert_eq!(set.rows[jr].name.get(), b"c.jr");
    let mv = set.decode(0x80aa, false).unwrap();
    assert_eq!(set.rows[mv].name.get(), b"c.mv");
}
