// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    None,
    Function,
    Record,
    Variant,
    Enum,
    Alias,
    Value,
}

impl Item {
    pub fn from_number(n: u8) -> Item {
        match n {
            1 => Item::Function,
            2 => Item::Record,
            3 => Item::Variant,
            4 => Item::Enum,
            5 => Item::Alias,
            6 => Item::Value,
            _ => Item::None,
        }
    }

    pub fn number(self) -> u8 {
        match self {
            Item::None => 0,
            Item::Function => 1,
            Item::Record => 2,
            Item::Variant => 3,
            Item::Enum => 4,
            Item::Alias => 5,
            Item::Value => 6,
        }
    }
}
