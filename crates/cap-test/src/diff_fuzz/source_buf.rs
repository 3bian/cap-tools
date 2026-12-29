// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::decimal;

use super::MAX_BUF;

pub struct SourceBuf {
    pub bytes: [u8; MAX_BUF],
    pub len: usize,
}

impl SourceBuf {
    pub fn new() -> SourceBuf {
        SourceBuf {
            bytes: [0u8; MAX_BUF],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }

    pub(super) fn put(&mut self, s: &[u8]) {
        let mut i = 0;
        while i < s.len() && self.len < MAX_BUF {
            self.bytes[self.len] = s[i];
            self.len += 1;
            i += 1;
        }
    }

    pub(super) fn put_u64(&mut self, n: u64) {
        let mut d = [0u8; 20];
        let k = decimal(n, &mut d);
        self.put(&d[..k]);
    }
}
