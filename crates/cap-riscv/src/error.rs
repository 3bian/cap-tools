// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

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
pub mod number;
pub mod phrase;

use crate::cli::ExitStatus;
pub use crate::error::number::Number;
pub use crate::error::phrase::Phrase;

pub const HELP: usize = 2048;
pub const MESSAGE: usize = 1024;
pub const PHRASE: usize = 1024;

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

impl Error {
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

    pub fn help(&self) -> Option<&[u8]> {
        if self.has_help {
            Some(&self.help[..self.help_length])
        } else {
            None
        }
    }

    pub fn input(message: &[u8]) -> Error {
        Error::new(ExitStatus::InputOutputFailed, message)
    }

    pub fn internal(message: &[u8]) -> Error {
        Error::new(ExitStatus::InternalError, message)
    }

    pub fn message(text: &[u8]) -> Error {
        Error::input(text).with_code(codes::MESSAGE)
    }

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

    pub fn not_built(what: &[u8]) -> Error {
        Error::of(ExitStatus::InternalError, &[what, b" is not built yet"])
            .with_code(codes::NOT_BUILT)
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

    pub fn refused(message: &[u8]) -> Error {
        Error::new(ExitStatus::Refused, message)
    }

    pub fn text(&self) -> &[u8] {
        &self.message[..self.message_length]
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
}

fn append(buffer: &mut [u8], length: &mut usize, text: &[u8]) {
    let mut index = 0;
    while index < text.len() && *length < buffer.len() {
        buffer[*length] = text[index];
        *length += 1;
        index += 1;
    }
}
