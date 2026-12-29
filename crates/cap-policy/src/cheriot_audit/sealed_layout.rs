// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct SealedLayout<'a> {
    pub name: &'a [u8],
    pub size: u64,
    pub align: u64,
    pub field_offsets: &'a [u64],
}
