// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod bounds;
pub mod capability;
pub mod changed;

pub use crate::capability::cheriot::bounds::Bounds;
pub use crate::capability::cheriot::capability::Capability;
pub use crate::capability::cheriot::changed::Changed;

pub const GRANULE_BYTES: u64 = 8;

const ADDRESS_MASK: u64 = 0xffff_ffff;
const BAND_GAP_EXPONENT: u32 = 14;
const LENGTH_MASK: u64 = 0x1_ffff_ffff;
const MANTISSA_BITS: u32 = 9;
const MANTISSA_MASK: u64 = 0x1ff;
const MAXIMUM_EXPONENT: u32 = 24;
const RESET_TOP: u16 = 0x100;
const STORED_MAXIMUM_EXPONENT: u64 = 0xf;
const WIDE_MANTISSA_MASK: u64 = 0x3ff;

#[derive(Clone, Copy)]
struct Mantissas {
    base: u64,
    top: u64,
    low_mask: u64,
    lost_top: bool,
}

fn bit_of(value: u64, index: u32) -> bool {
    value & (1 << index) != 0
}

fn mantissas(base: u64, top: u64, exponent: u32) -> Mantissas {
    let low_mask = (1u64 << exponent) - 1;
    let lost_top = top & low_mask != 0;
    let mut top_mantissa = (top >> exponent) & WIDE_MANTISSA_MASK;
    if lost_top {
        top_mantissa = top_mantissa.wrapping_add(1) & WIDE_MANTISSA_MASK;
    }
    Mantissas {
        base: (base >> exponent) & WIDE_MANTISSA_MASK,
        top: top_mantissa,
        low_mask,
        lost_top,
    }
}

fn place(set: bool, index: u32) -> u64 {
    u64::from(set) << index
}

fn significant_bits(value: u32) -> u32 {
    32 - value.leading_zeros()
}
