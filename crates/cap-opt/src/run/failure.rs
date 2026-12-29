// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Lisp(Error),
    Table,
}

impl Failure {
    pub fn code(self) -> &'static [u8] {
        match self {
            Failure::Lisp(e) => e.code().as_bytes(),
            Failure::Table => b"C006",
        }
    }
}
