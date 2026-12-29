// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_CODE;

pub struct CodeBytes {
    pub bytes: [u8; MAX_CODE],
    pub len: usize,
}

impl CodeBytes {
    pub fn new() -> CodeBytes {
        CodeBytes {
            bytes: [0u8; MAX_CODE],
            len: 0,
        }
    }
}
