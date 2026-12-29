// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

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
