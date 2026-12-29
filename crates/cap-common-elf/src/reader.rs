// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::error::Error;
use crate::header::Header;
use crate::note::{DESCRIPTION, NAME, Note};
use crate::relocation::Relocation;
use crate::section::Section;
use crate::section_type::SectionType;
use crate::segment::Segment;
use crate::symbol::Symbol;

pub struct Reader {
    base: u64,
    header: Header,
}

impl Reader {
    pub fn bytes(
        &self,
        system: &mut System,
        input: &mut Input,
        offset: u64,
        out: &mut [u8],
    ) -> Result<(), Error> {
        let n = Reader::copy(system, input, self.base + offset, out)?;
        if n < out.len() {
            return Err(Error::Truncated);
        }
        Ok(())
    }

    pub fn copy(
        system: &mut System,
        input: &mut Input,
        offset: u64,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let mut n = 0;
        while n < out.len() {
            match input.byte(system, offset + n as u64) {
                Ok(Some(b)) => out[n] = b,
                Ok(None) => break,
                Err(e) => return Err(Error::Window(e)),
            }
            n += 1;
        }
        Ok(n)
    }

    pub fn find(
        &self,
        system: &mut System,
        input: &mut Input,
        name: &[u8],
    ) -> Result<Option<u32>, Error> {
        if self.header.section_count == 0 {
            return Ok(None);
        }
        let names = self.section(system, input, self.header.names)?;
        let mut text = [0u8; 256];
        let mut index = 1;
        while index < self.header.section_count {
            let section = self.section(system, input, index)?;
            match self.name(system, input, &names, section.name, &mut text) {
                Ok(n) => {
                    if &text[..n] == name {
                        return Ok(Some(index));
                    }
                }
                Err(Error::Limit) => {}
                Err(e) => return Err(e),
            }
            index += 1;
        }
        Ok(None)
    }

    pub fn header(&self) -> Header {
        self.header
    }

    pub fn name(
        &self,
        system: &mut System,
        input: &mut Input,
        strings: &Section,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        let mut at = offset as u64;
        let mut n = 0;
        let mut b = [0u8; 1];
        loop {
            if at >= strings.size || strings.kind == SectionType::Nobits {
                return Err(Error::Format);
            }
            self.bytes(system, input, strings.offset + at, &mut b)?;
            if b[0] == 0 {
                return Ok(n);
            }
            if n == out.len() {
                return Err(Error::Limit);
            }
            out[n] = b[0];
            n += 1;
            at += 1;
        }
    }

    pub fn new(system: &mut System, input: &mut Input, base: u64) -> Result<Reader, Error> {
        let mut bytes = [0u8; 64];
        let n = Reader::copy(system, input, base, &mut bytes)?;
        if n < 4 {
            return Err(Error::Format);
        }
        let mut header = Header::read(&bytes[..n])?;
        let extended = header.section_count == 0
            || header.names == Header::XINDEX
            || header.segment_count == Header::PN_XNUM;
        let mut reader = Reader { base, header };
        if header.sections != 0 && extended {
            reader.header.section_count = 1;
            let first = reader.section(system, input, 0)?;
            if header.section_count == 0 {
                header.section_count = first.size as u32;
            }
            if header.names == Header::XINDEX {
                header.names = first.link;
            }
            if header.segment_count == Header::PN_XNUM {
                header.segment_count = first.info;
            }
            reader.header = header;
        }
        if header.section_count != 0 && header.names >= header.section_count {
            return Err(Error::Format);
        }
        Ok(reader)
    }

    pub fn note(
        &self,
        system: &mut System,
        input: &mut Input,
        section: &Section,
        offset: u64,
    ) -> Result<Note, Error> {
        if section.kind != SectionType::Note || offset + 12 > section.size {
            return Err(Error::Format);
        }
        let mut bytes = [0u8; 12 + NAME + 4 + DESCRIPTION];
        let room = section.size - offset;
        let want = if room < bytes.len() as u64 {
            room as usize
        } else {
            bytes.len()
        };
        self.bytes(system, input, section.offset + offset, &mut bytes[..want])?;
        Note::read(&bytes[..want])
    }

    pub fn relocations(
        &self,
        system: &mut System,
        input: &mut Input,
        section: &Section,
        first: u64,
        out: &mut [Relocation],
    ) -> Result<usize, Error> {
        let bits = self.header.bits;
        let size = Relocation::size(bits);
        if section.kind != SectionType::Rela || section.entry_size != size as u64 {
            return Err(Error::Format);
        }
        let count = section.size / size as u64;
        let mut bytes = [0u8; 24];
        let mut n = 0;
        while n < out.len() && first + (n as u64) < count {
            let at = section.offset + (first + n as u64) * size as u64;
            self.bytes(system, input, at, &mut bytes[..size])?;
            out[n] = Relocation::read(bits, &bytes);
            n += 1;
        }
        Ok(n)
    }

    pub fn section(
        &self,
        system: &mut System,
        input: &mut Input,
        index: u32,
    ) -> Result<Section, Error> {
        if index >= self.header.section_count {
            return Err(Error::Format);
        }
        let bits = self.header.bits;
        let size = Section::size(bits);
        let mut bytes = [0u8; 64];
        let at = self.header.sections + index as u64 * size as u64;
        self.bytes(system, input, at, &mut bytes[..size])?;
        Ok(Section::read(bits, &bytes))
    }

    pub fn segment(
        &self,
        system: &mut System,
        input: &mut Input,
        index: u32,
    ) -> Result<Segment, Error> {
        if index >= self.header.segment_count {
            return Err(Error::Format);
        }
        let bits = self.header.bits;
        let size = Segment::size(bits);
        let mut bytes = [0u8; 56];
        let at = self.header.segments + index as u64 * size as u64;
        self.bytes(system, input, at, &mut bytes[..size])?;
        Ok(Segment::read(bits, &bytes))
    }

    pub fn symbols(
        &self,
        system: &mut System,
        input: &mut Input,
        section: &Section,
        first: u64,
        out: &mut [Symbol],
    ) -> Result<usize, Error> {
        let bits = self.header.bits;
        let size = Symbol::size(bits);
        let table = section.kind == SectionType::Symtab || section.kind == SectionType::Dynsym;
        if !table || section.entry_size != size as u64 {
            return Err(Error::Format);
        }
        let count = section.size / size as u64;
        let mut bytes = [0u8; 24];
        let mut n = 0;
        while n < out.len() && first + (n as u64) < count {
            let at = section.offset + (first + n as u64) * size as u64;
            self.bytes(system, input, at, &mut bytes[..size])?;
            out[n] = Symbol::read(bits, &bytes);
            if out[n].section == Symbol::XINDEX {
                out[n].section = self.extended(system, input, section, first + n as u64)?;
            }
            n += 1;
        }
        Ok(n)
    }

    fn extended(
        &self,
        system: &mut System,
        input: &mut Input,
        table: &Section,
        index: u64,
    ) -> Result<u32, Error> {
        let mut k = 1;
        while k < self.header.section_count {
            let s = self.section(system, input, k)?;
            if s.kind == SectionType::SymtabShndx && s.link < self.header.section_count {
                let linked = self.section(system, input, s.link)?;
                if linked.offset == table.offset && linked.kind == table.kind {
                    if (index + 1) * 4 > s.size {
                        return Err(Error::Format);
                    }
                    let mut b = [0u8; 4];
                    self.bytes(system, input, s.offset + index * 4, &mut b)?;
                    return Ok(u32::from_le_bytes(b));
                }
            }
            k += 1;
        }
        Err(Error::Format)
    }
}
