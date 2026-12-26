// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::atom::Atom;
use cap_common::lisp::kind::Kind;
use cap_common::system::region;

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::error::Number;
use crate::error::codes;
use crate::protocol::message::FIELDS;
use crate::protocol::message::Messages;
use crate::protocol::message::NAME_LIMIT;
use crate::protocol::message::PAYLOAD;
use crate::protocol::message::Stamp;
use crate::protocol::message::Value;
use crate::protocol::sizes::MESSAGE_LIMIT;

pub const LINE_LIMIT: usize = 4 * PAYLOAD + 16 * 1024;

const HEX: &[u8; 16] = b"0123456789abcdef";
const WINDOW: usize = 1024;
const TOKEN: usize = 80;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Line {
    region: u32,
    length: usize,
    capacity: usize,
    pub overflowed: bool,
}

impl Line {
    pub fn create() -> Result<Line, Error> {
        match region::create(LINE_LIMIT) {
            Some(region) => Ok(Line {
                region,
                length: 0,
                capacity: LINE_LIMIT,
                overflowed: false,
            }),
            None => Err(Error::internal(b"a line buffer could not be made")),
        }
    }

    pub fn release(&mut self) {
        region::free(self.region);
    }

    pub fn clear(&mut self) {
        self.length = 0;
        self.overflowed = false;
    }

    pub fn length(&self) -> usize {
        self.length
    }

    pub fn push(&mut self, byte: u8) {
        if self.length >= self.capacity {
            self.overflowed = true;
            return;
        }
        region::set_byte(self.region, self.length, byte);
        self.length += 1;
    }

    pub fn extend(&mut self, bytes: &[u8]) {
        if self.length + bytes.len() > self.capacity {
            self.overflowed = true;
            return;
        }
        region::write(self.region, self.length, bytes);
        self.length += bytes.len();
    }

    pub fn read(&self, at: usize, out: &mut [u8]) -> usize {
        if at >= self.length {
            return 0;
        }
        let mut count = self.length - at;
        if count > out.len() {
            count = out.len();
        }
        region::read(self.region, at, &mut out[..count])
    }
}

pub fn encode(messages: &Messages, slot: u16, line: &mut Line) {
    line.extend(b"(msg ");
    match messages.stamp(slot) {
        Stamp::Count(count) => decimal(line, count),
        Stamp::At(count) => {
            line.extend(b"(at ");
            decimal(line, count);
            line.push(b')');
        }
        Stamp::Next => line.extend(b"nil"),
    }
    line.push(b' ');
    name(line, messages.channel(slot).as_bytes());
    line.push(b' ');
    name(line, messages.kind(slot).as_bytes());
    line.extend(b" {");
    let count = messages.count(slot);
    let mut index = 0;
    while index < count {
        let field = messages.field(slot, index);
        if index > 0 {
            line.extend(b", ");
        }
        line.push(b':');
        line.extend(field.name.as_bytes());
        line.push(b' ');
        match field.value {
            Value::Boolean(true) => line.extend(b"true"),
            Value::Boolean(false) => line.extend(b"false"),
            Value::Integer(integer) => hexadecimal(line, integer),
            Value::Text { start, length } => {
                line.push(b'"');
                let mut buffer = [0u8; 256];
                let mut done = 0;
                while done < length as usize {
                    let got = messages.payload(slot, start, length, done, &mut buffer);
                    if got == 0 {
                        break;
                    }
                    escaped(line, &buffer[..got]);
                    done += got;
                }
                line.push(b'"');
            }
            Value::Bytes { start, length } => {
                line.extend(b"(byte-array [");
                let mut buffer = [0u8; 256];
                let mut done = 0;
                while done < length as usize {
                    let got = messages.payload(slot, start, length, done, &mut buffer);
                    if got == 0 {
                        break;
                    }
                    let mut at = 0;
                    while at < got {
                        if done + at > 0 {
                            line.push(b' ');
                        }
                        decimal(line, u64::from(buffer[at]));
                        at += 1;
                    }
                    done += got;
                }
                line.extend(b"])");
            }
        }
        index += 1;
    }
    line.extend(b"})\n");
}

fn decimal(line: &mut Line, value: u64) {
    line.extend(Number::of(value).bytes());
}

fn hexadecimal(line: &mut Line, value: u64) {
    line.extend(b"0x");
    let mut shift: i32 = 60;
    while shift > 0 && (value >> shift) & 0xf == 0 {
        shift -= 4;
    }
    while shift >= 0 {
        line.push(HEX[((value >> shift) & 0xf) as usize]);
        shift -= 4;
    }
}

fn name(line: &mut Line, bytes: &[u8]) {
    let mut symbol = false;
    if let Ok(atom) = Atom::parse(bytes) {
        symbol =
            atom.kind == Kind::Symbol && bytes[0] != b':' && bytes[0] != b'~' && bytes[0] != b'^';
    }
    if symbol {
        line.extend(bytes);
    } else {
        line.push(b'"');
        escaped(line, bytes);
        line.push(b'"');
    }
}

fn escaped(line: &mut Line, bytes: &[u8]) {
    let mut index = 0;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'"' {
            line.extend(b"\\\"");
        } else if byte == b'\\' {
            line.extend(b"\\\\");
        } else if byte == b'\n' {
            line.extend(b"\\n");
        } else if byte == b'\t' {
            line.extend(b"\\t");
        } else if byte == b'\r' {
            line.extend(b"\\r");
        } else if byte <= 0x1f || byte == 0x7f {
            line.extend(b"\\x");
            line.push(HEX[usize::from(byte >> 4)]);
            line.push(HEX[usize::from(byte & 0xf)]);
            line.push(b';');
        } else {
            line.push(byte);
        }
        index += 1;
    }
}

fn refusal(parts: &[&[u8]]) -> Error {
    Error::of(ExitStatus::InputOutputFailed, parts).with_code(codes::MESSAGE)
}

#[derive(Clone, Copy)]
struct Token {
    bytes: [u8; TOKEN],
    length: usize,
    long: bool,
}

impl Token {
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}

fn delimiter(byte: u8) -> bool {
    byte == b' '
        || byte == b'\t'
        || byte == b'\n'
        || byte == b'\r'
        || byte == b'('
        || byte == b')'
        || byte == b'['
        || byte == b']'
        || byte == b'{'
        || byte == b'}'
        || byte == b','
        || byte == b'"'
        || byte == b';'
}

fn blank_byte(byte: u8) -> bool {
    byte == b' ' || byte == b'\t' || byte == b'\r' || byte == b'\n' || byte == b','
}

struct Cursor {
    region: u32,
    base: usize,
    at: usize,
    end: usize,
    window: [u8; WINDOW],
    window_at: usize,
    window_length: usize,
}

impl Cursor {
    fn peek(&mut self) -> Option<u8> {
        if self.at >= self.end {
            return None;
        }
        if self.at < self.window_at || self.at >= self.window_at + self.window_length {
            let mut count = self.end - self.at;
            if count > WINDOW {
                count = WINDOW;
            }
            self.window_at = self.at;
            self.window_length = region::read(self.region, self.at, &mut self.window[..count]);
            if self.window_length == 0 {
                return None;
            }
        }
        Some(self.window[self.at - self.window_at])
    }

    fn position(&self) -> u64 {
        (self.at - self.base) as u64 + 1
    }

    fn blank(&mut self) {
        while let Some(byte) = self.peek() {
            if !blank_byte(byte) {
                return;
            }
            self.at += 1;
        }
    }

    fn expect(&mut self, byte: u8) -> Result<(), Error> {
        if self.peek() == Some(byte) {
            self.at += 1;
            return Ok(());
        }
        Err(refusal(&[
            b"a message needs `",
            &[byte],
            b"` at byte ",
            Number::of(self.position()).bytes(),
        ]))
    }

    fn token(&mut self) -> Token {
        let mut token = Token {
            bytes: [0; TOKEN],
            length: 0,
            long: false,
        };
        while let Some(byte) = self.peek() {
            if delimiter(byte) {
                break;
            }
            if token.length < TOKEN {
                token.bytes[token.length] = byte;
                token.length += 1;
            } else {
                token.long = true;
            }
            self.at += 1;
        }
        token
    }

    fn integer(&mut self) -> Result<u64, Error> {
        let token = self.token();
        let text = token.as_bytes();
        let mut integer = false;
        let mut value: u128 = 0;
        let mut negative = false;
        if !token.long
            && let Ok(atom) = Atom::parse(text)
            && atom.kind == Kind::Integer
        {
            integer = true;
            value = atom.value;
            negative = atom.negative;
        }
        if !integer {
            return Err(refusal(&[b"`", text, b"` is not an integer"]));
        }
        if negative || value > u128::from(u64::MAX) {
            return Err(refusal(&[b"`", text, b"` does not fit 64 unsigned bits"]));
        }
        Ok(value as u64)
    }

    fn stamp(&mut self) -> Result<Stamp, Error> {
        if self.peek() == Some(b'(') {
            self.at += 1;
            self.blank();
            if self.token().as_bytes() != b"at" {
                return Err(Error::message(b"a listed stamp is `(at CYCLE)`"));
            }
            self.blank();
            let cycle = self.integer()?;
            self.blank();
            self.expect(b')')?;
            return Ok(Stamp::At(cycle));
        }
        let start = self.at;
        if self.token().as_bytes() == b"nil" {
            return Ok(Stamp::Next);
        }
        self.at = start;
        match self.integer() {
            Ok(cycle) => Ok(Stamp::Count(cycle)),
            Err(_) => Err(Error::message(b"a stamp is a cycle, `(at CYCLE)` or `nil`")),
        }
    }

    fn name(&mut self, what: &[u8], out: &mut [u8; NAME_LIMIT]) -> Result<usize, Error> {
        if self.peek() == Some(b'"') {
            self.at += 1;
            let mut length = 0;
            loop {
                let byte = match self.string_byte()? {
                    Some(byte) => byte,
                    None => return Ok(length),
                };
                if length >= NAME_LIMIT {
                    return Err(Messages::over_limit(what, NAME_LIMIT));
                }
                out[length] = byte;
                length += 1;
            }
        }
        let token = self.token();
        let text = token.as_bytes();
        let mut symbol = false;
        if let Ok(atom) = Atom::parse(text) {
            symbol = atom.kind == Kind::Symbol;
        }
        if !symbol {
            return Err(refusal(&[
                b"a message's ",
                what,
                b" is a symbol or a string",
            ]));
        }
        if token.long || text.len() > NAME_LIMIT {
            return Err(Messages::over_limit(what, NAME_LIMIT));
        }
        let mut index = 0;
        while index < text.len() {
            out[index] = text[index];
            index += 1;
        }
        Ok(text.len())
    }

    fn string_byte(&mut self) -> Result<Option<u8>, Error> {
        let byte = match self.peek() {
            Some(byte) => byte,
            None => return Err(Error::message(b"a string has no closing `\"`")),
        };
        self.at += 1;
        if byte == b'"' {
            return Ok(None);
        }
        if byte != b'\\' {
            return Ok(Some(byte));
        }
        let escape = match self.peek() {
            Some(escape) => escape,
            None => return Err(Error::message(b"a string ends in an escape")),
        };
        self.at += 1;
        match escape {
            b'a' => Ok(Some(7)),
            b'b' => Ok(Some(8)),
            b't' => Ok(Some(9)),
            b'n' => Ok(Some(10)),
            b'r' => Ok(Some(13)),
            b'"' => Ok(Some(b'"')),
            b'\\' => Ok(Some(b'\\')),
            b'x' => {
                let value = self.code_point()?;
                if value > 0x7f {
                    return Err(Error::message(b"a `\\x` escape in a name is not ASCII"));
                }
                Ok(Some(value as u8))
            }
            other => Err(refusal(&[b"`\\", &[other], b"` is not an escape"])),
        }
    }

    fn code_point(&mut self) -> Result<u32, Error> {
        let mut value: u32 = 0;
        let mut digits = 0;
        loop {
            let byte = match self.peek() {
                Some(byte) => byte,
                None => return Err(Error::message(b"a `\\x` escape has no `;`")),
            };
            self.at += 1;
            if byte == b';' {
                break;
            }
            let digit = if byte >= b'0' && byte <= b'9' {
                byte - b'0'
            } else if byte >= b'a' && byte <= b'f' {
                byte - b'a' + 10
            } else if byte >= b'A' && byte <= b'F' {
                byte - b'A' + 10
            } else {
                return Err(Error::message(b"a `\\x` escape is not hex"));
            };
            value = value * 16 + u32::from(digit);
            if value > 0x10_ffff {
                return Err(Error::message(b"a `\\x` escape is too large"));
            }
            digits += 1;
        }
        if digits == 0 || (value >= 0xd800 && value <= 0xdfff) {
            return Err(Error::message(b"a `\\x` escape is not a character"));
        }
        Ok(value)
    }

    fn string(&mut self, messages: &mut Messages, slot: u16, name: &[u8]) -> Result<(), Error> {
        self.expect(b'"')?;
        let start = messages.payload_used(slot);
        let mut piece = [0u8; 256];
        let mut length = 0;
        loop {
            let byte = match self.peek() {
                Some(byte) => byte,
                None => return Err(Error::message(b"a string has no closing `\"`")),
            };
            if byte == b'\\' {
                self.at += 1;
                if self.peek() == Some(b'x') {
                    self.at += 1;
                    let value = self.code_point()?;
                    let mut utf8 = [0u8; 4];
                    let count = utf8_of(value, &mut utf8);
                    let mut index = 0;
                    while index < count {
                        piece[length] = utf8[index];
                        length += 1;
                        index += 1;
                    }
                } else {
                    self.at -= 1;
                    if let Some(decoded) = self.string_byte()? {
                        piece[length] = decoded;
                        length += 1;
                    }
                }
            } else {
                self.at += 1;
                if byte == b'"' {
                    break;
                }
                piece[length] = byte;
                length += 1;
            }
            if length + 4 > piece.len() {
                if !messages.push_payload(slot, &piece[..length]) {
                    return Err(Messages::over_limit(b"a message's text", MESSAGE_LIMIT));
                }
                length = 0;
            }
        }
        if !messages.push_payload(slot, &piece[..length]) {
            return Err(Messages::over_limit(b"a message's text", MESSAGE_LIMIT));
        }
        if !utf8_valid(messages, slot, start) {
            return Err(Error::message(b"a string is not UTF-8"));
        }
        messages.close_text(slot, name, start);
        Ok(())
    }

    fn byte_array(&mut self, messages: &mut Messages, slot: u16, name: &[u8]) -> Result<(), Error> {
        self.blank();
        if self.token().as_bytes() != b"byte-array" {
            return Err(Error::message(b"a listed value is `(byte-array [..])`"));
        }
        self.blank();
        self.expect(b'[')?;
        let start = messages.payload_used(slot);
        let mut piece = [0u8; 256];
        let mut length = 0;
        let mut total = 0;
        loop {
            self.blank();
            if self.peek() == Some(b']') {
                self.at += 1;
                break;
            }
            let value = self.integer()?;
            if value > 255 {
                return Err(refusal(&[Number::of(value).bytes(), b" is not a byte"]));
            }
            piece[length] = value as u8;
            length += 1;
            total += 1;
            if total > MESSAGE_LIMIT {
                return Err(Messages::over_limit(b"a byte array", MESSAGE_LIMIT));
            }
            if length == piece.len() {
                if !messages.push_payload(slot, &piece[..length]) {
                    return Err(Messages::over_limit(b"a message's bytes", MESSAGE_LIMIT));
                }
                length = 0;
            }
        }
        if !messages.push_payload(slot, &piece[..length]) {
            return Err(Messages::over_limit(b"a message's bytes", MESSAGE_LIMIT));
        }
        self.blank();
        self.expect(b')')?;
        messages.close_bytes(slot, name, start);
        Ok(())
    }

    fn value(&mut self, messages: &mut Messages, slot: u16, name: &[u8]) -> Result<(), Error> {
        if self.peek() == Some(b'"') {
            return self.string(messages, slot, name);
        }
        if self.peek() == Some(b'(') {
            self.at += 1;
            return self.byte_array(messages, slot, name);
        }
        let start = self.at;
        let token = self.token();
        if !token.long
            && let Ok(atom) = Atom::parse(token.as_bytes())
            && atom.kind == Kind::Boolean
        {
            messages.boolean(slot, name, atom.value == 1);
            return Ok(());
        }
        self.at = start;
        let integer = self.integer()?;
        messages.integer(slot, name, integer);
        Ok(())
    }

    fn fields(&mut self, messages: &mut Messages, slot: u16) -> Result<(), Error> {
        loop {
            self.blank();
            if self.peek() == Some(b'}') {
                self.at += 1;
                return Ok(());
            }
            let token = self.token();
            let text = token.as_bytes();
            let mut keyword = false;
            if text.len() > 1
                && text[0] == b':'
                && let Ok(atom) = Atom::parse(text)
            {
                keyword = atom.kind == Kind::Symbol;
            }
            if !keyword {
                return Err(Error::message(
                    b"a message's field names are keywords, like `:bytes`",
                ));
            }
            let name = &text[1..];
            if token.long || name.len() > NAME_LIMIT {
                return Err(Messages::over_limit(b"a field name", NAME_LIMIT));
            }
            if messages.find(slot, name).is_some() {
                return Err(refusal(&[b"field `", name, b"` is repeated"]));
            }
            if messages.count(slot) >= FIELDS {
                return Err(Messages::over_limit(b"a message's fields", FIELDS));
            }
            self.blank();
            self.value(messages, slot, name)?;
        }
    }
}

fn utf8_of(value: u32, out: &mut [u8; 4]) -> usize {
    if value < 0x80 {
        out[0] = value as u8;
        1
    } else if value < 0x800 {
        out[0] = 0xc0 | (value >> 6) as u8;
        out[1] = 0x80 | (value & 0x3f) as u8;
        2
    } else if value < 0x1_0000 {
        out[0] = 0xe0 | (value >> 12) as u8;
        out[1] = 0x80 | ((value >> 6) & 0x3f) as u8;
        out[2] = 0x80 | (value & 0x3f) as u8;
        3
    } else {
        out[0] = 0xf0 | (value >> 18) as u8;
        out[1] = 0x80 | ((value >> 12) & 0x3f) as u8;
        out[2] = 0x80 | ((value >> 6) & 0x3f) as u8;
        out[3] = 0x80 | (value & 0x3f) as u8;
        4
    }
}

fn utf8_valid(messages: &Messages, slot: u16, start: usize) -> bool {
    let end = messages.payload_used(slot);
    let length = (end - start) as u32;
    let mut buffer = [0u8; 260];
    let mut done = 0;
    let mut owed = 0;
    while done < length as usize {
        let got = messages.payload(slot, start as u32, length, done, &mut buffer);
        if got == 0 {
            return false;
        }
        let mut index = 0;
        while index < got {
            let byte = buffer[index];
            if owed > 0 {
                if byte & 0xc0 != 0x80 {
                    return false;
                }
                owed -= 1;
            } else if byte < 0x80 {
            } else if byte & 0xe0 == 0xc0 && byte >= 0xc2 {
                owed = 1;
            } else if byte & 0xf0 == 0xe0 {
                owed = 2;
            } else if byte & 0xf8 == 0xf0 && byte <= 0xf4 {
                owed = 3;
            } else {
                return false;
            }
            index += 1;
        }
        done += got;
    }
    owed == 0
}

fn decode_into(
    region: u32,
    start: usize,
    end: usize,
    messages: &mut Messages,
    slot: u16,
) -> Result<(), Error> {
    let mut cursor = Cursor {
        region,
        base: start,
        at: start,
        end,
        window: [0; WINDOW],
        window_at: 0,
        window_length: 0,
    };
    cursor.blank();
    cursor.expect(b'(')?;
    cursor.blank();
    if cursor.token().as_bytes() != b"msg" {
        return Err(Error::message(b"a message starts with `(msg`"));
    }
    cursor.blank();
    let stamp = cursor.stamp()?;
    cursor.blank();
    let mut channel = [0u8; NAME_LIMIT];
    let channel_length = cursor.name(b"channel", &mut channel)?;
    cursor.blank();
    let mut kind = [0u8; NAME_LIMIT];
    let kind_length = cursor.name(b"kind", &mut kind)?;
    messages.begin(
        slot,
        stamp,
        &channel[..channel_length],
        &kind[..kind_length],
    );
    cursor.blank();
    if cursor.peek() == Some(b'{') {
        cursor.at += 1;
        cursor.fields(messages, slot)?;
        cursor.blank();
    }
    cursor.expect(b')')?;
    cursor.blank();
    match cursor.peek() {
        None => Ok(()),
        Some(b';') => Ok(()),
        Some(_) => Err(Error::message(b"a message line has more after its form")),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MessageDecoder {
    region: u32,
    capacity: usize,
    start: usize,
    end: usize,
    lines: u64,
    owned: bool,
}

impl MessageDecoder {
    pub fn create() -> Result<MessageDecoder, Error> {
        let capacity = 2 * LINE_LIMIT;
        match region::create(capacity) {
            Some(region) => Ok(MessageDecoder {
                region,
                capacity,
                start: 0,
                end: 0,
                lines: 0,
                owned: true,
            }),
            None => Err(Error::internal(b"a message decoder could not be made")),
        }
    }

    pub fn over(region: u32, length: usize) -> MessageDecoder {
        MessageDecoder {
            region,
            capacity: length,
            start: 0,
            end: length,
            lines: 0,
            owned: false,
        }
    }

    pub fn between(region: u32, start: usize, end: usize) -> MessageDecoder {
        MessageDecoder {
            region,
            capacity: end,
            start,
            end,
            lines: 0,
            owned: false,
        }
    }

    pub fn release(&mut self) {
        if self.owned {
            region::free(self.region);
        }
    }

    pub fn push(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.start > 0 {
            region::copy_within(self.region, self.start, 0, self.end - self.start);
            self.end -= self.start;
            self.start = 0;
        }
        if self.end + bytes.len() > self.capacity {
            return Err(refusal(&[
                b"line ",
                Number::of(self.lines + 1).bytes(),
                b" is over the limit of ",
                Number::of(LINE_LIMIT as u64).bytes(),
                b" bytes",
            ]));
        }
        region::write(self.region, self.end, bytes);
        self.end += bytes.len();
        Ok(())
    }

    pub fn is_pending(&self) -> bool {
        self.start < self.end
    }

    fn newline(&self) -> Option<usize> {
        let mut buffer = [0u8; WINDOW];
        let mut at = self.start;
        while at < self.end {
            let mut count = self.end - at;
            if count > WINDOW {
                count = WINDOW;
            }
            let got = region::read(self.region, at, &mut buffer[..count]);
            let mut index = 0;
            while index < got {
                if buffer[index] == b'\n' {
                    return Some(at + index);
                }
                index += 1;
            }
            if got == 0 {
                return None;
            }
            at += got;
        }
        None
    }

    pub fn next(&mut self, messages: &mut Messages) -> Result<Option<u16>, Error> {
        loop {
            let found = self.newline();
            if found.is_none() {
                if self.end - self.start > LINE_LIMIT {
                    return Err(refusal(&[
                        b"line ",
                        Number::of(self.lines + 1).bytes(),
                        b" is over the limit of ",
                        Number::of(LINE_LIMIT as u64).bytes(),
                        b" bytes",
                    ]));
                }
                return Ok(None);
            }
            let end = match found {
                Some(end) => end,
                None => return Ok(None),
            };
            let start = self.start;
            self.start = end + 1;
            if let Some(slot) = self.take(start, end, messages)? {
                return Ok(Some(slot));
            }
        }
    }

    pub fn finish(&mut self, messages: &mut Messages) -> Result<Option<u16>, Error> {
        let start = self.start;
        let end = self.end;
        self.start = end;
        if start == end {
            return Ok(None);
        }
        self.take(start, end, messages)
    }

    pub fn restart(&mut self) {
        self.start = 0;
        self.end = 0;
        self.lines = 0;
    }

    fn take(
        &mut self,
        start: usize,
        end: usize,
        messages: &mut Messages,
    ) -> Result<Option<u16>, Error> {
        self.lines += 1;
        let mut first = start;
        while first < end {
            let byte = region::byte(self.region, first);
            if byte != b' ' && byte != b'\t' && byte != b'\r' && byte != b',' {
                break;
            }
            first += 1;
        }
        if first == end || region::byte(self.region, first) == b';' {
            return Ok(None);
        }
        let slot = messages.allocate();
        match decode_into(self.region, start, end, messages, slot) {
            Ok(()) => Ok(Some(slot)),
            Err(error) => {
                messages.free(slot);
                Err(refusal(&[
                    b"line ",
                    Number::of(self.lines).bytes(),
                    b": ",
                    error.text(),
                ]))
            }
        }
    }
}

pub fn decode(line: &[u8], messages: &mut Messages) -> Result<u16, Error> {
    let mut decoder = MessageDecoder::create()?;
    let mut outcome = decoder.push(line);
    let mut slot = None;
    if outcome.is_ok() {
        match decoder.finish(messages) {
            Ok(found) => slot = found,
            Err(error) => outcome = Err(error),
        }
    }
    decoder.release();
    outcome?;
    match slot {
        Some(slot) => Ok(slot),
        None => Err(Error::message(b"the line holds no message")),
    }
}
