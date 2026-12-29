// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::NONE;
use super::origin::Origin;
use super::shape::Shape;

#[derive(Clone, Copy)]
pub struct Item {
    pub shape: Shape,
    pub negative: bool,
    pub value: u64,
    pub text: u32,
    pub text_length: u32,
    pub first: u32,
    pub last: u32,
    pub count: u32,
    pub next: u32,
    pub origin: Origin,
}

impl Item {
    pub(super) const BLANK: Item = Item {
        shape: Shape::Boolean,
        negative: false,
        value: 0,
        text: 0,
        text_length: 0,
        first: NONE,
        last: NONE,
        count: 0,
        next: NONE,
        origin: Origin::NOWHERE,
    };
}
