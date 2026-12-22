// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod cheriot;
pub mod y;

use cap_common::target::capabilities::Format as TargetFormat;
use cap_common::target::target::Target;
use cap_common::text::number::decimal;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Format {
    Cheriot,
    Y,
}

impl Format {
    pub fn from_target(target: &Target) -> Option<Format> {
        match target.capabilities.format {
            TargetFormat::Cheriot => Some(Format::Cheriot),
            TargetFormat::Y => Some(Format::Y),
            TargetFormat::None => None,
        }
    }

    pub fn granule_bytes(self) -> u64 {
        match self {
            Format::Cheriot => cheriot::GRANULE_BYTES,
            Format::Y => y::GRANULE_BYTES,
        }
    }

    pub fn representable_mask(self, length: u64) -> u64 {
        match self {
            Format::Cheriot => u64::from(cheriot::Capability::representable_mask(length as u32)),
            Format::Y => y::Capability::representable_mask(length),
        }
    }

    pub fn representable_length(self, length: u64) -> u64 {
        match self {
            Format::Cheriot => u64::from(cheriot::Capability::representable_length(length as u32)),
            Format::Y => y::Capability::representable_length(length),
        }
    }
}

pub const TEXT_BYTES: usize = 160;

#[derive(Clone, Copy)]
pub struct Text {
    bytes: [u8; TEXT_BYTES],
    length: usize,
}

const DIGITS_UPPER: &[u8; 16] = b"0123456789ABCDEF";
const DIGITS_LOWER: &[u8; 16] = b"0123456789abcdef";

impl Text {
    pub fn new() -> Text {
        Text {
            bytes: [0; TEXT_BYTES],
            length: 0,
        }
    }

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn clear(&mut self) {
        self.length = 0;
    }

    fn push(&mut self, byte: u8) {
        if self.length < TEXT_BYTES {
            self.bytes[self.length] = byte;
            self.length += 1;
        }
    }

    pub fn text(&mut self, text: &[u8]) {
        let mut i = 0;
        while i < text.len() {
            self.push(text[i]);
            i += 1;
        }
    }

    pub fn letters(&mut self, set: bool, text: &[u8]) {
        if set {
            self.text(text);
        }
    }

    pub fn flag(&mut self, set: bool, letter: u8) {
        if set {
            self.push(letter);
        } else {
            self.push(b'-');
        }
    }

    pub fn number(&mut self, value: u64) {
        let mut digits = [0u8; 20];
        let n = decimal(value, &mut digits);
        self.text(&digits[..n]);
    }

    fn hex_digits(&mut self, value: u128, minimum: usize, table: &[u8; 16]) {
        self.text(b"0x");
        let mut digits = [0u8; 32];
        let mut count = 0;
        let mut rest = value;
        while count < minimum || count == 0 || rest != 0 {
            digits[count] = table[(rest & 15) as usize];
            rest >>= 4;
            count += 1;
        }
        while count > 0 {
            count -= 1;
            self.push(digits[count]);
        }
    }

    pub fn hex(&mut self, value: u64, minimum: usize) {
        self.hex_digits(u128::from(value), minimum, DIGITS_UPPER);
    }

    pub fn hex_lower(&mut self, value: u128) {
        self.hex_digits(value, 0, DIGITS_LOWER);
    }
}
