// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod elf_file;
pub mod elf_segment;
pub mod elf_symbol;

use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::error::Error as ElfError;
use cap_common_elf::note::Note;
use cap_common_elf::reader::Reader;

pub use crate::debug::elf::elf_file::ElfFile;
pub use crate::debug::elf::elf_segment::ElfSegment;
pub use crate::debug::elf::elf_symbol::ElfSymbol;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;

pub const NAME: usize = 1024;
pub const SEGMENTS: usize = 32;
pub const TARGET_NAME: usize = 256;

const BATCH: usize = 64;
const LOADABLE: u32 = 1;
const MAXIMUM_SEGMENT: u64 = 1 << 32;
const PAGES: u32 = 16;
const PIECE: usize = 4096;
const RISCV: u16 = 0xf3;
const SYMBOL_HEAD: usize = 18;

pub fn target_of(
    system: &mut System,
    path: &[u8],
    out: &mut [u8; TARGET_NAME],
) -> Result<usize, Error> {
    let file = match system.open(path, Access::Read) {
        Ok(file) => file,
        Err(code) => {
            let mut number = Number::new();
            number.signed(i64::from(code));
            let text = Phrase::of(&[
                b"could not read `",
                path,
                b"` (error ",
                number.bytes(),
                b")",
            ]);
            return Err(Error::input(text.bytes()));
        }
    };
    let mut input = match Input::new(system, file, None, PAGES) {
        Ok(input) => input,
        Err(problem) => {
            system.close(file);
            let text = Phrase::of(&[
                b"could not read `",
                path,
                b"` (",
                problem.code().as_bytes(),
                b")",
            ]);
            return Err(Error::input(text.bytes()));
        }
    };
    let result = note_of(system, &mut input);
    input.finish();
    system.close(file);
    match result {
        Ok(Some(note)) => Ok(note_name(note.description(), out)),
        Ok(None) => Ok(0),
        Err(problem) => Err(elf_error(path, problem)),
    }
}

fn elf_error(path: &[u8], problem: ElfError) -> Error {
    match problem {
        ElfError::Window(window) => {
            let text = Phrase::of(&[
                b"could not read `",
                path,
                b"` (",
                window.code().as_bytes(),
                b")",
            ]);
            Error::input(text.bytes())
        }
        _ => {
            let text = Phrase::of(&[
                b"`",
                path,
                b"` is not an ELF file cap-riscv reads (",
                problem.code().as_bytes(),
                b")",
            ]);
            Error::input(text.bytes()).with_code(codes::MALFORMED_OBJECT)
        }
    }
}

fn note_name(form: &[u8], out: &mut [u8; TARGET_NAME]) -> usize {
    let key: &[u8] = b":name \"";
    let mut at = 0;
    while at + key.len() <= form.len() {
        if &form[at..at + key.len()] == key {
            let start = at + key.len();
            let mut end = start;
            while end < form.len() && form[end] != b'"' {
                end += 1;
            }
            if end == form.len() || end - start > TARGET_NAME {
                return 0;
            }
            out[..end - start].copy_from_slice(&form[start..end]);
            return end - start;
        }
        at += 1;
    }
    0
}

fn note_of(system: &mut System, input: &mut Input) -> Result<Option<Note>, ElfError> {
    let reader = Reader::new(system, input, 0)?;
    let index = match reader.find(system, input, Note::SECTION)? {
        Some(index) => index,
        None => return Ok(None),
    };
    let section = reader.section(system, input, index)?;
    let note = reader.note(system, input, &section, 0)?;
    if note.is_target() {
        Ok(Some(note))
    } else {
        Ok(None)
    }
}
