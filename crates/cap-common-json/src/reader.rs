// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::byte_stream::ByteStream;
use cap_common::text::number::parse_decimal;

use crate::parse_error::ParseError;
use crate::span::Span;

pub const MAX_DEPTH: u32 = 512;

#[derive(Clone, Copy)]
pub struct Reader<'a> {
    depth: u32,
    stream: ByteStream<'a>,
}

impl<'a> Reader<'a> {
    pub fn array_first(&self, array_offset: usize) -> Option<Span> {
        let mut r = Reader::at(self.stream.bytes(), array_offset);
        r.skip_ws();
        if !r.stream.eat_byte(b'[') {
            return None;
        }
        r.skip_ws();
        if r.stream.peek() == Some(b']') {
            return None;
        }
        r.parse_value().ok()
    }

    pub fn array_next(&self, elem_offset: usize) -> Option<Span> {
        let mut r = Reader::at(self.stream.bytes(), elem_offset);
        let _ = r.parse_value().ok()?;
        r.skip_ws();
        if !r.stream.eat_byte(b',') {
            return None;
        }
        r.parse_value().ok()
    }

    pub fn at(bytes: &'a [u8], offset: usize) -> Reader<'a> {
        let mut stream = ByteStream::new(bytes);
        let _ = stream.advance(offset);
        Reader { depth: 0, stream }
    }

    pub fn check(bytes: &'a [u8]) -> Result<Span, ParseError> {
        let mut r = Reader::new(bytes);
        r.parse_document()
    }

    pub fn decode_bool(&self, offset: usize) -> Option<bool> {
        let mut r = Reader::at(self.stream.bytes(), offset);
        r.parse_boolean().ok()
    }

    pub fn decode_i64(&self, offset: usize) -> Option<i64> {
        let mut r = Reader::at(self.stream.bytes(), offset);
        r.skip_ws();
        let negative = r.stream.eat_byte(b'-');
        let digits = r.stream.take_while(is_digit);
        if digits.is_empty() {
            return None;
        }
        if let Some(next) = r.stream.peek()
            && !is_value_delim(next)
        {
            return None;
        }
        if negative {
            let max_neg = (i64::MAX as u64) + 1;
            let mag = parse_decimal(digits, max_neg)?;
            if mag == max_neg {
                Some(i64::MIN)
            } else {
                Some(-(mag as i64))
            }
        } else {
            let mag = parse_decimal(digits, i64::MAX as u64)?;
            Some(mag as i64)
        }
    }

    pub fn decode_string(&self, offset: usize, out: &mut [u8]) -> Option<usize> {
        let mut r = Reader::at(self.stream.bytes(), offset);
        r.skip_ws();
        if !r.stream.eat_byte(b'"') {
            return None;
        }
        let mut len = 0usize;
        while let Some(b) = r.stream.next() {
            if b == b'"' {
                return Some(len);
            }
            if b == b'\\' {
                let mut unit = [0u8; 4];
                let count = decode_escape_unit(&mut r.stream, &mut unit)?;
                if len + count > out.len() {
                    return None;
                }
                let mut i = 0;
                while i < count {
                    out[len] = unit[i];
                    len += 1;
                    i += 1;
                }
            } else {
                if len >= out.len() {
                    return None;
                }
                out[len] = b;
                len += 1;
            }
        }
        None
    }

    pub fn decode_u64(&self, offset: usize) -> Option<u64> {
        let mut r = Reader::at(self.stream.bytes(), offset);
        r.skip_ws();
        let digits = r.stream.take_while(is_digit);
        if digits.is_empty() {
            return None;
        }
        if let Some(next) = r.stream.peek()
            && !is_value_delim(next)
        {
            return None;
        }
        parse_decimal(digits, u64::MAX)
    }

    pub fn find_member(&self, object_offset: usize, key: &[u8]) -> Option<Span> {
        let mut r = Reader::at(self.stream.bytes(), object_offset);
        r.skip_ws();
        if !r.stream.eat_byte(b'{') {
            return None;
        }
        r.skip_ws();
        if r.stream.peek() == Some(b'}') {
            return None;
        }
        loop {
            let (key_span, val_span) = r.parse_member().ok()?;
            if self.string_equals(key_span.start, key) {
                return Some(val_span);
            }
            r.skip_ws();
            if r.stream.eat_byte(b',') {
                continue;
            }
            return None;
        }
    }

    pub fn find_path(&self, object_offset: usize, keys: &[&[u8]]) -> Option<Span> {
        if keys.is_empty() {
            let mut r = Reader::at(self.stream.bytes(), object_offset);
            return r.parse_value().ok();
        }
        let mut current = object_offset;
        let mut last = Span::new(object_offset, object_offset);
        let mut i = 0;
        while i < keys.len() {
            let span = self.find_member(current, keys[i])?;
            current = span.start;
            last = span;
            i += 1;
        }
        Some(last)
    }

    pub fn is_empty(&self) -> bool {
        self.stream.is_empty()
    }

    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader {
            depth: 0,
            stream: ByteStream::new(bytes),
        }
    }

    pub fn offset(&self) -> usize {
        self.stream.offset()
    }

    pub fn parse_array(&mut self) -> Result<Span, ParseError> {
        self.skip_ws();
        let start = self.stream.offset();
        if !self.stream.eat_byte(b'[') {
            return Err(ParseError::new(start, b"expected `[`"));
        }
        self.enter()?;
        self.skip_ws();
        if self.stream.eat_byte(b']') {
            self.leave();
            return Ok(Span::new(start, self.stream.offset()));
        }
        loop {
            let _ = self.parse_value()?;
            self.skip_ws();
            if self.stream.eat_byte(b',') {
                continue;
            }
            if self.stream.eat_byte(b']') {
                self.leave();
                return Ok(Span::new(start, self.stream.offset()));
            }
            self.leave();
            return Err(ParseError::new(self.stream.offset(), b"expected `,` or `]`"));
        }
    }

    pub fn parse_boolean(&mut self) -> Result<bool, ParseError> {
        self.skip_ws();
        if self.stream.eat(b"true") {
            Ok(true)
        } else if self.stream.eat(b"false") {
            Ok(false)
        } else {
            Err(ParseError::new(self.stream.offset(), b"expected boolean"))
        }
    }

    pub fn parse_document(&mut self) -> Result<Span, ParseError> {
        self.skip_ws();
        let span = self.parse_value()?;
        self.skip_ws();
        if !self.stream.is_empty() {
            return Err(ParseError::new(
                self.stream.offset(),
                b"trailing bytes after JSON value",
            ));
        }
        Ok(span)
    }

    pub fn parse_exponent(&mut self) -> Result<Span, ParseError> {
        let start = self.stream.offset();
        if !self.stream.eat_byte(b'e') && !self.stream.eat_byte(b'E') {
            return Err(ParseError::new(start, b"expected exponent"));
        }
        let _ = self.stream.eat_byte(b'+') || self.stream.eat_byte(b'-');
        let digits = self.stream.take_while(is_digit);
        if digits.is_empty() {
            return Err(ParseError::new(
                self.stream.offset(),
                b"expected exponent digit",
            ));
        }
        Ok(Span::new(start, self.stream.offset()))
    }

    pub fn parse_fraction(&mut self) -> Result<Span, ParseError> {
        let start = self.stream.offset();
        if !self.stream.eat_byte(b'.') {
            return Err(ParseError::new(start, b"expected `.`"));
        }
        let digits = self.stream.take_while(is_digit);
        if digits.is_empty() {
            return Err(ParseError::new(
                self.stream.offset(),
                b"expected fraction digit",
            ));
        }
        Ok(Span::new(start, self.stream.offset()))
    }

    pub fn parse_integer(&mut self) -> Result<Span, ParseError> {
        let start = self.stream.offset();
        match self.stream.peek() {
            Some(b'0') => {
                let _ = self.stream.advance(1);
                if let Some(next) = self.stream.peek()
                    && next.is_ascii_digit()
                {
                    return Err(ParseError::new(
                        self.stream.offset(),
                        b"leading zero in number",
                    ));
                }
                Ok(Span::new(start, self.stream.offset()))
            }
            Some(b) if b >= b'1' && b <= b'9' => {
                let _ = self.stream.advance(1);
                self.stream.skip_while(is_digit);
                Ok(Span::new(start, self.stream.offset()))
            }
            _ => Err(ParseError::new(start, b"expected integer digit")),
        }
    }

    pub fn parse_member(&mut self) -> Result<(Span, Span), ParseError> {
        self.skip_ws();
        let key = self.parse_string()?;
        self.skip_ws();
        if !self.stream.eat_byte(b':') {
            return Err(ParseError::new(self.stream.offset(), b"expected `:`"));
        }
        let value = self.parse_value()?;
        Ok((key, value))
    }

    pub fn parse_null(&mut self) -> Result<(), ParseError> {
        self.skip_ws();
        if self.stream.eat(b"null") {
            Ok(())
        } else {
            Err(ParseError::new(self.stream.offset(), b"expected `null`"))
        }
    }

    pub fn parse_number(&mut self) -> Result<Span, ParseError> {
        self.skip_ws();
        let start = self.stream.offset();
        let _ = self.stream.eat_byte(b'-');
        let _ = self.parse_integer()?;
        if self.stream.peek() == Some(b'.') {
            let _ = self.parse_fraction()?;
        }
        if self.stream.peek() == Some(b'e') || self.stream.peek() == Some(b'E') {
            let _ = self.parse_exponent()?;
        }
        Ok(Span::new(start, self.stream.offset()))
    }

    pub fn parse_object(&mut self) -> Result<Span, ParseError> {
        self.skip_ws();
        let start = self.stream.offset();
        if !self.stream.eat_byte(b'{') {
            return Err(ParseError::new(start, b"expected `{`"));
        }
        self.enter()?;
        self.skip_ws();
        if self.stream.eat_byte(b'}') {
            self.leave();
            return Ok(Span::new(start, self.stream.offset()));
        }
        loop {
            let _ = self.parse_member()?;
            self.skip_ws();
            if self.stream.eat_byte(b',') {
                continue;
            }
            if self.stream.eat_byte(b'}') {
                self.leave();
                return Ok(Span::new(start, self.stream.offset()));
            }
            self.leave();
            return Err(ParseError::new(self.stream.offset(), b"expected `,` or `}`"));
        }
    }

    pub fn parse_string(&mut self) -> Result<Span, ParseError> {
        self.skip_ws();
        let start = self.stream.offset();
        if !self.stream.eat_byte(b'"') {
            return Err(ParseError::new(start, b"expected string"));
        }
        while let Some(b) = self.stream.next() {
            if b == b'"' {
                return Ok(Span::new(start, self.stream.offset()));
            }
            if b == b'\\' {
                self.parse_escape()?;
            } else if b < 0x20 {
                return Err(ParseError::new(
                    self.stream.offset() - 1,
                    b"unescaped control character in string",
                ));
            }
        }
        Err(ParseError::new(
            self.stream.offset(),
            b"unterminated string",
        ))
    }

    pub fn parse_value(&mut self) -> Result<Span, ParseError> {
        self.skip_ws();
        let start = self.stream.offset();
        match self.stream.peek() {
            Some(b'{') => self.parse_object(),
            Some(b'[') => self.parse_array(),
            Some(b'"') => self.parse_string(),
            Some(b't') | Some(b'f') => {
                let _ = self.parse_boolean()?;
                Ok(Span::new(start, self.stream.offset()))
            }
            Some(b'n') => {
                self.parse_null()?;
                Ok(Span::new(start, self.stream.offset()))
            }
            Some(b'-') => self.parse_number(),
            Some(b) if b.is_ascii_digit() => self.parse_number(),
            Some(_) => Err(ParseError::new(start, b"not a JSON value")),
            None => Err(ParseError::new(start, b"no JSON value")),
        }
    }

    pub fn skip_ws(&mut self) {
        self.stream.skip_while(is_json_ws);
    }

    pub fn stream(&self) -> ByteStream<'a> {
        self.stream
    }

    pub fn string_equals(&self, offset: usize, expected: &[u8]) -> bool {
        let mut r = Reader::at(self.stream.bytes(), offset);
        r.skip_ws();
        if !r.stream.eat_byte(b'"') {
            return false;
        }
        let mut matched = 0usize;
        while let Some(b) = r.stream.next() {
            if b == b'"' {
                return matched == expected.len();
            }
            if b == b'\\' {
                let mut unit = [0u8; 4];
                let count = match decode_escape_unit(&mut r.stream, &mut unit) {
                    Some(c) => c,
                    None => return false,
                };
                if matched + count > expected.len() {
                    return false;
                }
                let mut i = 0;
                while i < count {
                    if expected[matched] != unit[i] {
                        return false;
                    }
                    matched += 1;
                    i += 1;
                }
            } else {
                if matched >= expected.len() || expected[matched] != b {
                    return false;
                }
                matched += 1;
            }
        }
        false
    }

    fn enter(&mut self) -> Result<(), ParseError> {
        if self.depth >= MAX_DEPTH {
            return Err(ParseError::new(
                self.stream.offset(),
                b"JSON nesting too deep",
            ));
        }
        self.depth += 1;
        Ok(())
    }

    fn leave(&mut self) {
        if self.depth > 0 {
            self.depth -= 1;
        }
    }

    fn parse_escape(&mut self) -> Result<(), ParseError> {
        let pos = self.stream.offset();
        match self.stream.next() {
            Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => Ok(()),
            Some(b'u') => {
                if parse_hex4(&mut self.stream).is_some() {
                    Ok(())
                } else {
                    Err(ParseError::new(pos, b"invalid `\\u` escape"))
                }
            }
            Some(_) => Err(ParseError::new(pos, b"unknown string escape")),
            None => Err(ParseError::new(pos, b"unterminated string")),
        }
    }
}

fn decode_escape_unit(stream: &mut ByteStream<'_>, out: &mut [u8; 4]) -> Option<usize> {
    match stream.next()? {
        b'"' => {
            out[0] = b'"';
            Some(1)
        }
        b'\\' => {
            out[0] = b'\\';
            Some(1)
        }
        b'/' => {
            out[0] = b'/';
            Some(1)
        }
        b'b' => {
            out[0] = 0x08;
            Some(1)
        }
        b'f' => {
            out[0] = 0x0c;
            Some(1)
        }
        b'n' => {
            out[0] = b'\n';
            Some(1)
        }
        b'r' => {
            out[0] = b'\r';
            Some(1)
        }
        b't' => {
            out[0] = b'\t';
            Some(1)
        }
        b'u' => {
            let code = parse_hex4(stream)?;
            Some(encode_utf8(code, out))
        }
        _ => None,
    }
}

fn encode_utf8(code: u32, out: &mut [u8; 4]) -> usize {
    let cp = if code >= 0xd800 && code < 0xe000 {
        0xfffd
    } else {
        code
    };
    if cp < 0x80 {
        out[0] = cp as u8;
        1
    } else if cp < 0x800 {
        out[0] = 0xc0 | (cp >> 6) as u8;
        out[1] = 0x80 | (cp & 0x3f) as u8;
        2
    } else {
        out[0] = 0xe0 | (cp >> 12) as u8;
        out[1] = 0x80 | ((cp >> 6) & 0x3f) as u8;
        out[2] = 0x80 | (cp & 0x3f) as u8;
        3
    }
}

fn hex_value(b: u8) -> Option<u32> {
    if b.is_ascii_digit() {
        Some(u32::from(b - b'0'))
    } else if b >= b'a' && b <= b'f' {
        Some(u32::from(b - b'a' + 10))
    } else if b >= b'A' && b <= b'F' {
        Some(u32::from(b - b'A' + 10))
    } else {
        None
    }
}

fn is_digit(b: u8) -> bool {
    b.is_ascii_digit()
}

fn is_json_ws(b: u8) -> bool {
    b == b' ' || b == b'\t' || b == b'\r' || b == b'\n'
}

fn is_value_delim(b: u8) -> bool {
    is_json_ws(b) || b == b',' || b == b'}' || b == b']'
}

fn parse_hex4(stream: &mut ByteStream<'_>) -> Option<u32> {
    let mut value = 0u32;
    let mut i = 0;
    while i < 4 {
        let d = hex_value(stream.next()?)?;
        value = (value << 4) | d;
        i += 1;
    }
    Some(value)
}
