// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const MAX_VLEN_BYTES: usize = 64;
pub const DEFAULT_VLEN: u32 = 128;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct VTypeConfig {
    pub sew_bytes: usize,
    pub sew_bits: u32,
    pub vlmax: u64,
    pub tail_agnostic: bool,
    pub mask_agnostic: bool,
    pub emul_regs: usize,
}

pub fn decode_vtype(vtype: u64, vlen: u32, xlen_bits: u32) -> Option<VTypeConfig> {
    let vill_bit = 1u64 << (xlen_bits - 1);
    if vtype & vill_bit != 0 {
        return None;
    }
    if (vtype & !vill_bit) >> 8 != 0 {
        return None;
    }
    let vlmul = vtype & 7;
    let vsew = (vtype >> 3) & 7;
    let tail_agnostic = (vtype >> 6) & 1 != 0;
    let mask_agnostic = (vtype >> 7) & 1 != 0;
    let sew_bits: u32 = match vsew {
        0 => 8,
        1 => 16,
        2 => 32,
        3 => 64,
        _ => return None,
    };
    let sew_bytes = (sew_bits / 8) as usize;
    let (vlmax, emul_regs) = match vlmul {
        0 => (u64::from(vlen / sew_bits), 1),
        1 => (u64::from((vlen * 2) / sew_bits), 2),
        2 => (u64::from((vlen * 4) / sew_bits), 4),
        3 => (u64::from((vlen * 8) / sew_bits), 8),
        5 => {
            if vlen < sew_bits * 8 {
                return None;
            }
            (u64::from(vlen / (sew_bits * 8)), 1)
        }
        6 => {
            if vlen < sew_bits * 4 {
                return None;
            }
            (u64::from(vlen / (sew_bits * 4)), 1)
        }
        7 => {
            if vlen < sew_bits * 2 {
                return None;
            }
            (u64::from(vlen / (sew_bits * 2)), 1)
        }
        _ => return None,
    };
    if vlmax == 0 {
        return None;
    }
    Some(VTypeConfig {
        sew_bytes,
        sew_bits,
        vlmax,
        tail_agnostic,
        mask_agnostic,
        emul_regs,
    })
}

pub fn is_valid_vlen(vlen: u32) -> bool {
    vlen == 128 || vlen == 256 || vlen == 512
}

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

    pub fn vlen_bytes(&self) -> usize {
        (self.vlen / 8) as usize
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

    pub fn read_mask_bit(&self, reg: usize, index: usize) -> bool {
        let byte_index = index / 8;
        let bit_index = index % 8;
        if byte_index >= self.vlen_bytes() {
            return false;
        }
        (self.regs[reg & 31][byte_index] >> bit_index) & 1 != 0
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
}
