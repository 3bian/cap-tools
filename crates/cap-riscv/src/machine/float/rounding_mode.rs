// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Order;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum RoundingMode {
    Down,
    NearestEven,
    NearestMaximumMagnitude,
    TowardZero,
    Up,
}

impl RoundingMode {
    pub const DYNAMIC: u64 = 7;

    pub fn from_bits(bits: u64) -> Option<RoundingMode> {
        match bits {
            0 => Some(RoundingMode::NearestEven),
            1 => Some(RoundingMode::TowardZero),
            2 => Some(RoundingMode::Down),
            3 => Some(RoundingMode::Up),
            4 => Some(RoundingMode::NearestMaximumMagnitude),
            _ => None,
        }
    }

    pub fn is_overflow_infinite(self, negative: bool) -> bool {
        match self {
            RoundingMode::Down => negative,
            RoundingMode::NearestEven | RoundingMode::NearestMaximumMagnitude => true,
            RoundingMode::TowardZero => false,
            RoundingMode::Up => !negative,
        }
    }

    pub fn is_rounded_up(self, negative: bool, odd: bool, remainder: Order, inexact: bool) -> bool {
        match self {
            RoundingMode::Down => negative && inexact,
            RoundingMode::NearestEven => {
                remainder == Order::Greater || (remainder == Order::Equal && odd)
            }
            RoundingMode::NearestMaximumMagnitude => remainder != Order::Less,

            RoundingMode::TowardZero => false,
            RoundingMode::Up => !negative && inexact,
        }
    }

    pub fn sum_of_opposites_is_negative(self) -> bool {
        self == RoundingMode::Down
    }
}
