// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Human,
    Lisp,
}

impl Format {
    pub fn parse(text: &[u8]) -> Option<Format> {
        if text == b"human" {
            return Some(Format::Human);
        }
        if text == b"lisp" {
            return Some(Format::Lisp);
        }
        None
    }
}
