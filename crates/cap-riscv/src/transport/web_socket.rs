// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::sha1;

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::transport::base64;

const GLOBALLY_UNIQUE_IDENTIFIER: &[u8] = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const VERSION: &[u8] = b"13";
const HEAD_LIMIT: usize = 16 * 1024;
pub const LEFTOVER_LIMIT: usize = 4096;
pub const HEADER_LIMIT: usize = 14;
pub const REPLY_LIMIT: usize = 512;
const KEY_LENGTH: usize = 28;

fn failed(what: &[u8], code: i32) -> Error {
    let mut number = Number::new();
    number.signed(i64::from(code));
    Error::of(
        ExitStatus::InputOutputFailed,
        &[what, b" (error ", number.bytes(), b")"],
    )
}

struct Head {
    bytes: [u8; HEAD_LIMIT],
    end: usize,
    length: usize,
}

impl Head {
    fn first(&self) -> &[u8] {
        let mut index = 0;
        while index + 1 < self.end {
            if self.bytes[index] == b'\r' && self.bytes[index + 1] == b'\n' {
                return &self.bytes[..index];
            }
            index += 1;
        }
        &self.bytes[..self.end]
    }

    fn header(&self, name: &[u8]) -> Option<&[u8]> {
        let mut start = 0;
        let mut first = true;
        while start < self.end {
            let mut stop = start;
            while stop < self.end
                && !(stop + 1 < self.end
                    && self.bytes[stop] == b'\r'
                    && self.bytes[stop + 1] == b'\n')
            {
                stop += 1;
            }
            if !first {
                let line = &self.bytes[start..stop];
                let mut colon = 0;
                while colon < line.len() && line[colon] != b':' {
                    colon += 1;
                }
                if colon < line.len() && same_name(trim(&line[..colon]), name) {
                    return Some(trim(&line[colon + 1..]));
                }
            }
            first = false;
            start = stop + 2;
        }
        None
    }

    fn rest(&self) -> &[u8] {
        &self.bytes[self.end + 4..self.length]
    }
}

fn trim(text: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = text.len();
    while start < end && (text[start] == b' ' || text[start] == b'\t') {
        start += 1;
    }
    while end > start && (text[end - 1] == b' ' || text[end - 1] == b'\t') {
        end -= 1;
    }
    &text[start..end]
}

fn lower(byte: u8) -> u8 {
    if byte >= b'A' && byte <= b'Z' {
        byte + 32
    } else {
        byte
    }
}

fn same_name(text: &[u8], name: &[u8]) -> bool {
    if text.len() != name.len() {
        return false;
    }
    let mut index = 0;
    while index < text.len() {
        if lower(text[index]) != name[index] {
            return false;
        }
        index += 1;
    }
    true
}

fn keep_rest(head: &Head, leftover: &mut [u8; LEFTOVER_LIMIT]) -> Result<usize, Error> {
    let rest = head.rest();
    if rest.len() > LEFTOVER_LIMIT {
        return Err(Error::input(b"too many bytes came with the handshake"));
    }
    leftover[..rest.len()].copy_from_slice(rest);
    Ok(rest.len())
}

pub fn accept(
    system: &mut System,
    file: File,
    leftover: &mut [u8; LEFTOVER_LIMIT],
) -> Result<usize, Error> {
    let mut head = Head {
        bytes: [0; HEAD_LIMIT],
        end: 0,
        length: 0,
    };
    read_head(system, file, &mut head)?;
    let request = head.first();
    let get = request.len() >= 4 && &request[..4] == b"GET ";
    let upgrade = match head.header(b"upgrade") {
        Some(value) => same_name(value, b"websocket"),
        None => false,
    };
    let key = match head.header(b"sec-websocket-key") {
        Some(key) => key,
        None => b"" as &[u8],
    };
    if key.is_empty() || !upgrade || !get {
        let _ = system.write(
            file,
            b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n",
        );
        return Err(Error::input(b"the client did not ask for a WebSocket"));
    }
    let version = head.header(b"sec-websocket-version");
    if version != Some(VERSION) {
        let _ = system.write(
            file,
            b"HTTP/1.1 426 Upgrade Required\r\nSec-WebSocket-Version: 13\r\nContent-Length: 0\r\n\r\n",
        );
        return Err(Error::input(
            b"the client asked for another WebSocket version",
        ));
    }
    let mut accepted = [0u8; KEY_LENGTH];
    accept_key(key, &mut accepted);
    let answer = Phrase::of(&[
        b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: ",
        &accepted,
        b"\r\n\r\n",
    ]);
    if let Err(code) = system.write(file, answer.bytes()) {
        return Err(failed(b"the handshake could not be written", code));
    }
    keep_rest(&head, leftover)
}

pub fn accept_key(key: &[u8], out: &mut [u8; KEY_LENGTH]) {
    let mut hash = sha1::Sha1::new();
    hash.update(trim(key));
    hash.update(GLOBALLY_UNIQUE_IDENTIFIER);
    let digest = hash.finish();
    base64::encode(&digest, out);
}

pub fn connect(
    system: &mut System,
    file: File,
    host: &[u8],
    path: &[u8],
    leftover: &mut [u8; LEFTOVER_LIMIT],
) -> Result<usize, Error> {
    let mut nonce = [0u8; 16];
    let mut seed = system.clock() | 1;
    let mut index = 0;
    while index < nonce.len() {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        nonce[index] = seed as u8;
        index += 1;
    }
    let mut key = [0u8; 24];
    base64::encode(&nonce, &mut key);
    let request = Phrase::of(&[
        b"GET ",
        path,
        b" HTTP/1.1\r\nHost: ",
        host,
        b"\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: ",
        &key,
        b"\r\nSec-WebSocket-Version: ",
        VERSION,
        b"\r\n\r\n",
    ]);
    if let Err(code) = system.write(file, request.bytes()) {
        return Err(failed(b"the handshake could not be written", code));
    }
    let mut head = Head {
        bytes: [0; HEAD_LIMIT],
        end: 0,
        length: 0,
    };
    read_head(system, file, &mut head)?;
    let status = head.first();
    let mut space = 0;
    while space < status.len() && status[space] != b' ' {
        space += 1;
    }
    let code = if space + 4 <= status.len() {
        &status[space + 1..space + 4]
    } else {
        b"" as &[u8]
    };
    if code != b"101" || (space + 4 < status.len() && status[space + 4] != b' ') {
        return Err(Error::of(
            ExitStatus::InputOutputFailed,
            &[b"the server answered `", status, b"`"],
        ));
    }
    let mut expected = [0u8; KEY_LENGTH];
    accept_key(&key, &mut expected);
    if head.header(b"sec-websocket-accept") != Some(&expected[..]) {
        return Err(Error::input(
            b"the server's `Sec-WebSocket-Accept` is wrong",
        ));
    }
    keep_rest(&head, leftover)
}

fn read_head(system: &mut System, file: File, head: &mut Head) -> Result<(), Error> {
    loop {
        if let Some(at) = find_blank_line(&head.bytes[..head.length]) {
            head.end = at;
            return Ok(());
        }
        if head.length >= HEAD_LIMIT {
            return Err(Error::input(b"the handshake's head is too long"));
        }
        let length = head.length;
        let count = match system.read(file, &mut head.bytes[length..]) {
            Ok(count) => count,
            Err(code) => return Err(failed(b"the handshake could not be read", code)),
        };
        if count == 0 {
            return Err(Error::input(b"the connection closed during the handshake"));
        }
        head.length += count;
    }
}

fn find_blank_line(bytes: &[u8]) -> Option<usize> {
    let mut index = 0;
    while index + 4 <= bytes.len() {
        if &bytes[index..index + 4] == b"\r\n\r\n" {
            return Some(index);
        }
        index += 1;
    }
    None
}

const CONTINUATION: u8 = 0x0;
const LENGTH: u8 = 0x7f;
const MASK: u8 = 0x80;
const MEDIUM: u8 = 126;
const OPCODE: u8 = 0x0f;
const PING: u8 = 0x9;
const RESERVED: u8 = 0x70;
pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
const FINAL: u8 = 0x80;
const LONG: u8 = 127;
pub const PONG: u8 = 0xa;
pub const TEXT: u8 = 0x1;
const CONTROL_LIMIT: usize = 125;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Pushed {
    pub payload: usize,
    pub replies: usize,
    pub failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Framing {
    pub closed: bool,
    pub file: File,
    masked: bool,
    serial: u32,
    key: [u8; 4],
    leftover: [u8; LEFTOVER_LIMIT],
    leftover_length: usize,
    header: [u8; HEADER_LIMIT],
    header_length: usize,
    in_frame: bool,
    opcode: u8,
    remaining: u64,
    frame_masked: bool,
    frame_key: [u8; 4],
    offset: u64,
    control: [u8; CONTROL_LIMIT],
    control_length: usize,
}

impl Framing {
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

    fn header_needed(&self) -> usize {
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

    fn feed(&mut self, byte: u8, payload: &mut [u8], replies: &mut [u8], pushed: &mut Pushed) {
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

    fn begin_frame(&mut self, pushed: &mut Pushed) {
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

    fn end_frame(&mut self, replies: &mut [u8], pushed: &mut Pushed) {
        self.in_frame = false;
        if self.opcode == CLOSE {
            self.closed = true;
            self.reply(CLOSE, replies, pushed);
        } else if self.opcode == PING {
            self.reply(PONG, replies, pushed);
        }
    }

    fn reply(&mut self, opcode: u8, replies: &mut [u8], pushed: &mut Pushed) {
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
}
