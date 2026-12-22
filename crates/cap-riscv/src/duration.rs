// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::ExitStatus;
use crate::error::Error;
use crate::size;

const UNITS: [(&[u8], u64); 4] = [
    (b"ms", 1_000_000),
    (b"s", 1_000_000_000),
    (b"m", 60_000_000_000),
    (b"h", 3_600_000_000_000),
];

pub fn parse(text: &[u8]) -> Result<u64, Error> {
    let text = size::trim(text);
    let split = size::number_end(text);
    let number = &text[..split];
    let unit = size::trim(&text[split..]);
    let mut points = 0;
    let mut index = 0;
    while index < number.len() {
        if number[index] == b'.' {
            points += 1;
        }
        index += 1;
    }
    if number.is_empty() || points > 1 || number == b"." {
        return Err(Error::of(
            ExitStatus::Refused,
            &[
                b"`",
                text,
                b"` is not a duration; write a number and a unit, such as `500ms`, `2s`, `1m` or `1h`",
            ],
        ));
    }
    let mut scale = 0;
    if unit.is_empty() {
        scale = 1_000_000_000;
    } else {
        let mut index = 0;
        while index < UNITS.len() {
            if UNITS[index].0 == unit {
                scale = UNITS[index].1;
                break;
            }
            index += 1;
        }
        if scale == 0 {
            return Err(Error::of(
                ExitStatus::Refused,
                &[b"`", unit, b"` is not a duration unit; use ms, s, m or h"],
            ));
        }
    }
    match size::scaled(number, scale) {
        Some(nanoseconds) => Ok(nanoseconds),
        None => Err(Error::of(
            ExitStatus::Refused,
            &[b"`", text, b"` is too long a duration"],
        )),
    }
}
