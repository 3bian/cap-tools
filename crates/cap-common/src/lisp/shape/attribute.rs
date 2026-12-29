// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Attribute {
    pub key: [u8; 32],
    pub key_length: usize,
    pub first: u32,
    pub count: u32,
    pub node: u32,
}

impl Attribute {
    pub fn key(&self) -> &[u8] {
        &self.key[..self.key_length]
    }
}
