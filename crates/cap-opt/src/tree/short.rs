// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::TEXT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Short {
    pub bytes: [u8; TEXT],
    pub length: usize,
}

impl Short {
    pub const fn empty() -> Short {
        Short {
            bytes: [0; TEXT],
            length: 0,
        }
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new(text: &[u8]) -> Option<Short> {
        if text.len() > TEXT {
            return None;
        }
        let mut s = Short::empty();
        s.bytes[..text.len()].copy_from_slice(text);
        s.length = text.len();
        Some(s)
    }

    pub fn push(&mut self, text: &[u8]) -> bool {
        if self.length + text.len() > TEXT {
            return false;
        }
        self.bytes[self.length..self.length + text.len()].copy_from_slice(text);
        self.length += text.len();
        true
    }
}
