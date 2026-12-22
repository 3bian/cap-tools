// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub fn csr(word: u32) -> u16 {
    (word >> 20) as u16
}

pub fn destination(word: u32) -> u32 {
    (word >> 7) & 31
}

pub fn immediate_b(word: u32) -> u64 {
    let signed = (word.cast_signed() >> 31) << 12;
    let value = signed as u32
        | ((word >> 7) & 1) << 11
        | ((word >> 25) & 0x3f) << 5
        | ((word >> 8) & 0xf) << 1;
    i64::from(value.cast_signed()) as u64
}

pub fn immediate_i(word: u32) -> u64 {
    i64::from(word.cast_signed() >> 20) as u64
}

pub fn immediate_j(word: u32) -> u64 {
    let signed = (word.cast_signed() >> 31) << 20;
    let value = signed as u32
        | ((word >> 12) & 0xff) << 12
        | ((word >> 20) & 1) << 11
        | ((word >> 21) & 0x3ff) << 1;
    i64::from(value.cast_signed()) as u64
}

pub fn immediate_s(word: u32) -> u64 {
    let value = ((word.cast_signed() >> 25) << 5) as u32 | ((word >> 7) & 31);
    i64::from(value.cast_signed()) as u64
}

pub fn immediate_u(word: u32) -> u64 {
    i64::from((word & 0xffff_f000).cast_signed()) as u64
}

pub fn shift_amount(word: u32) -> u32 {
    (word >> 20) & 63
}

pub fn source1(word: u32) -> u32 {
    (word >> 15) & 31
}

pub fn source2(word: u32) -> u32 {
    (word >> 20) & 31
}

pub fn source3(word: u32) -> u32 {
    word >> 27
}

pub fn unsigned_immediate5(word: u32) -> u64 {
    u64::from((word >> 15) & 31)
}
