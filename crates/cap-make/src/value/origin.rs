// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Origin {
    pub file: u16,
    pub line: u32,
    pub column: u32,
    pub layer: u16,
}

impl Origin {
    pub const NOWHERE: Origin = Origin {
        file: u16::MAX,
        line: 0,
        column: 0,
        layer: 0,
    };
}
