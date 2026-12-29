// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::COMMAND_ARGUMENTS;
use super::COMMAND_BYTES;

#[derive(Clone, Copy)]
pub struct Command {
    pub(super) bytes: [u8; COMMAND_BYTES],
    pub(super) ends: [usize; COMMAND_ARGUMENTS],
    pub(super) count: usize,
    pub overflowed: bool,
}

impl Command {
    pub fn arguments<'a>(&'a self, list: &mut [&'a [u8]; COMMAND_ARGUMENTS]) -> usize {
        let mut index = 1;
        while index < self.count {
            list[index - 1] = self.get(index);
            index += 1;
        }
        if self.count == 0 { 0 } else { self.count - 1 }
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn get(&self, index: usize) -> &[u8] {
        let start = if index == 0 { 0 } else { self.ends[index - 1] };
        &self.bytes[start..self.ends[index]]
    }

    pub fn is(&self, expected: &[&[u8]]) -> bool {
        if expected.len() != self.count {
            return false;
        }
        let mut index = 0;
        while index < self.count {
            if self.get(index) != expected[index] {
                return false;
            }
            index += 1;
        }
        true
    }

    pub fn new(program: &[u8]) -> Command {
        let mut command = Command {
            bytes: [0; COMMAND_BYTES],
            ends: [0; COMMAND_ARGUMENTS],
            count: 0,
            overflowed: false,
        };
        command.push(program);
        command
    }

    pub fn program(&self) -> &[u8] {
        self.get(0)
    }

    pub fn push(&mut self, argument: &[u8]) {
        self.push_parts(&[argument]);
    }

    pub fn push_parts(&mut self, parts: &[&[u8]]) {
        if self.count == COMMAND_ARGUMENTS {
            self.overflowed = true;
            return;
        }
        let mut end = if self.count == 0 {
            0
        } else {
            self.ends[self.count - 1]
        };
        let mut part = 0;
        while part < parts.len() {
            let text = parts[part];
            if end + text.len() > COMMAND_BYTES {
                self.overflowed = true;
                return;
            }
            let mut index = 0;
            while index < text.len() {
                self.bytes[end] = text[index];
                end += 1;
                index += 1;
            }
            part += 1;
        }
        self.ends[self.count] = end;
        self.count += 1;
    }
}
