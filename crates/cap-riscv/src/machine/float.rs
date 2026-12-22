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

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum FloatFormat {
    Double,
    Half,
    Single,
}

impl FloatFormat {
    pub fn bias(self) -> i32 {
        (1 << (self.exponent_bits() - 1)) - 1
    }

    pub fn bits(self) -> u32 {
        1 + self.exponent_bits() + self.fraction_bits()
    }

    pub fn canonical_nan(self) -> u64 {
        self.exponent_mask() | (1 << (self.fraction_bits() - 1))
    }

    pub fn exponent_bits(self) -> u32 {
        match self {
            FloatFormat::Double => 11,
            FloatFormat::Half => 5,
            FloatFormat::Single => 8,
        }
    }

    pub fn exponent_mask(self) -> u64 {
        ((1 << self.exponent_bits()) - 1) << self.fraction_bits()
    }

    pub fn fraction_bits(self) -> u32 {
        match self {
            FloatFormat::Double => 52,
            FloatFormat::Half => 10,
            FloatFormat::Single => 23,
        }
    }

    pub fn fraction_mask(self) -> u64 {
        (1 << self.fraction_bits()) - 1
    }

    pub fn infinity(self, negative: bool) -> u64 {
        self.sign(negative) | self.exponent_mask()
    }

    pub fn largest_finite(self, negative: bool) -> u64 {
        self.sign(negative)
            | (self.exponent_mask() - (1 << self.fraction_bits()))
            | self.fraction_mask()
    }

    pub fn mask(self) -> u64 {
        u64::MAX >> (64 - self.bits())
    }

    pub fn maximum_biased_exponent(self) -> i32 {
        (1 << self.exponent_bits()) - 1
    }

    pub fn minimum_exponent(self) -> i32 {
        1 - self.bias()
    }

    pub fn precision(self) -> i32 {
        self.fraction_bits().cast_signed() + 1
    }

    pub fn sign(self, negative: bool) -> u64 {
        u64::from(negative) << (self.bits() - 1)
    }

    pub fn zero(self, negative: bool) -> u64 {
        self.sign(negative)
    }
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum FloatValue {
    Finite {
        exponent: i32,
        negative: bool,
        significand: u128,
    },
    Infinity {
        negative: bool,
    },
    NotANumber {
        signaling: bool,
    },
    Zero {
        negative: bool,
    },
}

impl FloatValue {
    pub fn is_nan(&self) -> bool {
        match *self {
            FloatValue::NotANumber { .. } => true,
            _ => false,
        }
    }

    pub fn is_negative(&self) -> bool {
        match *self {
            FloatValue::Finite { negative, .. }
            | FloatValue::Infinity { negative }
            | FloatValue::Zero { negative } => negative,
            FloatValue::NotANumber { .. } => false,
        }
    }

    pub fn is_signaling(&self) -> bool {
        match *self {
            FloatValue::NotANumber { signaling: true } => true,
            _ => false,
        }
    }

    pub fn unpack(bits: u64, format: FloatFormat) -> FloatValue {
        let negative = bits & format.sign(true) != 0;
        let biased = ((bits & format.exponent_mask()) >> format.fraction_bits()) as i32;
        let fraction = bits & format.fraction_mask();
        let quiet = 1 << (format.fraction_bits() - 1);
        let offset = format.bias() + format.fraction_bits().cast_signed();
        match (biased, fraction) {
            (0, 0) => FloatValue::Zero { negative },
            (0, _) => FloatValue::Finite {
                exponent: 1 - offset,
                negative,
                significand: u128::from(fraction),
            },
            (top, 0) if top == format.maximum_biased_exponent() => {
                FloatValue::Infinity { negative }
            }
            (top, _) if top == format.maximum_biased_exponent() => FloatValue::NotANumber {
                signaling: fraction & quiet == 0,
            },
            _ => FloatValue::Finite {
                exponent: biased - offset,
                negative,
                significand: u128::from(fraction | (1 << format.fraction_bits())),
            },
        }
    }
}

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
