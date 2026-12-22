// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::builtin::Builtin;

pub const HEADER: usize = 32;
pub const TOKEN_HEADER: usize = 7;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Definition {
    pub function_like: bool,
    pub variadic: bool,
    pub parameters: usize,
    pub builtin: Builtin,
    pub file: u32,
    pub line: u32,
    pub column: u32,
    pub offset: u64,
    pub body: u64,
    pub end: u64,
}

impl Definition {
    pub fn new() -> Definition {
        Definition {
            function_like: false,
            variadic: false,
            parameters: 0,
            builtin: Builtin::None,
            file: 0,
            line: 0,
            column: 0,
            offset: 0,
            body: 0,
            end: 0,
        }
    }

    pub fn header(&self) -> [u8; HEADER] {
        let mut h = [0u8; HEADER];
        h[0] = self.function_like as u8;
        h[1] = self.variadic as u8;
        h[2] = self.parameters as u8;
        h[3] = self.builtin.code();
        let fields = [self.file, self.line, self.column];
        let mut i = 0;
        while i < 3 {
            let mut k = 0;
            while k < 4 {
                h[4 + 4 * i + k] = (fields[i] >> (8 * k)) as u8;
                k += 1;
            }
            i += 1;
        }
        let mut k = 0;
        while k < 8 {
            h[16 + k] = (self.end >> (8 * k)) as u8;
            h[24 + k] = (self.offset >> (8 * k)) as u8;
            k += 1;
        }
        h
    }

    pub fn from_header(h: &[u8; HEADER], body: u64) -> Definition {
        let mut d = Definition::new();
        d.function_like = h[0] != 0;
        d.variadic = h[1] != 0;
        d.parameters = h[2] as usize;
        d.builtin = Builtin::of(h[3]);
        let mut fields = [0u32; 3];
        let mut i = 0;
        while i < 3 {
            let mut k = 0;
            while k < 4 {
                fields[i] |= (h[4 + 4 * i + k] as u32) << (8 * k);
                k += 1;
            }
            i += 1;
        }
        d.file = fields[0];
        d.line = fields[1];
        d.column = fields[2];
        let mut k = 0;
        while k < 8 {
            d.end |= (h[16 + k] as u64) << (8 * k);
            d.offset |= (h[24 + k] as u64) << (8 * k);
            k += 1;
        }
        d.body = body;
        d
    }
}
