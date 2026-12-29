// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_DTB;

pub struct FdtBlob {
    pub(super) bytes: [u8; MAX_DTB],
    pub(super) length: usize,
}

impl FdtBlob {
    pub const EMPTY: FdtBlob = FdtBlob {
        bytes: [0; MAX_DTB],
        length: 0,
    };

    pub fn bytes(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn is_empty(&self) -> bool {
        self.length == 0
    }

    pub fn len(&self) -> usize {
        self.length
    }
}
