// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::number::decimal;

const CAPACITY: usize = 65536;

pub struct OutBuf {
    bytes: [u8; CAPACITY],
    length: usize,
}

impl OutBuf {
    pub fn decimal(&mut self, system: &mut System, value: u64) {
        let mut text = [0u8; 24];
        let n = decimal(value, &mut text);
        self.put(system, &text[..n]);
    }

    pub fn flush(&mut self, system: &mut System) {
        let _ = system.write(File::OUTPUT, &self.bytes[..self.length]);
        self.length = 0;
    }

    pub fn hex(&mut self, system: &mut System, value: u64, digits: u32) {
        let mut text = [0u8; 16];
        let mut k = 0;
        while k < digits {
            let shift = (digits - 1 - k) * 4;
            let d = ((value >> shift) & 15) as u8;
            text[k as usize] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
            k += 1;
        }
        self.put(system, &text[..digits as usize]);
    }

    pub fn new() -> OutBuf {
        OutBuf {
            bytes: [0; CAPACITY],
            length: 0,
        }
    }

    pub fn put(&mut self, system: &mut System, b: &[u8]) {
        if self.length + b.len() > self.bytes.len() {
            self.flush(system);
        }
        if b.len() > self.bytes.len() {
            let _ = system.write(File::OUTPUT, b);
            return;
        }
        self.bytes[self.length..self.length + b.len()].copy_from_slice(b);
        self.length += b.len();
    }
}
