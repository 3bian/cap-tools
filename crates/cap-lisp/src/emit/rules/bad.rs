// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Bad {
    pub file: &'static [u8],
    pub message: [u8; 128],
    pub length: usize,
}
