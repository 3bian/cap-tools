// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;

pub mod codes {
    pub const UNKNOWN_FLAG: &[u8] = b"C001";
    pub const FLAG_VALUE: &[u8] = b"C002";
    pub const TARGET: &[u8] = b"C004";
    pub const FILE: &[u8] = b"C006";
    pub const MALFORMED_OBJECT: &[u8] = b"K007";
    pub const FIRMWARE_FIT: &[u8] = b"S001";
    pub const NOT_BUILT: &[u8] = b"S002";
    pub const MESSAGE: &[u8] = b"S003";
    pub const INTERNAL: &[u8] = b"S004";
}

pub const MESSAGE: usize = 1024;
pub const HELP: usize = 2048;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Error {
    pub code: &'static [u8],
    pub status: ExitStatus,
    message: [u8; MESSAGE],
    message_length: usize,
    help: [u8; HELP],
    help_length: usize,
    has_help: bool,
}

fn append(buffer: &mut [u8], length: &mut usize, text: &[u8]) {
    let mut index = 0;
    while index < text.len() && *length < buffer.len() {
        buffer[*length] = text[index];
        *length += 1;
        index += 1;
    }
}

impl Error {
    pub fn new(status: ExitStatus, message: &[u8]) -> Error {
        let code = match status {
            ExitStatus::InputOutputFailed => codes::FILE,
            ExitStatus::InternalError => codes::INTERNAL,
            _ => codes::FLAG_VALUE,
        };
        let mut error = Error {
            code,
            status,
            message: [0; MESSAGE],
            message_length: 0,
            help: [0; HELP],
            help_length: 0,
            has_help: false,
        };
        append(&mut error.message, &mut error.message_length, message);
        error
    }

    pub fn of(status: ExitStatus, parts: &[&[u8]]) -> Error {
        let mut error = Error::new(status, b"");
        let mut index = 0;
        while index < parts.len() {
            append(&mut error.message, &mut error.message_length, parts[index]);
            index += 1;
        }
        error
    }

    pub fn from_input(code: i32) -> Error {
        let mut number = Number::new();
        number.signed(i64::from(code));
        Error::of(
            ExitStatus::InputOutputFailed,
            &[b"reading the input failed (error ", number.bytes(), b")"],
        )
    }

    pub fn from_output(code: i32) -> Error {
        let mut number = Number::new();
        number.signed(i64::from(code));
        Error::of(
            ExitStatus::InputOutputFailed,
            &[b"writing the output failed (error ", number.bytes(), b")"],
        )
    }

    pub fn input(message: &[u8]) -> Error {
        Error::new(ExitStatus::InputOutputFailed, message)
    }

    pub fn message(text: &[u8]) -> Error {
        Error::input(text).with_code(codes::MESSAGE)
    }

    pub fn not_built(what: &[u8]) -> Error {
        Error::of(ExitStatus::InternalError, &[what, b" is not built yet"])
            .with_code(codes::NOT_BUILT)
    }

    pub fn internal(message: &[u8]) -> Error {
        Error::new(ExitStatus::InternalError, message)
    }

    pub fn refused(message: &[u8]) -> Error {
        Error::new(ExitStatus::Refused, message)
    }

    pub fn with_code(self, code: &'static [u8]) -> Error {
        let mut error = self;
        error.code = code;
        error
    }

    pub fn with_help(self, help: &[u8]) -> Error {
        let mut error = self;
        error.help_length = 0;
        error.has_help = true;
        append(&mut error.help, &mut error.help_length, help);
        error
    }

    pub fn prefixed(self, text: &[u8]) -> Error {
        let mut error = self;
        error.message_length = 0;
        append(&mut error.message, &mut error.message_length, text);
        append(
            &mut error.message,
            &mut error.message_length,
            &self.message[..self.message_length],
        );
        error
    }

    pub fn text(&self) -> &[u8] {
        &self.message[..self.message_length]
    }

    pub fn help(&self) -> Option<&[u8]> {
        if self.has_help {
            Some(&self.help[..self.help_length])
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
pub struct Number {
    digits: [u8; 24],
    length: usize,
}

impl Number {
    pub fn new() -> Number {
        Number {
            digits: [0; 24],
            length: 0,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.digits[..self.length]
    }

    fn push(&mut self, byte: u8) {
        if self.length < self.digits.len() {
            self.digits[self.length] = byte;
            self.length += 1;
        }
    }

    pub fn decimal(&mut self, value: u64) {
        let mut reversed = [0u8; 20];
        let mut count = 0;
        let mut rest = value;
        loop {
            reversed[count] = b'0' + (rest % 10) as u8;
            count += 1;
            rest /= 10;
            if rest == 0 {
                break;
            }
        }
        while count > 0 {
            count -= 1;
            self.push(reversed[count]);
        }
    }

    pub fn signed(&mut self, value: i64) {
        if value < 0 {
            self.push(b'-');
        }
        self.decimal(value.unsigned_abs());
    }

    pub fn hex(&mut self, value: u64) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        self.push(b'0');
        self.push(b'x');
        let mut shift: i32 = 60;
        while shift > 0 && (value >> shift) & 0xf == 0 {
            shift -= 4;
        }
        while shift >= 0 {
            self.push(HEX[((value >> shift) & 0xf) as usize]);
            shift -= 4;
        }
    }

    pub fn of(value: u64) -> Number {
        let mut number = Number::new();
        number.decimal(value);
        number
    }

    pub fn of_hex(value: u64) -> Number {
        let mut number = Number::new();
        number.hex(value);
        number
    }
}

pub const PHRASE: usize = 1024;

#[derive(Clone, Copy)]
pub struct Phrase {
    bytes: [u8; PHRASE],
    length: usize,
}

impl Phrase {
    pub fn new() -> Phrase {
        Phrase {
            bytes: [0; PHRASE],
            length: 0,
        }
    }

    pub fn of(parts: &[&[u8]]) -> Phrase {
        let mut phrase = Phrase::new();
        let mut index = 0;
        while index < parts.len() {
            phrase.add(parts[index]);
            index += 1;
        }
        phrase
    }

    pub fn add(&mut self, text: &[u8]) {
        append(&mut self.bytes, &mut self.length, text);
    }

    pub fn byte(&mut self, byte: u8) {
        append(&mut self.bytes, &mut self.length, &[byte]);
    }

    pub fn decimal(&mut self, value: u64) {
        self.add(Number::of(value).bytes());
    }

    pub fn hex(&mut self, value: u64) {
        self.add(Number::of_hex(value).bytes());
    }

    pub fn clear(&mut self) {
        self.length = 0;
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}
