// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::nearest;

use crate::error::Error;
use crate::error::Phrase;

pub fn refuse_value(long: &[u8], given: &[u8], possible: &[&[u8]]) -> Error {
    let error = Error::of(
        crate::cli::ExitStatus::Refused,
        &[b"`", given, b"` is not a value `--", long, b"` takes"],
    );
    match nearest::nearest(given, possible) {
        Some(index) => error
            .with_help(Phrase::of(&[b"a similar value exists: `", possible[index], b"`"]).bytes()),
        None => {
            let mut list = Phrase::of(&[b"use one of "]);
            let mut index = 0;
            while index < possible.len() {
                if index > 0 {
                    list.add(b", ");
                }
                list.byte(b'`');
                list.add(possible[index]);
                list.byte(b'`');
                index += 1;
            }
            error.with_help(list.bytes())
        }
    }
}

pub fn suggest<'a>(given: &[u8], possible: &[&'a [u8]]) -> Option<&'a [u8]> {
    match nearest::nearest(given, possible) {
        Some(index) => Some(possible[index]),
        None => None,
    }
}
