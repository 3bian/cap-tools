// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::semantics::{RefState, SemSection, SemanticsTable};
use cap_common_riscv::tables::set::Set;

use crate::helpers::load;

fn set_has_mnemonic(set: &Set, mnemonic: &[u8]) -> bool {
    let mut i = 0usize;
    while i < set.row_count {
        if set.rows[i].name.get() == mnemonic {
            return true;
        }
        i += 1;
    }
    false
}

#[test]
fn builtin_sail_semantics_loads_and_matches_instruction_tables() {
    let sem = match SemanticsTable::load_builtin() {
        Ok(t) => t,
        Err(e) => panic!(
            "SemanticsTable::load_builtin failed: {}",
            String::from_utf8_lossy(e.message())
        ),
    };
    assert_eq!(sem.section_count(SemSection::Rv64Imc), 98);
    assert_eq!(sem.section_count(SemSection::Rvy), 48);
    assert_eq!(sem.section_count(SemSection::Cheriot), 45);
    assert_eq!(sem.len(), 191);

    let mut system = System::new();
    let set = load(&mut system, None).unwrap_or_else(|_| panic!("failed to load riscv tables"));

    let mut i = 0;
    while i < sem.len() {
        let rule = sem.rule(i);
        let mn = rule.mnemonic();
        assert!(
            set_has_mnemonic(&set, mn),
            "semantics rule `{}` not found in instruction tables",
            String::from_utf8_lossy(mn),
        );
        i += 1;
    }
}

#[test]
fn sail_semantics_concrete_step_rv64im_rvy_and_cheriot() {
    let sem = SemanticsTable::load_builtin()
        .unwrap_or_else(|e| panic!("load_builtin: {}", String::from_utf8_lossy(e.message())));

    let mut st = RefState::new_rv64(0x1000, 0x8000);
    st.x[1] = 0x7fff_ffff;
    let r_addiw = sem.lookup(SemSection::Rv64Imc, b"addiw").unwrap();
    assert!(sem.eval_rule(r_addiw, &mut st, &[2, 1, 1], 4).is_ok());
    assert_eq!(st.x[2], 0xffff_ffff_8000_0000);
    assert_eq!(st.pc, 0x1004);

    st.x[3] = i64::MIN as u64;
    st.x[4] = u64::MAX;
    let r_div = sem.lookup(SemSection::Rv64Imc, b"div").unwrap();
    assert!(sem.eval_rule(r_div, &mut st, &[5, 3, 4], 4).is_ok());
    assert_eq!(st.x[5], i64::MIN as u64);

    st.x[4] = 0;
    assert!(sem.eval_rule(r_div, &mut st, &[6, 3, 4], 4).is_ok());
    assert_eq!(st.x[6], u64::MAX);

    let mut yst = RefState::new_rvy(0x2000, 0x8000);
    yst.y_caps[1] = cap_common_riscv::capability::y::Capability::root();
    yst.x[2] = 64;
    let r_yaddi = sem.lookup(SemSection::Rvy, b"yaddi").unwrap();
    assert!(sem.eval_rule(r_yaddi, &mut yst, &[1, 1, 0x100], 4).is_ok());
    assert_eq!(yst.y_caps[1].address, 0x100);
    assert!(yst.y_caps[1].tag);

    let r_ybndsw = sem.lookup(SemSection::Rvy, b"ybndsw").unwrap();
    assert!(sem.eval_rule(r_ybndsw, &mut yst, &[3, 1, 2], 4).is_ok());
    assert!(yst.y_caps[3].tag);
    assert_eq!(yst.y_caps[3].base(), 0x100);
    assert_eq!(yst.y_caps[3].top(), 0x140);

    let r_yseale = sem.lookup(SemSection::Rvy, b"yseale").unwrap();
    assert!(sem.eval_rule(r_yseale, &mut yst, &[4, 3], 4).is_ok());
    assert!(yst.y_caps[4].tag);
    assert!(yst.y_caps[4].is_sealed());

    let mut cst = RefState::new_cheriot(0x3000, 0x8000);
    cst.ch_caps[1] = cap_common_riscv::capability::cheriot::Capability::memory_root();
    cst.x[2] = 32;
    let r_cincoff = sem.lookup(SemSection::Cheriot, b"cincaddrimm").unwrap();
    assert!(sem.eval_rule(r_cincoff, &mut cst, &[1, 1, 0x40], 4).is_ok());
    assert_eq!(cst.ch_caps[1].address, 0x40);

    let r_csbe = sem.lookup(SemSection::Cheriot, b"csetboundsexact").unwrap();
    assert!(sem.eval_rule(r_csbe, &mut cst, &[3, 1, 2], 4).is_ok());
    assert!(cst.ch_caps[3].tag);
    assert_eq!(cst.ch_caps[3].base(), 0x40);
    assert_eq!(cst.ch_caps[3].top(), 0x60);

    let r_cclr = sem.lookup(SemSection::Cheriot, b"ccleartag").unwrap();
    assert!(sem.eval_rule(r_cclr, &mut cst, &[4, 3], 4).is_ok());
    assert!(!cst.ch_caps[4].tag);
}
