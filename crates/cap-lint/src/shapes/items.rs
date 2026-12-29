// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::ITEMS;

pub struct Items {
    pub starts: [usize; ITEMS],
    pub ends: [usize; ITEMS],
    pub broken: [bool; ITEMS],
    pub count: usize,
}
