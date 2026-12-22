// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;

pub const COLUMNS: usize = 8;
pub const WORD: usize = 64;
pub const TEXT: usize = 256;

pub struct Rows {
    pub names: [[u8; WORD]; COLUMNS],
    pub name_lengths: [usize; COLUMNS],
    pub count: usize,
    pub numbers: [u64; COLUMNS],
    pub texts: [[u8; TEXT]; COLUMNS],
    pub text_lengths: [usize; COLUMNS],
    pub results: usize,
    at: u64,
    inside: bool,
}

fn space(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n' || c == b'\r' || c == b','
}

impl Rows {
    pub fn new() -> Rows {
        Rows {
            names: [[0; WORD]; COLUMNS],
            name_lengths: [0; COLUMNS],
            count: 0,
            numbers: [0; COLUMNS],
            texts: [[0; TEXT]; COLUMNS],
            text_lengths: [0; COLUMNS],
            results: 0,
            at: 0,
            inside: false,
        }
    }

    fn byte(&mut self, system: &mut System, input: &mut Input) -> Option<u8> {
        match input.byte(system, self.at) {
            Ok(Some(b)) => Some(b),
            _ => None,
        }
    }

    fn skip(&mut self, system: &mut System, input: &mut Input) -> Option<u8> {
        loop {
            let b = self.byte(system, input)?;
            if !space(b) {
                return Some(b);
            }
            self.at += 1;
        }
    }

    fn word(&mut self, system: &mut System, input: &mut Input, out: &mut [u8]) -> usize {
        let mut n = 0;
        while let Some(b) = self.byte(system, input) {
            if space(b) || b == b'[' || b == b']' || b == b'(' || b == b')' {
                break;
            }
            if n < out.len() {
                out[n] = b;
                n += 1;
            }
            self.at += 1;
        }
        n
    }

    pub fn column(&self, name: &[u8]) -> Option<usize> {
        let mut k = 0;
        while k < self.count {
            if &self.names[k][..self.name_lengths[k]] == name {
                return Some(k);
            }
            k += 1;
        }
        None
    }

    pub fn aggregate(&self) -> bool {
        if self.count == 0 {
            return false;
        }
        let n = &self.names[self.count - 1][..self.name_lengths[self.count - 1]];
        n.starts_with(b"count-")
            || n.starts_with(b"sum-")
            || n.starts_with(b"min-")
            || n.starts_with(b"max-")
    }

    pub fn text(&self, k: usize) -> &[u8] {
        &self.texts[k][..self.text_lengths[k]]
    }

    pub fn next(&mut self, system: &mut System, input: &mut Input) -> Option<bool> {
        let mut fresh = false;
        loop {
            let b = self.skip(system, input)?;
            if b == b')' {
                self.inside = false;
                self.at += 1;
                continue;
            }
            if b == b'[' && self.inside {
                self.at += 1;
                self.row(system, input)?;
                return Some(fresh);
            }
            if b != b'(' {
                return None;
            }
            self.at += 1;
            let mut head = [0u8; 16];
            let h = self.word(system, input, &mut head);
            let mut name = [0u8; 16];
            self.skip(system, input)?;
            self.word(system, input, &mut name);
            if &head[..h] == b"facts" {
                self.inside = true;
                continue;
            }
            if &head[..h] != b"relation" {
                return None;
            }
            if self.skip(system, input)? != b'[' {
                return None;
            }
            self.at += 1;
            self.count = 0;
            loop {
                let c = self.skip(system, input)?;
                if c == b']' {
                    self.at += 1;
                    break;
                }
                let mut w = [0u8; WORD];
                let n = self.word(system, input, &mut w);
                self.skip(system, input)?;
                let mut kind = [0u8; 16];
                self.word(system, input, &mut kind);
                if n == 0 {
                    return None;
                }
                if self.count < COLUMNS {
                    self.names[self.count] = w;
                    self.name_lengths[self.count] = n;
                    self.count += 1;
                }
            }
            if self.skip(system, input)? != b')' {
                return None;
            }
            self.at += 1;
            self.results += 1;
            fresh = true;
        }
    }

    fn row(&mut self, system: &mut System, input: &mut Input) -> Option<()> {
        let mut k = 0;
        loop {
            let b = self.skip(system, input)?;
            if b == b']' {
                self.at += 1;
                return Some(());
            }
            let slot = if k < COLUMNS { k } else { COLUMNS - 1 };
            self.numbers[slot] = 0;
            self.text_lengths[slot] = 0;
            if b == b'"' {
                self.at += 1;
                let mut n = 0;
                loop {
                    let mut c = self.byte(system, input)?;
                    self.at += 1;
                    if c == b'"' {
                        break;
                    }
                    if c == b'\\' {
                        c = self.byte(system, input)?;
                        self.at += 1;
                        if c == b'n' {
                            c = b'\n';
                        } else if c == b't' {
                            c = b'\t';
                        }
                    }
                    if n < TEXT {
                        self.texts[slot][n] = c;
                        n += 1;
                    }
                }
                self.text_lengths[slot] = n;
            } else {
                let mut w = [0u8; TEXT];
                let n = self.word(system, input, &mut w);
                if n == 0 {
                    return None;
                }
                self.texts[slot] = w;
                self.text_lengths[slot] = n;
                let mut value = 0u64;
                let mut digits = true;
                let mut i = 0;
                while i < n {
                    if !w[i].is_ascii_digit() {
                        digits = false;
                    } else {
                        value = value.wrapping_mul(10).wrapping_add((w[i] - b'0') as u64);
                    }
                    i += 1;
                }
                self.numbers[slot] = if digits { value } else { 0 };
            }
            k += 1;
        }
    }
}
