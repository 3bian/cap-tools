// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

/// Live `WildnessGraph` pointer classification (`RETRO-023`, `INF-013`, `INF-TST-007`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PointerKind {
    Safe,
    Seq,
    Wild,
}

impl PointerKind {
    pub fn name(self) -> &'static [u8] {
        match self {
            PointerKind::Safe => b"safe",
            PointerKind::Seq => b"seq",
            PointerKind::Wild => b"wild",
        }
    }
}
