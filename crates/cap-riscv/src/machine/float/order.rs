// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Order {
    Equal,
    Greater,
    Less,
}

impl Order {
    pub fn of(a: u128, b: u128) -> Order {
        if a < b {
            Order::Less
        } else if a > b {
            Order::Greater
        } else {
            Order::Equal
        }
    }
}
