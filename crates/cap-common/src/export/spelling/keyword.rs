// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy)]
pub struct Keyword {
    pub head: &'static [u8],
    pub role: &'static [u8],
    pub c: &'static [u8],
    pub rust: &'static [u8],
}
