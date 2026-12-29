// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::style::Style;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    pub name: &'static [u8],
    pub style: Style,
    pub id: u8,
}

impl Flag {
    pub const fn new(name: &'static [u8], style: Style, id: u8) -> Flag {
        Flag { name, style, id }
    }
}
