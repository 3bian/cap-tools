// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod bounds;
pub mod capability;
pub mod changed;
pub mod decoded;
pub mod permissions;
pub mod pointer_mode;
pub mod unpacked;

pub use crate::capability::y::bounds::Bounds;
pub use crate::capability::y::capability::Capability;
pub use crate::capability::y::changed::Changed;
pub use crate::capability::y::decoded::Decoded;
pub use crate::capability::y::permissions::Permissions;
pub use crate::capability::y::pointer_mode::PointerMode;
pub use crate::capability::y::unpacked::Unpacked;

pub const GRANULE_BYTES: u64 = 16;
pub const POINTER_MODE_BIT: u64 = 1 << 44;

const ADDRESS_LIMIT: u128 = 1 << 64;
const BOTTOM_MASK: u64 = 0x3fff;
const EXPONENT_BITS: u32 = 3;
const LENGTH_MASK: u128 = (1 << 65) - 1;
const MANTISSA_BITS: u32 = 14;
const MAXIMUM_EXPONENT: i32 = 52;
const MINIMUM_EXPONENT: i32 = MAXIMUM_EXPONENT - 63;
const PERMISSION_RESERVED: u64 = 0x00f8_fc00;
const ROOT_METADATA: u64 = 0xf01f_f800_0000_0000;
const ROOT_PERMISSIONS: u64 = 0x1ff;
const SHORT_MANTISSA_MASK: u64 = 0x7ff;

#[derive(Clone, Copy, Eq, PartialEq)]
struct Fields {
    bottom: u64,
    exponent: i32,
    internal_exponent: bool,
    top: u64,
}

fn assemble(address_top: i128, correction: i128, mantissa: u64, exponent: u32) -> u128 {
    ((((address_top + correction) as u128) << (exponent + MANTISSA_BITS))
        | (u128::from(mantissa) << exponent))
        & LENGTH_MASK
}

fn bit_of(value: u64, index: u32) -> bool {
    value & (1 << index) != 0
}

fn encode_fields(metadata: u64, fields: Fields) -> u64 {
    let mut top_low = fields.top & 7;
    let mut bottom_low = fields.bottom & 7;
    if fields.internal_exponent {
        let encoded = ((MAXIMUM_EXPONENT - fields.exponent) as u32 as u64) & 0x3f;
        top_low = encoded >> EXPONENT_BITS;
        bottom_low = encoded & 7;
    }
    (metadata & !((1 << 27) - 1))
        | (u64::from(!fields.internal_exponent) << 26)
        | (((fields.top >> EXPONENT_BITS) & 0x1ff) << 17)
        | (top_low << 14)
        | (((fields.bottom >> EXPONENT_BITS) & SHORT_MANTISSA_MASK) << 3)
        | bottom_low
}

fn high(value: u64, representable: u64) -> i128 {
    if value < representable { 1 } else { 0 }
}

fn place(set: bool, index: u32) -> u64 {
    u64::from(set) << index
}
