// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::encoding::fields::{
    immediate_b, immediate_i, immediate_j, immediate_s, immediate_u,
};
use cap_common_riscv::encoding::li::{ADDI, ADDI_ZERO, ADDIW, LUI, MOST, SLLI, li_steps};
use cap_common_riscv::encoding::pack;
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::mnemonic;
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::Set;

use super::helpers::{scratch, target};

#[test]
fn fixed_words_are_the_old_literals() {
    assert_eq!(pack::NOP, 0x0000_0013);
    assert_eq!(pack::C_NOP, 0x0001);
    assert_eq!(pack::C_J, 0xa001);
    assert_eq!(pack::C_JAL, 0x2001);
    assert_eq!(pack::ADD_A0_A0_TP, 0x0045_0533);
    assert_eq!(pack::LD_A0_8_A0, 0x0085_3503);
    assert_eq!(pack::LW_A0_4_A0, 0x0045_2503);
    assert_eq!(pack::JR_T0, 0x0002_8067);
    assert_eq!(pack::AUIPC_T3, 0x0000_0e17);
    assert_eq!(pack::LD_T3_T3, 0x000e_3e03);
    assert_eq!(pack::LW_T3_T3, 0x000e_2e03);
    assert_eq!(pack::JALR_T1_T3, 0x000e_0367);
    assert_eq!((pack::AUIPC_A0, pack::AUIPC_A0_MASK), (0x517, 0xfff));
    assert_eq!(
        (pack::ADDI_A0_A0, pack::NO_IMMEDIATE_MASK),
        (0x0005_0513, 0x000f_ffff)
    );
    assert_eq!((pack::JALR_RA, pack::JALR_RA_MASK), (0xe7, 0x7fff));
    assert_eq!(
        (pack::LOAD_A0, pack::LOAD_A0_MASK),
        (0x0005_0003, 0x000f_807f)
    );
    assert_eq!(pack::JALR_T0_T0, 0x0002_82e7);
    assert_eq!((pack::JALR, pack::JALR_MASK), (0x67, 0x707f));
}

#[test]
fn packers_invert_the_decoders() {
    let values: [i64; 8] = [0, 2, -2, 0x7fe, -0x800, 0x123, -0x124, 0x7ff];
    for v in values {
        let u = v as u64;
        assert_eq!(immediate_i(pack::i(u) | 0x13) as i64, v << 52 >> 52);
        assert_eq!(immediate_s(pack::s(u) | 0x23) as i64, v << 52 >> 52);
        let even = v & !1;
        assert_eq!(
            immediate_b(pack::b(even as u64) | 0x63) as i64,
            even << 51 >> 51
        );
        assert_eq!(
            immediate_j(pack::j((even * 256) as u64) | 0x6f) as i64,
            (even * 256) << 43 >> 43
        );
    }
    assert_eq!(immediate_u(pack::u(0x12345) | 0x37), 0x1234_5000);
    assert_eq!(pack::with_cj(pack::C_J, 2046), 0xaffd);
    assert_eq!(pack::with_cb(0xc001, (-256i64) as u64), 0xd001);
}

#[test]
fn hi_and_lo_rebuild_the_value() {
    let values: [i64; 6] = [0, 0x7ff, 0x800, -0x801, 0x1234_5678, -0x1234_5678];
    for v in values {
        let hi = pack::hi20(v as u64) as i64;
        let back = ((hi << 12) as i32 as i64).wrapping_add(pack::lo12(v as u64));
        assert_eq!(back, v as i32 as i64, "{v:#x}");
        assert!(pack::fits_signed(pack::lo12(v as u64), 12));
    }
}

fn run(steps: &[(u8, i64)], xlen: u32) -> i64 {
    let mut r = 0i64;
    for &(op, imm) in steps {
        r = match op {
            ADDI_ZERO => imm,
            LUI => ((imm << 12) as i32) as i64,
            ADDI => r.wrapping_add(imm),
            ADDIW => (r.wrapping_add(imm) as i32) as i64,
            SLLI => r << imm,
            _ => panic!("op {op}"),
        };
        if xlen == 32 {
            r = r as i32 as i64;
        }
    }
    r
}

#[test]
fn li_steps_rebuild_the_value() {
    let values: [i64; 9] = [
        0,
        -1,
        2047,
        2048,
        0x1234_5678,
        -0x8000_0000,
        0x1_0000_0000,
        0x1234_5678_9abc_def0,
        i64::MIN,
    ];
    for v in values {
        for xlen in [32u32, 64] {
            let mut out = [(0u8, 0i64); MOST];
            let n = li_steps(v, xlen, &mut out);
            assert!(n >= 1 && n <= MOST);
            let want = if xlen == 32 { v as i32 as i64 } else { v };
            assert_eq!(run(&out[..n], xlen), want, "{v:#x} on rv{xlen}");
        }
    }
    let mut out = [(0u8, 0i64); MOST];
    assert_eq!(li_steps(0x1234_5678, 64, &mut out), 2);
    assert_eq!(&out[..2], &[(LUI, 0x12345), (ADDIW, 0x678)]);
}

#[test]
fn mnemonic_roles_agree_with_the_tables() {
    let mut system = System::new();
    let mut set = Box::new(Set::new());
    Tables::load(&mut system, &scratch(), Flavour::Plain, &mut set)
        .ok()
        .unwrap();
    let t = target(&mut system, &[("--target", "rv64gc")]);
    set.select(&t).ok().unwrap();
    set.validate().ok().unwrap();
    let names = [
        "add", "addi", "sub", "lui", "auipc", "lb", "lw", "ld", "lbu", "addiw", "sraw", "mul",
        "remuw", "sh1add", "andn", "rev8", "sb", "sh", "sw", "sd", "fsw", "fsd", "beq", "bne",
        "blt", "bgeu",
    ];
    let mut checked = 0;
    for name in names {
        let Some(r) = set.usable(name.as_bytes()) else {
            continue;
        };
        checked += 1;
        assert_eq!(
            mnemonic::writes_first(name.as_bytes()),
            mnemonic::row_writes_first(&set, r),
            "{name}"
        );
    }
    assert!(checked >= 20, "{checked} rows checked");
    assert_eq!(mnemonic::inverse_branch(b"bltu"), Some(&b"bgeu"[..]));
    assert!(mnemonic::is_store(b"csc") && !mnemonic::writes_first(b"csc"));
    assert!(mnemonic::role(b"frobnicate").is_none());
}
