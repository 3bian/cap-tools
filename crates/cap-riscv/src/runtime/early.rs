// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;
use crate::protocol::message::Messages;
use crate::protocol::stream;
use crate::protocol::stream::Line;
use crate::protocol::stream::MessageDecoder;
use cap_common::system::region;

const ENTRY: usize = 24;
const FIRST: usize = 64 * 1024;
const PIECE: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EarlyInputs {
    data: u32,
    data_capacity: usize,
    data_length: usize,
    index: u32,
    index_capacity: usize,
    count: usize,
    head: usize,
    line: Option<Line>,
}

fn grow(old: u32, capacity: usize, used: usize, needed: usize) -> Result<(u32, usize), Error> {
    let mut size = if capacity < FIRST {
        FIRST
    } else {
        capacity * 2
    };
    while size < needed {
        size *= 2;
    }
    let new = match region::create(size) {
        Some(new) => new,
        None => {
            return Err(Error::internal(
                b"the region for inputs before cycle 0 could not grow",
            ));
        }
    };
    if capacity > 0 {
        let mut piece = [0u8; PIECE];
        let mut at = 0;
        while at < used {
            let mut count = used - at;
            if count > PIECE {
                count = PIECE;
            }
            let got = region::read(old, at, &mut piece[..count]);
            region::write(new, at, &piece[..got]);
            if got == 0 {
                break;
            }
            at += got;
        }
        region::free(old);
    }
    Ok((new, size))
}

impl EarlyInputs {
    pub const BLANK: EarlyInputs = EarlyInputs {
        data: 0,
        data_capacity: 0,
        data_length: 0,
        index: 0,
        index_capacity: 0,
        count: 0,
        head: 0,
        line: None,
    };

    pub fn release(&mut self) {
        if self.data_capacity > 0 {
            region::free(self.data);
        }
        if self.index_capacity > 0 {
            region::free(self.index);
        }
        if let Some(line) = &mut self.line {
            line.release();
        }
        *self = EarlyInputs::BLANK;
    }

    pub fn is_empty(&self) -> bool {
        self.head == self.count
    }

    pub fn first(&self) -> Option<u64> {
        if self.is_empty() {
            return None;
        }
        Some(region::load(self.index, self.head * ENTRY, 8))
    }

    pub fn hold(&mut self, cycle: u64, messages: &Messages, slot: u16) -> Result<(), Error> {
        if self.line.is_none() {
            self.line = Some(Line::create()?);
        }
        let line = match &mut self.line {
            Some(line) => line,
            None => return Err(Error::internal(b"no line for an input before cycle 0")),
        };
        line.clear();
        stream::encode(messages, slot, line);
        if line.overflowed {
            return Err(Error::internal(
                b"an input before cycle 0 is longer than a line",
            ));
        }
        let length = line.length();
        if self.data_length + length > self.data_capacity {
            let (data, capacity) = grow(
                self.data,
                self.data_capacity,
                self.data_length,
                self.data_length + length,
            )?;
            self.data = data;
            self.data_capacity = capacity;
        }
        let start = self.data_length;
        let mut piece = [0u8; PIECE];
        let mut at = 0;
        while at < length {
            let got = line.read(at, &mut piece);
            if got == 0 {
                break;
            }
            region::write(self.data, start + at, &piece[..got]);
            at += got;
        }
        self.data_length = start + length;
        if (self.count + 1) * ENTRY > self.index_capacity {
            let (index, capacity) = grow(
                self.index,
                self.index_capacity,
                self.count * ENTRY,
                (self.count + 1) * ENTRY,
            )?;
            self.index = index;
            self.index_capacity = capacity;
        }
        let mut place = self.count;
        while place > self.head && region::load(self.index, (place - 1) * ENTRY, 8) > cycle {
            place -= 1;
        }
        if place < self.count {
            region::copy_within(
                self.index,
                place * ENTRY,
                (place + 1) * ENTRY,
                (self.count - place) * ENTRY,
            );
        }
        region::store(self.index, place * ENTRY, 8, cycle);
        region::store(self.index, place * ENTRY + 8, 8, start as u64);
        region::store(self.index, place * ENTRY + 16, 8, (start + length) as u64);
        self.count += 1;
        Ok(())
    }

    pub fn take(&mut self, messages: &mut Messages) -> Result<u16, Error> {
        let at = self.head * ENTRY;
        let start = region::load(self.index, at + 8, 8) as usize;
        let end = region::load(self.index, at + 16, 8) as usize;
        self.head += 1;
        if self.head == self.count {
            self.head = 0;
            self.count = 0;
            self.data_length = 0;
        }
        let mut decoder = MessageDecoder::between(self.data, start, end);
        match decoder.next(messages)? {
            Some(slot) => Ok(slot),
            None => Err(Error::internal(
                b"an input before cycle 0 could not be read back",
            )),
        }
    }
}
