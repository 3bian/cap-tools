// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::Xlen;

pub fn carryless_multiply_high(a: u64, b: u64, xlen: Xlen) -> u64 {
    (carryless_product(xlen.unsigned(a), xlen.unsigned(b)) >> xlen.bits()) as u64
}

pub fn carryless_multiply_low(a: u64, b: u64, xlen: Xlen) -> u64 {
    carryless_product(xlen.unsigned(a), xlen.unsigned(b)) as u64
}

pub fn carryless_multiply_reversed(a: u64, b: u64, xlen: Xlen) -> u64 {
    (carryless_product(xlen.unsigned(a), xlen.unsigned(b)) >> (xlen.bits() - 1)) as u64
}

pub fn count_leading_zeros(a: u64, xlen: Xlen) -> u64 {
    match xlen {
        Xlen::Rv32 => u64::from((a as u32).leading_zeros()),
        Xlen::Rv64 => u64::from(a.leading_zeros()),
    }
}

pub fn count_trailing_zeros(a: u64, xlen: Xlen) -> u64 {
    match xlen {
        Xlen::Rv32 => u64::from((a as u32).trailing_zeros()),
        Xlen::Rv64 => u64::from(a.trailing_zeros()),
    }
}

pub fn divide_signed(a: u64, b: u64) -> u64 {
    if b == 0 {
        return u64::MAX;
    }
    a.cast_signed().wrapping_div(b.cast_signed()) as u64
}

pub fn divide_unsigned(a: u64, b: u64) -> u64 {
    if b == 0 {
        return u64::MAX;
    }
    a / b
}

pub fn multiply_high_signed(a: u64, b: u64, xlen: Xlen) -> u64 {
    ((i128::from(a.cast_signed()) * i128::from(b.cast_signed())) >> xlen.bits()) as u64
}

pub fn multiply_high_signed_unsigned(a: u64, b: u64, xlen: Xlen) -> u64 {
    ((i128::from(a.cast_signed()) * i128::from(xlen.unsigned(b))) >> xlen.bits()) as u64
}

pub fn multiply_high_unsigned(a: u64, b: u64, xlen: Xlen) -> u64 {
    ((u128::from(xlen.unsigned(a)) * u128::from(xlen.unsigned(b))) >> xlen.bits()) as u64
}

pub fn or_combine_bytes(a: u64) -> u64 {
    let mut result = 0;
    let mut byte = 0;
    while byte < 8 {
        if (a >> (8 * byte)) & 0xff != 0 {
            result |= 0xff << (8 * byte);
        }
        byte += 1;
    }
    result
}

pub fn remainder_signed(a: u64, b: u64) -> u64 {
    if b == 0 {
        return a;
    }
    a.cast_signed().wrapping_rem(b.cast_signed()) as u64
}

pub fn remainder_unsigned(a: u64, b: u64) -> u64 {
    if b == 0 {
        return a;
    }
    a % b
}

pub fn reverse_bytes(a: u64, xlen: Xlen) -> u64 {
    match xlen {
        Xlen::Rv32 => u64::from((a as u32).swap_bytes()),
        Xlen::Rv64 => a.swap_bytes(),
    }
}

pub fn rotate_left(a: u64, amount: u64, xlen: Xlen) -> u64 {
    let amount = (amount & xlen.shift_mask()) as u32;
    match xlen {
        Xlen::Rv32 => u64::from((a as u32).rotate_left(amount)),
        Xlen::Rv64 => a.rotate_left(amount),
    }
}

pub fn rotate_right(a: u64, amount: u64, xlen: Xlen) -> u64 {
    let amount = (amount & xlen.shift_mask()) as u32;
    match xlen {
        Xlen::Rv32 => u64::from((a as u32).rotate_right(amount)),
        Xlen::Rv64 => a.rotate_right(amount),
    }
}

pub fn sign_extend(value: u64, bits: u32) -> u64 {
    let shift = 64 - bits;
    ((value << shift).cast_signed() >> shift) as u64
}

pub fn sign_extend_word(value: u32) -> u64 {
    i64::from(value.cast_signed()) as u64
}

fn carryless_product(a: u64, b: u64) -> u128 {
    let mut product = 0u128;
    let mut bit = 0;
    while bit < 64 {
        if (b >> bit) & 1 == 1 {
            product ^= u128::from(a) << bit;
        }
        bit += 1;
    }
    product
}
