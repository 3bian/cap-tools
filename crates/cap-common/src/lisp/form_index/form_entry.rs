// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::FormKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FormEntry {
    pub byte_offset: u64,
    pub byte_len: u32,
    pub kind: FormKind,
    pub sha1: [u8; 20],
    pub name_offset: u64,
    pub name_len: u32,
}
