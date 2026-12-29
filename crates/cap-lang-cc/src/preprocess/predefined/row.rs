// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub struct Row {
    pub head: &'static [u8],
    pub name: &'static [u8],
    pub conditions: &'static [u8],
    pub rest: &'static [u8],
    pub next: usize,
}
