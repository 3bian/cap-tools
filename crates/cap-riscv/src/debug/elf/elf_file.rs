// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common::system::region;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::input::Input;
use cap_common_elf::binding::Binding;
use cap_common_elf::error::Error as ElfError;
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

use super::BATCH;
use super::ElfSegment;
use super::ElfSymbol;
use super::LOADABLE;
use super::MAXIMUM_SEGMENT;
use super::NAME;
use super::PAGES;
use super::PIECE;
use super::RISCV;
use super::SEGMENTS;
use super::SYMBOL_HEAD;
use super::elf_error;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct ElfFile {
    pub class: Xlen,
    pub entry: u64,
    pub lines: LineTable,
    pub machine: u16,
    pub(super) segments: [ElfSegment; SEGMENTS],
    pub(super) segment_count: usize,
    pub(super) bytes: u32,
    pub(super) bytes_size: usize,
    pub(super) symbols: ByteQueue,
    pub(super) symbol_count: usize,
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

    pub fn next_symbol(&self, symbol: &ElfSymbol) -> usize {
        symbol.at + SYMBOL_HEAD + self.name_length(symbol.at)
    }

    pub fn release(&mut self) {
        if self.bytes_size > 0 {
            region::free(self.bytes);
        }
        self.symbols.release();
        self.lines.release();
        *self = ElfFile::EMPTY;
    }

    pub fn segment(&self, index: usize) -> ElfSegment {
        self.segments[index]
    }

    pub fn segment_address(&self, index: usize) -> u64 {
        self.segments[index].address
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

    pub fn segment_count(&self) -> usize {
        self.segment_count
    }

    pub fn segment_file_size(&self, index: usize) -> u64 {
        self.segments[index].file_size
    }

    pub fn segment_memory_size(&self, index: usize) -> u64 {
        self.segments[index].memory_size
    }

    pub fn segment_physical(&self, index: usize) -> u64 {
        self.segments[index].physical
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

    pub fn symbol_at(&self, at: usize) -> ElfSymbol {
        let mut head = [0u8; SYMBOL_HEAD];
        self.symbols.peek(at, &mut head);
        ElfSymbol {
            address: Field::get64(&head, 0),
            size: Field::get64(&head, 8),
            at,
        }
    }

    pub fn symbol_count(&self) -> usize {
        self.symbol_count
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

    pub(super) fn name_length(&self, at: usize) -> usize {
        let mut length = [0u8; 2];
        self.symbols.peek(at + 16, &mut length);
        Field::get(&length, 0, 2) as usize
    }

    pub(super) fn read(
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

    pub(super) fn read_symbols(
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
