// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::error::Error as ElfError;
use cap_common_elf::line_reader::LineReader;
use cap_common_elf::line_reader::Row;
use cap_common_elf::reader::Reader;

use super::END_SEQUENCE;
use super::FILE_NAME;
use super::FIRST_NAMES;
use super::FIRST_ROWS;
use super::LineRow;
use super::ROW;
use super::STATEMENT;
use super::contains;
use super::ends_with_path;
use super::grow;
use super::is_separator;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct LineTable {
    pub(super) rows: u32,
    pub(super) row_capacity: usize,
    pub(super) row_count: usize,
    pub(super) names: u32,
    pub(super) names_capacity: usize,
    pub(super) names_used: usize,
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

    pub fn is_empty(&self) -> bool {
        self.row_count == 0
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

    pub fn release(&mut self) {
        if self.row_capacity > 0 {
            region::free(self.rows);
        }
        if self.names_capacity > 0 {
            region::free(self.names);
        }
        *self = LineTable::EMPTY;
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

    pub fn row_count(&self) -> usize {
        self.row_count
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

    pub(super) fn intern(&mut self, name: &[u8]) -> Option<u32> {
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

    pub(super) fn push(&mut self, row: &Row, file: u32) -> bool {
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
}
