// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::compress;
use cap_common_riscv::tables::set::ROWS;
use cap_common_riscv::tables::set::Set;

use crate::error::Error;
use crate::error::Phrase;
use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::instructions::Operation;
use crate::isa::instructions::y;
use crate::isa::instructions::y::CapabilityRows;

use super::CACHE_SIZE;
use super::Cached;
use super::EXPANSIONS;
use super::Expansion;
use super::NAME;
use super::NO_CACHED;
use super::NO_EXPANSION;
use super::operation;
use super::tables;
use super::without_y;

pub struct InstructionDecoder {
    pub(super) cache: [Cached; CACHE_SIZE],
    pub(super) capability_expansions: [Expansion; EXPANSIONS],
    pub(super) expansions: [Expansion; EXPANSIONS],
    pub(super) compressed: bool,
    pub(super) full: Set,
    pub(super) operations: [Option<Operation>; ROWS],
    pub(super) plain: Set,
    pub(super) has_plain: bool,
    pub(super) y: bool,
    pub(super) capability_rows: CapabilityRows,
}

impl InstructionDecoder {
    pub const BLANK: InstructionDecoder = InstructionDecoder {
        cache: [NO_CACHED; CACHE_SIZE],
        capability_expansions: [NO_EXPANSION; EXPANSIONS],
        expansions: [NO_EXPANSION; EXPANSIONS],
        compressed: false,
        full: Set::new(),
        operations: [None; ROWS],
        plain: Set::new(),
        has_plain: false,
        y: false,
        capability_rows: CapabilityRows::NONE,
    };

    pub fn clear(&mut self) {
        let mut index = 0;
        while index < CACHE_SIZE {
            self.cache[index] = NO_CACHED;
            index += 1;
        }
        index = 0;
        while index < EXPANSIONS {
            self.capability_expansions[index] = NO_EXPANSION;
            self.expansions[index] = NO_EXPANSION;
            index += 1;
        }
    }

    pub fn decode(&mut self, word: u32) -> Option<Operation> {
        let slot = (word.wrapping_mul(0x9e37_79b9) >> 16) as usize % CACHE_SIZE;
        let cached = self.cache[slot];
        if cached.valid && cached.word == word {
            return cached.operation;
        }
        let operation = match self.full.decode(word, true) {
            Some(row) => self.operations[row],
            None => None,
        };
        self.cache[slot] = Cached {
            word,
            operation,
            valid: true,
        };
        operation
    }

    #[inline(always)]
    pub fn expand(&mut self, halfword: u16) -> Option<u32> {
        if !self.compressed {
            return None;
        }
        let slot = halfword as usize % EXPANSIONS;
        let cached = self.expansions[slot];
        let word = if cached.valid && cached.halfword == halfword {
            cached.word
        } else {
            let set = if self.has_plain {
                &self.plain
            } else {
                &self.full
            };
            let word = match compress::expand(set, halfword) {
                Some(word) => word,
                None => 0,
            };
            self.expansions[slot] = Expansion {
                halfword,
                word,
                valid: true,
            };
            word
        };
        if word == 0 { None } else { Some(word) }
    }

    pub fn expand_capability_mode(&mut self, halfword: u16) -> Option<u32> {
        if !self.compressed || !self.y {
            return None;
        }
        let slot = halfword as usize % EXPANSIONS;
        let cached = self.capability_expansions[slot];
        let word = if cached.valid && cached.halfword == halfword {
            cached.word
        } else {
            let word =
                match y::capability_mode_expansion(&self.full, &self.capability_rows, halfword) {
                    Some(Some(word)) => word,
                    Some(None) => 0,
                    None => match self.expand(halfword) {
                        Some(word) => word,
                        None => 0,
                    },
                };
            self.capability_expansions[slot] = Expansion {
                halfword,
                word,
                valid: true,
            };
            word
        };
        if word == 0 { None } else { Some(word) }
    }

    pub fn init(&mut self, isa: &Isa, directory: &[u8]) -> Result<(), Error> {
        let mut system = System::new();
        let mut canonical = Phrase::new();
        isa.canonical(&mut canonical);
        let name = canonical.bytes();
        tables(&mut system, directory, name, &mut self.full)?;
        self.y = isa.has(Extension::Y);
        self.has_plain = self.y;
        if self.y {
            let mut without = [0u8; NAME];
            let length = without_y(name, &mut without);
            tables(&mut system, directory, &without[..length], &mut self.plain)?;
            self.capability_rows = match CapabilityRows::find(&self.full) {
                Some(rows) => rows,
                None => {
                    return Err(Error::internal(
                        b"the Y tables lack `yaddi`, `ly`, `sy` or `ymv`",
                    ));
                }
            };
        }
        let mut row = 0;
        while row < ROWS {
            self.operations[row] = None;
            if row < self.full.row_count && self.full.rows[row].usable {
                self.operations[row] = operation(&self.full, row, isa);
            }
            row += 1;
        }
        self.clear();
        self.compressed = isa.has(Extension::C);
        Ok(())
    }

    pub fn is_y(&self) -> bool {
        self.y
    }
}
