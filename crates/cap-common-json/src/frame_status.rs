// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FrameStatus {
    Eof,
    Malformed,
    Ok(usize),
}
