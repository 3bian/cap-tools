// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NAME;

pub struct Usage {
    pub code: &'static [u8],
    pub detail: [u8; NAME],
    pub detail_length: usize,
}

impl Usage {
    pub fn new(code: &'static [u8], text: &[u8]) -> Usage {
        let mut u = Usage {
            code,
            detail: [0; NAME],
            detail_length: 0,
        };
        u.detail_length = if text.len() > NAME { NAME } else { text.len() };
        u.detail[..u.detail_length].copy_from_slice(&text[..u.detail_length]);
        u
    }
}
