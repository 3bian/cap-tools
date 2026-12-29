// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Allocation escape lattice for cross-TU summary reduction & `ptr-tidy` parity (`RETRO-016`, `INF-008`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EscapeState {
    NoEscape = 0,
    EscapesToCallee = 1,
    EscapesToReturnOrHeap = 2,
    SharedEscape = 3,
}

impl EscapeState {
    pub fn join(self, other: EscapeState) -> EscapeState {
        if (self as u8) >= (other as u8) {
            self
        } else {
            other
        }
    }
}
