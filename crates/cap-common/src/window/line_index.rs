// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;
use crate::text::field::Field;

use super::error::Error;
use super::input::Input;
use super::store::Store;

pub struct LineIndex {
    starts: Store,
    total_len: u64,
}

impl LineIndex {
    pub fn clear(&mut self, system: &mut System) -> Result<(), Error> {
        self.starts.truncate(0);
        let zero = [0u8; 8];
        self.starts.add(system, &zero)?;
        self.total_len = 0;
        Ok(())
    }

    pub fn feed(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Error> {
        let mut rec = [0u8; 8];
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            self.total_len += 1;
            if b == b'\n' {
                Field::put64(&mut rec, 0, self.total_len);
                self.starts.add(system, &rec)?;
            }
            i += 1;
        }
        Ok(())
    }

    pub fn finish(&mut self, system: &mut System) {
        self.starts.finish(system);
        self.total_len = 0;
    }

    pub fn from_bytes(
        system: &mut System,
        directory: &[u8],
        bytes: &[u8],
        pages: u32,
    ) -> Result<LineIndex, Error> {
        let mut index = LineIndex::new(system, directory, pages)?;
        if let Err(e) = index.feed(system, bytes) {
            index.finish(system);
            return Err(e);
        }
        Ok(index)
    }

    pub fn from_input(
        system: &mut System,
        directory: &[u8],
        input: &mut Input,
        pages: u32,
    ) -> Result<LineIndex, Error> {
        let saved = input.position();
        input.replay(0);
        let mut index = LineIndex::new(system, directory, pages)?;
        let mut rec = [0u8; 8];
        loop {
            match input.next(system) {
                Ok(Some(b)) => {
                    index.total_len += 1;
                    if b == b'\n' {
                        Field::put64(&mut rec, 0, index.total_len);
                        if let Err(e) = index.starts.add(system, &rec) {
                            input.replay(saved);
                            index.finish(system);
                            return Err(e);
                        }
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    input.replay(saved);
                    index.finish(system);
                    return Err(e);
                }
            }
        }
        input.replay(saved);
        Ok(index)
    }

    pub fn line_col(&mut self, system: &mut System, offset: u64) -> Result<(u32, u32), Error> {
        let clamped = if offset > self.total_len {
            self.total_len
        } else {
            offset
        };
        let count = self.starts.length();
        let mut lo = 0u64;
        let mut hi = count;
        while lo + 1 < hi {
            let mid = lo + (hi - lo) / 2;
            let start = self.start_at(system, mid)?;
            if start <= clamped {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let line_start = self.start_at(system, lo)?;
        let line = (lo + 1) as u32;
        let col = (clamped - line_start + 1) as u32;
        Ok((line, col))
    }

    pub fn line_col_zero(&mut self, system: &mut System, offset: u64) -> Result<(u32, u32), Error> {
        let (line, col) = self.line_col(system, offset)?;
        Ok((line - 1, col - 1))
    }

    pub fn line_count(&self) -> u32 {
        self.starts.length() as u32
    }

    pub fn line_start(&mut self, system: &mut System, line: u32) -> Result<Option<u64>, Error> {
        if line == 0 || (line as u64) > self.starts.length() {
            return Ok(None);
        }
        let off = self.start_at(system, (line - 1) as u64)?;
        Ok(Some(off))
    }

    pub fn new(system: &mut System, directory: &[u8], pages: u32) -> Result<LineIndex, Error> {
        let mut starts = Store::new(system, directory, 8, pages)?;
        let zero = [0u8; 8];
        if let Err(e) = starts.add(system, &zero) {
            starts.finish(system);
            return Err(e);
        }
        Ok(LineIndex {
            starts,
            total_len: 0,
        })
    }

    pub fn offset_of(
        &mut self,
        system: &mut System,
        line: u32,
        col: u32,
    ) -> Result<Option<u64>, Error> {
        if line == 0 || col == 0 {
            return Ok(None);
        }
        let count = self.starts.length();
        let idx = (line - 1) as u64;
        if idx >= count {
            return Ok(None);
        }
        let start = self.start_at(system, idx)?;
        let off = match start.checked_add((col - 1) as u64) {
            Some(v) => v,
            None => return Ok(None),
        };
        if idx + 1 < count {
            let next_start = self.start_at(system, idx + 1)?;
            if off >= next_start {
                return Ok(None);
            }
        } else if off > self.total_len {
            return Ok(None);
        }
        Ok(Some(off))
    }

    pub fn offset_of_zero(
        &mut self,
        system: &mut System,
        line: u32,
        col: u32,
    ) -> Result<Option<u64>, Error> {
        if line == u32::MAX || col == u32::MAX {
            return Ok(None);
        }
        self.offset_of(system, line + 1, col + 1)
    }

    pub fn total_bytes(&self) -> u64 {
        self.total_len
    }

    fn start_at(&mut self, system: &mut System, idx: u64) -> Result<u64, Error> {
        let mut rec = [0u8; 8];
        self.starts.get(system, idx, &mut rec)?;
        Ok(Field::get64(&rec, 0))
    }
}
