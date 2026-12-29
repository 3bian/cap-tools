// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;

use super::BINARY;
use super::CLOSE;
use super::CONTINUATION;
use super::CONTROL_LIMIT;
use super::FINAL;
use super::HEADER_LIMIT;
use super::LEFTOVER_LIMIT;
use super::LENGTH;
use super::LONG;
use super::MASK;
use super::MEDIUM;
use super::OPCODE;
use super::PING;
use super::PONG;
use super::Pushed;
use super::RESERVED;
use super::TEXT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Framing {
    pub closed: bool,
    pub file: File,
    pub(super) masked: bool,
    pub(super) serial: u32,
    pub(super) key: [u8; 4],
    pub(super) leftover: [u8; LEFTOVER_LIMIT],
    pub(super) leftover_length: usize,
    pub(super) header: [u8; HEADER_LIMIT],
    pub(super) header_length: usize,
    pub(super) in_frame: bool,
    pub(super) opcode: u8,
    pub(super) remaining: u64,
    pub(super) frame_masked: bool,
    pub(super) frame_key: [u8; 4],
    pub(super) offset: u64,
    pub(super) control: [u8; CONTROL_LIMIT],
    pub(super) control_length: usize,
}

impl Framing {
    pub fn header(&mut self, opcode: u8, length: usize, out: &mut [u8; HEADER_LIMIT]) -> usize {
        out[0] = FINAL | opcode;
        let mask_bit = if self.masked { MASK } else { 0 };
        let mut size = 2;
        if length < usize::from(MEDIUM) {
            out[1] = mask_bit | length as u8;
        } else if length <= 0xffff {
            out[1] = mask_bit | MEDIUM;
            out[2] = (length >> 8) as u8;
            out[3] = length as u8;
            size = 4;
        } else {
            out[1] = mask_bit | LONG;
            let mut index = 0;
            while index < 8 {
                out[2 + index] = ((length as u64) >> (56 - 8 * index)) as u8;
                index += 1;
            }
            size = 10;
        }
        if self.masked {
            self.serial = self.serial.wrapping_add(1);
            let key = self.serial.wrapping_mul(0x9e37_79b9) ^ 0xa5a5_5a5a;
            self.key = [
                (key >> 24) as u8,
                (key >> 16) as u8,
                (key >> 8) as u8,
                key as u8,
            ];
            out[size..size + 4].copy_from_slice(&self.key);
            size += 4;
        }
        size
    }

    pub fn mask(&self, piece: &mut [u8], offset: usize) {
        if !self.masked {
            return;
        }
        let mut index = 0;
        while index < piece.len() {
            piece[index] ^= self.key[(offset + index) % 4];
            index += 1;
        }
    }

    pub fn new(file: File, masked: bool, leftover: &[u8]) -> Framing {
        let mut framing = Framing {
            closed: false,
            file,
            masked,
            serial: 0,
            key: [0; 4],
            leftover: [0; LEFTOVER_LIMIT],
            leftover_length: 0,
            header: [0; HEADER_LIMIT],
            header_length: 0,
            in_frame: false,
            opcode: 0,
            remaining: 0,
            frame_masked: false,
            frame_key: [0; 4],
            offset: 0,
            control: [0; CONTROL_LIMIT],
            control_length: 0,
        };
        let mut count = leftover.len();
        if count > LEFTOVER_LIMIT {
            count = LEFTOVER_LIMIT;
        }
        framing.leftover[..count].copy_from_slice(&leftover[..count]);
        framing.leftover_length = count;
        framing
    }

    pub fn push(&mut self, bytes: &[u8], payload: &mut [u8], replies: &mut [u8]) -> Pushed {
        let mut pushed = Pushed {
            payload: 0,
            replies: 0,
            failed: false,
        };
        if self.leftover_length > 0 {
            let leftover = self.leftover;
            let count = self.leftover_length;
            self.leftover_length = 0;
            let mut index = 0;
            while index < count && !self.closed && !pushed.failed {
                self.feed(leftover[index], payload, replies, &mut pushed);
                index += 1;
            }
        }
        let mut index = 0;
        while index < bytes.len() && !self.closed && !pushed.failed {
            self.feed(bytes[index], payload, replies, &mut pushed);
            index += 1;
        }
        pushed
    }

    pub(super) fn begin_frame(&mut self, pushed: &mut Pushed) {
        self.header_length = 0;
        if self.header[0] & RESERVED != 0 {
            pushed.failed = true;
            return;
        }
        self.opcode = self.header[0] & OPCODE;
        let mut at = 2;
        let mut length = u64::from(self.header[1] & LENGTH);
        if length == u64::from(MEDIUM) {
            length = (u64::from(self.header[2]) << 8) | u64::from(self.header[3]);
            at += 2;
        } else if length == u64::from(LONG) {
            length = 0;
            let mut index = 0;
            while index < 8 {
                length = (length << 8) | u64::from(self.header[at + index]);
                index += 1;
            }
            at += 8;
        }
        self.frame_masked = self.header[1] & MASK != 0;
        if self.frame_masked {
            self.frame_key = [
                self.header[at],
                self.header[at + 1],
                self.header[at + 2],
                self.header[at + 3],
            ];
        }
        let known = self.opcode == CONTINUATION
            || self.opcode == TEXT
            || self.opcode == BINARY
            || self.opcode == CLOSE
            || self.opcode == PING
            || self.opcode == PONG;
        if !known || (self.opcode >= CLOSE && length > CONTROL_LIMIT as u64) {
            pushed.failed = true;
            return;
        }
        self.in_frame = true;
        self.remaining = length;
        self.offset = 0;
        self.control_length = 0;
    }

    pub(super) fn end_frame(&mut self, replies: &mut [u8], pushed: &mut Pushed) {
        self.in_frame = false;
        if self.opcode == CLOSE {
            self.closed = true;
            self.reply(CLOSE, replies, pushed);
        } else if self.opcode == PING {
            self.reply(PONG, replies, pushed);
        }
    }

    pub(super) fn feed(&mut self, byte: u8, payload: &mut [u8], replies: &mut [u8], pushed: &mut Pushed) {
        if !self.in_frame {
            self.header[self.header_length] = byte;
            self.header_length += 1;
            let needed = self.header_needed();
            if needed == 0 || self.header_length < needed {
                return;
            }
            self.begin_frame(pushed);
            if !pushed.failed && self.remaining == 0 {
                self.end_frame(replies, pushed);
            }
            return;
        }
        let mut value = byte;
        if self.frame_masked {
            value ^= self.frame_key[(self.offset % 4) as usize];
        }
        self.offset += 1;
        self.remaining -= 1;
        if self.opcode >= CLOSE {
            if self.control_length < CONTROL_LIMIT {
                self.control[self.control_length] = value;
                self.control_length += 1;
            }
        } else if pushed.payload < payload.len() {
            payload[pushed.payload] = value;
            pushed.payload += 1;
        } else {
            pushed.failed = true;
        }
        if self.remaining == 0 {
            self.end_frame(replies, pushed);
        }
    }

    pub(super) fn header_needed(&self) -> usize {
        if self.header_length < 2 {
            return 0;
        }
        let mut needed = 2;
        let length = self.header[1] & LENGTH;
        if length == MEDIUM {
            needed += 2;
        } else if length == LONG {
            needed += 8;
        }
        if self.header[1] & MASK != 0 {
            needed += 4;
        }
        needed
    }

    pub(super) fn reply(&mut self, opcode: u8, replies: &mut [u8], pushed: &mut Pushed) {
        let control = self.control;
        let length = self.control_length;
        let mut header = [0u8; HEADER_LIMIT];
        let size = self.header(opcode, length, &mut header);
        if pushed.replies + size + length > replies.len() {
            return;
        }
        replies[pushed.replies..pushed.replies + size].copy_from_slice(&header[..size]);
        pushed.replies += size;
        let start = pushed.replies;
        replies[start..start + length].copy_from_slice(&control[..length]);
        self.mask(&mut replies[start..start + length], 0);
        pushed.replies += length;
    }
}
