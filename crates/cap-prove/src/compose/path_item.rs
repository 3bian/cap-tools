// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct PathItem {
    pub bytes: [u8; 256],
    pub len: usize,
}

impl PathItem {
    pub fn empty() -> PathItem {
        PathItem {
            bytes: [0u8; 256],
            len: 0,
        }
    }

    pub fn from_slice(s: &[u8]) -> PathItem {
        let mut p = PathItem::empty();
        let n = if s.len() > 256 { 256 } else { s.len() };
        p.bytes[..n].copy_from_slice(&s[..n]);
        p.len = n;
        p
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
