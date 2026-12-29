// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::codec::put_i64;
use crate::codec::take_i64;
use crate::length::NONE;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub present: bool,
    pub bytes: bool,
    pub param: u8,
    pub constant: i64,
}

impl Size {
    pub fn none() -> Size {
        Size {
            present: false,
            bytes: false,
            param: NONE,
            constant: 0,
        }
    }

    pub(super) fn put(&self, b: &mut [u8], at: usize) {
        b[at] = self.present as u8;
        b[at + 1] = self.bytes as u8;
        b[at + 2] = self.param;
        put_i64(b, at + 3, self.constant);
    }

    pub(super) fn take(b: &[u8], at: usize) -> Size {
        Size {
            present: b[at] != 0,
            bytes: b[at + 1] != 0,
            param: b[at + 2],
            constant: take_i64(b, at + 3),
        }
    }
}
