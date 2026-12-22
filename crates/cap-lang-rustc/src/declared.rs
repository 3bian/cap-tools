// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parser::Parser;
use crate::problem::Problem;

pub struct Declared;

impl Declared {
    pub fn run(parser: &mut Parser) -> Result<(), Problem> {
        parser.first = true;
        parser.take()?;
        parser.file()?;
        if parser.has_deferred {
            parser.lexer.report.copy(&parser.deferred);
            return Err(Problem::Reported);
        }
        Ok(())
    }

    pub fn replay(parser: &mut Parser) -> Result<(), Problem> {
        parser.lexer.replay();
        parser.first = false;
        parser.take()?;
        parser.file()
    }
}
