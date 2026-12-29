// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::error::Error;

use super::PATH_LIMIT;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Path {
    pub(super) bytes: [u8; PATH_LIMIT],
    pub(super) length: usize,
}

impl Path {
    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new(text: &[u8]) -> Result<Path, Error> {
        if text.is_empty() {
            return Err(Error::refused(b"name a file"));
        }
        if text.len() > PATH_LIMIT {
            return Err(Error::refused(b"a path is over 512 bytes"));
        }
        let mut path = Path {
            bytes: [0; PATH_LIMIT],
            length: text.len(),
        };
        path.bytes[..text.len()].copy_from_slice(text);
        Ok(path)
    }
}
