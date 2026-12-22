// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const MOST: usize = 10;

pub fn write_unsigned(value: u64, out: &mut [u8; MOST]) -> usize {
    let mut v = value;
    let mut n = 0;
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out[n] = b;
            return n + 1;
        }
        out[n] = b | 0x80;
        n += 1;
    }
}

pub fn write_signed(value: i64, out: &mut [u8; MOST]) -> usize {
    let mut v = value;
    let mut n = 0;
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if (v == 0 && b & 0x40 == 0) || (v == -1 && b & 0x40 != 0) {
            out[n] = b;
            return n + 1;
        }
        out[n] = b | 0x80;
        n += 1;
    }
}

pub fn read_unsigned(value: &mut u64, shift: &mut u32, byte: u8) -> bool {
    if *shift < 64 {
        *value |= ((byte & 0x7f) as u64).wrapping_shl(*shift);
    }
    *shift += 7;
    byte & 0x80 == 0
}

pub fn read_signed(value: &mut i64, shift: &mut u32, byte: u8) -> bool {
    if *shift < 64 {
        *value |= ((byte & 0x7f) as i64).wrapping_shl(*shift);
    }
    *shift += 7;
    if byte & 0x80 != 0 {
        return false;
    }
    if *shift < 64 && byte & 0x40 != 0 {
        *value |= (-1i64).wrapping_shl(*shift);
    }
    true
}
