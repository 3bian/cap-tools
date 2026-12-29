// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub argument: usize,
    pub reason: &'static [u8],
}
