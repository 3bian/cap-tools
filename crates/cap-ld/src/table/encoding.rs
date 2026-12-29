// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    B,
    Capability,
    Cb,
    Cj,
    I,
    J,
    Low6,
    None,
    Pair,
    S,
    U,
    Uleb,
    Word16,
    Word32,
    Word64,
    Word8,
}
