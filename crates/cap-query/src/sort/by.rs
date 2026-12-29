// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::kind::Kind;

#[derive(Clone, Copy)]
pub enum By {
    Keys(usize),
    Row {
        column: usize,
        kind: Kind,
        descending: bool,
    },
}
