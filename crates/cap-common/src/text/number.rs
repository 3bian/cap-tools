// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub fn decimal(value: u64, out: &mut [u8]) -> usize {
    decimal_wide(value as u128, out)
}

pub fn decimal_wide(value: u128, out: &mut [u8]) -> usize {
    let mut digits = [0u8; 39];
    let mut d = 0;
    let mut v = value;
    loop {
        digits[d] = b'0' + (v % 10) as u8;
        d += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    if d > out.len() {
        return 0;
    }
    let mut i = 0;
    while i < d {
        out[i] = digits[d - 1 - i];
        i += 1;
    }
    d
}

pub fn signed(value: i64, out: &mut [u8]) -> usize {
    signed_wide(value as i128, out)
}

pub fn signed_wide(value: i128, out: &mut [u8]) -> usize {
    if value >= 0 {
        return decimal_wide(value as u128, out);
    }
    if out.is_empty() {
        return 0;
    }
    out[0] = b'-';
    let n = decimal_wide(value.unsigned_abs(), &mut out[1..]);
    if n == 0 { 0 } else { n + 1 }
}

pub fn hex(value: u64, prefix: &[u8], out: &mut [u8]) -> usize {
    let mut digits = 1;
    while digits < 16 && (value >> (4 * digits)) != 0 {
        digits += 1;
    }
    let n = prefix.len() + digits;
    if n > out.len() {
        return 0;
    }
    out[..prefix.len()].copy_from_slice(prefix);
    let mut i = 0;
    while i < digits {
        let d = ((value >> (4 * (digits - 1 - i))) & 0xf) as u8;
        out[prefix.len() + i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
        i += 1;
    }
    n
}

pub fn parse_decimal(text: &[u8], most: u64) -> Option<u64> {
    if text.is_empty() {
        return None;
    }
    let mut n = 0u64;
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if !c.is_ascii_digit() {
            return None;
        }
        n = n.checked_mul(10)?.checked_add((c - b'0') as u64)?;
        if n > most {
            return None;
        }
        i += 1;
    }
    Some(n)
}

pub fn align_up(value: u64, align: u64) -> u64 {
    if align <= 1 {
        value
    } else {
        value.div_ceil(align) * align
    }
}
