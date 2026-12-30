// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;
use cap_common_riscv::encoding::li;

use crate::types::key::Key;

use super::asm::Emit;

impl Emit {
    pub(crate) fn call(
        &mut self,
        system: &mut System,
        out: &mut Output,
        symbol: &[u8],
    ) -> Result<(), Error> {
        self.sp_cache_clear();
        if self.cheriot && self.current_compartment().1 > 0 {
            return self.instruction(system, out, &[b"cjal", b"ra", symbol]);
        }
        let auipc = self.flavoured(b"auipc");
        let jalr = self.flavoured(b"jalr");
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, auipc)?;
        self.emitter.atom(system, out, b"ra")?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"%call_plt")?;
        self.emitter.atom(system, out, symbol)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;
        self.immediate(system, out, jalr, b"ra", b"ra", 0)
    }

    pub(crate) fn la(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        symbol: &[u8],
    ) -> Result<(), Error> {
        if self.cheriot {
            return self.compartment_address(system, out, rd, symbol, false);
        }
        let auipc = self.flavoured(b"auipc");
        let addi = self.pointer_addi();
        self.labels += 1;
        let mut l = Key::new();
        l.put(b".Lpcrel.").number(self.labels as u128, false);
        self.label(system, out, l.get())?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, auipc)?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"%pcrel_hi")?;
        self.emitter.atom(system, out, symbol)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, addi)?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"%pcrel_lo")?;
        self.emitter.atom(system, out, l.get())?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }

    pub(crate) fn li(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        value: i128,
    ) -> Result<(), Error> {
        let xlen = if self.xlen == 4 { 32 } else { 64 };
        let mut steps = [(0u8, 0i64); li::MOST];
        let n = li::li_steps(value as u64 as i64, xlen, &mut steps);
        let mut i = 0;
        while i < n {
            let (op, imm) = steps[i];
            if op == li::ADDI_ZERO {
                self.immediate(system, out, b"addi", rd, b"zero", imm as i128)?;
            } else if op == li::LUI {
                if rd == b"sp" {
                    self.sp_cache_clear();
                } else {
                    self.sp_cache_kill_reg(rd);
                }
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b"lui")?;
                self.emitter.atom(system, out, rd)?;
                self.emitter.number(system, out, imm as i128)?;
                self.emitter.close(system, out)?;
            } else {
                self.immediate(system, out, li::mnemonic(op), rd, rd, imm as i128)?;
            }
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn tail_call(
        &mut self,
        system: &mut System,
        out: &mut Output,
        symbol: &[u8],
    ) -> Result<(), Error> {
        self.sp_cache_clear();
        if self.cheriot {
            return self.instruction(system, out, &[b"cjal", b"zero", symbol]);
        }
        if symbol == &self.name[..self.name_length] {
            let jal = self.flavoured(b"jal");
            return self.instruction(system, out, &[jal, b"zero", symbol]);
        }
        let auipc = self.flavoured(b"auipc");
        let jalr = self.flavoured(b"jalr");
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, auipc)?;
        self.emitter.atom(system, out, b"t1")?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"%call_plt")?;
        self.emitter.atom(system, out, symbol)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;
        self.immediate(system, out, jalr, b"zero", b"t1", 0)
    }
}

pub fn fits12(v: i128) -> bool {
    (-2048..=2047).contains(&v)
}
