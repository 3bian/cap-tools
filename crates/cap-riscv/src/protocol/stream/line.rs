// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::region;

use crate::error::Error;

use super::LINE_LIMIT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Line {
    pub(super) region: u32,
    pub(super) length: usize,
    pub(super) capacity: usize,
    pub overflowed: bool,
}

impl Line {
    pub fn clear(&mut self) {
        self.length = 0;
        self.overflowed = false;
    }

    pub fn create() -> Result<Line, Error> {
        match region::create(LINE_LIMIT) {
            Some(region) => Ok(Line {
                region,
                length: 0,
                capacity: LINE_LIMIT,
                overflowed: false,
            }),
            None => Err(Error::internal(b"a line buffer could not be made")),
        }
    }

    pub fn extend(&mut self, bytes: &[u8]) {
        if self.length + bytes.len() > self.capacity {
            self.overflowed = true;
            return;
        }
        region::write(self.region, self.length, bytes);
        self.length += bytes.len();
    }

    pub fn length(&self) -> usize {
        self.length
    }

    pub fn push(&mut self, byte: u8) {
        if self.length >= self.capacity {
            self.overflowed = true;
            return;
        }
        region::set_byte(self.region, self.length, byte);
        self.length += 1;
    }

    pub fn read(&self, at: usize, out: &mut [u8]) -> usize {
        if at >= self.length {
            return 0;
        }
        let mut count = self.length - at;
        if count > out.len() {
            count = out.len();
        }
        region::read(self.region, at, &mut out[..count])
    }

    pub fn release(&mut self) {
        region::free(self.region);
    }
}
