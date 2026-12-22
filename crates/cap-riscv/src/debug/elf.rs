// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::region;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error as ElfError;
use cap_common_elf::note::Note;
use cap_common_elf::reader::Reader;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol;

use crate::debug::dwarf::LineTable;
use crate::devices::byte_queue::ByteQueue;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::error::codes;
use crate::isa::Xlen;

const LOADABLE: u32 = 1;
const RISCV: u16 = 0xf3;
const PAGES: u32 = 16;
const MAXIMUM_SEGMENT: u64 = 1 << 32;
const BATCH: usize = 64;
pub const NAME: usize = 1024;
pub const SEGMENTS: usize = 32;
const PIECE: usize = 4096;
const SYMBOL_HEAD: usize = 18;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ElfSegment {
    pub address: u64,
    pub physical: u64,
    pub start: usize,
    pub file_size: u64,
    pub memory_size: u64,
}

impl ElfSegment {
    pub const EMPTY: ElfSegment = ElfSegment {
        address: 0,
        physical: 0,
        start: 0,
        file_size: 0,
        memory_size: 0,
    };
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ElfSymbol {
    pub address: u64,
    pub size: u64,
    pub at: usize,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ElfFile {
    pub class: Xlen,
    pub entry: u64,
    pub lines: LineTable,
    pub machine: u16,
    segments: [ElfSegment; SEGMENTS],
    segment_count: usize,
    bytes: u32,
    bytes_size: usize,
    symbols: ByteQueue,
    symbol_count: usize,
}

impl ElfFile {
    pub const EMPTY: ElfFile = ElfFile {
        class: Xlen::Rv32,
        entry: 0,
        lines: LineTable::EMPTY,
        machine: 0,
        segments: [ElfSegment::EMPTY; SEGMENTS],
        segment_count: 0,
        bytes: 0,
        bytes_size: 0,
        symbols: ByteQueue::EMPTY,
        symbol_count: 0,
    };

    pub fn load(system: &mut System, path: &[u8], lines: bool) -> Result<ElfFile, Error> {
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
        let mut elf = ElfFile::EMPTY;
        let result = elf.read(system, &mut input, lines);
        input.finish();
        system.close(file);
        match result {
            Ok(()) if elf.machine != RISCV => {
                elf.release();
                let text = Phrase::of(&[b"`", path, b"` is not for RISC-V"]);
                Err(Error::input(text.bytes()).with_code(codes::MALFORMED_OBJECT))
            }
            Ok(()) => Ok(elf),
            Err(problem) => {
                elf.release();
                Err(elf_error(path, problem))
            }
        }
    }

    pub fn release(&mut self) {
        if self.bytes_size > 0 {
            region::free(self.bytes);
        }
        self.symbols.release();
        self.lines.release();
        *self = ElfFile::EMPTY;
    }

    pub fn segment_count(&self) -> usize {
        self.segment_count
    }

    pub fn segment(&self, index: usize) -> ElfSegment {
        self.segments[index]
    }

    pub fn segment_address(&self, index: usize) -> u64 {
        self.segments[index].address
    }

    pub fn segment_physical(&self, index: usize) -> u64 {
        self.segments[index].physical
    }

    pub fn segment_memory_size(&self, index: usize) -> u64 {
        self.segments[index].memory_size
    }

    pub fn segment_file_size(&self, index: usize) -> u64 {
        self.segments[index].file_size
    }

    pub fn segment_bytes(&self, index: usize, offset: u64, out: &mut [u8]) -> usize {
        let segment = self.segments[index];
        if offset >= segment.file_size {
            return 0;
        }
        let left = (segment.file_size - offset) as usize;
        let count = if left < out.len() { left } else { out.len() };
        region::read(
            self.bytes,
            segment.start + offset as usize,
            &mut out[..count],
        )
    }

    pub fn symbol_count(&self) -> usize {
        self.symbol_count
    }

    pub fn symbol_at(&self, at: usize) -> ElfSymbol {
        let mut head = [0u8; SYMBOL_HEAD];
        self.symbols.peek(at, &mut head);
        ElfSymbol {
            address: Field::get64(&head, 0),
            size: Field::get64(&head, 8),
            at,
        }
    }

    pub fn next_symbol(&self, symbol: &ElfSymbol) -> usize {
        symbol.at + SYMBOL_HEAD + self.name_length(symbol.at)
    }

    pub fn symbol_name(&self, symbol: &ElfSymbol, out: &mut [u8]) -> usize {
        let length = self.name_length(symbol.at);
        let count = if length < out.len() {
            length
        } else {
            out.len()
        };
        self.symbols
            .peek(symbol.at + SYMBOL_HEAD, &mut out[..count])
    }

    pub fn symbol(&self, name: &[u8]) -> Option<u64> {
        let mut text = [0u8; NAME];
        let mut at = 0;
        let mut index = 0;
        while index < self.symbol_count {
            let symbol = self.symbol_at(at);
            let length = self.name_length(at);
            if length == name.len() {
                self.symbols.peek(at + SYMBOL_HEAD, &mut text[..length]);
                if &text[..length] == name {
                    return Some(symbol.address);
                }
            }
            at += SYMBOL_HEAD + length;
            index += 1;
        }
        None
    }

    fn name_length(&self, at: usize) -> usize {
        let mut length = [0u8; 2];
        self.symbols.peek(at + 16, &mut length);
        Field::get(&length, 0, 2) as usize
    }

    fn read(
        &mut self,
        system: &mut System,
        input: &mut Input,
        lines: bool,
    ) -> Result<(), ElfError> {
        let reader = Reader::new(system, input, 0)?;
        let header = reader.header();
        self.class = if header.bits == 64 {
            Xlen::Rv64
        } else {
            Xlen::Rv32
        };
        self.entry = header.entry;
        self.machine = header.machine;
        let mut total = 0usize;
        let mut index = 0;
        while index < header.segment_count {
            let segment = reader.segment(system, input, index)?;
            index += 1;
            if segment.kind != LOADABLE {
                continue;
            }
            if segment.file_size > MAXIMUM_SEGMENT || self.segment_count == SEGMENTS {
                return Err(ElfError::Format);
            }
            self.segments[self.segment_count] = ElfSegment {
                address: segment.address,
                physical: segment.physical,
                start: total,
                file_size: segment.file_size,
                memory_size: segment.memory_size,
            };
            self.segment_count += 1;
            total += segment.file_size as usize;
        }
        if total > 0 {
            self.bytes = match region::create(total) {
                Some(bytes) => bytes,
                None => return Err(ElfError::Limit),
            };
            self.bytes_size = total;
        }
        let mut piece = [0u8; PIECE];
        let mut loadable = 0;
        index = 0;
        while index < header.segment_count {
            let segment = reader.segment(system, input, index)?;
            index += 1;
            if segment.kind != LOADABLE {
                continue;
            }
            let start = self.segments[loadable].start;
            loadable += 1;
            let mut done = 0u64;
            while done < segment.file_size {
                let left = segment.file_size - done;
                let count = if left < PIECE as u64 {
                    left as usize
                } else {
                    PIECE
                };
                reader.bytes(system, input, segment.offset + done, &mut piece[..count])?;
                region::write(self.bytes, start + done as usize, &piece[..count]);
                done += count as u64;
            }
        }
        self.read_symbols(system, input, &reader)?;
        if lines && header.machine == RISCV {
            self.lines = LineTable::read(system, input, &reader)?;
        }
        Ok(())
    }

    fn read_symbols(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<(), ElfError> {
        let header = reader.header();
        let mut index = 1;
        while index < header.section_count {
            let section = reader.section(system, input, index)?;
            index += 1;
            if section.kind != SectionType::Symtab {
                continue;
            }
            let names = reader.section(system, input, section.link)?;
            let mut batch = [Symbol::new(0, Binding::Local, 0, 0, 0); BATCH];
            let mut first = 0u64;
            loop {
                let count = reader.symbols(system, input, &section, first, &mut batch)?;
                if count == 0 {
                    break;
                }
                let mut k = 0;
                while k < count {
                    let symbol = batch[k];
                    let mut text = [0u8; NAME];
                    let length = match reader.name(system, input, &names, symbol.name, &mut text) {
                        Ok(length) => length,
                        Err(ElfError::Limit) => 0,
                        Err(problem) => return Err(problem),
                    };
                    if length > 0 {
                        let mut head = [0u8; SYMBOL_HEAD];
                        Field::put64(&mut head, 0, symbol.value);
                        Field::put64(&mut head, 8, symbol.size);
                        Field::set(&mut head, 16, 2, length as u64);
                        if !self.symbols.push(&head) || !self.symbols.push(&text[..length]) {
                            return Err(ElfError::Limit);
                        }
                        self.symbol_count += 1;
                    }
                    k += 1;
                }
                first += count as u64;
            }
        }
        Ok(())
    }
}

pub const TARGET_NAME: usize = 256;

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
