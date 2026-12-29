// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod v_type_config;
pub mod vector_state;

pub use crate::machine::vector::v_type_config::VTypeConfig;
pub use crate::machine::vector::vector_state::VectorState;

pub const DEFAULT_VLEN: u32 = 128;
pub const MAX_VLEN_BYTES: usize = 64;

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
