// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    Delete,
    Extract,
    Index,
    List,
    Move,
    Print,
    Quick,
    Replace,
}
