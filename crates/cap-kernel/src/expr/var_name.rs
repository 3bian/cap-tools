// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_NAME;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VarName {
    pub bytes: [u8; MAX_NAME],
    pub len: usize,
}

impl VarName {
    pub fn empty() -> VarName {
        VarName {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
