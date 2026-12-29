// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HeaderStatus {
    Incomplete,
    Malformed(usize),
    Ok { body_len: usize, header_end: usize },
    TooLong,
}
