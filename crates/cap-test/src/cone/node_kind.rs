// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Def,
    Test,
    Proof,
}

impl NodeKind {
    pub fn as_bytes(self) -> &'static [u8] {
        match self {
            NodeKind::Def => b"def",
            NodeKind::Test => b"test",
            NodeKind::Proof => b"proof",
        }
    }
}
