// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::types::key::Key;

use super::asm::Emit;
use super::register::Register;

impl Emit {
    pub(crate) fn cap_load(&self) -> &'static [u8] {
        if self.cheriot { b"lc" } else { b"ly" }
    }

    pub(crate) fn cap_move(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        rs: &[u8],
    ) -> Result<(), Error> {
        if self.cap == 0 {
            return self.immediate(system, out, b"addi", rd, rs, 0);
        }
        let op: &[u8] = if self.cheriot { b"cmove" } else { b"ymv" };
        self.instruction(system, out, &[op, rd, rs])
    }

    pub(crate) fn cap_store(&self) -> &'static [u8] {
        if self.cheriot { b"sc" } else { b"sy" }
    }

    pub(crate) fn capability_slot(&self, n: u32) -> u64 {
        let mapped = if n > 0
            && (n as usize) < super::asm::CAP_REMAT_MAX
            && self.cap_compact_map[n as usize] != 0
        {
            self.cap_compact_map[n as usize]
        } else {
            n
        };
        let k = if mapped == 0 { 0 } else { mapped as u64 - 1 };
        self.layout.capabilities + k * self.cap
    }

    pub(crate) fn flavoured<'a>(&self, head: &'a [u8]) -> &'a [u8] {
        if !self.cheriot {
            return head;
        }
        match head {
            b"jal" => b"cjal",
            b"jalr" => b"cjalr",
            b"auipc" => b"auipcc",
            _ => head,
        }
    }

    pub(crate) fn got(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        symbol: &[u8],
    ) -> Result<(), Error> {
        self.labels += 1;
        let mut l = Key::new();
        l.put(b".Lpcrel.").number(self.labels as u128, false);
        self.label(system, out, l.get())?;
        let auipc = self.flavoured(b"auipc");
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, auipc)?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"%got_pcrel_hi")?;
        self.emitter.atom(system, out, symbol)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;
        let load = self.cap_load();
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, load)?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"mem")?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"%pcrel_lo")?;
        self.emitter.atom(system, out, l.get())?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }

    pub(crate) fn load_capability(
        &mut self,
        system: &mut System,
        out: &mut Output,
        reg: Register,
        n: u32,
    ) -> Result<(), Error> {
        if n > 0
            && (n as usize) < super::asm::CAP_REMAT_MAX
            && self.cap_remat_state[n as usize] == 1
        {
            let offset = self.layout.named as i128 + self.cap_remat_off[n as usize] as i128;
            let base = self.frame_base();
            let addi = self.pointer_addi();
            let add = self.pointer_add();
            let r = reg.name();
            self.sp_cache_kill_reg(r);
            if offset >= -2048 && offset <= 2047 {
                self.immediate(system, out, addi, r, base, offset)?;
            } else {
                self.li(system, out, r, offset)?;
                self.instruction(system, out, &[add, r, base, r])?;
            }
            let bounds = self.cap_remat_bounds[n as usize];
            if bounds >= 0 {
                self.immediate(system, out, b"csetboundsimm", r, r, bounds as i128)?;
            }
            return Ok(());
        }
        let at = self.capability_slot(n);
        let op = self.cap_load();
        let base = self.frame_base();
        self.frame_access(system, out, op, reg.name(), base, at, reg)
    }

    pub(crate) fn pointer_add(&self) -> &'static [u8] {
        if !self.purecap {
            b"add"
        } else if self.cheriot {
            b"cincaddr"
        } else {
            b"yadd"
        }
    }

    pub(crate) fn pointer_addi(&self) -> &'static [u8] {
        if !self.purecap {
            b"addi"
        } else if self.cheriot {
            b"cincaddrimm"
        } else {
            b"yaddi"
        }
    }

    pub(crate) fn pointer_move(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        rs: &[u8],
    ) -> Result<(), Error> {
        if !self.purecap {
            return self.immediate(system, out, b"addi", rd, rs, 0);
        }
        let op: &[u8] = if self.cheriot { b"cmove" } else { b"ymv" };
        self.instruction(system, out, &[op, rd, rs])
    }

    pub(crate) fn save_load(&self) -> &'static [u8] {
        if self.purecap {
            self.cap_load()
        } else {
            self.load_word()
        }
    }

    pub(crate) fn save_store(&self) -> &'static [u8] {
        if self.purecap {
            self.cap_store()
        } else {
            self.store_word()
        }
    }

    pub(crate) fn saved(&self) -> u64 {
        if self.purecap { self.cap } else { self.xlen }
    }

    pub(crate) fn set_address(&self) -> &'static [u8] {
        if self.cheriot { b"csetaddr" } else { b"yaddrw" }
    }

    pub(crate) fn store_capability(
        &mut self,
        system: &mut System,
        out: &mut Output,
        reg: Register,
        n: u32,
        scratch: Register,
    ) -> Result<(), Error> {
        let at = self.capability_slot(n);
        let op = self.cap_store();
        let base = self.frame_base();
        self.frame_access(system, out, op, reg.name(), base, at, scratch)
    }
}
