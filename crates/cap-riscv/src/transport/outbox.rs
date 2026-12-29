// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::region;

use crate::error::Error;
use crate::protocol::message::Messages;
use crate::protocol::message::SLOTS;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::stream;
use crate::protocol::stream::Line;

use super::Chunks;
use super::RESERVE;
use super::WRITES;
use super::WRITE_BYTES;
use super::Write;

pub struct Outbox {
    pub messages: Messages,
    pub chunks: Chunks,
    pub now: u64,
    pub line: Line,
    pub overflowed: bool,
    pub(super) outgoing: [u16; SLOTS],
    pub(super) outgoing_count: usize,
    pub(super) write_region: u32,
    pub(super) write_used: usize,
    pub(super) writes: [Write; WRITES],
    pub(super) write_count: usize,
}

impl Outbox {
    pub fn boolean(&mut self, slot: u16, name: &[u8], value: bool) {
        self.messages.boolean(slot, name, value);
    }

    pub fn bytes(&mut self, slot: u16, name: &[u8], bytes: &[u8]) {
        self.messages.bytes(slot, name, bytes);
    }

    pub fn chunk(&self, chunk: u16, length: u16, out: &mut [u8]) -> usize {
        self.chunks.read(chunk, length, out)
    }

    pub fn clear_outgoing(&mut self) {
        self.outgoing_count = 0;
    }

    pub fn create() -> Result<Outbox, Error> {
        let write_region = match region::create(WRITE_BYTES) {
            Some(region) => region,
            None => return Err(Error::internal(b"the write buffer could not be made")),
        };
        Ok(Outbox {
            messages: Messages::create()?,
            chunks: Chunks::create()?,
            now: 0,
            line: Line::create()?,
            overflowed: false,
            outgoing: [0; SLOTS],
            outgoing_count: 0,
            write_region,
            write_used: 0,
            writes: [Write {
                file: File::OUTPUT,
                start: 0,
                length: 0,
            }; WRITES],
            write_count: 0,
        })
    }

    pub fn discard(&mut self) {
        let mut index = 0;
        while index < self.outgoing_count {
            self.messages.free(self.outgoing[index]);
            index += 1;
        }
        self.outgoing_count = 0;
    }

    pub fn integer(&mut self, slot: u16, name: &[u8], value: u64) {
        self.messages.integer(slot, name, value);
    }

    pub fn is_empty(&self) -> bool {
        self.outgoing_count == 0
    }

    pub fn outgoing(&self, index: usize) -> u16 {
        self.outgoing[index]
    }

    pub fn outgoing_count(&self) -> usize {
        self.outgoing_count
    }

    pub fn push(&mut self, slot: u16) {
        if self.outgoing_count >= SLOTS {
            self.overflowed = true;
            self.messages.free(slot);
            return;
        }
        self.outgoing[self.outgoing_count] = slot;
        self.outgoing_count += 1;
    }

    pub fn release(&mut self) {
        self.messages.release();
        self.chunks.release();
        self.line.release();
        region::free(self.write_region);
    }

    pub fn room(&self) -> usize {
        let free = self.messages.free_count();
        free.saturating_sub(RESERVE)
    }

    pub fn send(&mut self, stamp: Stamp, channel: &[u8], kind: &[u8]) -> u16 {
        let slot = self.messages.allocate();
        self.messages.begin(slot, stamp, channel, kind);
        self.push(slot);
        slot
    }

    pub fn text(&mut self, slot: u16, name: &[u8], text: &[u8]) {
        self.messages.text(slot, name, text);
    }

    pub fn write(&mut self, file: File, bytes: &[u8]) {
        if self.write_used + bytes.len() > WRITE_BYTES {
            self.overflowed = true;
            return;
        }
        region::write(self.write_region, self.write_used, bytes);
        self.note_write(file, bytes.len());
    }

    pub fn write_field(&mut self, file: File, slot: u16, name: &[u8]) {
        let (start, length) = match self.messages.find(slot, name) {
            Some(Value::Bytes { start, length }) => (start, length),
            Some(Value::Text { start, length }) => (start, length),
            _ => return,
        };
        if self.write_used + length as usize > WRITE_BYTES {
            self.overflowed = true;
            return;
        }
        let mut piece = [0u8; 4096];
        let mut done = 0;
        while done < length as usize {
            let got = self.messages.payload(slot, start, length, done, &mut piece);
            if got == 0 {
                break;
            }
            region::write(self.write_region, self.write_used + done, &piece[..got]);
            done += got;
        }
        self.note_write(file, done);
    }

    pub fn write_line(&mut self, file: File) {
        if self.line.overflowed {
            self.overflowed = true;
            return;
        }
        let length = self.line.length();
        if self.write_used + length > WRITE_BYTES {
            self.overflowed = true;
            return;
        }
        let mut piece = [0u8; 4096];
        let mut done = 0;
        while done < length {
            let got = self.line.read(done, &mut piece);
            if got == 0 {
                break;
            }
            region::write(self.write_region, self.write_used + done, &piece[..got]);
            done += got;
        }
        self.note_write(file, done);
    }

    pub fn write_message(&mut self, file: File, slot: u16) {
        self.line.clear();
        stream::encode(&self.messages, slot, &mut self.line);
        self.write_line(file);
    }

    pub(super) fn note_write(&mut self, file: File, length: usize) {
        let start = self.write_used;
        self.write_used += length;
        if self.write_count > 0 {
            let last = self.write_count - 1;
            let previous = self.writes[last];
            if previous.file == file && (previous.start + previous.length) as usize == start {
                self.writes[last].length += length as u32;
                return;
            }
        }
        if self.write_count >= WRITES {
            self.overflowed = true;
            return;
        }
        self.writes[self.write_count] = Write {
            file,
            start: start as u32,
            length: length as u32,
        };
        self.write_count += 1;
    }
}
