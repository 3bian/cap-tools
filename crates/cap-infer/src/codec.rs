// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::text::{NAME, Name, SHORT_NAME, ShortName};
use cap_common::text::field::Field;

pub fn put_i64(b: &mut [u8], at: usize, v: i64) {
    Field::put64(b, at, v as u64);
}

pub fn take_i64(b: &[u8], at: usize) -> i64 {
    Field::get64(b, at) as i64
}

pub const NAME_WIDTH: usize = NAME + 2;
pub const SHORT_NAME_WIDTH: usize = SHORT_NAME + 2;

pub fn put_name(b: &mut [u8], at: usize, n: &Name) {
    b[at] = n.length as u8;
    b[at + 1] = (n.length >> 8) as u8;
    b[at + 2..at + 2 + NAME].copy_from_slice(&n.bytes);
}

pub fn take_name(b: &[u8], at: usize) -> Name {
    let mut n = Name::new();
    n.length = b[at] as usize | (b[at + 1] as usize) << 8;
    n.bytes.copy_from_slice(&b[at + 2..at + 2 + NAME]);
    n
}

pub fn put_short(b: &mut [u8], at: usize, n: &ShortName) {
    b[at] = n.length as u8;
    b[at + 1] = (n.length >> 8) as u8;
    b[at + 2..at + 2 + SHORT_NAME].copy_from_slice(&n.bytes);
}

pub fn take_short(b: &[u8], at: usize) -> ShortName {
    let mut n = ShortName::new();
    n.length = b[at] as usize | (b[at + 1] as usize) << 8;
    n.bytes.copy_from_slice(&b[at + 2..at + 2 + SHORT_NAME]);
    n
}

pub const POSITION_WIDTH: usize = 16;

pub fn put_position(b: &mut [u8], at: usize, p: cap_common::lisp::position::Position) {
    Field::put64(b, at, p.offset);
    Field::put32(b, at + 8, p.line);
    Field::put32(b, at + 12, p.column);
}

pub fn take_position(b: &[u8], at: usize) -> cap_common::lisp::position::Position {
    cap_common::lisp::position::Position {
        offset: Field::get64(b, at),
        line: Field::get32(b, at + 8),
        column: Field::get32(b, at + 12),
    }
}
