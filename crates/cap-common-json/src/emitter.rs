// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::text_buf::TextBuf;

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
const MAX_DEPTH: u32 = 63;

pub struct Emitter<'a> {
    after_key: bool,
    buf: TextBuf<'a>,
    depth: u32,
    items: u64,
    overflowed: bool,
}

impl<'a> Emitter<'a> {
    pub fn as_slice(&self) -> &[u8] {
        self.buf.as_slice()
    }

    pub fn begin_array(&mut self) {
        self.before_value();
        self.push_byte(b'[');
        self.open();
    }

    pub fn begin_object(&mut self) {
        self.before_value();
        self.push_byte(b'{');
        self.open();
    }

    pub fn begin_string(&mut self) {
        self.before_value();
        self.push_byte(b'"');
    }

    pub fn bool_member(&mut self, key: &[u8], value: bool) {
        self.key(key);
        self.bool_value(value);
    }

    pub fn bool_value(&mut self, value: bool) {
        self.before_value();
        self.raw(if value { b"true" } else { b"false" });
    }

    pub fn clear(&mut self) {
        self.buf.clear();
        self.depth = 0;
        self.items = 0;
        self.after_key = false;
        self.overflowed = false;
    }

    pub fn end_array(&mut self) {
        self.close();
        self.push_byte(b']');
    }

    pub fn end_object(&mut self) {
        self.close();
        self.push_byte(b'}');
    }

    pub fn end_string(&mut self) {
        self.push_byte(b'"');
    }

    pub fn escaped_bytes(&mut self, text: &[u8]) {
        let mut i = 0usize;
        while i < text.len() {
            let byte = text[i];
            match byte {
                b'"' => self.raw(b"\\\""),
                b'\\' => self.raw(b"\\\\"),
                b'\n' => self.raw(b"\\n"),
                b'\r' => self.raw(b"\\r"),
                b'\t' => self.raw(b"\\t"),
                _ if byte < 0x20 => {
                    self.raw(b"\\u00");
                    self.push_byte(HEX_DIGITS[usize::from(byte >> 4)]);
                    self.push_byte(HEX_DIGITS[usize::from(byte & 0x0f)]);
                }
                _ => self.push_byte(byte),
            }
            i += 1;
        }
    }

    pub fn hex_member(&mut self, key: &[u8], value: u64) {
        self.key(key);
        self.hex_string(value);
    }

    pub fn hex_string(&mut self, value: u64) {
        let mut scratch = [0u8; 20];
        let mut t = TextBuf::new(&mut scratch);
        let _ = t.hex(b"0x", value);
        self.string_value(t.as_slice());
    }

    pub fn i64_member(&mut self, key: &[u8], value: i64) {
        self.key(key);
        self.i64_value(value);
    }

    pub fn i64_value(&mut self, value: i64) {
        self.before_value();
        if !self.buf.signed(value) {
            self.overflowed = true;
        }
    }

    pub fn is_empty(&self) -> bool {
        self.buf.is_empty()
    }

    pub fn key(&mut self, key: &[u8]) {
        self.before_value();
        self.quoted(key);
        self.push_byte(b':');
        self.after_key = true;
    }

    pub fn len(&self) -> usize {
        self.buf.len()
    }

    pub fn new(bytes: &'a mut [u8]) -> Emitter<'a> {
        Emitter {
            after_key: false,
            buf: TextBuf::new(bytes),
            depth: 0,
            items: 0,
            overflowed: false,
        }
    }

    pub fn null_member(&mut self, key: &[u8]) {
        self.key(key);
        self.null_value();
    }

    pub fn null_value(&mut self) {
        self.before_value();
        self.raw(b"null");
    }

    pub fn overflowed(&self) -> bool {
        self.overflowed
    }

    pub fn raw(&mut self, text: &[u8]) {
        if !self.buf.append(text) {
            self.overflowed = true;
        }
    }

    pub fn raw_member(&mut self, key: &[u8], raw_json: &[u8]) {
        self.key(key);
        self.raw_value(raw_json);
    }

    pub fn raw_value(&mut self, raw_json: &[u8]) {
        self.before_value();
        self.raw(raw_json);
    }

    pub fn string_member(&mut self, key: &[u8], text: &[u8]) {
        self.key(key);
        self.string_value(text);
    }

    pub fn string_piece(&mut self, text: &[u8]) {
        self.escaped_bytes(text);
    }

    pub fn string_value(&mut self, text: &[u8]) {
        self.before_value();
        self.quoted(text);
    }

    pub fn u64_member(&mut self, key: &[u8], value: u64) {
        self.key(key);
        self.u64_value(value);
    }

    pub fn u64_value(&mut self, value: u64) {
        self.before_value();
        if !self.buf.decimal(value) {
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
                self.push_byte(b',');
            }
            self.items |= bit;
        }
    }

    fn close(&mut self) {
        if self.depth > 0 {
            self.depth -= 1;
        }
    }

    fn open(&mut self) {
        if self.depth < MAX_DEPTH {
            self.depth += 1;
        }
        self.items &= !(1u64 << self.depth);
    }

    fn push_byte(&mut self, byte: u8) {
        if !self.buf.push(byte) {
            self.overflowed = true;
        }
    }

    fn quoted(&mut self, text: &[u8]) {
        self.push_byte(b'"');
        self.escaped_bytes(text);
        self.push_byte(b'"');
    }
}
