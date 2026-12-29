// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::LOCAL;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LocalName {
    pub(super) bytes: [u8; LOCAL],
    pub(super) length: u8,
}

impl LocalName {
    pub const fn empty() -> LocalName {
        LocalName {
            bytes: [0; LOCAL],
            length: 0,
        }
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length as usize]
    }

    pub fn new(text: &[u8]) -> Option<LocalName> {
        if text.len() > LOCAL {
            return None;
        }
        let mut w = LocalName::empty();
        w.bytes[..text.len()].copy_from_slice(text);
        w.length = text.len() as u8;
        Some(w)
    }
}
