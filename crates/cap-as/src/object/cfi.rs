// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::arena::{Arena, BytePool};
use cap_common_elf::eh_frame::{
    CFA_NOP, CFA_REMEMBER_STATE, CFA_RESTORE_STATE, encode_advance, encode_def_cfa,
    encode_def_cfa_offset, encode_def_cfa_register, encode_offset, encode_offset_sf,
    encode_register, encode_restore, encode_same_value, encode_undefined, write_cie,
};
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::leb;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section_type::SectionType;
use cap_common_riscv::encoding::registers::{capability, float};
use crate::assembler::{Assembler, Pass};
use crate::fault::Fault;
use crate::object::sections::Recorded;
use crate::syntax::statement::{Kind, NO_SYMBOL, Statement};

const FDE_REC: usize = 40;

pub struct Cfi {
    fdes: Option<Arena>,
    ops: Option<BytePool>,
    active: bool,
    section: usize,
    start: u64,
    last_pc: u64,
    ops_start: usize,
    cfa_offset: i64,
    lsda_sym: u32,
    personality_sym: u32,
}

impl Assembler {
    pub fn cfi_directive(&mut self, s: &Statement) -> Result<(), Fault> {
        if self.stage != Pass::Encode {
            return Ok(());
        }
        let name = s.name();
        if name == b".cfi_startproc" {
            let (section, offset) = self.here()?;
            if !self.cfi.ensure() {
                return Err(Assembler::at(b"R010", &[b"out of memory for CFI"], s));
            }
            self.cfi.active = true;
            self.cfi.section = section;
            self.cfi.start = offset;
            self.cfi.last_pc = offset;
            self.cfi.ops_start = match self.cfi.ops {
                Some(p) => p.used(),
                None => 0,
            };
            self.cfi.cfa_offset = 0;
            self.cfi.lsda_sym = NO_SYMBOL;
            self.cfi.personality_sym = NO_SYMBOL;
            return Ok(());
        }
        if name == b".cfi_endproc" {
            if !self.cfi.active {
                return Ok(());
            }
            let (_, end) = self.here()?;
            let ops_end = match self.cfi.ops {
                Some(p) => p.used(),
                None => 0,
            };
            let mut rec = [0u8; FDE_REC];
            Field::put32(&mut rec, 0, self.cfi.section as u32);
            Field::put64(&mut rec, 4, self.cfi.start);
            Field::put64(&mut rec, 12, end);
            Field::put32(&mut rec, 20, self.cfi.ops_start as u32);
            Field::put32(&mut rec, 24, (ops_end - self.cfi.ops_start) as u32);
            Field::put32(&mut rec, 28, self.cfi.lsda_sym);
            Field::put32(&mut rec, 32, self.cfi.personality_sym);
            if let Some(a) = &mut self.cfi.fdes {
                let _ = a.push(&rec);
            }
            self.cfi.active = false;
            return Ok(());
        }
        if !self.cfi.active {
            return Ok(());
        }
        if name == b".cfi_lsda" {
            if s.count >= 2 && s.operands[1].expr.is_name() {
                self.cfi.lsda_sym = s.operands[1].expr.plus;
            }
            return Ok(());
        }
        if name == b".cfi_personality" {
            if s.count >= 2 && s.operands[1].expr.is_name() {
                self.cfi.personality_sym = s.operands[1].expr.plus;
            }
            return Ok(());
        }
        let (_, here) = self.here()?;
        if here > self.cfi.last_pc {
            let mut adv = [0u8; 8];
            let n = encode_advance(here - self.cfi.last_pc, &mut adv);
            self.cfi.push_ops(&adv[..n]);
            self.cfi.last_pc = here;
        }
        let mut buf = [0u8; 32];
        if name == b".cfi_def_cfa" && s.count >= 2 {
            if let Some(reg) = self.cfi_register(s, 0)
                && let Some(off) = self.constant(&s.operands[1].expr)?
            {
                self.cfi.cfa_offset = off;
                let n = encode_def_cfa(reg, off as u64, &mut buf);
                self.cfi.push_ops(&buf[..n]);
            }
        } else if name == b".cfi_def_cfa_offset" && s.count >= 1 {
            if let Some(off) = self.constant(&s.operands[0].expr)? {
                self.cfi.cfa_offset = off;
                let n = encode_def_cfa_offset(off as u64, &mut buf);
                self.cfi.push_ops(&buf[..n]);
            }
        } else if name == b".cfi_adjust_cfa_offset" && s.count >= 1 {
            if let Some(delta) = self.constant(&s.operands[0].expr)? {
                self.cfi.cfa_offset = self.cfi.cfa_offset.wrapping_add(delta);
                let n = encode_def_cfa_offset(self.cfi.cfa_offset as u64, &mut buf);
                self.cfi.push_ops(&buf[..n]);
            }
        } else if name == b".cfi_def_cfa_register" && s.count >= 1 {
            if let Some(reg) = self.cfi_register(s, 0) {
                let n = encode_def_cfa_register(reg, &mut buf);
                self.cfi.push_ops(&buf[..n]);
            }
        } else if (name == b".cfi_offset" || name == b".cfi_rel_offset") && s.count >= 2 {
            if let Some(reg) = self.cfi_register(s, 0)
                && let Some(raw_off) = self.constant(&s.operands[1].expr)?
            {
                let off = if name == b".cfi_rel_offset" {
                    raw_off.wrapping_sub(self.cfi.cfa_offset)
                } else {
                    raw_off
                };
                let unit = (self.bits() / 8) as i64;
                let step = if unit > 0 { unit } else { 1 };
                let n = if off <= 0 {
                    encode_offset(reg, (-off / step) as u64, &mut buf)
                } else {
                    encode_offset_sf(reg, -(off / step), &mut buf)
                };
                self.cfi.push_ops(&buf[..n]);
            }
        } else if name == b".cfi_restore"
            && s.count >= 1
            && let Some(reg) = self.cfi_register(s, 0)
        {
            let n = encode_restore(reg, &mut buf);
            self.cfi.push_ops(&buf[..n]);
        } else if name == b".cfi_remember_state" {
            self.cfi.push_ops(&[CFA_REMEMBER_STATE]);
        } else if name == b".cfi_restore_state" {
            self.cfi.push_ops(&[CFA_RESTORE_STATE]);
        } else if name == b".cfi_undefined"
            && s.count >= 1
            && let Some(reg) = self.cfi_register(s, 0)
        {
            let n = encode_undefined(reg, &mut buf);
            self.cfi.push_ops(&buf[..n]);
        } else if name == b".cfi_same_value"
            && s.count >= 1
            && let Some(reg) = self.cfi_register(s, 0)
        {
            let n = encode_same_value(reg, &mut buf);
            self.cfi.push_ops(&buf[..n]);
        } else if name == b".cfi_register"
            && s.count >= 2
            && let Some(reg) = self.cfi_register(s, 0)
            && let Some(target) = self.cfi_register(s, 1)
        {
            let n = encode_register(reg, target, &mut buf);
            self.cfi.push_ops(&buf[..n]);
        }
        Ok(())
    }

    fn cfi_register(&mut self, s: &Statement, i: usize) -> Option<u64> {
        if i >= s.count || s.operands[i].kind != Kind::Expr {
            return None;
        }
        let e = s.operands[i].expr;
        if e.is_number() {
            return Some(e.addend as u64);
        }
        if e.is_name() {
            let mut w = [0u8; 32];
            let n = self.text(e.plus, &mut w);
            if let Some(r) = capability(&w[..n]) {
                return Some(r as u64);
            }
            if let Some(f) = float(&w[..n]) {
                return Some(32 + f as u64);
            }
        }
        None
    }

    pub fn emit_eh_frame(&mut self) -> Result<(), Fault> {
        let count = self.cfi.count();
        if count == 0 {
            return Ok(());
        }
        let bits = self.bits();
        let align = if bits == 64 { 8usize } else { 4usize };
        let eh = self.sections.add(
            &mut self.system,
            b".eh_frame",
            Flags::new(Flags::ALLOC),
            SectionType::Progbits,
        )?;
        let mut eh_sec = self.sections.get(&mut self.system, eh)?;
        eh_sec.align = align as u64;
        self.sections.set(&mut self.system, eh, &eh_sec)?;
        let d = self.directory;
        let dn = self.directory_length;
        self.sections.open(&mut self.system, &d[..dn], self.pages)?;
        self.sections.current = Some(eh);

        let mut i = 0;
        while i < count {
            let mut rec = [0u8; FDE_REC];
            if let Some(a) = self.cfi.fdes
                && !a.get(i, &mut rec)
            {
                i += 1;
                continue;
            }
            let section = Field::get32(&rec, 0) as usize;
            let start = Field::get64(&rec, 4);
            let end = Field::get64(&rec, 12);
            let ops_off = Field::get32(&rec, 20) as usize;
            let ops_len = Field::get32(&rec, 24) as usize;
            let lsda_sym = Field::get32(&rec, 28);
            let personality_sym = Field::get32(&rec, 32);

            let has_pers = personality_sym != NO_SYMBOL;
            let has_lsda = lsda_sym != NO_SYMBOL;

            let cie_start = self.sections.get(&mut self.system, eh)?.offset;
            let mut cie_buf = [0u8; 64];
            let mut pers_off = None;
            let cie_len = write_cie(bits, has_pers, has_lsda, &mut pers_off, &mut cie_buf);
            if let Some(po) = pers_off {
                let r = Recorded {
                    offset: cie_start + po as u64,
                    target: personality_sym,
                    section: false,
                    kind: RelocationType::Pcrel32,
                    addend: 0,
                };
                self.sections.relocate(&mut self.system, eh, &r)?;
            }
            self.emit(&cie_buf[..cie_len], cie_len as u64)?;

            let fde_start = self.sections.get(&mut self.system, eh)?.offset;
            let aug_data_len: usize = if has_lsda { 4 } else { 0 };
            let mut aug_hdr = [0u8; leb::MOST];
            let aug_hdr_len = leb::write_unsigned(aug_data_len as u64, &mut aug_hdr);
            let body_unpadded = 4 + 4 + 4 + aug_hdr_len + aug_data_len + ops_len;
            let total_unpadded = 4 + body_unpadded;
            let pad = (align - (total_unpadded % align)) % align;
            let fde_len = (body_unpadded + pad) as u32;

            let mut hdr = [0u8; 16];
            Field::put32(&mut hdr, 0, fde_len);
            Field::put32(&mut hdr, 4, (fde_start + 4 - cie_start) as u32);
            Field::put32(&mut hdr, 8, 0);
            Field::put32(&mut hdr, 12, end.saturating_sub(start) as u32);
            let pc_rel = Recorded {
                offset: fde_start + 8,
                target: section as u32,
                section: true,
                kind: RelocationType::Pcrel32,
                addend: start as i64,
            };
            self.sections.relocate(&mut self.system, eh, &pc_rel)?;
            self.emit(&hdr, 16)?;

            self.emit(&aug_hdr[..aug_hdr_len], aug_hdr_len as u64)?;
            if has_lsda {
                let lsda_off = self.sections.get(&mut self.system, eh)?.offset;
                let lsda_rel = Recorded {
                    offset: lsda_off,
                    target: lsda_sym,
                    section: false,
                    kind: RelocationType::Pcrel32,
                    addend: 0,
                };
                self.sections.relocate(&mut self.system, eh, &lsda_rel)?;
                self.emit(&[0u8; 4], 4)?;
            }

            let mut copied = 0usize;
            let mut chunk = [0u8; 256];
            while copied < ops_len {
                let take = (ops_len - copied).min(chunk.len());
                let got = match self.cfi.ops {
                    Some(p) => p.read(ops_off + copied, take, &mut chunk),
                    None => 0,
                };
                if got == 0 {
                    break;
                }
                self.emit(&chunk[..got], got as u64)?;
                copied += got;
            }
            if pad > 0 {
                let nops = [CFA_NOP; 8];
                self.emit(&nops[..pad], pad as u64)?;
            }
            i += 1;
        }
        self.sections.end(&mut self.system)?;
        Ok(())
    }
}

impl Cfi {
    pub fn count(&self) -> usize {
        match self.fdes {
            Some(a) => a.length(),
            None => 0,
        }
    }

    fn ensure(&mut self) -> bool {
        if self.fdes.is_none() {
            self.fdes = Arena::new(FDE_REC, 16);
        }
        if self.ops.is_none() {
            self.ops = BytePool::new(4096);
        }
        self.fdes.is_some() && self.ops.is_some()
    }

    pub fn finish(&mut self) {
        if let Some(mut a) = self.fdes {
            a.free();
            self.fdes = None;
        }
        if let Some(mut p) = self.ops {
            p.free();
            self.ops = None;
        }
    }

    pub fn new() -> Cfi {
        Cfi {
            fdes: None,
            ops: None,
            active: false,
            section: 0,
            start: 0,
            last_pc: 0,
            ops_start: 0,
            cfa_offset: 0,
            lsda_sym: NO_SYMBOL,
            personality_sym: NO_SYMBOL,
        }
    }

    fn push_ops(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if let Some(p) = &mut self.ops {
            let _ = p.append(bytes);
        }
    }

    pub fn restart(&mut self) {
        if let Some(a) = &mut self.fdes {
            a.clear();
        }
        if let Some(p) = &mut self.ops {
            p.clear();
        }
        self.active = false;
        self.cfa_offset = 0;
        self.lsda_sym = NO_SYMBOL;
        self.personality_sym = NO_SYMBOL;
    }
}
