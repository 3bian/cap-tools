// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Pass {
    Export,
    Import,
    Infer,
    Parse,
    Type,
}
