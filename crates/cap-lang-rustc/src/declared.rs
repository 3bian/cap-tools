// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parser::Parser;
use crate::problem::Problem;

pub struct Declared;

impl Declared {
    pub fn replay(parser: &mut Parser) -> Result<(), Problem> {
        parser.replay_pass()
    }

    pub fn run(parser: &mut Parser) -> Result<(), Problem> {
        parser.run_first_pass()
    }
}
