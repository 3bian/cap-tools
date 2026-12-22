// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::tables::row::NONE;
use cap_common_riscv::tables::set::Set;
use cap_common_riscv::tables::table::{RV32, RV64};

use super::helpers::{load, scratch, target};
use cap_common::target::target::Target;

fn everything(set: &Set, base: &str, bits: u8, skip: &[&str]) -> (String, Vec<String>) {
    let mut letters = String::new();
    let mut multi: Vec<String> = Vec::new();
    for t in &set.tables[..set.table_count] {
        if t.status.gated() || t.bases & bits == 0 {
            continue;
        }
        for m in &t.modules[..t.module_count] {
            let m = String::from_utf8(m.get().to_vec()).unwrap();
            if ["i", "system", "s", "aliases", "xcheriot", "y", "zcy"].contains(&m.as_str())
                || skip.contains(&m.as_str())
            {
                continue;
            }
            if m.len() == 1 {
                if !letters.contains(&m) {
                    letters.push_str(&m);
                }
            } else if !multi.contains(&m) {
                multi.push(m);
            }
        }
    }
    multi.sort();
    (format!("{base}{letters}"), multi)
}

fn validates(set: &mut Set, system: &mut System, flags: &[(&str, &str)]) -> usize {
    validates_with(set, system, flags, &[])
}

fn validates_with(
    set: &mut Set,
    system: &mut System,
    flags: &[(&str, &str)],
    extra: &[String],
) -> usize {
    let mut t = target(system, flags);
    for e in extra {
        assert!(t.isa.extension(e.as_bytes()));
    }
    set.select(&t).ok().unwrap();
    if let Err(p) = set.validate() {
        panic!("{flags:?}: {}", String::from_utf8_lossy(p.text()));
    }
    set.separated
}

#[test]
fn every_base_validates() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let with_fp = ["zcmp", "zcmt", "zclsd"];
    let without_fp = ["d", "q", "f"];
    for (base, bits) in [("rv32i", RV32), ("rv64i", RV64), ("rv32e", RV32)] {
        for (skip, separated) in [(&with_fp[..], 9), (&without_fp[..], 10)] {
            let (isa, extra) = everything(&set, base, bits, skip);
            let n = validates_with(&mut set, &mut system, &[("--target", &isa)], &extra);
            assert_eq!(n, separated, "{isa}");
        }
    }
    let cheriot = ["d", "q", "f", "zclsd"];
    for skip in [&with_fp[..], &cheriot[..]] {
        let (isa, extra) = everything(&set, "rv32e", RV32, skip);
        let isa = isa + "_xcheriot";
        validates_with(&mut set, &mut system, &[("--target", &isa)], &extra);
    }
    for pointers in ["purecap", "hybrid"] {
        let (isa, mut extra) = everything(&set, "rv64i", RV64, &with_fp);
        let variant = if pointers == "hybrid" { "-hybrid" } else { "" };
        let isa = isa + "_zyhybrid_y" + variant;
        for e in ["zalrsc", "zaamo"] {
            extra.push(e.to_string());
        }
        validates_with(
            &mut set,
            &mut system,
            &[("--target", &isa), ("--allow-draft", "y=0.9.10")],
            &extra,
        );
    }
}

#[test]
fn zext_h_stands_alone_without_zbkb() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let zext = set.find(b"rv64_zbb", b"zext.h").unwrap();
    let packw = set.find(b"rv64_zbkb", b"packw").unwrap();
    validates(&mut set, &mut system, &[("--target", "rv64i_zbb")]);
    assert!(set.rows[zext].usable);
    assert_eq!(set.rows[zext].decodes_as, NONE);
    validates(&mut set, &mut system, &[("--target", "rv64i_zbb_zbkb")]);
    assert_eq!(set.rows[zext].decodes_as as usize, packw);
}

#[test]
fn constraints_separate_c_jr_and_c_mv() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    assert!(validates(&mut set, &mut system, &[("--target", "rv64ic")]) > 0);
    let jr = set.find(b"rv_c", b"c.jr").unwrap();
    let mv = set.find(b"rv_c", b"c.mv").unwrap();
    assert!(set.rows[jr].usable && set.rows[mv].usable);
}

#[test]
fn a_planted_overlap_names_both_rows_and_a_word() {
    let mut system = System::new();
    let extra = b"(table planted {:bases rv64, :modules i, :status ratified, :source x})\n(insn copy [rd rs1 rs2] #x00000033 #xfe00707f)\n";
    let mut set = load(&mut system, Some(extra)).ok().unwrap();
    let t = target(&mut system, &[("--target", "rv64i")]);
    set.select(&t).ok().unwrap();
    let p = set.validate().err().unwrap();
    let text = String::from_utf8_lossy(p.text()).into_owned();
    assert_eq!(p.code, b"E002");
    assert!(
        text.contains("rv_i::add") && text.contains("planted::copy") && text.contains("#x00000033"),
        "{text}"
    );
}

#[test]
fn an_alias_to_an_undefined_row_fails() {
    let mut system = System::new();
    let extra = b"(table planted {:bases rv64, :modules i, :status ratified, :source x})\n(alias nop2 [] #x00000013 #xffffffff {:of rv_i::nothing})\n";
    let mut set = load(&mut system, Some(extra)).ok().unwrap();
    let t = target(&mut system, &[("--target", "rv64i")]);
    let p = set.select(&t).err().unwrap();
    assert_eq!(p.code, b"E003");
    assert!(String::from_utf8_lossy(p.text()).contains("rv_i::nothing"));
}

#[test]
fn an_unknown_modified_row_fails() {
    let mut system = System::new();
    let extra = b"(modified rvy [nothing])\n";
    let mut set = load(&mut system, Some(extra)).ok().unwrap();
    let t = target(&mut system, &[("--target", "rv64i")]);
    set.select(&t).ok().unwrap();
    let p = set.validate().err().unwrap();
    assert_eq!(p.code, b"E003");
    assert!(String::from_utf8_lossy(p.text()).contains("`nothing`"));
}

#[test]
fn cheriot_with_zclsd_is_refused() {
    let mut system = System::new();
    let mut t = Target::new();
    assert!(
        t.parse(b"--target", b"rv32emc_zclsd_xcheriot")
            .ok()
            .unwrap()
    );
    let p = t.check(&mut system, &scratch()).err().unwrap();
    assert_eq!(p.code, b"C004");
}

#[test]
fn every_row_has_a_word_of_its_own() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let with_fp = ["zcmp", "zcmt", "zclsd"];
    let without_fp = ["d", "q", "f"];
    let mut checked = 0;
    for (base, bits) in [("rv32i", RV32), ("rv64i", RV64)] {
        for skip in [&with_fp[..], &without_fp[..]] {
            let (isa, extra) = everything(&set, base, bits, skip);
            validates_with(&mut set, &mut system, &[("--target", &isa)], &extra);
            for r in 0..set.row_count {
                let row = set.rows[r];
                if !row.usable || (row.alias && row.decodes_as != NONE) {
                    continue;
                }
                let name = String::from_utf8_lossy(row.name.get()).into_owned();
                let w = set
                    .example(r)
                    .unwrap_or_else(|| panic!("{isa}: {name} has no word"));
                let d = set.decode(w, row.wide).unwrap();
                let same = set.rows[d].alias && set.rows[d].of_row == row.of_row && row.alias;
                assert!(
                    d == r || same,
                    "{isa}: {name}'s word {w:#x} decodes as another row"
                );
                checked += 1;
            }
        }
    }
    assert!(checked > 3000, "{checked}");
}

#[test]
fn every_unratified_table_validates_when_enabled() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let mut failures = Vec::new();
    for t in 0..set.table_count {
        let table = set.tables[t];
        if !table.status.gated() || table.y() {
            continue;
        }
        let name = String::from_utf8_lossy(table.name.get()).into_owned();
        let base = if table.bases & RV64 != 0 {
            "rv64i"
        } else {
            "rv32i"
        };
        let mut isa = base.to_string();
        let mut allow = Vec::new();
        for m in &table.modules[..table.module_count] {
            let m = String::from_utf8_lossy(m.get()).into_owned();
            isa.push_str(if m.len() == 1 { "" } else { "_" });
            isa.push_str(&m);
            allow.push(format!("{m}={}", String::from_utf8_lossy(table.version())));
        }
        let allow = allow.join(",");
        let t = target(
            &mut system,
            &[("--target", &isa), ("--allow-draft", &allow)],
        );
        set.select(&t).ok().unwrap();
        assert!(set.tables[t_index(&set, &name)].usable, "{name} on {isa}");
        if let Err(p) = set.validate() {
            failures.push(format!("{name}: {}", String::from_utf8_lossy(p.text())));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn t_index(set: &Set, name: &str) -> usize {
    set.table(name.as_bytes()).unwrap()
}

type Flags = (Vec<(String, String)>, Vec<String>);

fn note_usable(set: &Set, seen: &mut std::collections::BTreeSet<String>) {
    for t in &set.tables[..set.table_count] {
        if t.usable {
            seen.insert(String::from_utf8_lossy(t.name.get()).into_owned());
        }
    }
}

#[test]
fn every_table_validates_on_some_target() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let mut seen = std::collections::BTreeSet::new();
    let with_fp = ["zcmp", "zcmt", "zclsd"];
    let without_fp = ["d", "q", "f"];
    let cheriot = ["d", "q", "f", "zclsd"];
    let mut targets: Vec<Flags> = Vec::new();
    for (base, bits) in [("rv32i", RV32), ("rv64i", RV64), ("rv32e", RV32)] {
        for skip in [&with_fp[..], &without_fp[..]] {
            let (isa, extra) = everything(&set, base, bits, skip);
            targets.push((vec![("--target".into(), isa)], extra));
        }
    }
    for skip in [&with_fp[..], &cheriot[..]] {
        let (isa, extra) = everything(&set, "rv32e", RV32, skip);
        targets.push((vec![("--target".into(), isa + "_xcheriot")], extra));
    }
    for pointers in ["purecap", "hybrid"] {
        let (isa, mut extra) = everything(&set, "rv64i", RV64, &with_fp);
        extra.push("zalrsc".into());
        extra.push("zaamo".into());
        targets.push((
            vec![
                (
                    "--target".into(),
                    isa + "_zyhybrid_y" + if pointers == "hybrid" { "-hybrid" } else { "" },
                ),
                ("--allow-draft".into(), "y=0.9.10".into()),
            ],
            extra,
        ));
    }
    for t in 0..set.table_count {
        let table = set.tables[t];
        if !table.status.gated() || table.y() {
            continue;
        }
        let mut isa = if table.bases & RV64 != 0 {
            "rv64i"
        } else {
            "rv32i"
        }
        .to_string();
        let mut allow = Vec::new();
        for m in &table.modules[..table.module_count] {
            let m = String::from_utf8_lossy(m.get()).into_owned();
            isa.push_str(if m.len() == 1 { "" } else { "_" });
            isa.push_str(&m);
            allow.push(format!("{m}={}", String::from_utf8_lossy(table.version())));
        }
        targets.push((
            vec![
                ("--target".into(), isa),
                ("--allow-draft".into(), allow.join(",")),
            ],
            Vec::new(),
        ));
    }
    for (flags, extra) in &targets {
        let flags: Vec<(&str, &str)> = flags
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        validates_with(&mut set, &mut system, &flags, extra);
        note_usable(&set, &mut seen);
    }
    let summary = std::fs::read_to_string(super::root().join("tables/summary.lisp")).unwrap();
    let mut missing = Vec::new();
    for line in summary.lines().filter(|l| l.starts_with("(count ")) {
        let name = line.split(' ').nth(1).unwrap();
        if !seen.contains(name) {
            missing.push(name.to_string());
        }
    }
    assert!(
        missing.is_empty(),
        "never usable on a validated target: {missing:?}"
    );
}
