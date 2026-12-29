// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Number {
    pub(super) digits: [u8; 24],
    pub(super) length: usize,
}

impl Number {
    pub fn bytes(&self) -> &[u8] {
        &self.digits[..self.length]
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

    pub fn new() -> Number {
        Number {
            digits: [0; 24],
            length: 0,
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

    pub fn signed(&mut self, value: i64) {
        if value < 0 {
            self.push(b'-');
        }
        self.decimal(value.unsigned_abs());
    }

    pub(super) fn push(&mut self, byte: u8) {
        if self.length < self.digits.len() {
            self.digits[self.length] = byte;
            self.length += 1;
        }
    }
}
