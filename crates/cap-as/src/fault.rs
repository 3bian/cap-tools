// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::target::problem::Problem;

#[derive(Clone, Copy)]
pub struct Fault {
    pub problem: Problem,
    pub at: Position,
    pub length: u64,
}

impl Fault {
    pub fn new(code: &'static [u8], parts: &[&[u8]], at: Position, length: u64) -> Fault {
        Fault {
            problem: Problem::new(code, parts),
            at,
            length,
        }
    }

    pub fn bare(code: &'static [u8], parts: &[&[u8]]) -> Fault {
        Fault::new(code, parts, Position::new(), 0)
    }

    pub fn code(&self) -> &'static [u8] {
        self.problem.code
    }

    pub fn text(&self) -> &[u8] {
        self.problem.text()
    }
}
