// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::error::Error as ElfError;
use cap_common_elf::line_reader::LineReader;
use cap_common_elf::line_reader::Row;
use cap_common_elf::reader::Reader;

const ROW: usize = 24;
const FIRST_ROWS: usize = 1024 * ROW;
const FIRST_NAMES: usize = 4096;
const PIECE: usize = 4096;
pub const FILE_NAME: usize = 1024;
pub const ADDRESSES: usize = 64;

const STATEMENT: u64 = 1;
const END_SEQUENCE: u64 = 2;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct LineTable {
    rows: u32,
    row_capacity: usize,
    row_count: usize,
    names: u32,
    names_capacity: usize,
    names_used: usize,
}

impl LineTable {
    pub const EMPTY: LineTable = LineTable {
        rows: 0,
        row_capacity: 0,
        row_count: 0,
        names: 0,
        names_capacity: 0,
        names_used: 0,
    };

    pub fn is_empty(&self) -> bool {
        self.row_count == 0
    }

    pub fn row_count(&self) -> usize {
        self.row_count
    }

    pub fn row(&self, index: usize) -> LineRow {
        let at = index * ROW;
        let flags = region::load(self.rows, at + 20, 1);
        LineRow {
            address: region::load(self.rows, at, 8),
            end_sequence: flags & END_SEQUENCE != 0,
            file: region::load(self.rows, at + 16, 4) as u32,
            line: region::load(self.rows, at + 8, 8),
            statement: flags & STATEMENT != 0,
        }
    }

    pub fn file_name(&self, file: u32, out: &mut [u8]) -> usize {
        let at = file as usize;
        if self.names_capacity == 0 || at + 2 > self.names_used {
            return 0;
        }
        let length = region::load(self.names, at, 2) as usize;
        let count = if length < out.len() {
            length
        } else {
            out.len()
        };
        region::read(self.names, at + 2, &mut out[..count])
    }

    pub fn location(&self, address: u64) -> Option<LineRow> {
        let mut index = 0;
        while index + 1 < self.row_count {
            let row = self.row(index);
            if !row.end_sequence && row.address <= address && address < self.row(index + 1).address
            {
                return Some(row);
            }
            index += 1;
        }
        None
    }

    pub fn addresses(&self, path: &[u8], line: u64, out: &mut [u64]) -> Option<(u64, usize)> {
        let mut found: Option<u64> = None;
        let mut index = 0;
        while index < self.row_count {
            let row = self.row(index);
            let better = match found {
                Some(best) => row.line < best,
                None => true,
            };
            if better
                && row.statement
                && !row.end_sequence
                && row.line >= line
                && self.same_file(row.file, path)
            {
                found = Some(row.line);
            }
            index += 1;
        }
        let found = found?;
        let mut count = 0;
        let mut previous: Option<LineRow> = None;
        index = 0;
        while index < self.row_count {
            let row = self.row(index);
            let starts = match previous {
                Some(before) => {
                    before.end_sequence || before.line != row.line || before.file != row.file
                }
                None => true,
            };
            if starts
                && row.statement
                && !row.end_sequence
                && row.line == found
                && self.same_file(row.file, path)
                && !contains(&out[..count], row.address)
                && count < out.len()
            {
                out[count] = row.address;
                count += 1;
            }
            previous = Some(row);
            index += 1;
        }
        Some((found, count))
    }

    pub fn same_file(&self, file: u32, asked: &[u8]) -> bool {
        let mut stored = [0u8; FILE_NAME];
        let length = self.file_name(file, &mut stored);
        let stored = &stored[..length];
        if stored.len() == asked.len() {
            return ends_with_path(stored, asked);
        }
        if asked.len() > stored.len() {
            is_separator(asked[asked.len() - stored.len() - 1]) && ends_with_path(asked, stored)
        } else {
            is_separator(stored[stored.len() - asked.len() - 1]) && ends_with_path(stored, asked)
        }
    }

    pub fn release(&mut self) {
        if self.row_capacity > 0 {
            region::free(self.rows);
        }
        if self.names_capacity > 0 {
            region::free(self.names);
        }
        *self = LineTable::EMPTY;
    }

    pub fn read(
        system: &mut System,
        input: &mut Input,
        reader: &Reader,
    ) -> Result<LineTable, ElfError> {
        let mut table = LineTable::EMPTY;
        let mut lines = match LineReader::new(system, input, reader)? {
            Some(lines) => lines,
            None => return Ok(table),
        };
        let mut row = Row::new();
        let mut last = [0u8; FILE_NAME];
        let mut last_length = 0usize;
        let mut last_id: Option<u32> = None;
        loop {
            let more = match lines.next(system, input, reader, &mut row) {
                Ok(more) => more,
                Err(problem) => {
                    table.release();
                    return Err(problem);
                }
            };
            if !more {
                break;
            }
            let name = lines.file(row.file);
            let name = if name.len() > FILE_NAME {
                &name[..FILE_NAME]
            } else {
                name
            };
            let same = match last_id {
                Some(_) => name.len() == last_length && name == &last[..last_length],
                None => false,
            };
            let file = match last_id {
                Some(id) if same => id,
                _ => match table.intern(name) {
                    Some(id) => {
                        last[..name.len()].copy_from_slice(name);
                        last_length = name.len();
                        last_id = Some(id);
                        id
                    }
                    None => {
                        table.release();
                        return Err(ElfError::Limit);
                    }
                },
            };
            if !table.push(&row, file) {
                table.release();
                return Err(ElfError::Limit);
            }
        }
        Ok(table)
    }

    fn push(&mut self, row: &Row, file: u32) -> bool {
        let at = self.row_count * ROW;
        if at + ROW > self.row_capacity {
            match grow(self.rows, self.row_capacity, at, at + ROW, FIRST_ROWS) {
                Some((rows, capacity)) => {
                    self.rows = rows;
                    self.row_capacity = capacity;
                }
                None => return false,
            }
        }
        let mut flags = 0;
        if row.statement {
            flags |= STATEMENT;
        }
        if row.end_sequence {
            flags |= END_SEQUENCE;
        }
        region::store(self.rows, at, 8, row.address);
        region::store(self.rows, at + 8, 8, row.line);
        region::store(self.rows, at + 16, 4, u64::from(file));
        region::store(self.rows, at + 20, 1, flags);
        self.row_count += 1;
        true
    }

    fn intern(&mut self, name: &[u8]) -> Option<u32> {
        let mut at = 0;
        let mut stored = [0u8; FILE_NAME];
        while at + 2 <= self.names_used {
            let length = region::load(self.names, at, 2) as usize;
            if length == name.len() {
                region::read(self.names, at + 2, &mut stored[..length]);
                if &stored[..length] == name {
                    return Some(at as u32);
                }
            }
            at += 2 + length;
        }
        let needed = self.names_used + 2 + name.len();
        if needed > self.names_capacity {
            let (names, capacity) = grow(
                self.names,
                self.names_capacity,
                self.names_used,
                needed,
                FIRST_NAMES,
            )?;
            self.names = names;
            self.names_capacity = capacity;
        }
        let id = self.names_used;
        region::store(self.names, id, 2, name.len() as u64);
        region::write(self.names, id + 2, name);
        self.names_used = needed;
        Some(id as u32)
    }
}

fn grow(
    old: u32,
    capacity: usize,
    used: usize,
    needed: usize,
    first: usize,
) -> Option<(u32, usize)> {
    let mut size = if capacity < first {
        first
    } else {
        capacity * 2
    };
    while size < needed {
        size *= 2;
    }
    let new = region::create(size)?;
    if capacity > 0 {
        let mut piece = [0u8; PIECE];
        let mut done = 0;
        while done < used {
            let count = if used - done < PIECE {
                used - done
            } else {
                PIECE
            };
            region::read(old, done, &mut piece[..count]);
            region::write(new, done, &piece[..count]);
            done += count;
        }
        region::free(old);
    }
    Some((new, size))
}

fn contains(values: &[u64], value: u64) -> bool {
    let mut index = 0;
    while index < values.len() {
        if values[index] == value {
            return true;
        }
        index += 1;
    }
    false
}

fn is_separator(byte: u8) -> bool {
    byte == b'/' || byte == b'\\'
}

fn ends_with_path(long: &[u8], short: &[u8]) -> bool {
    if short.len() > long.len() {
        return false;
    }
    let start = long.len() - short.len();
    let mut index = 0;
    while index < short.len() {
        let a = long[start + index];
        let b = short[index];
        if a != b && !(is_separator(a) && is_separator(b)) {
            return false;
        }
        index += 1;
    }
    true
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct LineRow {
    pub address: u64,
    pub end_sequence: bool,
    pub file: u32,
    pub line: u64,
    pub statement: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct SourceStep {
    pub function: Option<(u64, u64)>,
    pub mode: StepMode,
    pub origin: Option<(u32, u64)>,
    pub previous_pc: u64,
    pub return_to: Option<u64>,
    pub stack: Option<u64>,
    pub steps: u64,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum StepMode {
    In,
    Out,
    Over,
}
