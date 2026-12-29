// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::PATH;

#[derive(Clone, Copy)]
pub struct Path {
    pub bytes: [u8; PATH],
    pub length: usize,
}

impl Path {
    pub fn from(text: &[u8]) -> Option<Path> {
        if text.len() > PATH {
            return None;
        }
        let mut p = Path::new();
        p.bytes[..text.len()].copy_from_slice(text);
        p.length = text.len();
        Some(p)
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn new() -> Path {
        Path {
            bytes: [0; PATH],
            length: 0,
        }
    }
}
