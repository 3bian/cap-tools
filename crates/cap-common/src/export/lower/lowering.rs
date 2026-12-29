// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::language::Language;

#[derive(Clone, Copy)]
pub struct Lowering {
    pub head: &'static [u8],
    pub from: Language,
    pub to: &'static [u8],
}
