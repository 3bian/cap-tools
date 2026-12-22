// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;

use crate::error::Error;
use crate::error::Number;
use crate::error::Phrase;

pub const WRITER: usize = 80 * 1024;
const DEPTH: u32 = 63;

fn damaged(position: usize, what: &[u8]) -> Error {
    Error::message(
        Phrase::of(&[
            b"the JSON is damaged at byte ",
            Number::of(position as u64).bytes(),
            b": ",
            what,
        ])
        .bytes(),
    )
}

pub fn skip_space(text: &[u8], at: usize) -> usize {
    let mut at = at;
    while at < text.len()
        && (text[at] == b' ' || text[at] == b'\t' || text[at] == b'\n' || text[at] == b'\r')
    {
        at += 1;
    }
    at
}

pub fn check(text: &[u8]) -> Result<(), Error> {
    let end = value_end(text, 0, 0)?;
    let end = skip_space(text, end);
    if end != text.len() {
        return Err(damaged(end, b"more after the value"));
    }
    Ok(())
}

pub fn value_end(text: &[u8], at: usize, depth: u32) -> Result<usize, Error> {
    let at = skip_space(text, at);
    if at >= text.len() {
        return Err(damaged(at, b"no value"));
    }
    if depth > 512 {
        return Err(damaged(at, b"too deep"));
    }
    match text[at] {
        b'{' => {
            let mut position = skip_space(text, at + 1);
            if position < text.len() && text[position] == b'}' {
                return Ok(position + 1);
            }
            loop {
                position = skip_space(text, position);
                if position >= text.len() || text[position] != b'"' {
                    return Err(damaged(position, b"a key that is not a string"));
                }
                position = string_end(text, position)?;
                position = skip_space(text, position);
                if position >= text.len() || text[position] != b':' {
                    return Err(damaged(position, b"no `:`"));
                }
                position = value_end(text, position + 1, depth + 1)?;
                position = skip_space(text, position);
                if position < text.len() && text[position] == b',' {
                    position += 1;
                } else if position < text.len() && text[position] == b'}' {
                    return Ok(position + 1);
                } else {
                    return Err(damaged(position, b"no `,` or `}`"));
                }
            }
        }
        b'[' => {
            let mut position = skip_space(text, at + 1);
            if position < text.len() && text[position] == b']' {
                return Ok(position + 1);
            }
            loop {
                position = value_end(text, position, depth + 1)?;
                position = skip_space(text, position);
                if position < text.len() && text[position] == b',' {
                    position += 1;
                } else if position < text.len() && text[position] == b']' {
                    return Ok(position + 1);
                } else {
                    return Err(damaged(position, b"no `,` or `]`"));
                }
            }
        }
        b'"' => string_end(text, at),
        b't' => word_end(text, at, b"true"),
        b'f' => word_end(text, at, b"false"),
        b'n' => word_end(text, at, b"null"),
        _ => {
            let mut position = at;
            while position < text.len() && is_number_byte(text[position]) {
                position += 1;
            }
            if position == at {
                return Err(damaged(at, b"not a value"));
            }
            Ok(position)
        }
    }
}

fn is_number_byte(byte: u8) -> bool {
    byte == b'-'
        || byte == b'+'
        || byte == b'.'
        || byte == b'e'
        || byte == b'E'
        || byte.is_ascii_digit()
}

fn word_end(text: &[u8], at: usize, word: &[u8]) -> Result<usize, Error> {
    if text.len() >= at + word.len() && &text[at..at + word.len()] == word {
        Ok(at + word.len())
    } else {
        Err(damaged(at, b"not a value"))
    }
}

fn string_end(text: &[u8], at: usize) -> Result<usize, Error> {
    let mut position = at + 1;
    while position < text.len() {
        match text[position] {
            b'"' => return Ok(position + 1),
            b'\\' => {
                if position + 1 >= text.len() {
                    break;
                }
                if text[position + 1] == b'u' {
                    let mut index = 0;
                    while index < 4 {
                        let digit = position + 2 + index;
                        if digit >= text.len() || !text[digit].is_ascii_hexdigit() {
                            return Err(damaged(position, b"a bad `\\u` escape"));
                        }
                        index += 1;
                    }
                    position += 6;
                } else {
                    match text[position + 1] {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => position += 2,
                        _ => return Err(damaged(position + 1, b"an unknown escape")),
                    }
                }
            }
            _ => position += 1,
        }
    }
    Err(damaged(position, b"a string with no end"))
}

pub fn member(text: &[u8], at: usize, key: &[u8]) -> Option<usize> {
    let at = skip_space(text, at);
    if at >= text.len() || text[at] != b'{' {
        return None;
    }
    let mut position = skip_space(text, at + 1);
    let mut name = [0u8; 64];
    while position < text.len() && text[position] == b'"' {
        let length = string(text, position, &mut name);
        let after = string_end(text, position).ok()?;
        let value = skip_space(text, skip_space(text, after) + 1);
        if length == Some(key.len()) && &name[..key.len()] == key {
            return Some(value);
        }
        position = skip_space(text, value_end(text, value, 0).ok()?);
        if position < text.len() && text[position] == b',' {
            position = skip_space(text, position + 1);
        } else {
            return None;
        }
    }
    None
}

pub fn path(text: &[u8], at: usize, keys: &[&[u8]]) -> Option<usize> {
    let mut position = at;
    let mut index = 0;
    while index < keys.len() {
        position = member(text, position, keys[index])?;
        index += 1;
    }
    Some(position)
}

pub fn first(text: &[u8], at: usize) -> Option<usize> {
    let at = skip_space(text, at);
    if at >= text.len() || text[at] != b'[' {
        return None;
    }
    let item = skip_space(text, at + 1);
    if item < text.len() && text[item] == b']' {
        return None;
    }
    Some(item)
}

pub fn next(text: &[u8], at: usize) -> Option<usize> {
    let end = skip_space(text, value_end(text, at, 0).ok()?);
    if end < text.len() && text[end] == b',' {
        Some(skip_space(text, end + 1))
    } else {
        None
    }
}

pub fn integer(text: &[u8], at: usize) -> Option<u64> {
    match signed(text, at)? {
        value if value >= 0 => Some(value as u64),
        _ => Some(0),
    }
}

pub fn signed(text: &[u8], at: usize) -> Option<i64> {
    let at = skip_space(text, at);
    let mut position = at;
    let negative = position < text.len() && text[position] == b'-';
    if negative {
        position += 1;
    }
    let start = position;
    while position < text.len() && text[position].is_ascii_digit() {
        position += 1;
    }
    if position == start {
        return None;
    }
    let magnitude = number::parse_decimal(&text[start..position], i64::MAX as u64)? as i64;
    Some(if negative { -magnitude } else { magnitude })
}

pub fn boolean(text: &[u8], at: usize) -> Option<bool> {
    let at = skip_space(text, at);
    if word_end(text, at, b"true").is_ok() {
        Some(true)
    } else if word_end(text, at, b"false").is_ok() {
        Some(false)
    } else {
        None
    }
}

pub fn string(text: &[u8], at: usize, out: &mut [u8]) -> Option<usize> {
    let at = skip_space(text, at);
    if at >= text.len() || text[at] != b'"' {
        return None;
    }
    let mut position = at + 1;
    let mut length = 0;
    while position < text.len() && text[position] != b'"' {
        let mut character = [0u8; 4];
        let count = if text[position] == b'\\' && position + 1 < text.len() {
            let escaped = text[position + 1];
            position += 2;
            match escaped {
                b'b' => put(&mut character, 8),
                b'f' => put(&mut character, 12),
                b'n' => put(&mut character, b'\n'),
                b'r' => put(&mut character, b'\r'),
                b't' => put(&mut character, b'\t'),
                b'u' => {
                    let code = hex4(text, position).unwrap_or(0xfffd);
                    position += 4;
                    utf8(code, &mut character)
                }
                other => put(&mut character, other),
            }
        } else {
            character[0] = text[position];
            position += 1;
            1
        };
        let mut index = 0;
        while index < count && length < out.len() {
            out[length] = character[index];
            length += 1;
            index += 1;
        }
    }
    Some(length)
}

pub fn string_is(text: &[u8], at: usize, expected: &[u8]) -> bool {
    let mut buffer = [0u8; 256];
    match string(text, at, &mut buffer) {
        Some(length) => {
            length == expected.len() && length <= buffer.len() && &buffer[..length] == expected
        }
        None => false,
    }
}

fn put(out: &mut [u8; 4], byte: u8) -> usize {
    out[0] = byte;
    1
}

fn hex4(text: &[u8], at: usize) -> Option<u32> {
    if at + 4 > text.len() {
        return None;
    }
    let mut value = 0u32;
    let mut index = 0;
    while index < 4 {
        let byte = text[at + index];
        let digit = if byte.is_ascii_digit() {
            byte - b'0'
        } else if byte >= b'a' && byte <= b'f' {
            byte - b'a' + 10
        } else if byte >= b'A' && byte <= b'F' {
            byte - b'A' + 10
        } else {
            return None;
        };
        value = (value << 4) | u32::from(digit);
        index += 1;
    }
    Some(value)
}

fn utf8(code: u32, out: &mut [u8; 4]) -> usize {
    let code = if code >= 0xd800 && code < 0xe000 {
        0xfffd
    } else {
        code
    };
    if code < 0x80 {
        out[0] = code as u8;
        1
    } else if code < 0x800 {
        out[0] = 0xc0 | (code >> 6) as u8;
        out[1] = 0x80 | (code & 0x3f) as u8;
        2
    } else {
        out[0] = 0xe0 | (code >> 12) as u8;
        out[1] = 0x80 | ((code >> 6) & 0x3f) as u8;
        out[2] = 0x80 | (code & 0x3f) as u8;
        3
    }
}

pub struct Writer {
    bytes: [u8; WRITER],
    length: usize,
    depth: u32,
    items: u64,
    after_key: bool,
    pub overflowed: bool,
}

impl Writer {
    pub fn new() -> Writer {
        Writer {
            bytes: [0; WRITER],
            length: 0,
            depth: 0,
            items: 0,
            after_key: false,
            overflowed: false,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn raw(&mut self, text: &[u8]) {
        if self.length + text.len() > WRITER {
            self.overflowed = true;
            return;
        }
        self.bytes[self.length..self.length + text.len()].copy_from_slice(text);
        self.length += text.len();
    }

    fn byte(&mut self, byte: u8) {
        if self.length < WRITER {
            self.bytes[self.length] = byte;
            self.length += 1;
        } else {
            self.overflowed = true;
        }
    }

    fn before_value(&mut self) {
        if self.after_key {
            self.after_key = false;
            return;
        }
        if self.depth > 0 {
            let bit = 1u64 << self.depth;
            if self.items & bit != 0 {
                self.byte(b',');
            }
            self.items |= bit;
        }
    }

    pub fn begin_object(&mut self) {
        self.before_value();
        self.byte(b'{');
        self.open();
    }

    pub fn end_object(&mut self) {
        self.close();
        self.byte(b'}');
    }

    pub fn begin_array(&mut self) {
        self.before_value();
        self.byte(b'[');
        self.open();
    }

    pub fn end_array(&mut self) {
        self.close();
        self.byte(b']');
    }

    fn open(&mut self) {
        if self.depth < DEPTH {
            self.depth += 1;
        }
        self.items &= !(1u64 << self.depth);
    }

    fn close(&mut self) {
        if self.depth > 0 {
            self.depth -= 1;
        }
    }

    pub fn key(&mut self, key: &[u8]) {
        self.before_value();
        self.quoted(key);
        self.byte(b':');
        self.after_key = true;
    }

    pub fn string(&mut self, text: &[u8]) {
        self.before_value();
        self.quoted(text);
    }

    pub fn integer(&mut self, value: u64) {
        self.before_value();
        let mut digits = [0u8; 20];
        let count = number::decimal(value, &mut digits);
        self.raw(&digits[..count]);
    }

    pub fn boolean(&mut self, value: bool) {
        self.before_value();
        self.raw(if value { b"true" } else { b"false" });
    }

    pub fn hex_string(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let count = number::hex(value, b"0x", &mut digits);
        self.string(&digits[..count]);
    }

    pub fn text_member(&mut self, key: &[u8], text: &[u8]) {
        self.key(key);
        self.string(text);
    }

    pub fn integer_member(&mut self, key: &[u8], value: u64) {
        self.key(key);
        self.integer(value);
    }

    pub fn boolean_member(&mut self, key: &[u8], value: bool) {
        self.key(key);
        self.boolean(value);
    }

    pub fn begin_string(&mut self) {
        self.before_value();
        self.byte(b'"');
    }

    pub fn string_piece(&mut self, text: &[u8]) {
        self.escaped(text);
    }

    pub fn end_string(&mut self) {
        self.byte(b'"');
    }

    fn quoted(&mut self, text: &[u8]) {
        self.byte(b'"');
        self.escaped(text);
        self.byte(b'"');
    }

    fn escaped(&mut self, text: &[u8]) {
        let mut index = 0;
        while index < text.len() {
            let byte = text[index];
            match byte {
                b'"' => self.raw(b"\\\""),
                b'\\' => self.raw(b"\\\\"),
                b'\n' => self.raw(b"\\n"),
                b'\r' => self.raw(b"\\r"),
                b'\t' => self.raw(b"\\t"),
                _ if byte < 0x20 => {
                    let digits = b"0123456789abcdef";
                    self.raw(b"\\u00");
                    self.byte(digits[usize::from(byte >> 4)]);
                    self.byte(digits[usize::from(byte & 0xf)]);
                }
                _ => self.byte(byte),
            }
            index += 1;
        }
    }
}
