// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::tys::TYPE;

#[derive(Clone, Copy)]
pub struct Text {
    pub bytes: [u8; TYPE],
    pub length: usize,
}

impl Text {
    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn new() -> Text {
        Text {
            bytes: [0; TYPE],
            length: 0,
        }
    }
}
