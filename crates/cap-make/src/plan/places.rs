// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Places<'a> {
    pub build: &'a [u8],
    pub output: &'a [u8],
    pub defer_cross_tu_warnings: bool,
}
