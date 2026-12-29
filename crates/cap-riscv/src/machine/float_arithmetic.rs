// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::machine::float::FloatFormat;
use crate::machine::float::FloatValue;
use crate::machine::float::Order;
use crate::machine::float::RoundingMode;

pub const DIVIDE_BY_ZERO: u64 = 0x08;
pub const INEXACT: u64 = 0x01;
pub const INVALID: u64 = 0x10;
pub const OVERFLOW: u64 = 0x04;
pub const UNDERFLOW: u64 = 0x02;

const ALIGNED_TOP: i32 = 124;
const DIVISION_TOP: i32 = 63;

pub fn add(a: u64, b: u64, format: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    sum(
        FloatValue::unpack(a, format),
        FloatValue::unpack(b, format),
        format,
        mode,
    )
}

pub fn classify(bits: u64, format: FloatFormat) -> u64 {
    let subnormal = bits & format.exponent_mask() == 0;
    let position = match FloatValue::unpack(bits, format) {
        FloatValue::Infinity { negative: true } => 0,
        FloatValue::Finite { negative: true, .. } if !subnormal => 1,
        FloatValue::Finite { negative: true, .. } => 2,
        FloatValue::Zero { negative: true } => 3,
        FloatValue::Zero { negative: false } => 4,
        FloatValue::Finite { .. } if subnormal => 5,
        FloatValue::Finite { .. } => 6,
        FloatValue::Infinity { .. } => 7,
        FloatValue::NotANumber { signaling: true } => 8,
        FloatValue::NotANumber { .. } => 9,
    };
    1 << position
}

pub fn convert(bits: u64, from: FloatFormat, to: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    let value = FloatValue::unpack(bits, from);
    match value {
        FloatValue::NotANumber { signaling } => (to.canonical_nan(), invalid_if(signaling)),
        _ => pack(value, to, mode),
    }
}

pub fn divide(a: u64, b: u64, format: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    let dividend = FloatValue::unpack(a, format);
    let divisor = FloatValue::unpack(b, format);
    let negative = dividend.is_negative() != divisor.is_negative();
    match (dividend, divisor) {
        _ if dividend.is_nan() || divisor.is_nan() => (
            format.canonical_nan(),
            invalid_if(dividend.is_signaling() || divisor.is_signaling()),
        ),
        (FloatValue::Infinity { .. }, FloatValue::Infinity { .. })
        | (FloatValue::Zero { .. }, FloatValue::Zero { .. }) => (format.canonical_nan(), INVALID),
        (FloatValue::Infinity { .. }, _) => (format.infinity(negative), 0),
        (_, FloatValue::Infinity { .. }) | (FloatValue::Zero { .. }, _) => {
            (format.zero(negative), 0)
        }
        (_, FloatValue::Zero { .. }) => (format.infinity(negative), DIVIDE_BY_ZERO),
        (
            FloatValue::Finite {
                exponent: dividend_exponent,
                significand: dividend_significand,
                ..
            },
            FloatValue::Finite {
                exponent: divisor_exponent,
                significand: divisor_significand,
                ..
            },
        ) => {
            let (dividend_exponent, dividend_significand) =
                aligned(dividend_exponent, dividend_significand, DIVISION_TOP);
            let (divisor_exponent, divisor_significand) =
                aligned(divisor_exponent, divisor_significand, DIVISION_TOP);
            let shifted = dividend_significand << 64;
            let quotient = shifted / divisor_significand;
            let inexact = shifted % divisor_significand != 0;
            round(
                negative,
                dividend_exponent - divisor_exponent - 65,
                (quotient << 1) | u128::from(inexact),
                format,
                mode,
            )
        }
        _ => (format.canonical_nan(), INVALID),
    }
}

pub fn equal(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    let first = FloatValue::unpack(a, format);
    let second = FloatValue::unpack(b, format);
    if first.is_nan() || second.is_nan() {
        return (0, invalid_if(first.is_signaling() || second.is_signaling()));
    }
    (
        u64::from(numeric_order(a, format) == numeric_order(b, format)),
        0,
    )
}

pub fn from_integer(
    value: u64,
    signed: bool,
    width: u32,
    format: FloatFormat,
    mode: RoundingMode,
) -> (u64, u64) {
    let value = u128::from(value & (u64::MAX >> (64 - width)));
    let negative = signed && value >> (width - 1) != 0;
    let magnitude = if negative {
        (1 << width) - value
    } else {
        value
    };
    if magnitude == 0 {
        return (format.zero(false), 0);
    }
    round(negative, 0, magnitude, format, mode)
}

pub fn less(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    if FloatValue::unpack(a, format).is_nan() || FloatValue::unpack(b, format).is_nan() {
        return (0, INVALID);
    }
    (
        u64::from(numeric_order(a, format) < numeric_order(b, format)),
        0,
    )
}

pub fn less_or_equal(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    if FloatValue::unpack(a, format).is_nan() || FloatValue::unpack(b, format).is_nan() {
        return (0, INVALID);
    }
    (
        u64::from(numeric_order(a, format) <= numeric_order(b, format)),
        0,
    )
}

pub fn less_or_equal_quiet(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    quiet(a, b, format, less_or_equal)
}

pub fn less_quiet(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    quiet(a, b, format, less)
}

pub fn maximum(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    select(a, b, format, true)
}

pub fn maximum_propagating(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    propagating(a, b, format, true)
}

pub fn minimum(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    select(a, b, format, false)
}

pub fn minimum_propagating(a: u64, b: u64, format: FloatFormat) -> (u64, u64) {
    propagating(a, b, format, false)
}

pub fn multiply(a: u64, b: u64, format: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    let first = FloatValue::unpack(a, format);
    let second = FloatValue::unpack(b, format);
    if first.is_nan() || second.is_nan() {
        return (
            format.canonical_nan(),
            invalid_if(first.is_signaling() || second.is_signaling()),
        );
    }
    match product(first, second) {
        Some(value) => pack(value, format, mode),
        None => (format.canonical_nan(), INVALID),
    }
}

pub fn multiply_add(a: u64, b: u64, c: u64, format: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    let first = FloatValue::unpack(a, format);
    let second = FloatValue::unpack(b, format);
    let addend = FloatValue::unpack(c, format);
    if first.is_nan() || second.is_nan() {
        return (
            format.canonical_nan(),
            invalid_if(first.is_signaling() || second.is_signaling() || addend.is_signaling()),
        );
    }
    match product(first, second) {
        Some(value) => sum(value, addend, format, mode),
        None => (format.canonical_nan(), INVALID),
    }
}

pub fn round_to_integral(
    bits: u64,
    format: FloatFormat,
    mode: RoundingMode,
    exact: bool,
) -> (u64, u64) {
    let (exponent, negative, significand) = match FloatValue::unpack(bits, format) {
        FloatValue::NotANumber { signaling } => {
            return (format.canonical_nan(), invalid_if(signaling));
        }
        FloatValue::Finite {
            exponent,
            negative,
            significand,
        } if exponent < 0 => (exponent, negative, significand),
        _ => return (bits, 0),
    };
    let (rounded, inexact) = round_at(negative, exponent, significand, 0, mode);
    let flags = if inexact && exact { INEXACT } else { 0 };
    if rounded == 0 {
        return (format.zero(negative), flags);
    }
    (round(negative, 0, rounded, format, mode).0, flags)
}

pub fn square_root(a: u64, format: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    match FloatValue::unpack(a, format) {
        FloatValue::NotANumber { signaling } => (format.canonical_nan(), invalid_if(signaling)),
        FloatValue::Zero { negative } => (format.zero(negative), 0),
        FloatValue::Infinity { negative: false } => (format.infinity(false), 0),
        FloatValue::Infinity { .. } | FloatValue::Finite { negative: true, .. } => {
            (format.canonical_nan(), INVALID)
        }
        FloatValue::Finite {
            exponent,
            significand,
            ..
        } => {
            let (mut exponent, mut significand) = aligned(exponent, significand, ALIGNED_TOP);
            if exponent.rem_euclid(2) != 0 {
                exponent -= 1;
                significand <<= 1;
            }
            let root = integer_square_root(significand);
            let inexact = root * root != significand;
            round(
                false,
                exponent / 2 - 1,
                (root << 1) | u128::from(inexact),
                format,
                mode,
            )
        }
    }
}

pub fn subtract(a: u64, b: u64, format: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    add(a, b ^ format.sign(true), format, mode)
}

pub fn to_integer(
    bits: u64,
    format: FloatFormat,
    mode: RoundingMode,
    signed: bool,
    width: u32,
) -> (u64, u64) {
    let (negative, rounded, inexact) = match FloatValue::unpack(bits, format) {
        FloatValue::NotANumber { .. } => return invalid_integer(false, signed, width),
        FloatValue::Infinity { negative } => return invalid_integer(negative, signed, width),
        FloatValue::Zero { .. } => return (0, 0),
        FloatValue::Finite {
            exponent,
            negative,
            significand,
        } => {
            if top_bit(significand) + exponent >= 64 {
                return invalid_integer(negative, signed, width);
            }
            let (rounded, inexact) = round_at(negative, exponent, significand, 0, mode);
            (negative, rounded, inexact)
        }
    };
    let limit = integer_limit(negative, signed, width).unsigned_abs();
    if rounded > limit {
        return invalid_integer(negative, signed, width);
    }
    let magnitude = rounded.cast_signed();
    let value = if negative { -magnitude } else { magnitude };
    (extend(value, width), if inexact { INEXACT } else { 0 })
}

pub fn to_integer_modular(bits: u64, format: FloatFormat) -> (u64, u64) {
    let (exponent, negative, significand) = match FloatValue::unpack(bits, format) {
        FloatValue::Zero { .. } => return (0, 0),
        FloatValue::NotANumber { .. } | FloatValue::Infinity { .. } => return (0, INVALID),
        FloatValue::Finite {
            exponent,
            negative,
            significand,
        } => (exponent, negative, significand),
    };
    let magnitude_exponent = top_bit(significand) + exponent;
    if magnitude_exponent >= 84 {
        return (0, INVALID);
    }
    if magnitude_exponent < 0 {
        return (0, INEXACT);
    }
    let (integer, fractional) = if exponent >= 0 {
        (significand << exponent, false)
    } else {
        let shift = -exponent;
        (significand >> shift, significand & ((1 << shift) - 1) != 0)
    };
    let low = (integer & 0xffff_ffff) as u32;
    let limit = if negative { 0x8000_0000 } else { 0x7fff_ffff };
    let flags = if magnitude_exponent > 31 || low > limit {
        INVALID
    } else if fractional {
        INEXACT
    } else {
        0
    };
    let result = if negative { low.wrapping_neg() } else { low };
    (i64::from(result.cast_signed()) as u64, flags)
}

fn aligned(exponent: i32, significand: u128, top: i32) -> (i32, u128) {
    let shift = top - top_bit(significand);
    (exponent - shift, significand << shift)
}

fn extend(value: i128, width: u32) -> u64 {
    if width == 32 {
        i64::from((value as u32).cast_signed()) as u64
    } else {
        value as u64
    }
}

fn integer_limit(negative: bool, signed: bool, width: u32) -> i128 {
    match (negative, signed) {
        (true, true) => -(1 << (width - 1)),
        (true, false) => 0,
        (false, true) => (1 << (width - 1)) - 1,
        (false, false) => (1 << width) - 1,
    }
}

fn integer_square_root(value: u128) -> u128 {
    let mut bit = 1u128 << 126;
    while bit > value {
        bit >>= 2;
    }
    let mut remainder = value;
    let mut root = 0u128;
    while bit != 0 {
        if remainder >= root + bit {
            remainder -= root + bit;
            root = (root >> 1) + bit;
        } else {
            root >>= 1;
        }
        bit >>= 2;
    }
    root
}

fn invalid_if(condition: bool) -> u64 {
    if condition { INVALID } else { 0 }
}

fn invalid_integer(negative: bool, signed: bool, width: u32) -> (u64, u64) {
    (
        extend(integer_limit(negative, signed, width), width),
        INVALID,
    )
}

fn numeric_order(bits: u64, format: FloatFormat) -> i128 {
    let magnitude = i128::from(bits & format.mask() & !format.sign(true));
    if bits & format.sign(true) != 0 {
        -magnitude
    } else {
        magnitude
    }
}

fn pack(value: FloatValue, format: FloatFormat, mode: RoundingMode) -> (u64, u64) {
    match value {
        FloatValue::Finite {
            exponent,
            negative,
            significand,
        } => round(negative, exponent, significand, format, mode),
        FloatValue::Infinity { negative } => (format.infinity(negative), 0),
        FloatValue::NotANumber { .. } => (format.canonical_nan(), 0),
        FloatValue::Zero { negative } => (format.zero(negative), 0),
    }
}

fn product(first: FloatValue, second: FloatValue) -> Option<FloatValue> {
    let negative = first.is_negative() != second.is_negative();
    match (first, second) {
        (FloatValue::Infinity { .. }, FloatValue::Zero { .. })
        | (FloatValue::Zero { .. }, FloatValue::Infinity { .. }) => None,
        (FloatValue::Infinity { .. }, _) | (_, FloatValue::Infinity { .. }) => {
            Some(FloatValue::Infinity { negative })
        }
        (FloatValue::Zero { .. }, _) | (_, FloatValue::Zero { .. }) => {
            Some(FloatValue::Zero { negative })
        }
        (
            FloatValue::Finite {
                exponent: first_exponent,
                significand: first_significand,
                ..
            },
            FloatValue::Finite {
                exponent: second_exponent,
                significand: second_significand,
                ..
            },
        ) => Some(FloatValue::Finite {
            exponent: first_exponent + second_exponent,
            negative,
            significand: first_significand * second_significand,
        }),
        _ => None,
    }
}

fn propagating(a: u64, b: u64, format: FloatFormat, larger: bool) -> (u64, u64) {
    let first = FloatValue::unpack(a, format);
    let second = FloatValue::unpack(b, format);
    if first.is_nan() || second.is_nan() {
        return (
            format.canonical_nan(),
            invalid_if(first.is_signaling() || second.is_signaling()),
        );
    }
    select(a, b, format, larger)
}

fn quiet(
    a: u64,
    b: u64,
    format: FloatFormat,
    compare: fn(u64, u64, FloatFormat) -> (u64, u64),
) -> (u64, u64) {
    let first = FloatValue::unpack(a, format);
    let second = FloatValue::unpack(b, format);
    if first.is_nan() || second.is_nan() {
        return (0, invalid_if(first.is_signaling() || second.is_signaling()));
    }
    compare(a, b, format)
}

fn round(
    negative: bool,
    exponent: i32,
    significand: u128,
    format: FloatFormat,
    mode: RoundingMode,
) -> (u64, u64) {
    let precision = format.precision();
    let minimum = format.minimum_exponent();
    let top = top_bit(significand) + exponent;
    let mut quantum = top.max(minimum) - (precision - 1);
    let (mut kept, inexact) = round_at(negative, exponent, significand, quantum, mode);
    let tiny = top < minimum
        && !(top == minimum - 1
            && round_at(negative, exponent, significand, top - (precision - 1), mode).0
                >> precision
                != 0);
    if kept >> precision != 0 {
        kept >>= 1;
        quantum += 1;
    }
    let normal = kept >> (precision - 1) != 0;
    let biased = if normal {
        quantum + precision - 1 + format.bias()
    } else {
        0
    };
    if biased >= format.maximum_biased_exponent() {
        let result = if mode.is_overflow_infinite(negative) {
            format.infinity(negative)
        } else {
            format.largest_finite(negative)
        };
        return (result, OVERFLOW | INEXACT);
    }
    let bits = format.sign(negative)
        | ((biased as u64) << format.fraction_bits())
        | (kept as u64 & format.fraction_mask());
    let flags = match (inexact, tiny) {
        (true, true) => INEXACT | UNDERFLOW,
        (true, false) => INEXACT,
        _ => 0,
    };
    (bits, flags)
}

fn round_at(
    negative: bool,
    exponent: i32,
    significand: u128,
    quantum: i32,
    mode: RoundingMode,
) -> (u128, bool) {
    let shift = quantum - exponent;
    if shift <= 0 {
        return (significand << -shift, false);
    }
    if shift >= 128 {
        let inexact = significand != 0;
        let up = mode.is_rounded_up(negative, false, Order::Less, inexact);
        return (u128::from(up), inexact);
    }
    let kept = significand >> shift;
    let remainder = significand & ((1 << shift) - 1);
    let inexact = remainder != 0;
    let up = mode.is_rounded_up(
        negative,
        kept & 1 == 1,
        Order::of(remainder, 1 << (shift - 1)),
        inexact,
    );
    (kept + u128::from(up), inexact)
}

fn select(a: u64, b: u64, format: FloatFormat, larger: bool) -> (u64, u64) {
    let first = FloatValue::unpack(a, format);
    let second = FloatValue::unpack(b, format);
    let flags = invalid_if(first.is_signaling() || second.is_signaling());
    let result = match (first.is_nan(), second.is_nan()) {
        (true, true) => format.canonical_nan(),
        (true, false) => b,
        (false, true) => a,
        _ if larger == (total_order(b, format) <= total_order(a, format)) => a,
        _ => b,
    };
    (result, flags)
}

fn shift_right_jam(value: u128, shift: i32) -> u128 {
    match shift {
        0 => value,
        1..=127 => (value >> shift) | u128::from(value & ((1 << shift) - 1) != 0),
        _ => u128::from(value != 0),
    }
}

fn sum(
    first: FloatValue,
    second: FloatValue,
    format: FloatFormat,
    mode: RoundingMode,
) -> (u64, u64) {
    match (first, second) {
        _ if first.is_nan() || second.is_nan() => (
            format.canonical_nan(),
            invalid_if(first.is_signaling() || second.is_signaling()),
        ),
        (
            FloatValue::Infinity {
                negative: first_negative,
            },
            FloatValue::Infinity {
                negative: second_negative,
            },
        ) if first_negative != second_negative => (format.canonical_nan(), INVALID),
        (FloatValue::Infinity { negative }, _) | (_, FloatValue::Infinity { negative }) => {
            (format.infinity(negative), 0)
        }
        (
            FloatValue::Zero {
                negative: first_negative,
            },
            FloatValue::Zero {
                negative: second_negative,
            },
        ) => {
            let negative = if first_negative == second_negative {
                first_negative
            } else {
                mode.sum_of_opposites_is_negative()
            };
            (format.zero(negative), 0)
        }
        (FloatValue::Zero { .. }, other) | (other, FloatValue::Zero { .. }) => {
            pack(other, format, mode)
        }
        (
            FloatValue::Finite {
                exponent: first_exponent,
                negative: first_negative,
                significand: first_significand,
            },
            FloatValue::Finite {
                exponent: second_exponent,
                negative: second_negative,
                significand: second_significand,
            },
        ) => {
            let first = (
                aligned(first_exponent, first_significand, ALIGNED_TOP),
                first_negative,
            );
            let second = (
                aligned(second_exponent, second_significand, ALIGNED_TOP),
                second_negative,
            );
            let (
                ((larger_exponent, larger), larger_negative),
                ((smaller_exponent, smaller), smaller_negative),
            ) = if first.0.0 >= second.0.0 {
                (first, second)
            } else {
                (second, first)
            };
            let smaller = shift_right_jam(smaller, larger_exponent - smaller_exponent);
            let (negative, significand) = if larger_negative == smaller_negative {
                (larger_negative, larger + smaller)
            } else if larger >= smaller {
                (larger_negative, larger - smaller)
            } else {
                (smaller_negative, smaller - larger)
            };
            if significand == 0 {
                return (format.zero(mode.sum_of_opposites_is_negative()), 0);
            }
            round(negative, larger_exponent, significand, format, mode)
        }
        _ => (format.canonical_nan(), INVALID),
    }
}

fn top_bit(value: u128) -> i32 {
    127 - value.leading_zeros().cast_signed()
}

fn total_order(bits: u64, format: FloatFormat) -> i128 {
    let magnitude = i128::from(bits & format.mask() & !format.sign(true));
    if bits & format.sign(true) != 0 {
        -magnitude - 1
    } else {
        magnitude
    }
}
