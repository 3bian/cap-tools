// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::TARGET;

pub struct Translated {
    pub name: [u8; TARGET],
    pub length: usize,
    pub abi: Option<&'static [u8]>,
    pub allow_draft: Option<&'static [u8]>,
}

impl Translated {
    pub fn target(&self) -> &[u8] {
        &self.name[..self.length]
    }
}
