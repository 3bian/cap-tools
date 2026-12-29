// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Token;

pub struct Finding {
    pub line: u32,
    pub column: u32,
    pub offset: u64,
    pub message: [u8; 256],
    pub length: usize,
}

impl Finding {
    pub fn message(&self) -> &[u8] {
        &self.message[..self.length]
    }

    pub(super) fn new(t: &Token, parts: &[&[u8]]) -> Finding {
        let mut f = Finding {
            line: t.line,
            column: t.column,
            offset: t.offset,
            message: [0; 256],
            length: 0,
        };
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && f.length < 256 {
                f.message[f.length] = p[i];
                f.length += 1;
                i += 1;
            }
            k += 1;
        }
        f
    }
}

impl Finding {
    pub fn empty() -> Finding {
        Finding {
            line: 0,
            column: 0,
            offset: 0,
            message: [0; 256],
            length: 0,
        }
    }
}
