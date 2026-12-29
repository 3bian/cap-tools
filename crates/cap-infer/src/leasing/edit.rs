// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::field::Field;

use super::EDIT_TEXT;
use super::EDIT_WIDTH;

#[derive(Clone, Copy)]
pub struct Edit {
    pub start: u64,
    pub stop: u64,
    pub text: [u8; EDIT_TEXT],
    pub length: usize,
}

impl Edit {
    pub(super) fn decode(b: &[u8; EDIT_WIDTH]) -> Edit {
        let mut text = [0u8; EDIT_TEXT];
        text.copy_from_slice(&b[18..18 + EDIT_TEXT]);
        Edit {
            start: Field::get64(b, 0),
            stop: Field::get64(b, 8),
            length: b[16] as usize | (b[17] as usize) << 8,
            text,
        }
    }

    pub(super) fn encode(&self, b: &mut [u8; EDIT_WIDTH]) {
        Field::put64(b, 0, self.start);
        Field::put64(b, 8, self.stop);
        b[16] = self.length as u8;
        b[17] = (self.length >> 8) as u8;
        b[18..18 + EDIT_TEXT].copy_from_slice(&self.text);
    }
}
