// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::cli::similarity;
use crate::error::Error;

#[derive(Clone, Copy, Eq, PartialEq)]
pub enum Timing {
    Auto,
    Exact,
    Live,
}

impl Timing {
    pub fn parse(text: &[u8]) -> Result<Timing, Error> {
        if text == b"auto" {
            Ok(Timing::Auto)
        } else if text == b"exact" {
            Ok(Timing::Exact)
        } else if text == b"live" {
            Ok(Timing::Live)
        } else {
            Err(similarity::refuse_value(
                b"timing",
                text,
                &[b"auto", b"exact", b"live"],
            ))
        }
    }
}
