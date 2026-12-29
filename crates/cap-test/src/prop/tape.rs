// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_TAPE;

/// Deterministic byte/choice tape driving property test generation and ShortLex shrinking.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Tape {
    pub bytes: [u8; MAX_TAPE],
    pub len: usize,
    pub cursor: usize,
}

impl Tape {
    pub fn draw_bool(&mut self) -> bool {
        (self.draw_u8() & 1) != 0
    }

    pub fn draw_range(&mut self, lo: i64, hi: i64) -> i64 {
        if hi <= lo {
            return lo;
        }
        let span = (hi - lo) as u64 + 1;
        let raw = self.draw_u32() as u64;
        lo + (raw % span) as i64
    }

    pub fn draw_u32(&mut self) -> u32 {
        let b0 = self.draw_u8() as u32;
        let b1 = self.draw_u8() as u32;
        let b2 = self.draw_u8() as u32;
        let b3 = self.draw_u8() as u32;
        b0 | (b1 << 8) | (b2 << 16) | (b3 << 24)
    }

    pub fn draw_u8(&mut self) -> u8 {
        if self.cursor < self.len {
            let b = self.bytes[self.cursor];
            self.cursor += 1;
            b
        } else {
            0
        }
    }

    pub fn empty() -> Tape {
        Tape {
            bytes: [0u8; MAX_TAPE],
            len: 0,
            cursor: 0,
        }
    }

    pub fn from_seed(seed: u64, len: usize) -> Tape {
        let mut t = Tape::empty();
        let n = if len > MAX_TAPE { MAX_TAPE } else { len };
        let mut s = if seed == 0 {
            0x9e37_79b9_7f4a_7c15
        } else {
            seed
        };
        let mut i = 0;
        while i < n {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            t.bytes[i] = (s & 0xff) as u8;
            i += 1;
        }
        t.len = n;
        t
    }

    pub fn reset(&mut self) {
        self.cursor = 0;
    }

    pub fn trim_to_used(&mut self) {
        if self.cursor < self.len {
            self.len = self.cursor;
        }
    }
}
