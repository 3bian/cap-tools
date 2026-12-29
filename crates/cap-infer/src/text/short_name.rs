// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Name;
use super::SHORT_NAME;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ShortName {
    pub bytes: [u8; SHORT_NAME],
    pub length: usize,
}

impl ShortName {
    pub fn from(text: &[u8]) -> Option<ShortName> {
        if text.len() > SHORT_NAME {
            return None;
        }
        let mut n = ShortName::new();
        n.bytes[..text.len()].copy_from_slice(text);
        n.length = text.len();
        Some(n)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn is(&self, text: &[u8]) -> bool {
        self.get() == text
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn name(&self) -> Name {
        let mut n = Name::new();
        n.bytes[..self.length].copy_from_slice(self.get());
        n.length = self.length;
        n
    }

    pub fn new() -> ShortName {
        ShortName {
            bytes: [0; SHORT_NAME],
            length: 0,
        }
    }
}
