// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

const MAX_REASON: usize = 512;

pub struct Refused {
    pub length: usize,
    pub line: u32,
    pub text: [u8; MAX_REASON],
}

impl Refused {
    pub fn new(line: u32, parts: &[&[u8]]) -> Refused {
        let mut r = Refused {
            length: 0,
            line,
            text: [0; MAX_REASON],
        };
        let mut k = 0;
        while k < parts.len() {
            let p = parts[k];
            let mut i = 0;
            while i < p.len() && r.length < r.text.len() {
                r.text[r.length] = p[i];
                r.length += 1;
                i += 1;
            }
            k += 1;
        }
        r
    }

    pub fn reason(&self) -> &[u8] {
        &self.text[..self.length]
    }
}
