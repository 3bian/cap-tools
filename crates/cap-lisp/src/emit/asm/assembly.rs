// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use super::asm::Emit;
use cap_common_riscv::mnemonic::{is_branch, is_store};

pub const NO_SECTION: u8 = 0;
pub const TEXT: u8 = 1;
pub const DATA: u8 = 2;
pub const BSS: u8 = 3;
pub const RODATA: u8 = 4;

fn mem_width(op: &[u8]) -> u8 {
    match op {
        b"lc" | b"sc" | b"ly" | b"sy" => 16,
        b"ld" | b"sd" => 8,
        b"lw" | b"sw" => 4,
        b"lh" | b"lhu" | b"sh" => 2,
        b"lb" | b"lbu" | b"sb" => 1,
        _ => 0,
    }
}

fn is_full_load(op: &[u8]) -> bool {
    op == b"lc" || op == b"ly" || op == b"ld" || op == b"lw"
}

impl Emit {
    pub(crate) fn sp_cache_clear(&mut self) {
        let mut i = 0;
        while i < self.sp_cache.len() {
            self.sp_cache[i].1 = 0;
            i += 1;
        }
    }

    pub(crate) fn sp_cache_kill_reg(&mut self, reg: &[u8]) {
        let mut i = 0;
        while i < self.sp_cache.len() {
            let len = self.sp_cache[i].3 as usize;
            if self.sp_cache[i].1 != 0 && len == reg.len() && &self.sp_cache[i].2[..len] == reg {
                self.sp_cache[i].1 = 0;
            }
            i += 1;
        }
    }

    pub(crate) fn sp_cache_kill_named(&mut self) {
        let int_start = self.layout.integers as i128;
        let frame_end = self.layout.size as i128;
        let mut i = 0;
        while i < self.sp_cache.len() {
            if self.sp_cache[i].1 != 0 {
                let off = self.sp_cache[i].0;
                if off < int_start || off >= frame_end {
                    self.sp_cache[i].1 = 0;
                }
            }
            i += 1;
        }
    }

    fn sp_cache_kill_range(&mut self, off: i128, width: u8) {
        let rw = if width == 16 && self.cap != 0 {
            self.cap as i128
        } else {
            width as i128
        };
        let end = off + rw;
        let mut i = 0;
        while i < self.sp_cache.len() {
            let w = self.sp_cache[i].1;
            if w != 0 {
                let sw = if w == 16 && self.cap != 0 {
                    self.cap as i128
                } else {
                    w as i128
                };
                let s = self.sp_cache[i].0;
                let e = s + sw;
                if s < end && off < e {
                    self.sp_cache[i].1 = 0;
                }
            }
            i += 1;
        }
    }

    fn sp_cache_put(&mut self, off: i128, width: u8, reg: &[u8]) {
        if width == 0 || reg.len() > 8 || reg == b"zero" || reg == b"sp" {
            return;
        }
        let mut slot = 0;
        let mut i = 0;
        while i < self.sp_cache.len() {
            if self.sp_cache[i].1 == 0 {
                slot = i;
                break;
            }
            i += 1;
        }
        if i == self.sp_cache.len() {
            self.sp_cache[0] = self.sp_cache[1];
            self.sp_cache[1] = self.sp_cache[2];
            self.sp_cache[2] = self.sp_cache[3];
            slot = 3;
        }
        let mut r = [0u8; 8];
        r[..reg.len()].copy_from_slice(reg);
        self.sp_cache[slot] = (off, width, r, reg.len() as u8);
    }

    fn sp_cache_find_reg(&self, off: i128, width: u8, out_reg: &mut [u8; 8]) -> Option<usize> {
        let mut i = self.sp_cache.len();
        while i > 0 {
            i -= 1;
            if self.sp_cache[i].1 == width && self.sp_cache[i].0 == off {
                let len = self.sp_cache[i].3 as usize;
                out_reg[..len].copy_from_slice(&self.sp_cache[i].2[..len]);
                return Some(len);
            }
        }
        None
    }

    fn sp_cache_has(&self, off: i128, width: u8, reg: &[u8]) -> bool {
        let mut i = 0;
        while i < self.sp_cache.len() {
            let len = self.sp_cache[i].3 as usize;
            if self.sp_cache[i].1 == width
                && self.sp_cache[i].0 == off
                && len == reg.len()
                && &self.sp_cache[i].2[..len] == reg
            {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn instruction(
        &mut self,
        system: &mut System,
        out: &mut Output,
        parts: &[&[u8]],
    ) -> Result<(), Error> {
        if !parts.is_empty() && !parts[0].starts_with(b".") {
            let op = parts[0];
            if op == b"label"
                || is_branch(op)
                || op == b"jal"
                || op == b"cjal"
                || op == b"jalr"
                || op == b"cjalr"
                || op == b"asm-text"
                || op.starts_with(b"amo")
                || op.starts_with(b"lr.")
                || op.starts_with(b"sc.")
            {
                self.sp_cache_clear();
            } else if parts.len() >= 2 {
                if parts[1] == b"sp" {
                    self.sp_cache_clear();
                } else {
                    self.sp_cache_kill_reg(parts[1]);
                }
            }
        }
        self.emitter.open(system, out)?;
        let mut i = 0;
        while i < parts.len() {
            self.emitter.atom(system, out, parts[i])?;
            i += 1;
        }
        self.emitter.close(system, out)
    }

    pub(crate) fn immediate(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        rd: &[u8],
        rs: &[u8],
        imm: i128,
    ) -> Result<(), Error> {
        if rd == b"sp" || is_branch(op) || op == b"jalr" || op == b"cjalr" {
            self.sp_cache_clear();
        } else {
            self.sp_cache_kill_reg(rd);
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, op)?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.atom(system, out, rs)?;
        self.emitter.number(system, out, imm)?;
        self.emitter.close(system, out)
    }

    pub(crate) fn memory(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        reg: &[u8],
        base: &[u8],
        offset: i128,
    ) -> Result<(), Error> {
        let store = is_store(op);
        let width = mem_width(op);
        if base == b"sp" && !store && is_full_load(op) {
            if self.sp_cache_has(offset, width, reg) {
                return Ok(());
            }
            if width < 16 {
                let mut src = [0u8; 8];
                if let Some(sl) = self.sp_cache_find_reg(offset, width, &mut src) {
                    self.immediate(system, out, b"addi", reg, &src[..sl], 0)?;
                    self.sp_cache_put(offset, width, reg);
                    return Ok(());
                }
            }
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, op)?;
        self.emitter.atom(system, out, reg)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"mem")?;
        self.emitter.atom(system, out, base)?;
        self.emitter.number(system, out, offset)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;
        if base != b"sp" {
            if store {
                self.sp_cache_kill_named();
            } else {
                self.sp_cache_kill_reg(reg);
            }
        } else if store {
            self.sp_cache_kill_range(offset, if width == 0 { 16 } else { width });
            if width >= 4 {
                self.sp_cache_put(offset, width, reg);
            }
        } else {
            self.sp_cache_kill_reg(reg);
            if is_full_load(op) {
                self.sp_cache_put(offset, width, reg);
            }
        }
        Ok(())
    }

    pub(crate) fn label(
        &mut self,
        system: &mut System,
        out: &mut Output,
        name: &[u8],
    ) -> Result<(), Error> {
        self.instruction(system, out, &[b"label", name])
    }

    pub(crate) fn section(
        &mut self,
        system: &mut System,
        out: &mut Output,
        section: u8,
    ) -> Result<(), Error> {
        if self.section == section {
            return Ok(());
        }
        self.section = section;
        let (name, flags): (&[u8], &[u8]) = match section {
            TEXT => (b".text", b"ax"),
            DATA => (b".data", b"aw"),
            RODATA => (b".rodata", b"a"),
            _ => (b".bss", b"aw"),
        };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b".section")?;
        self.emitter.text(system, out, name)?;
        self.emitter.open_map(system, out)?;
        self.emitter.atom(system, out, b":flags")?;
        self.emitter.text(system, out, flags)?;
        if section == BSS {
            self.emitter.atom(system, out, b":type")?;
            self.emitter.text(system, out, b"nobits")?;
        }
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }

    pub(crate) fn size_here(
        &mut self,
        system: &mut System,
        out: &mut Output,
        name: &[u8],
    ) -> Result<(), Error> {
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b".size")?;
        self.emitter.atom(system, out, name)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"-")?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"here")?;
        self.emitter.close(system, out)?;
        self.emitter.atom(system, out, name)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }
}
