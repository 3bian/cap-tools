// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Unsupported {
    end: usize,
    feature: &'static [u8],
    line: u32,
    start: usize,
}

impl Unsupported {
    pub fn end(&self) -> usize {
        self.end
    }

    pub fn feature(&self) -> &'static [u8] {
        self.feature
    }

    pub fn line(&self) -> u32 {
        self.line
    }

    pub fn new(feature: &'static [u8], line: u32, start: usize, end: usize) -> Unsupported {
        Unsupported {
            end,
            feature,
            line,
            start,
        }
    }

    pub fn start(&self) -> usize {
        self.start
    }
}
