// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_TOKEN;

/// Self-contained `bt1_<hex>` replay token buffer.
#[derive(Clone, Copy)]
pub struct ReplayToken {
    pub bytes: [u8; MAX_TOKEN],
    pub len: usize,
}

impl ReplayToken {
    pub fn empty() -> ReplayToken {
        ReplayToken {
            bytes: [0u8; MAX_TOKEN],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
