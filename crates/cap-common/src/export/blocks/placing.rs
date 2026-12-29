// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::position::Position;

use super::ITEMS;
use super::PATH;

pub struct Placing {
    pub places: [Position; ITEMS],
    pub ids: [u64; ITEMS],
    pub done: [bool; ITEMS],
    pub statics: [bool; ITEMS],
    pub count: usize,
    pub owner: [u8; PATH],
    pub owner_length: usize,
    pub open: u32,
}

impl Placing {
    pub fn new() -> Placing {
        Placing {
            places: [Position::new(); ITEMS],
            ids: [0; ITEMS],
            done: [false; ITEMS],
            statics: [false; ITEMS],
            count: 0,
            owner: [0; PATH],
            owner_length: 0,
            open: 0,
        }
    }
}
