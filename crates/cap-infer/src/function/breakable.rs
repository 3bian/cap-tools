// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::state::State;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Breakable {
    pub breaks: State,
    pub continues: State,
    pub is_loop: bool,
}
