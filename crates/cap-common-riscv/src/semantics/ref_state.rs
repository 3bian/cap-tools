// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::capability::cheriot::Capability as CheriotCap;
use crate::capability::y::Capability as YCap;

use super::MEM_WINDOW;
use super::StepTrap;
use super::normalize_xlen;

#[derive(Clone, Copy)]
pub struct RefState {
    pub x: [u64; 32],
    pub pc: u64,
    pub xlen: u8,
    pub y_caps: [YCap; 32],
    pub ch_caps: [CheriotCap; 32],
    pub y_pcc: YCap,
    pub ch_pcc: CheriotCap,
    pub ch_scrs: [CheriotCap; 4],
    pub mem_base: u64,
    pub mem: [u8; MEM_WINDOW],
    pub mem_tags_y: [bool; MEM_WINDOW / 16],
    pub mem_tags_ch: [bool; MEM_WINDOW / 8],
    pub reservation: Option<u64>,
    pub mie: bool,
    pub zyhybrid: bool,
}

impl RefState {
    pub fn new_cheriot(pc: u64, mem_base: u64) -> RefState {
        let mut state = RefState::new_rv64(pc & 0xffff_ffff, mem_base & 0xffff_ffff);
        state.xlen = 32;
        state
    }

    pub fn new_rv64(pc: u64, mem_base: u64) -> RefState {
        let mut y_pcc = YCap::root();
        y_pcc.address = pc;
        let mut ch_pcc = CheriotCap::executable_root();
        ch_pcc.address = pc as u32;
        RefState {
            x: [0; 32],
            pc,
            xlen: 64,
            y_caps: [YCap::null(); 32],
            ch_caps: [CheriotCap::null(); 32],
            y_pcc,
            ch_pcc,
            ch_scrs: [CheriotCap::null(); 4],
            mem_base,
            mem: [0; MEM_WINDOW],
            mem_tags_y: [false; MEM_WINDOW / 16],
            mem_tags_ch: [false; MEM_WINDOW / 8],
            reservation: None,
            mie: false,
            zyhybrid: false,
        }
    }

    pub fn new_rvy(pc: u64, mem_base: u64) -> RefState {
        RefState::new_rv64(pc, mem_base)
    }

    pub fn read_mem_cheriot(&self, addr: u64) -> Result<CheriotCap, StepTrap> {
        if addr & 7 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 8)?;
        let bits = self.read_mem_u64(addr)?;
        let tag = self.mem_tags_ch[off / 8];
        Ok(CheriotCap::decode(tag, bits))
    }

    pub fn read_mem_u16(&self, addr: u64) -> Result<u16, StepTrap> {
        let off = self.mem_offset(addr, 2)?;
        Ok(u16::from_le_bytes([self.mem[off], self.mem[off + 1]]))
    }

    pub fn read_mem_u32(&self, addr: u64) -> Result<u32, StepTrap> {
        let off = self.mem_offset(addr, 4)?;
        Ok(u32::from_le_bytes([
            self.mem[off],
            self.mem[off + 1],
            self.mem[off + 2],
            self.mem[off + 3],
        ]))
    }

    pub fn read_mem_u64(&self, addr: u64) -> Result<u64, StepTrap> {
        let off = self.mem_offset(addr, 8)?;
        Ok(u64::from_le_bytes([
            self.mem[off],
            self.mem[off + 1],
            self.mem[off + 2],
            self.mem[off + 3],
            self.mem[off + 4],
            self.mem[off + 5],
            self.mem[off + 6],
            self.mem[off + 7],
        ]))
    }

    pub fn read_mem_u8(&self, addr: u64) -> Result<u8, StepTrap> {
        let off = self.mem_offset(addr, 1)?;
        Ok(self.mem[off])
    }

    pub fn read_mem_y(&self, addr: u64) -> Result<YCap, StepTrap> {
        if addr & 15 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 16)?;
        let low = self.read_mem_u64(addr)?;
        let high = self.read_mem_u64(addr + 8)?;
        let tag = self.mem_tags_y[off / 16];
        Ok(YCap::from_parts(tag, high, low))
    }

    pub fn write_mem_cheriot(&mut self, addr: u64, cap: CheriotCap) -> Result<(), StepTrap> {
        if addr & 7 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 8)?;
        let bytes = cap.encode().to_le_bytes();
        let mut i = 0;
        while i < 8 {
            self.mem[off + i] = bytes[i];
            i += 1;
        }
        self.mem_tags_ch[off / 8] = cap.tag;
        self.mem_tags_y[off / 16] = false;
        Ok(())
    }

    pub fn write_mem_u16(&mut self, addr: u64, val: u16) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 2)?;
        let bytes = val.to_le_bytes();
        self.mem[off] = bytes[0];
        self.mem[off + 1] = bytes[1];
        self.clear_tags_for_range(off, 2);
        Ok(())
    }

    pub fn write_mem_u32(&mut self, addr: u64, val: u32) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 4)?;
        let bytes = val.to_le_bytes();
        let mut i = 0;
        while i < 4 {
            self.mem[off + i] = bytes[i];
            i += 1;
        }
        self.clear_tags_for_range(off, 4);
        Ok(())
    }

    pub fn write_mem_u64(&mut self, addr: u64, val: u64) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 8)?;
        let bytes = val.to_le_bytes();
        let mut i = 0;
        while i < 8 {
            self.mem[off + i] = bytes[i];
            i += 1;
        }
        self.clear_tags_for_range(off, 8);
        Ok(())
    }

    pub fn write_mem_u8(&mut self, addr: u64, val: u8) -> Result<(), StepTrap> {
        let off = self.mem_offset(addr, 1)?;
        self.mem[off] = val;
        self.clear_tags_for_range(off, 1);
        Ok(())
    }

    pub fn write_mem_y(&mut self, addr: u64, cap: YCap) -> Result<(), StepTrap> {
        if addr & 15 != 0 {
            return Err(StepTrap::Misaligned(addr));
        }
        let off = self.mem_offset(addr, 16)?;
        let lo = cap.address.to_le_bytes();
        let hi = cap.metadata.to_le_bytes();
        let mut i = 0;
        while i < 8 {
            self.mem[off + i] = lo[i];
            self.mem[off + 8 + i] = hi[i];
            i += 1;
        }
        self.mem_tags_y[off / 16] = cap.tag;
        self.mem_tags_ch[off / 8] = false;
        self.mem_tags_ch[off / 8 + 1] = false;
        Ok(())
    }

    pub(super) fn clear_tags_for_range(&mut self, off: usize, width: usize) {
        let end = off + width;
        let mut p = off;
        while p < end {
            self.mem_tags_y[p / 16] = false;
            self.mem_tags_ch[p / 8] = false;
            p += 1;
        }
    }

    pub(super) fn current_ch_pcc(&self) -> CheriotCap {
        let mut pcc = self.ch_pcc;
        pcc.address = self.pc as u32;
        pcc
    }

    pub(super) fn current_y_pcc(&self) -> YCap {
        if self.y_pcc.address == self.pc {
            self.y_pcc
        } else {
            self.y_pcc.set_address_checked(self.pc, false)
        }
    }

    pub(super) fn mem_offset(&self, addr: u64, width: usize) -> Result<usize, StepTrap> {
        if addr < self.mem_base {
            return Err(StepTrap::MemoryFault(addr));
        }
        let off = addr - self.mem_base;
        if off > MEM_WINDOW as u64 || (off as usize) + width > MEM_WINDOW {
            return Err(StepTrap::MemoryFault(addr));
        }
        Ok(off as usize)
    }

    pub(super) fn read_ch_reg(&self, reg: usize) -> CheriotCap {
        let idx = reg & 31;
        if idx == 0 {
            CheriotCap::null()
        } else {
            self.ch_caps[idx]
        }
    }

    pub(super) fn read_x(&self, reg: usize) -> u64 {
        let idx = reg & 31;
        if idx == 0 {
            0
        } else {
            normalize_xlen(self.x[idx], self.xlen)
        }
    }

    pub(super) fn read_y_reg(&self, reg: usize) -> YCap {
        let idx = reg & 31;
        if idx == 0 {
            YCap::null()
        } else {
            self.y_caps[idx]
        }
    }

    pub(super) fn write_ch_reg(&mut self, reg: usize, cap: CheriotCap) {
        let idx = reg & 31;
        if idx == 0 {
            return;
        }
        self.ch_caps[idx] = cap;
        self.x[idx] = u64::from(cap.address);
    }

    pub(super) fn write_x(&mut self, reg: usize, val: u64) {
        let idx = reg & 31;
        if idx == 0 {
            return;
        }
        let v = normalize_xlen(val, self.xlen);
        self.x[idx] = v;
        self.y_caps[idx] = YCap::from_parts(false, 0, v);
        self.ch_caps[idx] = CheriotCap::from_parts(false, 0, v);
    }

    pub(super) fn write_y_reg(&mut self, reg: usize, cap: YCap) {
        let idx = reg & 31;
        if idx == 0 {
            return;
        }
        self.y_caps[idx] = cap;
        self.x[idx] = cap.address;
    }
}
