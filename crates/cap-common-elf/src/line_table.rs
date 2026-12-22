// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::field::Field;
use crate::leb::{MOST, write_signed, write_unsigned};
use crate::relocation::Relocation;
use crate::relocation_type::RelocationType;
use crate::writer::Writer;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

const LINE_BASE: i64 = -5;
const LINE_RANGE: u64 = 14;
const OPCODE_BASE: u64 = 13;
const OPCODE_LENGTHS: [u8; 12] = [0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1];

const ADVANCE_PC: u8 = 2;
const ADVANCE_LINE: u8 = 3;
const SET_FILE: u8 = 4;
const SET_COLUMN: u8 = 5;
const CONST_ADD_PC: u8 = 8;
const END_SEQUENCE: u8 = 1;
const SET_ADDRESS: u8 = 2;

const PATH: u64 = 1;
const DIRECTORY_INDEX: u64 = 2;
const FORM_STRING: u64 = 0x08;
const FORM_UDATA: u64 = 0x0f;

const START: u8 = 0;
const ROW: u8 = 1;
const END: u8 = 2;
const RECORD: usize = 32;

pub struct LineTable {
    bits: u32,
    directories: Store,
    encoded: Bytes,
    files: Store,
    last: u64,
    measured: bool,
    names: Bytes,
    open: bool,
    relocations: Store,
    rows: Store,
}

impl LineTable {
    pub fn add(
        &mut self,
        system: &mut System,
        address: u64,
        file: u32,
        line: u32,
        column: u32,
    ) -> Result<(), Error> {
        if !self.open || address < self.last || file as u64 >= self.files.length() {
            return Err(Error::Layout);
        }
        self.last = address;
        self.record(system, ROW, address, file, line, column, 0)
    }

    pub fn directory(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        let start = self.name(system, name)?;
        let mut record = [0u8; 8];
        Field::set(&mut record, 0, 8, start);
        let index = self
            .directories
            .add(system, &record)
            .map_err(Error::Window)?;
        Ok(index as u32)
    }

    pub fn end(&mut self, system: &mut System, address: u64) -> Result<(), Error> {
        if !self.open || address < self.last {
            return Err(Error::Layout);
        }
        self.open = false;
        self.record(system, END, address, 0, 0, 0, 0)
    }

    pub fn file(&mut self, system: &mut System, name: &[u8], directory: u32) -> Result<u32, Error> {
        if directory as u64 >= self.directories.length() {
            return Err(Error::Layout);
        }
        let start = self.name(system, name)?;
        let mut record = [0u8; 16];
        Field::set(&mut record, 0, 8, start);
        Field::set(&mut record, 8, 8, directory as u64);
        let index = self.files.add(system, &record).map_err(Error::Window)?;
        Ok(index as u32)
    }

    pub fn finish(&mut self, system: &mut System) {
        self.directories.finish(system);
        self.encoded.finish(system);
        self.files.finish(system);
        self.names.finish(system);
        self.relocations.finish(system);
        self.rows.finish(system);
    }

    fn name(&mut self, system: &mut System, name: &[u8]) -> Result<u64, Error> {
        let mut i = 0;
        while i < name.len() {
            if name[i] == 0 {
                return Err(Error::Format);
            }
            i += 1;
        }
        self.measured = false;
        let start = self.names.add(system, name).map_err(Error::Window)?;
        self.names.add(system, &[0]).map_err(Error::Window)?;
        Ok(start)
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        pages: u32,
        bits: u32,
    ) -> Result<LineTable, Error> {
        if bits != 32 && bits != 64 {
            return Err(Error::Format);
        }
        let mut directories = Store::new(system, directory, 8, pages).map_err(Error::Window)?;
        let mut files = match Store::new(system, directory, 16, pages) {
            Ok(store) => store,
            Err(e) => {
                directories.finish(system);
                return Err(Error::Window(e));
            }
        };
        let mut rows = match Store::new(system, directory, RECORD, pages) {
            Ok(store) => store,
            Err(e) => {
                directories.finish(system);
                files.finish(system);
                return Err(Error::Window(e));
            }
        };
        let mut relocations = match Store::new(system, directory, 24, pages) {
            Ok(store) => store,
            Err(e) => {
                directories.finish(system);
                files.finish(system);
                rows.finish(system);
                return Err(Error::Window(e));
            }
        };
        let mut names = match Bytes::new(system, directory, pages) {
            Ok(bytes) => bytes,
            Err(e) => {
                directories.finish(system);
                files.finish(system);
                rows.finish(system);
                relocations.finish(system);
                return Err(Error::Window(e));
            }
        };
        let encoded = match Bytes::new(system, directory, pages) {
            Ok(bytes) => bytes,
            Err(e) => {
                directories.finish(system);
                files.finish(system);
                rows.finish(system);
                relocations.finish(system);
                names.finish(system);
                return Err(Error::Window(e));
            }
        };
        Ok(LineTable {
            bits,
            directories,
            encoded,
            files,
            last: 0,
            measured: false,
            names,
            open: false,
            relocations,
            rows,
        })
    }

    fn patch(&mut self, system: &mut System, offset: u64, value: u64) -> Result<(), Error> {
        let mut k = 0;
        while k < 4 {
            self.encoded
                .set(system, offset + k, (value >> (8 * k)) as u8)
                .map_err(Error::Window)?;
            k += 1;
        }
        Ok(())
    }

    fn push(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        self.encoded.add(system, bytes).map_err(Error::Window)?;
        Ok(())
    }

    fn push_name(&mut self, system: &mut System, start: u64) -> Result<(), Error> {
        let mut chunk = [0u8; 256];
        let mut at = start;
        loop {
            let n = self
                .names
                .copy(system, at, &mut chunk)
                .map_err(Error::Window)?;
            if n == 0 {
                return Err(Error::Format);
            }
            let mut k = 0;
            while k < n && chunk[k] != 0 {
                k += 1;
            }
            if k < n {
                return self.push(system, &chunk[..k + 1]);
            }
            self.push(system, &chunk[..n])?;
            at += n as u64;
        }
    }

    fn push_signed(&mut self, system: &mut System, value: i64) -> Result<(), Error> {
        let mut bytes = [0u8; MOST];
        let n = write_signed(value, &mut bytes);
        self.push(system, &bytes[..n])
    }

    fn push_unsigned(&mut self, system: &mut System, value: u64) -> Result<(), Error> {
        let mut bytes = [0u8; MOST];
        let n = write_unsigned(value, &mut bytes);
        self.push(system, &bytes[..n])
    }

    #[allow(clippy::too_many_arguments)]
    fn record(
        &mut self,
        system: &mut System,
        kind: u8,
        address: u64,
        file: u32,
        line: u32,
        column: u32,
        symbol: u32,
    ) -> Result<(), Error> {
        let mut record = [0u8; RECORD];
        record[0] = kind;
        Field::set(&mut record, 4, 4, file as u64);
        Field::set(&mut record, 8, 4, line as u64);
        Field::set(&mut record, 12, 4, column as u64);
        Field::set(&mut record, 16, 8, address);
        Field::set(&mut record, 24, 4, symbol as u64);
        self.rows.add(system, &record).map_err(Error::Window)?;
        self.measured = false;
        Ok(())
    }

    pub fn relocation(&mut self, system: &mut System, index: u64) -> Result<Relocation, Error> {
        if !self.measured || index >= self.relocations.length() {
            return Err(Error::Layout);
        }
        let mut record = [0u8; 24];
        self.relocations
            .get(system, index, &mut record)
            .map_err(Error::Window)?;
        let kind = if self.bits == 64 {
            RelocationType::Word64
        } else {
            RelocationType::Word32
        };
        Ok(Relocation::new(
            Field::get(&record, 0, 8),
            Field::get(&record, 8, 4) as u32,
            kind,
            Field::get(&record, 16, 8) as i64,
        ))
    }

    pub fn relocations(&self) -> u64 {
        self.relocations.length()
    }

    pub fn size(&mut self, system: &mut System) -> Result<u64, Error> {
        if self.open {
            return Err(Error::Layout);
        }
        if self.directories.length() == 0 || self.files.length() == 0 {
            return Err(Error::Format);
        }
        self.encoded.clear();
        self.relocations.truncate(0);
        let address_size = if self.bits == 64 { 8u8 } else { 4u8 };
        self.push(system, &[0, 0, 0, 0, 5, 0, address_size, 0, 0, 0, 0, 0])?;
        self.push(
            system,
            &[
                1,
                1,
                1,
                LINE_BASE as u8,
                LINE_RANGE as u8,
                OPCODE_BASE as u8,
            ],
        )?;
        self.push(system, &OPCODE_LENGTHS)?;
        self.push(system, &[1])?;
        self.push_unsigned(system, PATH)?;
        self.push_unsigned(system, FORM_STRING)?;
        self.push_unsigned(system, self.directories.length())?;
        let mut record = [0u8; RECORD];
        let mut i = 0;
        while i < self.directories.length() {
            self.directories
                .get(system, i, &mut record)
                .map_err(Error::Window)?;
            self.push_name(system, Field::get(&record, 0, 8))?;
            i += 1;
        }
        self.push(system, &[2])?;
        self.push_unsigned(system, PATH)?;
        self.push_unsigned(system, FORM_STRING)?;
        self.push_unsigned(system, DIRECTORY_INDEX)?;
        self.push_unsigned(system, FORM_UDATA)?;
        self.push_unsigned(system, self.files.length())?;
        i = 0;
        while i < self.files.length() {
            self.files
                .get(system, i, &mut record)
                .map_err(Error::Window)?;
            self.push_name(system, Field::get(&record, 0, 8))?;
            self.push_unsigned(system, Field::get(&record, 8, 8))?;
            i += 1;
        }
        let program = self.encoded.length();
        self.patch(system, 8, program - 12)?;
        let mut address = 0u64;
        let mut file = 1u64;
        let mut line = 1i64;
        let mut column = 0u64;
        i = 0;
        while i < self.rows.length() {
            self.rows
                .get(system, i, &mut record)
                .map_err(Error::Window)?;
            let at = Field::get(&record, 16, 8);
            match record[0] {
                START => {
                    self.push(system, &[0, 1 + address_size, SET_ADDRESS])?;
                    let mut relocation = [0u8; 24];
                    Field::set(&mut relocation, 0, 8, self.encoded.length());
                    Field::set(&mut relocation, 8, 4, Field::get(&record, 24, 4));
                    Field::set(&mut relocation, 16, 8, at);
                    self.relocations
                        .add(system, &relocation)
                        .map_err(Error::Window)?;
                    self.push(system, &[0u8; 8][..address_size as usize])?;
                    address = at;
                    file = 1;
                    line = 1;
                    column = 0;
                }
                ROW => {
                    let row_file = Field::get(&record, 4, 4);
                    let row_line = Field::get(&record, 8, 4) as i64;
                    let row_column = Field::get(&record, 12, 4);
                    if row_file != file {
                        self.push(system, &[SET_FILE])?;
                        self.push_unsigned(system, row_file)?;
                        file = row_file;
                    }
                    if row_column != column {
                        self.push(system, &[SET_COLUMN])?;
                        self.push_unsigned(system, row_column)?;
                        column = row_column;
                    }
                    self.step(system, row_line - line, at - address)?;
                    line = row_line;
                    address = at;
                }
                _ => {
                    if at > address {
                        self.push(system, &[ADVANCE_PC])?;
                        self.push_unsigned(system, at - address)?;
                    }
                    self.push(system, &[0, 1, END_SEQUENCE])?;
                }
            }
            i += 1;
        }
        let length = self.encoded.length();
        if length - 4 > 0xffff_fff0 {
            return Err(Error::Limit);
        }
        self.patch(system, 0, length - 4)?;
        self.measured = true;
        Ok(length)
    }

    pub fn start(&mut self, system: &mut System, symbol: u32, address: u64) -> Result<(), Error> {
        if self.open {
            return Err(Error::Layout);
        }
        self.open = true;
        self.last = address;
        self.record(system, START, address, 0, 0, 0, symbol)
    }

    fn step(&mut self, system: &mut System, line: i64, advance: u64) -> Result<(), Error> {
        let mut line = line;
        if line < LINE_BASE || line >= LINE_BASE + LINE_RANGE as i64 {
            self.push(system, &[ADVANCE_LINE])?;
            self.push_signed(system, line)?;
            line = 0;
        }
        let low = (line - LINE_BASE) as u64 + OPCODE_BASE;
        let constant = (255 - OPCODE_BASE) / LINE_RANGE;
        if advance <= (255 - low) / LINE_RANGE {
            return self.push(system, &[(low + LINE_RANGE * advance) as u8]);
        }
        if advance >= constant && advance - constant <= (255 - low) / LINE_RANGE {
            let rest = advance - constant;
            return self.push(system, &[CONST_ADD_PC, (low + LINE_RANGE * rest) as u8]);
        }
        self.push(system, &[ADVANCE_PC])?;
        self.push_unsigned(system, advance)?;
        self.push(system, &[low as u8])
    }

    pub fn write(
        &mut self,
        system: &mut System,
        writer: &mut Writer,
        output: &mut Output,
    ) -> Result<(), Error> {
        if !self.measured {
            return Err(Error::Layout);
        }
        let mut chunk = [0u8; 1024];
        let mut at = 0u64;
        while at < self.encoded.length() {
            let n = self
                .encoded
                .copy(system, at, &mut chunk)
                .map_err(Error::Window)?;
            writer.bytes(system, output, &chunk[..n])?;
            at += n as u64;
        }
        Ok(())
    }
}
