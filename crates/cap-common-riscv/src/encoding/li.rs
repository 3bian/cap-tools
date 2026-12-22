// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::pack::lo12;

pub const ADDI_ZERO: u8 = 0;
pub const LUI: u8 = 1;
pub const ADDI: u8 = 2;
pub const ADDIW: u8 = 3;
pub const SLLI: u8 = 4;

pub const MOST: usize = 8;

pub fn mnemonic(op: u8) -> &'static [u8] {
    match op {
        ADDI_ZERO | ADDI => b"addi",
        LUI => b"lui",
        ADDIW => b"addiw",
        _ => b"slli",
    }
}

pub fn li_steps(value: i64, xlen: u32, out: &mut [(u8, i64); MOST]) -> usize {
    let wide = xlen == 64;
    let v = if wide { value } else { value as i32 as i64 };
    steps(v, wide, out, 0)
}

fn push(out: &mut [(u8, i64); MOST], n: usize, op: u8, imm: i64) -> usize {
    if n < MOST {
        out[n] = (op, imm);
        n + 1
    } else {
        n
    }
}

fn steps(v: i64, wide: bool, out: &mut [(u8, i64); MOST], n: usize) -> usize {
    if v >= -2048 && v < 2048 {
        return push(out, n, ADDI_ZERO, v);
    }
    let lo = lo12(v as u64);
    if !wide || v == v as i32 as i64 {
        let hi = (v.wrapping_sub(lo) >> 12) & 0xf_ffff;
        let n = push(out, n, LUI, hi);
        if lo == 0 {
            return n;
        }
        return push(out, n, if wide { ADDIW } else { ADDI }, lo);
    }
    let mut hi = v.wrapping_sub(lo) >> 12;
    let mut shift = 12i64;
    while hi & 1 == 0 && hi != 0 {
        hi >>= 1;
        shift += 1;
    }
    let n = steps(hi, wide, out, n);
    let n = push(out, n, SLLI, shift);
    if lo == 0 {
        return n;
    }
    push(out, n, ADDI, lo)
}
