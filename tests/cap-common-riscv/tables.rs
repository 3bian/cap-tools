// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::tables::set::Set;

use super::helpers::{files, load, scratch, target, text};
use super::root;

#[test]
fn every_table_loads() {
    let mut system = System::new();
    let set = load(&mut system, None).ok().unwrap();
    assert_eq!(set.table_count, 146);
    assert_eq!(set.row_count, 1864);
    let add = set.find(b"rv_i", b"add").unwrap();
    assert!(set.rows[add].matches(0x00b50533));
    let alias = set.find(b"rv64_zbb", b"zext.h").unwrap();
    assert!(set.rows[alias].alias);
    assert_eq!(set.rows[alias].of_table.get(), b"rv64_zbkb");
    assert_eq!(set.rows[alias].of_row.get(), b"packw");
    assert!(set.scr_count >= 4);
}

#[test]
fn zbkb_imports_rotations() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let t = target(&mut system, &[("--target", "rv64i_zbkb")]);
    set.select(&t).ok().unwrap();
    let rorw = set.find(b"rv64_zbb", b"rorw").unwrap();
    assert!(set.rows[rorw].usable);
    let cpop = set.find(b"rv_zbb", b"cpop").unwrap();
    assert!(!set.rows[cpop].usable, "only the imported rows");
    let t = target(&mut system, &[("--target", "rv64i")]);
    set.select(&t).ok().unwrap();
    assert!(!set.rows[rorw].usable);
}

#[test]
fn unratified_rows_need_allow_draft() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let padd = set.find(b"rv_p", b"padd.h").unwrap();
    let t = target(&mut system, &[("--target", "rv64ip")]);
    set.select(&t).ok().unwrap();
    assert!(!set.rows[padd].usable);
    let t = target(
        &mut system,
        &[("--target", "rv64ip"), ("--allow-draft", "p=a97ddb2")],
    );
    set.select(&t).ok().unwrap();
    assert!(set.rows[padd].usable);
    let t = target(
        &mut system,
        &[("--target", "rv64ip"), ("--allow-draft", "p=0.19")],
    );
    let p = set.select(&t).err().unwrap();
    assert_eq!(p.code, b"C005");
    assert!(
        text(&p).contains("0.19") && text(&p).contains("a97ddb2"),
        "{}",
        text(&p)
    );
}

#[test]
fn y_needs_allow_draft_and_covers_rvy_zcy() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let base = [("--target", "rv64imacy")];
    let t = target(&mut system, &base);
    let p = set.select(&t).err().unwrap();
    assert_eq!(p.code, b"C005");
    assert!(text(&p).contains("--allow-draft y=0.9.10"), "{}", text(&p));

    let mut flags = base.to_vec();
    flags.push(("--allow-draft", "y=0.9.11"));
    let t = target(&mut system, &flags);
    let p = set.select(&t).err().unwrap();
    assert_eq!(p.code, b"C005");
    assert!(
        text(&p).contains("0.9.11") && text(&p).contains("0.9.10-draft"),
        "{}",
        text(&p)
    );

    flags.pop();
    flags.push(("--allow-draft", "y=0.9.10"));
    let t = target(&mut system, &flags);
    set.select(&t).ok().unwrap();
    let ly = set.find(b"rvy_zcy", b"c.ly").unwrap();
    let ymv = set.find(b"rvy", b"ymv").unwrap();
    assert!(set.rows[ly].usable, "y=VER covers rvy_zcy");
    assert!(set.rows[ymv].usable);
}

#[test]
fn slot_rows_replace_their_base_row() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let t = target(&mut system, &[("--target", "rv32emc_xcheriot")]);
    set.select(&t).ok().unwrap();
    let lc = set.find(b"xcheriot", b"lc").unwrap();
    assert!(set.rows[lc].usable);
    assert!(set.usable(b"ld").is_none(), "ld is replaced by lc");
}

#[test]
fn requires_gates_a_row() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let mut flags = vec![("--target", "rv64imacy")];
    flags.push(("--allow-draft", "y=0.9.10"));
    let t = target(&mut system, &flags);
    set.select(&t).ok().unwrap();
    let ymodew = set.find(b"rvy", b"ymodew").unwrap();
    assert!(!set.rows[ymodew].usable);
    flags[0] = ("--target", "rv64imacy_zyhybrid");
    let t = target(&mut system, &flags);
    set.select(&t).ok().unwrap();
    assert!(set.rows[ymodew].usable);
}

#[test]
fn a_fused_hex_row_is_r006() {
    let mut system = System::new();
    let extra = b"(table bad {:bases rv32, :modules i, :status ratified, :source x})\n(insn fused [rd rs1 rs2] #xe800603bxfe00707f)\n";
    let p = load(&mut system, Some(extra)).err().unwrap();
    assert_eq!(p.code, b"R006", "{}", text(&p));
    assert!(text(&p).contains("extra.lisp, form 2"), "{}", text(&p));
}

#[test]
fn an_unknown_operand_names_row_and_operand() {
    let mut system = System::new();
    let extra = b"(table bad {:bases rv32, :modules i, :status ratified, :source x})\n(insn typo [p__p] #x0000 #xffff)\n";
    let p = load(&mut system, Some(extra)).err().unwrap();
    assert_eq!(p.code, b"E003");
    assert!(
        text(&p).contains("bad::typo") && text(&p).contains("p__p"),
        "{}",
        text(&p)
    );
}

#[test]
fn a_draft_table_needs_a_spec_version() {
    let mut system = System::new();
    let extra = b"(table bad {:bases rv32, :modules q, :status draft, :source x})\n";
    let p = load(&mut system, Some(extra)).err().unwrap();
    assert_eq!(p.code, b"E002");
    assert!(text(&p).contains(":spec-version"), "{}", text(&p));
}

fn families() -> [(u64, u64); 4] {
    let s = std::fs::read_to_string(root().join("tables/summary.lisp")).unwrap();
    let mut f = [(0, 0); 4];
    for line in s.lines().filter(|l| l.starts_with("(count ")) {
        let w: Vec<&str> = line.trim_end_matches(')').split(' ').collect();
        let i = if w[1] == "xcheriot" {
            2
        } else if w[1].starts_with("rvy") {
            3
        } else {
            let header =
                std::fs::read_to_string(root().join(format!("tables/riscv/{}.lisp", w[1])))
                    .unwrap();
            if header
                .lines()
                .next()
                .unwrap()
                .contains(":status unratified")
            {
                1
            } else {
                0
            }
        };
        f[i].0 += w[2].parse::<u64>().unwrap();
        f[i].1 += w[3].parse::<u64>().unwrap();
    }
    f
}

#[test]
fn counts_match_the_summary() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let summary = std::fs::read(root().join("tables/summary.lisp")).unwrap();
    if let Err(p) = set.check_counts(&mut system, &scratch(), &summary) {
        panic!("{}", text(&p));
    }
    assert_eq!(families(), [(893, 189), (630, 67), (45, 0), (40, 0)]);
}

#[test]
fn a_deleted_row_fails_the_count() {
    let mut system = System::new();
    let dir = scratch();
    let mut set = Set::new();
    let operands = std::fs::read(root().join("tables/operands.lisp")).unwrap();
    set.read_operands(&mut system, &dir, &operands)
        .ok()
        .unwrap();
    for (name, bytes) in files() {
        let mut bytes = bytes;
        if name.ends_with("/rv_v.lisp") {
            let text = String::from_utf8(bytes).unwrap();
            let cut = text.trim_end().rfind('\n').unwrap();
            bytes = text.as_bytes()[..cut + 1].to_vec();
        }
        set.read(&mut system, &dir, &bytes, name.as_bytes())
            .ok()
            .unwrap();
    }
    let summary = std::fs::read(root().join("tables/summary.lisp")).unwrap();
    let p = set.check_counts(&mut system, &dir, &summary).err().unwrap();
    assert!(text(&p).contains("table rv_v has 374 rows"), "{}", text(&p));
}

#[test]
fn rvy_encodings_stay_parameterized_in_rvy_table() {
    let mut system = System::new();
    let mut set = load(&mut system, None).ok().unwrap();
    let t = target(
        &mut system,
        &[
            ("--target", "rv64imacy_zba_zyhybrid"),
            ("--allow-draft", "y=0.9.10"),
        ],
    );
    set.select(&t).ok().unwrap();

    let mut rvy_tables = 0usize;
    let mut rvy_rows = 0usize;
    for i in 0..set.table_count {
        let tbl = &set.tables[i];
        let name = tbl.name.get();
        if tbl.y() {
            assert!(
                name == b"rvy" || name == b"rvy_zcy",
                "unexpected RVY table: {}",
                String::from_utf8_lossy(name)
            );
            assert_eq!(tbl.spec_version(), b"0.9.10-draft");
            rvy_tables += 1;
            rvy_rows += tbl.row_count;
        } else {
            for r in tbl.first_row..tbl.first_row + tbl.row_count {
                let mnem = set.rows[r].name.get();
                assert!(
                    !matches!(
                        mnem,
                        b"yadd"
                            | b"ymv"
                            | b"yaddrw"
                            | b"ypermc"
                            | b"ybndsw"
                            | b"ybndsrw"
                            | b"ly"
                            | b"sy"
                            | b"yaddi"
                            | b"lr.y"
                            | b"sc.y"
                            | b"amoswap.y"
                            | b"c.ly"
                            | b"c.sy"
                            | b"c.lysp"
                            | b"c.sysp"
                    ),
                    "RVY mnemonic {} leaked into non-RVY table {}",
                    String::from_utf8_lossy(mnem),
                    String::from_utf8_lossy(name)
                );
            }
        }
    }
    assert_eq!(rvy_tables, 2);
    assert_eq!(rvy_rows, 40);

    let sem = std::fs::read_to_string(root().join("tables/semantics/riscv.lisp")).unwrap();
    let mut in_rvy = false;
    let mut checked = 0usize;
    for line in sem.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("(semantics ") {
            in_rvy = trimmed.starts_with("(semantics rvy ");
            continue;
        }
        if in_rvy && trimmed.starts_with("(sem ") {
            let mnem = trimmed[5..].split_whitespace().next().unwrap();
            assert!(
                set.usable(mnem.as_bytes()).is_some(),
                "RVY semantics row `{mnem}` does not resolve to an enabled table row"
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 40,
        "expected >= 40 RVY semantics rows, got {checked}"
    );
}
