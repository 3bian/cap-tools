// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_SYM_LEN;

#[derive(Clone, Copy)]
pub struct SymName {
    pub bytes: [u8; MAX_SYM_LEN],
    pub len: usize,
}

impl SymName {
    pub fn empty() -> SymName {
        SymName {
            bytes: [0u8; MAX_SYM_LEN],
            len: 0,
        }
    }

    pub fn from_slice(s: &[u8]) -> SymName {
        let mut out = SymName::empty();
        let n = if s.len() > MAX_SYM_LEN {
            MAX_SYM_LEN
        } else {
            s.len()
        };
        out.bytes[..n].copy_from_slice(&s[..n]);
        out.len = n;
        out
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
