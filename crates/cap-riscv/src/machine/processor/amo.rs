// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Amo {
    Add,
    And,
    Max,
    Maxu,
    Min,
    Minu,
    Or,
    Swap,
    Xor,
}

impl Amo {
    pub fn apply(self, length: u64, old: u64, b: u64) -> u64 {
        let word = length == 4;
        let signed_less_or_equal = if word {
            old as i32 <= b as i32
        } else {
            old.cast_signed() <= b.cast_signed()
        };
        let unsigned_less_or_equal = if word {
            old as u32 <= b as u32
        } else {
            old <= b
        };
        match self {
            Amo::Add => old.wrapping_add(b),
            Amo::And => old & b,
            Amo::Or => old | b,
            Amo::Xor => old ^ b,
            Amo::Swap => b,
            Amo::Max => {
                if signed_less_or_equal {
                    b
                } else {
                    old
                }
            }
            Amo::Min => {
                if signed_less_or_equal {
                    old
                } else {
                    b
                }
            }
            Amo::Maxu => {
                if unsigned_less_or_equal {
                    b
                } else {
                    old
                }
            }
            Amo::Minu => {
                if unsigned_less_or_equal {
                    old
                } else {
                    b
                }
            }
        }
    }
}
