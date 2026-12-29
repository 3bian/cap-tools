// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::DEFAULT_VLEN;
use super::MAX_VLEN_BYTES;
use super::is_valid_vlen;

#[derive(Clone, Eq, PartialEq)]
pub struct VectorState {
    pub regs: [[u8; MAX_VLEN_BYTES]; 32],
    pub vlen: u32,
}

impl VectorState {
    pub const BLANK: VectorState = VectorState {
        regs: [[0; MAX_VLEN_BYTES]; 32],
        vlen: DEFAULT_VLEN,
    };

    pub fn copy_register(&mut self, dst: usize, src: usize) {
        let vlenb = self.vlen_bytes();
        let dst = dst & 31;
        let src = src & 31;
        let mut i = 0;
        while i < vlenb {
            self.regs[dst][i] = self.regs[src][i];
            i += 1;
        }
    }

    pub fn new(vlen: u32) -> VectorState {
        VectorState {
            regs: [[0; MAX_VLEN_BYTES]; 32],
            vlen: if is_valid_vlen(vlen) {
                vlen
            } else {
                DEFAULT_VLEN
            },
        }
    }

    pub fn read_element(&self, base_reg: usize, sew_bytes: usize, index: usize) -> u64 {
        let vlenb = self.vlen_bytes();
        let byte_offset = index * sew_bytes;
        let reg = (base_reg + byte_offset / vlenb) & 31;
        let offset = byte_offset % vlenb;
        let mut value = 0u64;
        let mut i = 0;
        while i < sew_bytes && offset + i < MAX_VLEN_BYTES {
            value |= u64::from(self.regs[reg][offset + i]) << (8 * i);
            i += 1;
        }
        value
    }

    pub fn read_mask_bit(&self, reg: usize, index: usize) -> bool {
        let byte_index = index / 8;
        let bit_index = index % 8;
        if byte_index >= self.vlen_bytes() {
            return false;
        }
        (self.regs[reg & 31][byte_index] >> bit_index) & 1 != 0
    }

    pub fn vlen_bytes(&self) -> usize {
        (self.vlen / 8) as usize
    }

    pub fn write_element(&mut self, base_reg: usize, sew_bytes: usize, index: usize, value: u64) {
        let vlenb = self.vlen_bytes();
        let byte_offset = index * sew_bytes;
        let reg = (base_reg + byte_offset / vlenb) & 31;
        let offset = byte_offset % vlenb;
        let mut i = 0;
        while i < sew_bytes && offset + i < MAX_VLEN_BYTES {
            self.regs[reg][offset + i] = ((value >> (8 * i)) & 0xff) as u8;
            i += 1;
        }
    }

    pub fn write_mask_bit(&mut self, reg: usize, index: usize, value: bool) {
        let byte_index = index / 8;
        let bit_index = index % 8;
        if byte_index >= self.vlen_bytes() {
            return;
        }
        let mask = 1u8 << bit_index;
        if value {
            self.regs[reg & 31][byte_index] |= mask;
        } else {
            self.regs[reg & 31][byte_index] &= !mask;
        }
    }
}
