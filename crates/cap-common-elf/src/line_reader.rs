// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::leb::{read_signed, read_unsigned};
use crate::reader::Reader;
use crate::section::Section;
use crate::section_type::SectionType;
use cap_common::system::system::System;
use cap_common::text::path::concat;
use cap_common::window::input::Input;

pub const FILES: usize = 512;
pub const POOL: usize = 65536;
pub const PATH: usize = 1024;

const ADVANCE_LINE: u8 = 3;
const ADVANCE_PC: u8 = 2;
const CONSTANT_ADD_PC: u8 = 8;
const COPY: u8 = 1;
const DEFINE_FILE: u8 = 3;
const DIRECTORY_INDEX: u64 = 0x2;
const END_SEQUENCE: u8 = 1;
const EXTENDED: u8 = 0;
const FIXED_ADVANCE_PC: u8 = 9;
const FORM_BLOCK: u64 = 0x09;
const FORM_DATA1: u64 = 0x0b;
const FORM_DATA16: u64 = 0x1e;
const FORM_DATA2: u64 = 0x05;
const FORM_DATA4: u64 = 0x06;
const FORM_DATA8: u64 = 0x07;
const FORM_LINE_STRING_POINTER: u64 = 0x1f;
const FORM_STRING: u64 = 0x08;
const FORM_STRING_POINTER: u64 = 0x0e;
const FORM_UNSIGNED: u64 = 0x0f;
const LARGE_UNIT: u64 = 0xffff_ffff;
const NEGATE_STATEMENT: u8 = 6;
const PATH_CONTENT: u64 = 0x1;
const SET_ADDRESS: u8 = 2;
const SET_FILE: u8 = 4;
const FORMATS: usize = 16;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Row {
    pub address: u64,
    pub end_sequence: bool,
    pub file: u32,
    pub line: u64,
    pub statement: bool,
}

impl Row {
    pub fn new() -> Row {
        Row {
            address: 0,
            end_sequence: false,
            file: 0,
            line: 0,
            statement: false,
        }
    }
}

struct Paths {
    start: [u32; FILES],
    length: [u32; FILES],
    count: usize,
}

impl Paths {
    fn new() -> Paths {
        Paths {
            start: [0; FILES],
            length: [0; FILES],
            count: 0,
        }
    }
}

pub struct LineReader {
    lines: Section,
    strings: Option<Section>,
    line_strings: Option<Section>,
    at: u64,
    unit_end: u64,
    version: u64,
    offset_size: usize,
    address_size: u64,
    minimum_length: u64,
    default_statement: bool,
    line_base: i64,
    line_range: u64,
    opcode_base: u8,
    opcode_lengths: [u8; 256],
    pool: [u8; POOL],
    pool_length: usize,
    directories: Paths,
    files: Paths,
    address: u64,
    file: u64,
    line: u64,
    statement: bool,
}

impl LineReader {
    pub fn new(
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<Option<LineReader>, Error> {
        let lines = match LineReader::named(system, input, reader, b".debug_line")? {
            Some(section) => section,
            None => return Ok(None),
        };
        let strings = LineReader::named(system, input, reader, b".debug_str")?;
        let line_strings = LineReader::named(system, input, reader, b".debug_line_str")?;
        Ok(Some(LineReader {
            lines,
            strings,
            line_strings,
            at: 0,
            unit_end: 0,
            version: 0,
            offset_size: 4,
            address_size: 0,
            minimum_length: 1,
            default_statement: true,
            line_base: 0,
            line_range: 1,
            opcode_base: 1,
            opcode_lengths: [0; 256],
            pool: [0; POOL],
            pool_length: 0,
            directories: Paths::new(),
            files: Paths::new(),
            address: 0,
            file: 0,
            line: 1,
            statement: true,
        }))
    }

    fn named(
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
        name: &[u8],
    ) -> Result<Option<Section>, Error> {
        match reader.find(system, input, name)? {
            Some(index) => {
                let section = reader.section(system, input, index)?;
                if section.kind == SectionType::Nobits {
                    return Ok(None);
                }
                Ok(Some(section))
            }
            None => Ok(None),
        }
    }

    pub fn file(&self, index: u32) -> &[u8] {
        let index = index as usize;
        if index >= self.files.count {
            return b"";
        }
        let start = self.files.start[index] as usize;
        let length = self.files.length[index] as usize;
        &self.pool[start..start + length]
    }

    pub fn next(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
        row: &mut Row,
    ) -> Result<bool, Error> {
        loop {
            if self.at >= self.unit_end {
                if self.unit_end != 0 {
                    self.at = self.unit_end;
                }
                if self.at >= self.lines.size {
                    return Ok(false);
                }
                self.unit(system, input, reader)?;
                continue;
            }
            let opcode = self.byte(system, input, reader)?;
            if opcode >= self.opcode_base {
                let adjusted = (opcode - self.opcode_base) as u64;
                self.address = self
                    .address
                    .wrapping_add(adjusted / self.line_range * self.minimum_length);
                let step = self.line_base + (adjusted % self.line_range) as i64;
                self.line = self.line.wrapping_add_signed(step);
                self.emit(row, false);
                return Ok(true);
            }
            match opcode {
                EXTENDED => {
                    let length = self.unsigned(system, input, reader)?;
                    let after = self.at.saturating_add(length);
                    let extended = self.byte(system, input, reader)?;
                    if extended == END_SEQUENCE {
                        self.emit(row, true);
                        self.reset();
                        self.at = after;
                        return Ok(true);
                    }
                    if extended == SET_ADDRESS {
                        let size = if self.address_size == 0 {
                            length.saturating_sub(1)
                        } else {
                            self.address_size
                        };
                        if size > 8 {
                            return Err(Error::Format);
                        }
                        self.address = self.fixed(system, input, reader, size as usize)?;
                    }
                    if extended == DEFINE_FILE {
                        return Err(Error::Format);
                    }
                    self.at = after;
                }
                COPY => {
                    self.emit(row, false);
                    return Ok(true);
                }
                ADVANCE_PC => {
                    let delta = self.unsigned(system, input, reader)?;
                    self.address = self
                        .address
                        .wrapping_add(delta.wrapping_mul(self.minimum_length));
                }
                ADVANCE_LINE => {
                    let delta = self.signed(system, input, reader)?;
                    self.line = self.line.wrapping_add_signed(delta);
                }
                SET_FILE => self.file = self.unsigned(system, input, reader)?,
                NEGATE_STATEMENT => self.statement = !self.statement,
                CONSTANT_ADD_PC => {
                    let adjusted = (255 - self.opcode_base) as u64;
                    self.address = self
                        .address
                        .wrapping_add(adjusted / self.line_range * self.minimum_length);
                }
                FIXED_ADVANCE_PC => {
                    let delta = self.fixed(system, input, reader, 2)?;
                    self.address = self.address.wrapping_add(delta);
                }
                _ => {
                    let mut count = self.opcode_lengths[opcode as usize];
                    while count > 0 {
                        self.unsigned(system, input, reader)?;
                        count -= 1;
                    }
                }
            }
        }
    }

    fn emit(&self, row: &mut Row, end_sequence: bool) {
        row.address = self.address;
        row.end_sequence = end_sequence;
        row.file = if self.file > u32::MAX as u64 {
            u32::MAX
        } else {
            self.file as u32
        };
        row.line = self.line;
        row.statement = self.statement;
    }

    fn reset(&mut self) {
        self.address = 0;
        self.file = if self.version < 5 { 1 } else { 0 };
        self.line = 1;
        self.statement = self.default_statement;
    }

    fn unit(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<(), Error> {
        let mut length = self.fixed(system, input, reader, 4)?;
        self.offset_size = 4;
        if length == LARGE_UNIT {
            length = self.fixed(system, input, reader, 8)?;
            self.offset_size = 8;
        }
        self.unit_end = self.at.saturating_add(length);
        if self.unit_end > self.lines.size {
            return Err(Error::Truncated);
        }
        self.version = self.fixed(system, input, reader, 2)?;
        if self.version < 2 || self.version > 5 {
            return Err(Error::Format);
        }
        self.address_size = 0;
        if self.version >= 5 {
            self.address_size = self.fixed(system, input, reader, 1)?;
            self.fixed(system, input, reader, 1)?;
        }
        let header_length = self.fixed(system, input, reader, self.offset_size)?;
        let program = self.at.saturating_add(header_length);
        self.minimum_length = self.fixed(system, input, reader, 1)?;
        if self.version >= 4 {
            self.fixed(system, input, reader, 1)?;
        }
        self.default_statement = self.byte(system, input, reader)? != 0;
        self.line_base = (self.byte(system, input, reader)? as i8) as i64;
        self.line_range = self.fixed(system, input, reader, 1)?;
        if self.line_range == 0 {
            self.line_range = 1;
        }
        self.opcode_base = self.byte(system, input, reader)?;
        self.opcode_lengths = [0; 256];
        let mut opcode = 1;
        while opcode < self.opcode_base as usize {
            self.opcode_lengths[opcode] = self.byte(system, input, reader)?;
            opcode += 1;
        }
        self.pool_length = 0;
        self.directories = Paths::new();
        self.files = Paths::new();
        if self.version >= 5 {
            self.entries(system, input, reader, false)?;
            self.entries(system, input, reader, true)?;
        } else {
            self.old_entries(system, input, reader)?;
        }
        self.at = program;
        self.reset();
        Ok(())
    }

    fn entries(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
        files: bool,
    ) -> Result<(), Error> {
        let format_count = self.byte(system, input, reader)? as usize;
        if format_count > FORMATS {
            return Err(Error::Limit);
        }
        let mut contents = [0u64; FORMATS];
        let mut forms = [0u64; FORMATS];
        let mut k = 0;
        while k < format_count {
            contents[k] = self.unsigned(system, input, reader)?;
            forms[k] = self.unsigned(system, input, reader)?;
            k += 1;
        }
        let count = self.unsigned(system, input, reader)?;
        let mut entry = 0;
        while entry < count {
            let mut path = [0u8; PATH];
            let mut path_length = 0;
            let mut directory = 0u64;
            let mut k = 0;
            while k < format_count {
                let mut number = 0u64;
                let mut text = [0u8; PATH];
                let mut text_length = 0;
                let mut is_text = false;
                match forms[k] {
                    FORM_STRING => {
                        text_length = self.string(system, input, reader, &mut text)?;
                        is_text = true;
                    }
                    FORM_LINE_STRING_POINTER | FORM_STRING_POINTER => {
                        let offset = self.fixed(system, input, reader, self.offset_size)?;
                        let table = if forms[k] == FORM_STRING_POINTER {
                            self.strings
                        } else {
                            self.line_strings
                        };
                        text_length = match table {
                            Some(section) => LineReader::string_at(
                                system, input, reader, &section, offset, &mut text,
                            )?,
                            None => return Err(Error::Format),
                        };
                        is_text = true;
                    }
                    FORM_UNSIGNED => number = self.unsigned(system, input, reader)?,
                    FORM_DATA1 => number = self.fixed(system, input, reader, 1)?,
                    FORM_DATA2 => number = self.fixed(system, input, reader, 2)?,
                    FORM_DATA4 => number = self.fixed(system, input, reader, 4)?,
                    FORM_DATA8 => number = self.fixed(system, input, reader, 8)?,
                    FORM_DATA16 => self.at = self.at.saturating_add(16),
                    FORM_BLOCK => {
                        let length = self.unsigned(system, input, reader)?;
                        self.at = self.at.saturating_add(length);
                    }
                    _ => return Err(Error::Format),
                }
                if contents[k] == PATH_CONTENT && is_text {
                    path[..text_length].copy_from_slice(&text[..text_length]);
                    path_length = text_length;
                }
                if contents[k] == DIRECTORY_INDEX {
                    directory = number;
                }
                k += 1;
            }
            if files {
                let mut joined = [0u8; PATH];
                let mut joined_length = 0;
                if (directory as usize) < self.directories.count {
                    let mut place = [0u8; PATH];
                    let place_length = self.directory(directory as usize, &mut place);
                    if directory != 0 {
                        let mut first = [0u8; PATH];
                        let first_length = self.directory(0, &mut first);
                        joined_length =
                            join(&first[..first_length], &place[..place_length], &mut joined)?;
                    } else {
                        joined[..place_length].copy_from_slice(&place[..place_length]);
                        joined_length = place_length;
                    }
                }
                let mut whole = [0u8; PATH];
                let whole_length =
                    join(&joined[..joined_length], &path[..path_length], &mut whole)?;
                self.add(true, &whole[..whole_length])?;
            } else {
                self.add(false, &path[..path_length])?;
            }
            entry += 1;
        }
        Ok(())
    }

    fn old_entries(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<(), Error> {
        self.add(false, b"")?;
        loop {
            let mut text = [0u8; PATH];
            let length = self.string(system, input, reader, &mut text)?;
            if length == 0 {
                break;
            }
            self.add(false, &text[..length])?;
        }
        self.add(true, b"")?;
        loop {
            let mut name = [0u8; PATH];
            let length = self.string(system, input, reader, &mut name)?;
            if length == 0 {
                break;
            }
            let index = self.unsigned(system, input, reader)?;
            self.unsigned(system, input, reader)?;
            self.unsigned(system, input, reader)?;
            let mut place = [0u8; PATH];
            let mut place_length = 0;
            if (index as usize) < self.directories.count {
                place_length = self.directory(index as usize, &mut place);
            }
            let mut whole = [0u8; PATH];
            let whole_length = join(&place[..place_length], &name[..length], &mut whole)?;
            self.add(true, &whole[..whole_length])?;
        }
        Ok(())
    }

    fn directory(&self, index: usize, out: &mut [u8; PATH]) -> usize {
        let start = self.directories.start[index] as usize;
        let length = self.directories.length[index] as usize;
        out[..length].copy_from_slice(&self.pool[start..start + length]);
        length
    }

    fn add(&mut self, file: bool, path: &[u8]) -> Result<(), Error> {
        if self.pool_length + path.len() > POOL {
            return Err(Error::Limit);
        }
        let list = if file {
            &mut self.files
        } else {
            &mut self.directories
        };
        if list.count == FILES {
            return Err(Error::Limit);
        }
        list.start[list.count] = self.pool_length as u32;
        list.length[list.count] = path.len() as u32;
        list.count += 1;
        self.pool[self.pool_length..self.pool_length + path.len()].copy_from_slice(path);
        self.pool_length += path.len();
        Ok(())
    }

    fn byte(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<u8, Error> {
        if self.at >= self.lines.size {
            return Err(Error::Truncated);
        }
        let mut b = [0u8; 1];
        reader.bytes(system, input, self.lines.offset + self.at, &mut b)?;
        self.at += 1;
        Ok(b[0])
    }

    fn fixed(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
        size: usize,
    ) -> Result<u64, Error> {
        let mut value = 0u64;
        let mut k = 0;
        while k < size {
            let b = self.byte(system, input, reader)? as u64;
            if k < 8 {
                value |= b << (8 * k);
            }
            k += 1;
        }
        Ok(value)
    }

    fn unsigned(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<u64, Error> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let b = self.byte(system, input, reader)?;
            if read_unsigned(&mut value, &mut shift, b) {
                return Ok(value);
            }
        }
    }

    fn signed(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<i64, Error> {
        let mut value = 0i64;
        let mut shift = 0u32;
        loop {
            let b = self.byte(system, input, reader)?;
            if read_signed(&mut value, &mut shift, b) {
                return Ok(value);
            }
        }
    }

    fn string(
        &mut self,
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
        out: &mut [u8; PATH],
    ) -> Result<usize, Error> {
        let mut n = 0;
        loop {
            let b = self.byte(system, input, reader)?;
            if b == 0 {
                return Ok(n);
            }
            if n == PATH {
                return Err(Error::Limit);
            }
            out[n] = b;
            n += 1;
        }
    }

    fn string_at(
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
        section: &Section,
        offset: u64,
        out: &mut [u8; PATH],
    ) -> Result<usize, Error> {
        let mut at = offset;
        let mut n = 0;
        let mut b = [0u8; 1];
        loop {
            if at >= section.size {
                return Err(Error::Format);
            }
            reader.bytes(system, input, section.offset + at, &mut b)?;
            if b[0] == 0 {
                return Ok(n);
            }
            if n == PATH {
                return Err(Error::Limit);
            }
            out[n] = b[0];
            n += 1;
            at += 1;
        }
    }
}

fn join(directory: &[u8], name: &[u8], out: &mut [u8; PATH]) -> Result<usize, Error> {
    let joined = if directory.is_empty() || name.starts_with(b"/") {
        concat(&[name], out)
    } else {
        let mut kept = directory.len();
        while kept > 0 && directory[kept - 1] == b'/' {
            kept -= 1;
        }
        concat(&[&directory[..kept], b"/", name], out)
    };
    match joined {
        Some(n) => Ok(n),
        None => Err(Error::Limit),
    }
}
