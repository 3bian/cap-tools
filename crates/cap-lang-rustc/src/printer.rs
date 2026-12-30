// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::problem::Problem;

pub const SIZE: usize = 1048576;

pub struct Printer {
    pub output: Output,
    bytes: [u8; SIZE],
    length: usize,
    base: u64,
    pub silent: bool,
}

impl Printer {
    pub fn byte(&self, at: u64) -> u8 {
        self.bytes[self.index(at)]
    }

    pub fn copy(&mut self, from: u64, to: u64) -> Result<(), Problem> {
        let (a, b) = (self.index(from), self.index(to));
        if self.length + (b - a) > SIZE {
            return Err(full());
        }
        let mut i = a;
        while i < b {
            self.bytes[self.length] = self.bytes[i];
            self.length += 1;
            i += 1;
        }
        Ok(())
    }

    pub fn empty(&self) -> bool {
        self.length == 0
    }

    pub fn flush(&mut self, system: &mut System, keep: bool) -> Result<(), Problem> {
        if keep
            && !self.silent
            && self
                .output
                .write(system, &self.bytes[..self.length])
                .is_err()
        {
            return Err(Problem::Unwritten);
        }
        self.base += self.length as u64;
        self.length = 0;
        Ok(())
    }

    fn index(&self, at: u64) -> usize {
        if at < self.base {
            0
        } else {
            (at - self.base) as usize
        }
    }

    pub fn insert(&mut self, at: u64, text: &[u8]) -> Result<(), Problem> {
        if self.length + text.len() > SIZE {
            return Err(full());
        }
        let at = self.index(at);
        let mut i = self.length;
        while i > at {
            self.bytes[i - 1 + text.len()] = self.bytes[i - 1];
            i -= 1;
        }
        let mut k = 0;
        while k < text.len() {
            self.bytes[at + k] = text[k];
            k += 1;
        }
        self.length += text.len();
        Ok(())
    }

    pub fn line(&mut self, depth: u32) -> Result<(), Problem> {
        while self.length > 0 && self.bytes[self.length - 1] == b' ' {
            self.length -= 1;
        }
        self.token(b"\n")?;
        let mut i = 0;
        while i < depth {
            self.token(b"  ")?;
            i += 1;
        }
        Ok(())
    }

    pub fn mark(&self) -> u64 {
        self.base + self.length as u64
    }

    pub fn new(output: Output) -> Printer {
        Printer {
            output,
            bytes: [0; SIZE],
            length: 0,
            base: 0,
            silent: false,
        }
    }

    pub fn remove(&mut self, at: u64, n: usize) {
        let at = self.index(at);
        let mut i = at;
        while i + n < self.length {
            self.bytes[i] = self.bytes[i + n];
            i += 1;
        }
        self.length -= n;
    }

    fn reverse(&mut self, from: usize, to: usize) {
        let (mut a, mut b) = (from, to);
        while a + 1 < b {
            let t = self.bytes[a];
            self.bytes[a] = self.bytes[b - 1];
            self.bytes[b - 1] = t;
            a += 1;
            b -= 1;
        }
    }

    pub fn rotate(&mut self, at: u64, middle: u64) {
        let (a, m, e) = (self.index(at), self.index(middle), self.length);
        self.reverse(a, m);
        self.reverse(m, e);
        self.reverse(a, e);
    }

    pub fn since(&self, at: u64) -> &[u8] {
        &self.bytes[self.index(at)..self.length]
    }

    pub fn token(&mut self, text: &[u8]) -> Result<(), Problem> {
        if self.length + text.len() > SIZE {
            return Err(full());
        }
        let mut i = 0;
        while i < text.len() {
            self.bytes[self.length + i] = text[i];
            i += 1;
        }
        self.length += text.len();
        Ok(())
    }

    pub fn truncate(&mut self, at: u64) {
        self.length = self.index(at);
    }
}

fn full() -> Problem {
    Problem::Full
}
