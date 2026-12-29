// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::FloatFormat;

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
