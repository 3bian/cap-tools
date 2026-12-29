// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Name;
use super::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: Name,
    pub value: Value,
}
