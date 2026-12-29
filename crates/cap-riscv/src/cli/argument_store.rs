// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use super::ARGUMENTS;
use super::ARGUMENT_BYTES;

pub struct ArgumentStore {
    pub(super) bytes: [u8; ARGUMENT_BYTES],
    pub(super) ends: [usize; ARGUMENTS],
    pub(super) count: usize,
    pub(super) overflowed: bool,
}

impl ArgumentStore {
    pub fn list<'a>(&'a self, list: &mut [&'a [u8]; ARGUMENTS]) -> usize {
        let mut index = 0;
        while index < self.count {
            let start = if index == 0 { 0 } else { self.ends[index - 1] };
            list[index] = &self.bytes[start..self.ends[index]];
            index += 1;
        }
        self.count
    }

    pub fn load(&mut self, system: &mut System) {
        self.count = 0;
        self.overflowed = false;
        let mut index = 1;
        loop {
            let start = if self.count == 0 {
                0
            } else {
                self.ends[self.count - 1]
            };
            let length = match system.arguments(index, &mut self.bytes[start..]) {
                Some(length) => length,
                None => return,
            };
            if self.count >= ARGUMENTS || start + length > ARGUMENT_BYTES {
                self.overflowed = true;
                return;
            }
            self.ends[self.count] = start + length;
            self.count += 1;
            index += 1;
        }
    }

    pub fn new() -> ArgumentStore {
        ArgumentStore {
            bytes: [0; ARGUMENT_BYTES],
            ends: [0; ARGUMENTS],
            count: 0,
            overflowed: false,
        }
    }

    pub fn overflowed(&self) -> bool {
        self.overflowed
    }
}
