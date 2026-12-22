// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;
use crate::error::Error;

const UNITS: [(&[u8], u64); 9] = [
    (b"TiB", 1 << 40),
    (b"GiB", 1 << 30),
    (b"MiB", 1 << 20),
    (b"KiB", 1 << 10),
    (b"T", 1 << 40),
    (b"G", 1 << 30),
    (b"M", 1 << 20),
    (b"K", 1 << 10),
    (b"B", 1),
];

pub fn trim(text: &[u8]) -> &[u8] {
    let mut start = 0;
    let mut end = text.len();
    while start < end && text[start] == b' ' {
        start += 1;
    }
    while end > start && text[end - 1] == b' ' {
        end -= 1;
    }
    &text[start..end]
}

pub fn number_end(text: &[u8]) -> usize {
    let mut index = 0;
    while index < text.len() && (text[index].is_ascii_digit() || text[index] == b'.') {
        index += 1;
    }
    index
}

pub fn scaled(number: &[u8], multiplier: u64) -> Option<u64> {
    let mut whole: u128 = 0;
    let mut fraction: u128 = 0;
    let mut scale: u128 = 1;
    let mut point = false;
    let mut digits = 0;
    let mut index = 0;
    while index < number.len() {
        let byte = number[index];
        index += 1;
        if byte == b'.' {
            if point {
                return None;
            }
            point = true;
            continue;
        }
        let digit = (byte - b'0') as u128;
        digits += 1;
        if point {
            if scale < 1_000_000_000_000_000_000 {
                fraction = fraction * 10 + digit;
                scale *= 10;
            }
        } else {
            whole = whole * 10 + digit;
            if whole > u64::MAX as u128 {
                return None;
            }
        }
    }
    if digits == 0 {
        return None;
    }
    let total = whole * multiplier as u128 + (fraction * multiplier as u128 + scale / 2) / scale;
    if total > u64::MAX as u128 {
        return None;
    }
    Some(total as u64)
}

fn same_ignoring_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut index = 0;
    while index < a.len() {
        if !a[index].eq_ignore_ascii_case(&b[index]) {
            return false;
        }
        index += 1;
    }
    true
}

pub fn parse(text: &[u8]) -> Result<u64, Error> {
    let text = trim(text);
    let split = number_end(text);
    let number = &text[..split];
    let unit = trim(&text[split..]);
    if number.is_empty() {
        return Err(Error::of(
            ExitStatus::Refused,
            &[
                b"`",
                text,
                b"` is not a size; write a number and a unit, such as `512MiB`",
            ],
        ));
    }
    if same_ignoring_case(unit, b"KB")
        || same_ignoring_case(unit, b"MB")
        || same_ignoring_case(unit, b"GB")
        || same_ignoring_case(unit, b"TB")
    {
        return Err(Error::of(
            ExitStatus::Refused,
            &[
                b"`",
                unit,
                b"` is ambiguous; use binary units: B, KiB, MiB, GiB or TiB",
            ],
        ));
    }
    let mut multiplier = 0;
    if unit.is_empty() {
        multiplier = 1;
    } else {
        let mut index = 0;
        while index < UNITS.len() {
            if same_ignoring_case(UNITS[index].0, unit) {
                multiplier = UNITS[index].1;
                break;
            }
            index += 1;
        }
        if multiplier == 0 {
            return Err(Error::of(
                ExitStatus::Refused,
                &[
                    b"`",
                    unit,
                    b"` is not a size unit; use B, KiB, MiB, GiB or TiB",
                ],
            ));
        }
    }
    let mut points = 0;
    let mut index = 0;
    while index < number.len() {
        if number[index] == b'.' {
            points += 1;
        }
        index += 1;
    }
    if points > 1 || number == b"." {
        return Err(Error::of(
            ExitStatus::Refused,
            &[b"`", number, b"` is not a number"],
        ));
    }
    match scaled(number, multiplier) {
        Some(bytes) => Ok(bytes),
        None => Err(Error::of(
            ExitStatus::Refused,
            &[b"`", text, b"` is too large"],
        )),
    }
}
