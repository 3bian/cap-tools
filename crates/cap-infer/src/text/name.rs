// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NAME;
use super::SHORT_NAME;
use super::ShortName;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Name {
    pub bytes: [u8; NAME],
    pub length: usize,
}

impl Name {
    pub fn from(text: &[u8]) -> Option<Name> {
        if text.len() > NAME {
            return None;
        }
        let mut n = Name::new();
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

    pub fn new() -> Name {
        Name {
            bytes: [0; NAME],
            length: 0,
        }
    }

    pub fn short(&self) -> Option<ShortName> {
        ShortName::from(self.get())
    }

    pub fn short_hashed(&self) -> ShortName {
        if let Some(s) = self.short() {
            return s;
        }
        let mut h: u32 = 2166136261;
        let mut i = 0;
        while i < self.length {
            h ^= self.bytes[i] as u32;
            h = h.wrapping_mul(16777619);
            i += 1;
        }
        let mut s = ShortName::new();
        let prefix = SHORT_NAME - 9;
        s.bytes[..prefix].copy_from_slice(&self.bytes[..prefix]);
        s.bytes[prefix] = b'#';
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut k = 0;
        while k < 8 {
            let shift = (7 - k) * 4;
            s.bytes[prefix + 1 + k] = HEX[((h >> shift) & 0xf) as usize];
            k += 1;
        }
        s.length = SHORT_NAME;
        s
    }

    pub fn short_or_empty(&self) -> ShortName {
        match self.short() {
            Some(n) => n,
            None => ShortName::new(),
        }
    }
}
