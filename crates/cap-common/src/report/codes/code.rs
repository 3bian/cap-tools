// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MESSAGE;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Code {
    pub name: [u8; 4],
    pub name_length: usize,
    pub message: [u8; MESSAGE],
    pub message_length: usize,
}
