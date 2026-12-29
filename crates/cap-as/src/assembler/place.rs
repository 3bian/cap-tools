// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Absolute(i64),
    Defined(usize, u64),
    Elsewhere,
    Unknown,
}
