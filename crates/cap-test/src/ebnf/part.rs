// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Shape;

#[derive(Clone, Copy)]
pub struct Part {
    pub shape: Shape,
    pub start: u32,
    pub length: u32,
    pub first: u32,
    pub next: u32,
}
