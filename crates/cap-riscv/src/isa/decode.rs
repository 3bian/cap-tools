// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod instruction_decoder;
pub mod instruction_entry;

use cap_common::system::system::System;
use cap_common::target::target::Target;
use cap_common_riscv::flavour::Flavour;
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::Set;

use crate::error::Error;
use crate::isa::Extension;
use crate::isa::Isa;
pub use crate::isa::decode::instruction_decoder::InstructionDecoder;
pub use crate::isa::decode::instruction_entry::InstructionEntry;
use crate::isa::instructions::Operation;

const CACHE_SIZE: usize = 8192;
const EXPANSIONS: usize = 4096;
const NAME: usize = 256;
const NO_CACHED: Cached = Cached {
    word: 0,
    operation: None,
    valid: false,
};
const NO_EXPANSION: Expansion = Expansion {
    halfword: 0,
    word: 0,
    valid: false,
};
const RENAMED: [(&[u8], &[u8]); 2] = [(b"ymodeswy", b"ymodesw"), (b"ymodeswi", b"ymodesw")];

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

fn wanted(isa: &Isa, extension: Extension, also: Option<Extension>) -> bool {
    if !isa.has(extension) {
        return false;
    }
    match also {
        Some(also) => isa.has(also),
        None => true,
    }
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
