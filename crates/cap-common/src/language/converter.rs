// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Language;

pub struct Converter {
    pub language: Language,
    pub program: &'static [u8],
    pub dialect: &'static [u8],
    pub target: bool,
    pub infer: bool,
}
