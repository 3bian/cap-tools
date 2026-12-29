// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::kind::InputKind;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Summary {
    pub kind: InputKind,
    pub fired: u64,
}
