// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::takes::Takes;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Flag {
    pub name: &'static [u8],
    pub takes: Takes,
    pub value: &'static [u8],
    pub help: &'static [u8],
}

impl Flag {
    pub const fn new(
        name: &'static [u8],
        takes: Takes,
        value: &'static [u8],
        help: &'static [u8],
    ) -> Flag {
        Flag {
            name,
            takes,
            value,
            help,
        }
    }
}
