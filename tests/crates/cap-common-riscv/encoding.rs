// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::encoding::word::{decode, encode};
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::Set;

use super::helpers::{scratch, target};

fn loaded(system: &mut System, flavour: Flavour, triple: &str) -> Box<Set> {
    let mut set = Box::new(Set::new());
    Tables::load(system, &scratch(), flavour, &mut set)
        .ok()
        .unwrap();
    let t = if flavour == Flavour::Y {
        target(
            system,
            &[("--target", triple), ("--allow-draft", "y=0.9.10")],
        )
    } else {
        target(system, &[("--target", triple)])
    };
    set.select(&t).ok().unwrap();
    set.validate().ok().unwrap();
    set
}

fn round_trips(flavour: Flavour, triple: &str) {
    let mut system = System::new();
    let set = loaded(&mut system, flavour, triple);
    let mut failures = Vec::new();
    let mut checked = 0;
    for r in 0..set.row_count {
        if !set.rows[r].usable {
            continue;
        }
        let Some(word) = set.example(r) else {
            continue;
        };
        checked += 1;
        let name = String::from_utf8_lossy(set.rows[r].name.get()).into_owned();
        match decode(&set, word) {
            None => failures.push(format!("{name} {word:#x}: no row decodes it")),
            Some(d) => match encode(&set, d.row, &d.values) {
                Ok(w) if w == word => {}
                Ok(w) => failures.push(format!("{name} {word:#x}: encodes back as {w:#x}")),
                Err(_) => failures.push(format!("{name} {word:#x}: values refused")),
            },
        }
    }
    assert!(checked > 100, "{triple}: {checked} rows checked");
    assert!(failures.is_empty(), "{triple}:\n{}", failures.join("\n"));
}

#[test]
fn rv32_round_trips() {
    round_trips(Flavour::Plain, "rv32gc");
}

#[test]
fn rv64_round_trips() {
    round_trips(Flavour::Plain, "rv64gcv");
}

#[test]
fn rv32e_round_trips() {
    round_trips(Flavour::Plain, "rv32emc");
}

#[test]
fn cheriot_round_trips() {
    round_trips(Flavour::Cheriot, "rv32emcxcheriot");
}

#[test]
fn y_round_trips() {
    round_trips(Flavour::Y, "rv64gcy");
}

#[test]
fn compressions_come_from_the_tables() {
    let mut system = System::new();
    let set = loaded(&mut system, Flavour::Cheriot, "rv32emcxcheriot");
    assert_eq!(set.compress_count, 75);
    let mut found = 0;
    for i in 0..set.compress_count {
        let c = set.compression(i).unwrap();
        if c.short.get() == b"c.add" {
            found += 1;
            assert_eq!(c.long.get(), b"add");
        }
    }
    assert_eq!(found, 2);
}
