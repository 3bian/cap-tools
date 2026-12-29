// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Choice<'a> {
    pub project: &'a [u8],
    pub overlays: &'a [&'a [u8]],
    pub board: &'a [u8],
    pub sdk: &'a [u8],
    pub firmware: &'a [u8],
    pub mode: &'a [u8],
    pub temp: &'a [u8],
}
