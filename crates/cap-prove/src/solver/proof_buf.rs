// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::MAX_PROOF_BYTES;

pub struct ProofBuf {
    pub bytes: [u8; MAX_PROOF_BYTES],
    pub len: usize,
}

impl ProofBuf {
    pub fn new() -> ProofBuf {
        ProofBuf {
            bytes: [0u8; MAX_PROOF_BYTES],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}
