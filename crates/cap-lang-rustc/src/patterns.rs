// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::kind::Kind;
use crate::parser::Parser;
use crate::problem::Problem;

impl Parser {
    pub fn pattern(&mut self) -> Result<(), Problem> {
        self.enter()?;
        let mark = self.out.mark();
        self.alternative()?;
        if self.at(b"|") {
            self.out.insert(mark, b"(or ")?;
            while self.at(b"|") {
                self.take()?;
                self.write(b" ")?;
                self.alternative()?;
            }
            self.write(b")")?;
        }
        self.leave();
        Ok(())
    }

    pub fn alternative(&mut self) -> Result<(), Problem> {
        if self.at(b"_") {
            self.take()?;
            self.write(b"_")?;
        } else if self.at(b"..") {
            self.take()?;
            self.write(b"..")?;
        } else if self.starts_literal() || self.at(b"-") {
            self.literal_pattern()?;
        } else if self.at(b"(") {
            self.tuple_pattern()?;
        } else if self.at(b"[") {
            self.array_pattern()?;
        } else if self.at(b"&") || self.at(b"&&") {
            let double = self.at(b"&&");
            self.take()?;
            if double {
                self.write(b"(borrow ")?;
            }
            if self.at(b"mut") {
                self.take()?;
                self.write(b"(borrow-mut ")?;
            } else {
                self.write(b"(borrow ")?;
            }
            self.enter()?;
            self.alternative()?;
            self.leave();
            self.write(if double { b"))" } else { b")" })?;
        } else if self.at(b"mut") || self.at(b"ref") {
            self.binding()?;
        } else if self.starts_path() {
            let mark = self.out.mark();
            self.path()?;
            if self.at(b"@") {
                self.take()?;
                self.out.insert(mark, b"(at ")?;
                self.write(b" ")?;
                self.alternative()?;
                self.write(b")")?;
            } else if self.at(b"(") {
                self.variant_pattern(mark)?;
            } else if self.at(b"{") {
                self.structure(mark)?;
            }
        } else {
            return Err(self.expected(&[b"a pattern"]));
        }
        Ok(())
    }

    pub fn literal_pattern(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        if self.at(b"-") {
            self.take()?;
            self.write(b"-")?;
        }
        self.literal()?;
        if self.at(b"..=") {
            self.take()?;
            self.out.insert(mark, b"(range-inclusive ")?;
            self.write(b" ")?;
            if self.at(b"-") {
                self.take()?;
                self.write(b"-")?;
            }
            self.literal()?;
            self.write(b")")?;
        }
        Ok(())
    }

    pub fn tuple_pattern(&mut self) -> Result<(), Problem> {
        self.expect(b"(")?;
        if self.starts_pattern() {
            let mark = self.out.mark();
            self.pattern()?;
            if !self.at(b",") {
                return self.expect(b")");
            }
            self.out.insert(mark, b"[")?;
            self.take()?;
            if self.starts_pattern() {
                self.write(b" ")?;
                self.patterns()?;
            }
            self.expect(b")")?;
            return self.write(b"]");
        }
        self.write(b"[")?;
        self.expect(b")")?;
        self.write(b"]")
    }

    pub fn array_pattern(&mut self) -> Result<(), Problem> {
        self.expect(b"[")?;
        self.write(b"(array")?;
        if self.starts_pattern() {
            self.write(b" ")?;
            self.patterns()?;
        }
        self.expect(b"]")?;
        self.write(b")")
    }

    pub fn patterns(&mut self) -> Result<(), Problem> {
        self.pattern()?;
        if self.at(b",") {
            self.take()?;
            if self.starts_pattern() {
                self.write(b" ")?;
                self.link()?;
                self.patterns()?;
                self.unlink();
            }
        }
        Ok(())
    }

    pub fn binding(&mut self) -> Result<(), Problem> {
        if self.at(b"mut") {
            let mark = self.out.mark();
            self.take()?;
            self.name()?;
            self.mutable = true;
            self.write(b"(mut ")?;
            self.write_saved()?;
            self.write(b")")?;
            if self.at(b"@") {
                self.take()?;
                self.out.insert(mark, b"(at ")?;
                self.write(b" ")?;
                self.alternative()?;
                return self.write(b")");
            }
            return Ok(());
        }
        self.expect(b"ref")?;
        if self.at(b"mut") {
            self.take()?;
            self.write(b"(ref-mut ")?;
        } else {
            self.write(b"(ref ")?;
        }
        self.name()?;
        self.write_saved()?;
        self.write(b")")
    }

    pub fn variant_pattern(&mut self, mark: u64) -> Result<(), Problem> {
        self.expect(b"(")?;
        self.out.insert(mark, b"(")?;
        if self.starts_pattern() {
            self.write(b" ")?;
            self.patterns()?;
        }
        self.expect(b")")?;
        self.write(b")")
    }

    pub fn structure(&mut self, mark: u64) -> Result<(), Problem> {
        self.expect(b"{")?;
        self.out.insert(mark, b"(")?;
        self.write(b" {")?;
        if self.at(b"..") || self.kind() == Kind::Identifier {
            self.field_patterns()?;
        }
        self.expect(b"}")?;
        self.write(b"})")
    }

    pub fn field_patterns(&mut self) -> Result<(), Problem> {
        if self.at(b"..") {
            self.take()?;
            return self.write(b":rest true");
        }
        self.field_pattern()?;
        if self.at(b",") {
            self.take()?;
            if self.at(b"..") || self.kind() == Kind::Identifier {
                self.write(b", ")?;
                self.link()?;
                self.field_patterns()?;
                self.unlink();
            }
        }
        Ok(())
    }

    pub fn field_pattern(&mut self) -> Result<(), Problem> {
        self.name()?;
        self.write_saved()?;
        self.write(b" ")?;
        if self.at(b":") {
            self.take()?;
            self.pattern()?;
            return Ok(());
        }
        self.write_saved()
    }
}
