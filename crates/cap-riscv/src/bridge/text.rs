// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NAME;

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct Text {
    pub(super) bytes: [u8; NAME],
    pub(super) length: usize,
}

impl Text {
    pub const EMPTY: Text = Text {
        bytes: [0; NAME],
        length: 0,
    };

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn of(text: &[u8]) -> Text {
        let mut out = Text::EMPTY;
        while out.length < text.len() && out.length < NAME {
            out.bytes[out.length] = text[out.length];
            out.length += 1;
        }
        out
    }
}
