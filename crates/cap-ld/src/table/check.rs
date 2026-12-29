// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Check {
    Aligned,
    Either,
    Fit,
    Hi20,
    None,
    Signed,
}
