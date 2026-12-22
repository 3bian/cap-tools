// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common_riscv::compress;
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::ROWS;
use cap_common_riscv::tables::set::Set;

use crate::error::Error;
use crate::error::Phrase;
use crate::isa::Bases;
use crate::isa::Extension;
use crate::isa::Isa;
use crate::isa::instructions::Operation;
use crate::isa::instructions::y;
use crate::isa::instructions::y::CapabilityRows;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct InstructionEntry {
    pub also: Option<Extension>,
    pub bases: Bases,
    pub extension: Extension,
    pub instead: Option<(Extension, Option<Extension>)>,
    pub mnemonic: &'static [u8],
}

fn wanted(isa: &Isa, extension: Extension, also: Option<Extension>) -> bool {
    if !isa.has(extension) {
        return false;
    }
    match also {
        Some(also) => isa.has(also),
        None => true,
    }
}

impl InstructionEntry {
    fn enabled(&self, isa: &Isa) -> bool {
        if !self.bases.includes(isa.xlen) {
            return false;
        }
        if wanted(isa, self.extension, self.also) {
            return true;
        }
        match self.instead {
            Some((extension, also)) => wanted(isa, extension, also),
            None => false,
        }
    }
}

const RENAMED: [(&[u8], &[u8]); 2] = [(b"ymodeswy", b"ymodesw"), (b"ymodeswi", b"ymodesw")];

const CACHE_SIZE: usize = 8192;
const EXPANSIONS: usize = 4096;
const NAME: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Cached {
    word: u32,
    operation: Option<Operation>,
    valid: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Expansion {
    halfword: u16,
    word: u32,
    valid: bool,
}

const NO_EXPANSION: Expansion = Expansion {
    halfword: 0,
    word: 0,
    valid: false,
};

pub struct InstructionDecoder {
    cache: [Cached; CACHE_SIZE],
    capability_expansions: [Expansion; EXPANSIONS],
    expansions: [Expansion; EXPANSIONS],
    compressed: bool,
    full: Set,
    operations: [Option<Operation>; ROWS],
    plain: Set,
    has_plain: bool,
    y: bool,
    capability_rows: CapabilityRows,
}

const NO_CACHED: Cached = Cached {
    word: 0,
    operation: None,
    valid: false,
};

impl InstructionDecoder {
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

    pub fn is_y(&self) -> bool {
        self.y
    }
}

fn operation(set: &Set, row: usize, isa: &Isa) -> Option<Operation> {
    let mut name = set.rows[row].name.get();
    let mut index = 0;
    while index < RENAMED.len() {
        if RENAMED[index].0 == name {
            name = RENAMED[index].1;
        }
        index += 1;
    }
    let mut fallback = None;
    let mut index = 0;
    while index < Operation::ALL.len() {
        let operation = Operation::ALL[index];
        let entry = operation.entry();
        if entry.mnemonic == name && entry.enabled(isa) {
            if entry.extension == Extension::Y {
                return Some(operation);
            }
            if fallback.is_none() {
                fallback = Some(operation);
            }
        }
        index += 1;
    }
    fallback
}

fn refused(name: &[u8], code: &'static [u8], text: &[u8]) -> Error {
    Error::of(
        crate::cli::ExitStatus::Refused,
        &[b"the tables for `", name, b"` could not be used: ", text],
    )
    .with_code(code)
}

fn tables(system: &mut System, directory: &[u8], name: &[u8], set: &mut Set) -> Result<(), Error> {
    let mut target = Target::new();
    if let Err(problem) = target.parse(b"--target", name) {
        return Err(refused(name, problem.code, problem.text()));
    }
    if let Err(problem) = target.check(system, directory) {
        return Err(refused(name, problem.code, problem.text()));
    }
    if let Err(problem) = Tables::load(system, directory, Flavour::from_target(&target), set) {
        return Err(refused(name, problem.code, problem.text()));
    }
    let mut table = 0;
    while table < set.table_count {
        if set.tables[table].y() {
            let version = set.tables[table].version();
            let mut allowed = [0u8; NAME];
            allowed[0] = b'y';
            allowed[1] = b'=';
            let mut length = 2;
            let mut index = 0;
            while index < version.len() && length < NAME {
                allowed[length] = version[index];
                length += 1;
                index += 1;
            }
            if let Err(problem) = target.parse(b"--allow-draft", &allowed[..length]) {
                return Err(refused(name, problem.code, problem.text()));
            }
            break;
        }
        table += 1;
    }
    if let Err(problem) = set.select(&target) {
        return Err(refused(name, problem.code, problem.text()));
    }
    Ok(())
}

fn without_y(name: &[u8], out: &mut [u8; NAME]) -> usize {
    let mut length = 0;
    let mut letters = true;
    let mut index = 0;
    while index < name.len() && length < NAME {
        let byte = name[index];
        if byte == b'_' {
            letters = false;
            if starts_with_token(&name[index..], b"_zyhybrid") {
                index += b"_zyhybrid".len();
                continue;
            }
            if starts_with_token(&name[index..], b"_zcy") {
                index += b"_zcy".len();
                continue;
            }
        }
        if !(letters && index >= 2 && byte == b'y') {
            out[length] = byte;
            length += 1;
        }
        index += 1;
    }
    length
}

fn starts_with_token(slice: &[u8], prefix: &[u8]) -> bool {
    if slice.len() < prefix.len() {
        return false;
    }
    let mut i = 0;
    while i < prefix.len() {
        if slice[i] != prefix[i] {
            return false;
        }
        i += 1;
    }
    slice.len() == prefix.len() || slice[prefix.len()] == b'_'
}
