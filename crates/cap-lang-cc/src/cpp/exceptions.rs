// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::lisp::Lisp;
use super::state::{NONE, Reach};
use super::support::Line;

impl Parser {
    fn cpp_catch_clause(&mut self, system: &mut System) -> Result<(), Error> {
        let m = self.mark();
        let mut s = Specifiers::new(m);
        self.declaration_specifiers(system, &mut s)?;
        let cm = self.mark();
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - cm;
        let mut name = crate::parse::name::Name::new();
        if !self.is(b")") {
            self.declarator(system, cm, n, &mut name)?;
        }
        let mut ty = Line::new();
        self.cpp_copy(system, cm, self.mark(), &mut ty)?;
        self.out.truncate(m);
        self.expect(system, b")")?;
        if name.given {
            self.declare(system, name.spelling(), name.index, false)?;
            let mut l = Lisp::new();
            let (class, reach) = match l.read(ty.get()) {
                Some(n) => self.cpp_reach(&l, n),
                None => (NONE, Reach::Plain),
            };
            let idx = self.pp.intern(system, name.spelling())?;
            let ty_span = if !ty.overflow {
                self.cpp_put(system, ty.get())?
            } else {
                (0, 0)
            };
            self.cpp_variable(
                &name.token,
                idx,
                class,
                reach,
                false,
                self.scope.depth,
                ty_span,
            )?;
        }
        self.write(system, b" (catch [")?;
        if name.given {
            self.write(system, name.spelling())?;
        } else {
            self.write(system, b"_")?;
        }
        self.write(system, b" ")?;
        self.write(system, ty.get())?;
        self.write(system, b"] ")?;
        self.compound_statement(system)?;
        self.write(system, b")")
    }

    pub(crate) fn cpp_noexcept_expression(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.write(system, b"(noexcept-expr ")?;
        self.expression(system)?;
        self.expect(system, b")")?;
        self.write(system, b")")
    }

    pub(crate) fn cpp_throw_expression(&mut self, system: &mut System) -> Result<(), Error> {
        if self.no_exceptions {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[b"exceptions are disabled by `-fno-exceptions`"],
            ));
        }
        self.advance(system)?;
        if self.is(b";")
            || self.is(b")")
            || self.is(b",")
            || self.is(b":")
            || self.is(b"}")
            || self.t.kind == Kind::End
        {
            return self.write(system, b"(rethrow)");
        }
        self.write(system, b"(throw ")?;
        self.assignment_expression(system)?;
        self.write(system, b")")
    }

    pub(crate) fn cpp_try_statement(&mut self, system: &mut System) -> Result<(), Error> {
        if self.no_exceptions {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[b"exceptions are disabled by `-fno-exceptions`"],
            ));
        }
        self.advance(system)?;
        self.write(system, b"(try ")?;
        self.compound_statement(system)?;
        let mut count = 0usize;
        while self.cpp_is(b"catch") {
            count += 1;
            self.advance(system)?;
            self.expect(system, b"(")?;
            if self.is(b"...") {
                self.advance(system)?;
                self.expect(system, b")")?;
                self.write(system, b" (catch-all ")?;
                self.compound_statement(system)?;
                self.write(system, b")")?;
            } else {
                self.scope.enter(&self.t)?;
                self.cpp_enter()?;
                let parse_res = self.cpp_catch_clause(system);
                let cpp_leave_res = self.cpp_leave(system);
                let leave_res = self.scope.leave(system);
                parse_res?;
                cpp_leave_res?;
                leave_res?;
            }
        }
        if count == 0 {
            return Err(self.expected(b"at least one `catch` handler after `try`"));
        }
        self.write(system, b")")
    }
}
