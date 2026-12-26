// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Why a target was refused: a code and a message naming the cause.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Problem {
    pub code: &'static [u8],
    pub text: [u8; 320],
    pub length: usize,
}

impl Problem {
    /// A problem whose message is the parts joined.
    pub fn new(code: &'static [u8], parts: &[&[u8]]) -> Problem {
        let mut p = Problem {
            code,
            text: [0; 320],
            length: 0,
        };
        let mut i = 0;
        while i < parts.len() {
            let mut j = 0;
            while j < parts[i].len() && p.length < 320 {
                p.text[p.length] = parts[i][j];
                p.length += 1;
                j += 1;
            }
            i += 1;
        }
        p
    }

    pub fn text(&self) -> &[u8] {
        &self.text[..self.length]
    }
}
