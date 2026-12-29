// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod framing;
pub mod pushed;

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::sha1;

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;
use crate::transport::base64;
pub use crate::transport::web_socket::framing::Framing;
pub use crate::transport::web_socket::pushed::Pushed;

pub const BINARY: u8 = 0x2;
pub const CLOSE: u8 = 0x8;
pub const HEADER_LIMIT: usize = 14;
pub const LEFTOVER_LIMIT: usize = 4096;
pub const PONG: u8 = 0xa;
pub const REPLY_LIMIT: usize = 512;
pub const TEXT: u8 = 0x1;

const CONTINUATION: u8 = 0x0;
const CONTROL_LIMIT: usize = 125;
const FINAL: u8 = 0x80;
const GLOBALLY_UNIQUE_IDENTIFIER: &[u8] = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11";
const HEAD_LIMIT: usize = 16 * 1024;
const KEY_LENGTH: usize = 28;
const LENGTH: u8 = 0x7f;
const LONG: u8 = 127;
const MASK: u8 = 0x80;
const MEDIUM: u8 = 126;
const OPCODE: u8 = 0x0f;
const PING: u8 = 0x9;
const RESERVED: u8 = 0x70;
const VERSION: &[u8] = b"13";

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

fn failed(what: &[u8], code: i32) -> Error {
    let mut number = Number::new();
    number.signed(i64::from(code));
    Error::of(
        ExitStatus::InputOutputFailed,
        &[what, b" (error ", number.bytes(), b")"],
    )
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

fn keep_rest(head: &Head, leftover: &mut [u8; LEFTOVER_LIMIT]) -> Result<usize, Error> {
    let rest = head.rest();
    if rest.len() > LEFTOVER_LIMIT {
        return Err(Error::input(b"too many bytes came with the handshake"));
    }
    leftover[..rest.len()].copy_from_slice(rest);
    Ok(rest.len())
}

fn lower(byte: u8) -> u8 {
    if byte >= b'A' && byte <= b'Z' {
        byte + 32
    } else {
        byte
    }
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
