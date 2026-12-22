// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::name::Name;

pub const ROW_OPERANDS: usize = 6;
pub const SAME: usize = 2;
pub const REQUIRES: usize = 2;

#[derive(Clone, Copy)]
pub struct Row {
    pub name: Name,
    pub table: u16,
    pub operands: [u16; ROW_OPERANDS],
    pub operand_count: usize,
    pub matched: u32,
    pub mask: u32,
    pub wide: bool,
    pub alias: bool,
    pub of_table: Name,
    pub of_row: Name,
    pub same: [(u16, u16); SAME],
    pub same_count: usize,
    pub slot: Name,
    pub requires: [Name; REQUIRES],
    pub requires_count: usize,
    pub modified: bool,
    pub usable: bool,
    pub replaced_by: u16,
    pub decodes_as: u16,
}

pub const NONE: u16 = u16::MAX;

impl Row {
    pub const fn new() -> Row {
        Row {
            name: Name::empty(),
            table: 0,
            operands: [0; ROW_OPERANDS],
            operand_count: 0,
            matched: 0,
            mask: 0,
            wide: true,
            alias: false,
            of_table: Name::empty(),
            of_row: Name::empty(),
            same: [(0, 0); SAME],
            same_count: 0,
            slot: Name::empty(),
            requires: [Name::empty(); REQUIRES],
            requires_count: 0,
            modified: false,
            usable: false,
            replaced_by: NONE,
            decodes_as: NONE,
        }
    }

    pub fn matches(&self, word: u32) -> bool {
        word & self.mask == self.matched
    }
}
