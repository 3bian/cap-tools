// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod insert;

use crate::codec::POSITION_WIDTH;
pub use crate::place::insert::Insert;

pub const ABSENT: u8 = 1;
pub const EMPTY: u8 = 2;
pub const FULL: u8 = 3;
pub const INSERT_WIDTH: usize = POSITION_WIDTH + 1;
pub const NOWHERE: u8 = 0;
