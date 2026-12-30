// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod bits;
pub mod name;
pub mod operand;
pub mod row;
pub mod set;
pub mod status;
pub mod table;
pub mod validate;

use cap_common::system::system::System;
use cap_common::target::problem::Problem;
use cap_common::target::target::Target;
use set::Set;

use crate::flavour::Flavour;

pub const CHERIOT: &[u8] = include_bytes!("../../../tables/cheriot.lisp");
pub const OPERANDS: &[u8] = include_bytes!("../../../tables/operands.lisp");
pub const RISCV: [(&[u8], &[u8]); 143] = [
    (
        b"rv32_c",
        include_bytes!("../../../tables/riscv/rv32_c.lisp"),
    ),
    (
        b"rv32_c_f",
        include_bytes!("../../../tables/riscv/rv32_c_f.lisp"),
    ),
    (
        b"rv32_d_zfa",
        include_bytes!("../../../tables/riscv/rv32_d_zfa.lisp"),
    ),
    (
        b"rv32_i",
        include_bytes!("../../../tables/riscv/rv32_i.lisp"),
    ),
    (
        b"rv32_p",
        include_bytes!("../../../tables/riscv/rv32_p.lisp"),
    ),
    (
        b"rv32_zbb",
        include_bytes!("../../../tables/riscv/rv32_zbb.lisp"),
    ),
    (
        b"rv32_zbkb",
        include_bytes!("../../../tables/riscv/rv32_zbkb.lisp"),
    ),
    (
        b"rv32_zbs",
        include_bytes!("../../../tables/riscv/rv32_zbs.lisp"),
    ),
    (
        b"rv32_zclsd",
        include_bytes!("../../../tables/riscv/rv32_zclsd.lisp"),
    ),
    (
        b"rv32_zicntr",
        include_bytes!("../../../tables/riscv/rv32_zicntr.lisp"),
    ),
    (
        b"rv32_zilsd",
        include_bytes!("../../../tables/riscv/rv32_zilsd.lisp"),
    ),
    (
        b"rv32_zk",
        include_bytes!("../../../tables/riscv/rv32_zk.lisp"),
    ),
    (
        b"rv32_zkn",
        include_bytes!("../../../tables/riscv/rv32_zkn.lisp"),
    ),
    (
        b"rv32_zknd",
        include_bytes!("../../../tables/riscv/rv32_zknd.lisp"),
    ),
    (
        b"rv32_zkne",
        include_bytes!("../../../tables/riscv/rv32_zkne.lisp"),
    ),
    (
        b"rv32_zknh",
        include_bytes!("../../../tables/riscv/rv32_zknh.lisp"),
    ),
    (
        b"rv32_zks",
        include_bytes!("../../../tables/riscv/rv32_zks.lisp"),
    ),
    (
        b"rv64_a",
        include_bytes!("../../../tables/riscv/rv64_a.lisp"),
    ),
    (
        b"rv64_c",
        include_bytes!("../../../tables/riscv/rv64_c.lisp"),
    ),
    (
        b"rv64_d",
        include_bytes!("../../../tables/riscv/rv64_d.lisp"),
    ),
    (
        b"rv64_f",
        include_bytes!("../../../tables/riscv/rv64_f.lisp"),
    ),
    (
        b"rv64_h",
        include_bytes!("../../../tables/riscv/rv64_h.lisp"),
    ),
    (
        b"rv64_i",
        include_bytes!("../../../tables/riscv/rv64_i.lisp"),
    ),
    (
        b"rv64_m",
        include_bytes!("../../../tables/riscv/rv64_m.lisp"),
    ),
    (
        b"rv64_p",
        include_bytes!("../../../tables/riscv/rv64_p.lisp"),
    ),
    (
        b"rv64_q",
        include_bytes!("../../../tables/riscv/rv64_q.lisp"),
    ),
    (
        b"rv64_q_zfa",
        include_bytes!("../../../tables/riscv/rv64_q_zfa.lisp"),
    ),
    (
        b"rv64_zacas",
        include_bytes!("../../../tables/riscv/rv64_zacas.lisp"),
    ),
    (
        b"rv64_zalasr",
        include_bytes!("../../../tables/riscv/rv64_zalasr.lisp"),
    ),
    (
        b"rv64_zba",
        include_bytes!("../../../tables/riscv/rv64_zba.lisp"),
    ),
    (
        b"rv64_zbb",
        include_bytes!("../../../tables/riscv/rv64_zbb.lisp"),
    ),
    (
        b"rv64_zbkb",
        include_bytes!("../../../tables/riscv/rv64_zbkb.lisp"),
    ),
    (
        b"rv64_zbp",
        include_bytes!("../../../tables/riscv/rv64_zbp.lisp"),
    ),
    (
        b"rv64_zbs",
        include_bytes!("../../../tables/riscv/rv64_zbs.lisp"),
    ),
    (
        b"rv64_zcb",
        include_bytes!("../../../tables/riscv/rv64_zcb.lisp"),
    ),
    (
        b"rv64_zfh",
        include_bytes!("../../../tables/riscv/rv64_zfh.lisp"),
    ),
    (
        b"rv64_zicfiss",
        include_bytes!("../../../tables/riscv/rv64_zicfiss.lisp"),
    ),
    (
        b"rv64_zilx",
        include_bytes!("../../../tables/riscv/rv64_zilx.lisp"),
    ),
    (
        b"rv64_zk",
        include_bytes!("../../../tables/riscv/rv64_zk.lisp"),
    ),
    (
        b"rv64_zkn",
        include_bytes!("../../../tables/riscv/rv64_zkn.lisp"),
    ),
    (
        b"rv64_zknd",
        include_bytes!("../../../tables/riscv/rv64_zknd.lisp"),
    ),
    (
        b"rv64_zkne",
        include_bytes!("../../../tables/riscv/rv64_zkne.lisp"),
    ),
    (
        b"rv64_zknh",
        include_bytes!("../../../tables/riscv/rv64_zknh.lisp"),
    ),
    (
        b"rv64_zks",
        include_bytes!("../../../tables/riscv/rv64_zks.lisp"),
    ),
    (b"rv_a", include_bytes!("../../../tables/riscv/rv_a.lisp")),
    (b"rv_c", include_bytes!("../../../tables/riscv/rv_c.lisp")),
    (
        b"rv_c_d",
        include_bytes!("../../../tables/riscv/rv_c_d.lisp"),
    ),
    (
        b"rv_c_zicfiss",
        include_bytes!("../../../tables/riscv/rv_c_zicfiss.lisp"),
    ),
    (
        b"rv_c_zihintntl",
        include_bytes!("../../../tables/riscv/rv_c_zihintntl.lisp"),
    ),
    (b"rv_d", include_bytes!("../../../tables/riscv/rv_d.lisp")),
    (
        b"rv_d_zfa",
        include_bytes!("../../../tables/riscv/rv_d_zfa.lisp"),
    ),
    (
        b"rv_d_zfhmin",
        include_bytes!("../../../tables/riscv/rv_d_zfhmin.lisp"),
    ),
    (b"rv_f", include_bytes!("../../../tables/riscv/rv_f.lisp")),
    (
        b"rv_f_zfa",
        include_bytes!("../../../tables/riscv/rv_f_zfa.lisp"),
    ),
    (b"rv_h", include_bytes!("../../../tables/riscv/rv_h.lisp")),
    (b"rv_i", include_bytes!("../../../tables/riscv/rv_i.lisp")),
    (b"rv_m", include_bytes!("../../../tables/riscv/rv_m.lisp")),
    (b"rv_p", include_bytes!("../../../tables/riscv/rv_p.lisp")),
    (b"rv_q", include_bytes!("../../../tables/riscv/rv_q.lisp")),
    (
        b"rv_q_zfa",
        include_bytes!("../../../tables/riscv/rv_q_zfa.lisp"),
    ),
    (
        b"rv_q_zfhmin",
        include_bytes!("../../../tables/riscv/rv_q_zfhmin.lisp"),
    ),
    (b"rv_s", include_bytes!("../../../tables/riscv/rv_s.lisp")),
    (
        b"rv_sdext",
        include_bytes!("../../../tables/riscv/rv_sdext.lisp"),
    ),
    (
        b"rv_smrnmi",
        include_bytes!("../../../tables/riscv/rv_smrnmi.lisp"),
    ),
    (
        b"rv_ssctr",
        include_bytes!("../../../tables/riscv/rv_ssctr.lisp"),
    ),
    (
        b"rv_svinval",
        include_bytes!("../../../tables/riscv/rv_svinval.lisp"),
    ),
    (
        b"rv_svinval_h",
        include_bytes!("../../../tables/riscv/rv_svinval_h.lisp"),
    ),
    (
        b"rv_system",
        include_bytes!("../../../tables/riscv/rv_system.lisp"),
    ),
    (b"rv_v", include_bytes!("../../../tables/riscv/rv_v.lisp")),
    (
        b"rv_v_aliases",
        include_bytes!("../../../tables/riscv/rv_v_aliases.lisp"),
    ),
    (
        b"rv_zabha",
        include_bytes!("../../../tables/riscv/rv_zabha.lisp"),
    ),
    (
        b"rv_zabha_zacas",
        include_bytes!("../../../tables/riscv/rv_zabha_zacas.lisp"),
    ),
    (
        b"rv_zabhlrsc",
        include_bytes!("../../../tables/riscv/rv_zabhlrsc.lisp"),
    ),
    (
        b"rv_zacas",
        include_bytes!("../../../tables/riscv/rv_zacas.lisp"),
    ),
    (
        b"rv_zalasr",
        include_bytes!("../../../tables/riscv/rv_zalasr.lisp"),
    ),
    (
        b"rv_zawrs",
        include_bytes!("../../../tables/riscv/rv_zawrs.lisp"),
    ),
    (
        b"rv_zba",
        include_bytes!("../../../tables/riscv/rv_zba.lisp"),
    ),
    (
        b"rv_zbb",
        include_bytes!("../../../tables/riscv/rv_zbb.lisp"),
    ),
    (
        b"rv_zbc",
        include_bytes!("../../../tables/riscv/rv_zbc.lisp"),
    ),
    (
        b"rv_zbkb",
        include_bytes!("../../../tables/riscv/rv_zbkb.lisp"),
    ),
    (
        b"rv_zbkc",
        include_bytes!("../../../tables/riscv/rv_zbkc.lisp"),
    ),
    (
        b"rv_zbkx",
        include_bytes!("../../../tables/riscv/rv_zbkx.lisp"),
    ),
    (
        b"rv_zbp",
        include_bytes!("../../../tables/riscv/rv_zbp.lisp"),
    ),
    (
        b"rv_zbs",
        include_bytes!("../../../tables/riscv/rv_zbs.lisp"),
    ),
    (
        b"rv_zcb",
        include_bytes!("../../../tables/riscv/rv_zcb.lisp"),
    ),
    (
        b"rv_zcmop",
        include_bytes!("../../../tables/riscv/rv_zcmop.lisp"),
    ),
    (
        b"rv_zcmp",
        include_bytes!("../../../tables/riscv/rv_zcmp.lisp"),
    ),
    (
        b"rv_zcmt",
        include_bytes!("../../../tables/riscv/rv_zcmt.lisp"),
    ),
    (
        b"rv_zfbfmin",
        include_bytes!("../../../tables/riscv/rv_zfbfmin.lisp"),
    ),
    (
        b"rv_zfh",
        include_bytes!("../../../tables/riscv/rv_zfh.lisp"),
    ),
    (
        b"rv_zfh_zfa",
        include_bytes!("../../../tables/riscv/rv_zfh_zfa.lisp"),
    ),
    (
        b"rv_zfhmin",
        include_bytes!("../../../tables/riscv/rv_zfhmin.lisp"),
    ),
    (
        b"rv_zibi",
        include_bytes!("../../../tables/riscv/rv_zibi.lisp"),
    ),
    (
        b"rv_zicbo",
        include_bytes!("../../../tables/riscv/rv_zicbo.lisp"),
    ),
    (
        b"rv_zicfilp",
        include_bytes!("../../../tables/riscv/rv_zicfilp.lisp"),
    ),
    (
        b"rv_zicfiss",
        include_bytes!("../../../tables/riscv/rv_zicfiss.lisp"),
    ),
    (
        b"rv_zicntr",
        include_bytes!("../../../tables/riscv/rv_zicntr.lisp"),
    ),
    (
        b"rv_zicond",
        include_bytes!("../../../tables/riscv/rv_zicond.lisp"),
    ),
    (
        b"rv_zicsr",
        include_bytes!("../../../tables/riscv/rv_zicsr.lisp"),
    ),
    (
        b"rv_zifencei",
        include_bytes!("../../../tables/riscv/rv_zifencei.lisp"),
    ),
    (
        b"rv_zihintntl",
        include_bytes!("../../../tables/riscv/rv_zihintntl.lisp"),
    ),
    (
        b"rv_zilx",
        include_bytes!("../../../tables/riscv/rv_zilx.lisp"),
    ),
    (
        b"rv_zimop",
        include_bytes!("../../../tables/riscv/rv_zimop.lisp"),
    ),
    (b"rv_zk", include_bytes!("../../../tables/riscv/rv_zk.lisp")),
    (
        b"rv_zkn",
        include_bytes!("../../../tables/riscv/rv_zkn.lisp"),
    ),
    (
        b"rv_zknh",
        include_bytes!("../../../tables/riscv/rv_zknh.lisp"),
    ),
    (
        b"rv_zks",
        include_bytes!("../../../tables/riscv/rv_zks.lisp"),
    ),
    (
        b"rv_zksed",
        include_bytes!("../../../tables/riscv/rv_zksed.lisp"),
    ),
    (
        b"rv_zksh",
        include_bytes!("../../../tables/riscv/rv_zksh.lisp"),
    ),
    (
        b"rv_zvabd",
        include_bytes!("../../../tables/riscv/rv_zvabd.lisp"),
    ),
    (
        b"rv_zvbb",
        include_bytes!("../../../tables/riscv/rv_zvbb.lisp"),
    ),
    (
        b"rv_zvbc",
        include_bytes!("../../../tables/riscv/rv_zvbc.lisp"),
    ),
    (
        b"rv_zvdot4a",
        include_bytes!("../../../tables/riscv/rv_zvdot4a.lisp"),
    ),
    (
        b"rv_zvfbdota32f",
        include_bytes!("../../../tables/riscv/rv_zvfbdota32f.lisp"),
    ),
    (
        b"rv_zvfbfmin",
        include_bytes!("../../../tables/riscv/rv_zvfbfmin.lisp"),
    ),
    (
        b"rv_zvfbfwma",
        include_bytes!("../../../tables/riscv/rv_zvfbfwma.lisp"),
    ),
    (
        b"rv_zvfofp4min",
        include_bytes!("../../../tables/riscv/rv_zvfofp4min.lisp"),
    ),
    (
        b"rv_zvfofp8min",
        include_bytes!("../../../tables/riscv/rv_zvfofp8min.lisp"),
    ),
    (
        b"rv_zvfqwbdota8f",
        include_bytes!("../../../tables/riscv/rv_zvfqwbdota8f.lisp"),
    ),
    (
        b"rv_zvfqwdota8f",
        include_bytes!("../../../tables/riscv/rv_zvfqwdota8f.lisp"),
    ),
    (
        b"rv_zvfwbdota16bf",
        include_bytes!("../../../tables/riscv/rv_zvfwbdota16bf.lisp"),
    ),
    (
        b"rv_zvfwdota16bf",
        include_bytes!("../../../tables/riscv/rv_zvfwdota16bf.lisp"),
    ),
    (
        b"rv_zvkg",
        include_bytes!("../../../tables/riscv/rv_zvkg.lisp"),
    ),
    (
        b"rv_zvkn",
        include_bytes!("../../../tables/riscv/rv_zvkn.lisp"),
    ),
    (
        b"rv_zvkned",
        include_bytes!("../../../tables/riscv/rv_zvkned.lisp"),
    ),
    (
        b"rv_zvknha",
        include_bytes!("../../../tables/riscv/rv_zvknha.lisp"),
    ),
    (
        b"rv_zvknhb",
        include_bytes!("../../../tables/riscv/rv_zvknhb.lisp"),
    ),
    (
        b"rv_zvks",
        include_bytes!("../../../tables/riscv/rv_zvks.lisp"),
    ),
    (
        b"rv_zvksed",
        include_bytes!("../../../tables/riscv/rv_zvksed.lisp"),
    ),
    (
        b"rv_zvksh",
        include_bytes!("../../../tables/riscv/rv_zvksh.lisp"),
    ),
    (
        b"rv_zvqwbdota8i",
        include_bytes!("../../../tables/riscv/rv_zvqwbdota8i.lisp"),
    ),
    (
        b"rv_zvqwdota8i",
        include_bytes!("../../../tables/riscv/rv_zvqwdota8i.lisp"),
    ),
    (
        b"rv_zvt16e",
        include_bytes!("../../../tables/riscv/rv_zvt16e.lisp"),
    ),
    (
        b"rv_zvt64e",
        include_bytes!("../../../tables/riscv/rv_zvt64e.lisp"),
    ),
    (
        b"rv_zvt8e",
        include_bytes!("../../../tables/riscv/rv_zvt8e.lisp"),
    ),
    (
        b"rv_zvtbase",
        include_bytes!("../../../tables/riscv/rv_zvtbase.lisp"),
    ),
    (
        b"rv_zvtbf16fmm",
        include_bytes!("../../../tables/riscv/rv_zvtbf16fmm.lisp"),
    ),
    (
        b"rv_zvtdmm",
        include_bytes!("../../../tables/riscv/rv_zvtdmm.lisp"),
    ),
    (
        b"rv_zvtfmm",
        include_bytes!("../../../tables/riscv/rv_zvtfmm.lisp"),
    ),
    (
        b"rv_zvtfp16fmm",
        include_bytes!("../../../tables/riscv/rv_zvtfp16fmm.lisp"),
    ),
    (
        b"rv_zvti8i32mm",
        include_bytes!("../../../tables/riscv/rv_zvti8i32mm.lisp"),
    ),
    (
        b"rv_zvtofp8fmm",
        include_bytes!("../../../tables/riscv/rv_zvtofp8fmm.lisp"),
    ),
    (
        b"rv_zvzip",
        include_bytes!("../../../tables/riscv/rv_zvzip.lisp"),
    ),
];
pub const RVY: &[u8] = include_bytes!("../../../tables/rvy.lisp");
pub const SUMMARY: &[u8] = include_bytes!("../../../tables/summary.lisp");

pub struct Tables {}

impl Tables {
    pub fn ensure_for_target(
        system: &mut System,
        directory: &[u8],
        target: &Target,
        set: &mut Set,
    ) -> Result<(), Problem> {
        let flavour = Flavour::from_target(target);
        let mut i = 0;
        while let Some((name, bytes)) = Tables::get(flavour, i) {
            let table_key: &[u8] = if name == b"cheriot" { b"xcheriot" } else { name };
            if set.table(table_key).is_none() && Set::table_matches_target(bytes, target) {
                set.read(system, directory, bytes, name)?;
            }
            i += 1;
        }
        let mut needed = [0u8; 24];
        while let Some(len) = set.missing_import(&mut needed) {
            let mut found = false;
            let mut j = 0;
            while let Some((name, bytes)) = Tables::get(flavour, j) {
                if name == &needed[..len] {
                    set.read(system, directory, bytes, name)?;
                    found = true;
                    break;
                }
                j += 1;
            }
            if !found {
                break;
            }
        }
        Ok(())
    }

    pub fn find_table_for_mnemonic(flavour: Flavour, mnemonic: &[u8]) -> Option<&'static [u8]> {
        if mnemonic.is_empty() {
            return None;
        }
        let mut i = 0;
        while let Some((name, bytes)) = Tables::get(flavour, i) {
            if table_defines_mnemonic(bytes, mnemonic) {
                return Some(name);
            }
            i += 1;
        }
        None
    }

    pub fn get(flavour: Flavour, index: usize) -> Option<(&'static [u8], &'static [u8])> {
        if index < RISCV.len() {
            return Some(RISCV[index]);
        }
        if index > RISCV.len() {
            return None;
        }
        match flavour {
            Flavour::Plain => None,
            Flavour::Cheriot => Some((b"cheriot", CHERIOT)),
            Flavour::Y => Some((b"rvy", RVY)),
        }
    }

    pub fn load(
        system: &mut System,
        directory: &[u8],
        flavour: Flavour,
        set: &mut Set,
    ) -> Result<(), Problem> {
        set.partial = false;
        set.read_operands(system, directory, OPERANDS)?;
        let mut i = 0;
        while let Some((name, bytes)) = Tables::get(flavour, i) {
            set.read(system, directory, bytes, name)?;
            i += 1;
        }
        Ok(())
    }

    pub fn load_for_target(
        system: &mut System,
        directory: &[u8],
        target: &Target,
        set: &mut Set,
    ) -> Result<(), Problem> {
        set.partial = true;
        set.read_operands(system, directory, OPERANDS)?;
        Tables::ensure_for_target(system, directory, target, set)
    }
}

fn table_defines_mnemonic(bytes: &[u8], mnemonic: &[u8]) -> bool {
    let mlen = mnemonic.len();
    let len = bytes.len();
    let mut i = 0;
    while i + 6 + mlen < len {
        if bytes[i] == b'(' {
            let prefix_len = if bytes[i + 1..].starts_with(b"insn ") {
                6
            } else if bytes[i + 1..].starts_with(b"alias ") {
                7
            } else {
                0
            };
            if prefix_len > 0 {
                let mut pos = i + prefix_len;
                while pos < len && bytes[pos] == b' ' {
                    pos += 1;
                }
                if pos + mlen < len
                    && &bytes[pos..pos + mlen] == mnemonic
                    && (bytes[pos + mlen] <= b' ' || bytes[pos + mlen] == b'[' || bytes[pos + mlen] == b'{')
                {
                    return true;
                }
            }
        }
        i += 1;
    }
    false
}
