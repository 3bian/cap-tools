// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const MESSAGE: usize = 256;

#[derive(Clone, Copy)]
pub struct Message {
    bytes: [u8; MESSAGE],
    length: usize,
}

impl Message {
    pub const fn new() -> Message {
        Message {
            bytes: [0; MESSAGE],
            length: 0,
        }
    }

    pub fn put(&mut self, text: &[u8]) -> &mut Message {
        let mut i = 0;
        while i < text.len() && self.length < MESSAGE {
            self.bytes[self.length] = text[i];
            self.length += 1;
            i += 1;
        }
        self
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }
}
