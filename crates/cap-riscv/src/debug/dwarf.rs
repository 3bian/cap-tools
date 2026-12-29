// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod line_row;
pub mod line_table;
pub mod source_step;
pub mod step_mode;

use cap_common::system::region;

pub use crate::debug::dwarf::line_row::LineRow;
pub use crate::debug::dwarf::line_table::LineTable;
pub use crate::debug::dwarf::source_step::SourceStep;
pub use crate::debug::dwarf::step_mode::StepMode;

pub const ADDRESSES: usize = 64;
pub const FILE_NAME: usize = 1024;

const END_SEQUENCE: u64 = 2;
const FIRST_NAMES: usize = 4096;
const FIRST_ROWS: usize = 1024 * ROW;
const PIECE: usize = 4096;
const ROW: usize = 24;
const STATEMENT: u64 = 1;

fn contains(values: &[u64], value: u64) -> bool {
    let mut index = 0;
    while index < values.len() {
        if values[index] == value {
            return true;
        }
        index += 1;
    }
    false
}

fn ends_with_path(long: &[u8], short: &[u8]) -> bool {
    if short.len() > long.len() {
        return false;
    }
    let start = long.len() - short.len();
    let mut index = 0;
    while index < short.len() {
        let a = long[start + index];
        let b = short[index];
        if a != b && !(is_separator(a) && is_separator(b)) {
            return false;
        }
        index += 1;
    }
    true
}

fn grow(
    old: u32,
    capacity: usize,
    used: usize,
    needed: usize,
    first: usize,
) -> Option<(u32, usize)> {
    let mut size = if capacity < first {
        first
    } else {
        capacity * 2
    };
    while size < needed {
        size *= 2;
    }
    let new = region::create(size)?;
    if capacity > 0 {
        let mut piece = [0u8; PIECE];
        let mut done = 0;
        while done < used {
            let count = if used - done < PIECE {
                used - done
            } else {
                PIECE
            };
            region::read(old, done, &mut piece[..count]);
            region::write(new, done, &piece[..count]);
            done += count;
        }
        region::free(old);
    }
    Some((new, size))
}

fn is_separator(byte: u8) -> bool {
    byte == b'/' || byte == b'\\'
}
