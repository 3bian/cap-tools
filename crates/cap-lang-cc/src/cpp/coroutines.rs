// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::parse::parser::Parser;

impl Parser {
    pub(crate) fn cpp_co_await_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.cpp.in_coroutine = true;
        self.advance(system)?;
        self.write(system, b"(co-await ")?;
        self.cast_expression(system)?;
        self.write(system, b")")
    }

    pub(crate) fn cpp_co_return_statement(&mut self, system: &mut System) -> Result<(), Error> {
        self.cpp.in_coroutine = true;
        self.advance(system)?;
        if self.is(b";") {
            self.advance(system)?;
            return self.write(system, b"(co-return)");
        }
        self.write(system, b"(co-return ")?;
        if self.is(b"{") {
            self.compound_literal(system)?;
        } else {
            self.expression(system)?;
        }
        self.expect(system, b";")?;
        self.write(system, b")")
    }

    pub(crate) fn cpp_co_yield_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.cpp.in_coroutine = true;
        self.advance(system)?;
        self.write(system, b"(co-yield ")?;
        if self.is(b"{") {
            self.compound_literal(system)?;
        } else {
            self.assignment_expression(system)?;
        }
        self.write(system, b")")
    }

    pub(crate) fn cpp_coro_handle_call(
        &mut self,
        system: &mut System,
        m: u64,
        member_name: &[u8],
    ) -> Result<bool, Error> {
        let head: &[u8] = match member_name {
            b"resume" => b"(coro-resume ",
            b"destroy" => b"(coro-destroy ",
            b"done" => b"(coro-done? ",
            b"promise" => b"(coro-promise ",
            _ => return Ok(false),
        };
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let zero_arg_call = if self.is(b"(") {
            self.advance(system)?;
            self.is(b")")
        } else {
            false
        };
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, super::state::NONE)?;
        if !zero_arg_call || self.t.kind == Kind::End {
            return Ok(false);
        }
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.expect(system, b")")?;
        self.wrap(system, m, head)?;
        self.write(system, b")")?;
        Ok(true)
    }
}
