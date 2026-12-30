// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::text::Name;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub text: Name,
    pub vars: u128,
    pub memory: bool,
    pub nonneg: bool,
    pub live: bool,
    pub ghost: bool,
}
