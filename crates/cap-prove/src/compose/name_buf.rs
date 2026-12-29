// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::expr::MAX_NAME;

#[derive(Clone, Copy)]
pub struct NameBuf {
    pub bytes: [u8; MAX_NAME],
    pub len: usize,
}

impl NameBuf {
    pub fn empty() -> NameBuf {
        NameBuf {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    pub fn from_slice(s: &[u8]) -> NameBuf {
        let mut b = NameBuf::empty();
        let n = if s.len() > MAX_NAME { MAX_NAME } else { s.len() };
        b.bytes[..n].copy_from_slice(&s[..n]);
        b.len = n;
        b
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
