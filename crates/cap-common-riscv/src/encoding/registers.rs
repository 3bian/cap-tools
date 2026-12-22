// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::decimal;
use cap_common::text::words::index_of;

use crate::tables::operand::Class;

pub const ZERO: u8 = 0;
pub const RA: u8 = 1;
pub const SP: u8 = 2;
pub const GP: u8 = 3;
pub const TP: u8 = 4;
pub const T0: u8 = 5;
pub const T1: u8 = 6;
pub const A0: u8 = 10;
pub const T3: u8 = 28;

pub const CALLEE_SAVED: [u8; 11] = [9, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27];

pub const FLOAT_CALLEE_SAVED: [u8; 12] = [8, 9, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27];

const INTEGER: [&[u8]; 32] = [
    b"zero", b"ra", b"sp", b"gp", b"tp", b"t0", b"t1", b"t2", b"s0", b"s1", b"a0", b"a1", b"a2",
    b"a3", b"a4", b"a5", b"a6", b"a7", b"s2", b"s3", b"s4", b"s5", b"s6", b"s7", b"s8", b"s9",
    b"s10", b"s11", b"t3", b"t4", b"t5", b"t6",
];

const FLOAT: [&[u8]; 32] = [
    b"ft0", b"ft1", b"ft2", b"ft3", b"ft4", b"ft5", b"ft6", b"ft7", b"fs0", b"fs1", b"fa0", b"fa1",
    b"fa2", b"fa3", b"fa4", b"fa5", b"fa6", b"fa7", b"fs2", b"fs3", b"fs4", b"fs5", b"fs6", b"fs7",
    b"fs8", b"fs9", b"fs10", b"fs11", b"ft8", b"ft9", b"ft10", b"ft11",
];

fn numbered(name: &[u8], prefix: u8) -> Option<u8> {
    if name.len() < 2 || name.len() > 3 || name[0] != prefix {
        return None;
    }
    let mut v: u32 = 0;
    let mut i = 1;
    while i < name.len() {
        let c = name[i];
        if !c.is_ascii_digit() || (i == 1 && c == b'0' && name.len() > 2) {
            return None;
        }
        v = v * 10 + (c - b'0') as u32;
        i += 1;
    }
    if v < 32 { Some(v as u8) } else { None }
}

fn listed(name: &[u8], list: &[&[u8]; 32]) -> Option<u8> {
    if let Some(i) = index_of(name, list) {
        return Some(i as u8);
    }
    None
}

pub fn integer(name: &[u8]) -> Option<u8> {
    if name == b"fp" {
        return Some(8);
    }
    match numbered(name, b'x') {
        Some(n) => Some(n),
        None => listed(name, &INTEGER),
    }
}

pub fn float(name: &[u8]) -> Option<u8> {
    match numbered(name, b'f') {
        Some(n) => Some(n),
        None => listed(name, &FLOAT),
    }
}

pub fn vector(name: &[u8]) -> Option<u8> {
    numbered(name, b'v')
}

pub fn capability(name: &[u8]) -> Option<u8> {
    if let Some(n) = numbered(name, b'c') {
        return Some(n);
    }
    if name == b"cnull" {
        return Some(0);
    }
    if name.len() > 1 && name[0] == b'c' {
        let rest = &name[1..];
        if rest == b"fp" {
            return Some(8);
        }
        if let Some(n) = listed(rest, &INTEGER) {
            return Some(n);
        }
    }
    integer(name)
}

pub fn integer_name(n: u8) -> &'static [u8] {
    INTEGER[(n & 31) as usize]
}

pub fn float_name(n: u8) -> &'static [u8] {
    FLOAT[(n & 31) as usize]
}

pub fn callee_saved_index(name: &[u8]) -> Option<usize> {
    let n = integer(name)?;
    let mut i = 0;
    while i < CALLEE_SAVED.len() {
        if CALLEE_SAVED[i] == n {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub fn float_callee_saved_index(name: &[u8]) -> Option<usize> {
    let n = float(name)?;
    let mut i = 0;
    while i < FLOAT_CALLEE_SAVED.len() {
        if FLOAT_CALLEE_SAVED[i] == n {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub fn find(class: Class, name: &[u8]) -> Option<u8> {
    match class {
        Class::Integer => integer(name),
        Class::Float => float(name),
        Class::Vector => vector(name),
        Class::Capability => capability(name),
        _ => None,
    }
}

pub fn name(class: Class, n: u8, out: &mut [u8; 8]) -> usize {
    let n = (n & 31) as usize;
    let text: &[u8] = match class {
        Class::Float => FLOAT[n],
        Class::Vector => {
            out[0] = b'v';
            return 1 + decimal(n as u64, &mut out[1..]);
        }
        Class::Capability => {
            if n == 0 {
                b"cnull"
            } else {
                out[0] = b'c';
                let t = INTEGER[n];
                out[1..1 + t.len()].copy_from_slice(t);
                return 1 + t.len();
            }
        }
        _ => INTEGER[n],
    };
    out[..text.len()].copy_from_slice(text);
    text.len()
}
