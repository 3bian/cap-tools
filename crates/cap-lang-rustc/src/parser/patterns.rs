// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::kind::Kind;
use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::Parser;

impl Parser {
    /// `alternative = "_" | ".." | literal_pattern | tuple_pattern | array_pattern | ( "&" | "&&" ) , [ "mut" ] , alternative | binding | path , [ variant_pattern | structure ] ;`
    pub fn alternative(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"_") {
            self.take()?;
            self.write(b"_")?;
        } else if self.at(b"..") {
            self.take()?;
            self.write(b"..")?;
        } else if self.starts_literal() || self.at(b"-") {
            self.literal_pattern()?;
        } else if self.at(b"(") {
            self.tuple_pattern(ctx)?;
        } else if self.at(b"[") {
            self.array_pattern(ctx)?;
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
            self.alternative(ctx)?;
            self.leave();
            self.write(if double { b"))" } else { b")" })?;
        } else if self.at(b"mut") || self.at(b"ref") {
            self.binding(ctx)?;
        } else if self.starts_path() {
            let mark = self.out.mark();
            self.path(ctx)?;
            if self.at(b"@") {
                self.take()?;
                self.out.insert(mark, b"(at ")?;
                self.write(b" ")?;
                self.alternative(ctx)?;
                self.write(b")")?;
            } else if self.at(b"(") {
                self.variant_pattern(mark, ctx)?;
            } else if self.at(b"{") {
                self.structure(mark, ctx)?;
            }
        } else {
            return Err(self.expected(&[b"a pattern"]));
        }
        Ok(())
    }

    /// `array_pattern = "[" , [ patterns ] , "]" ;`
    pub fn array_pattern(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"[")?;
        self.write(b"(array")?;
        if self.starts_pattern() {
            self.write(b" ")?;
            self.patterns(ctx)?;
        }
        self.expect(b"]")?;
        self.write(b")")
    }

    /// `binding = "mut" , identifier | "ref" , [ "mut" ] , identifier ;`
    pub fn binding(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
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
                self.alternative(ctx)?;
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

    /// `field_pattern = identifier , [ ":" , pattern ] ;`
    pub fn field_pattern(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.name()?;
        self.write_saved()?;
        self.write(b" ")?;
        if self.at(b":") {
            self.take()?;
            self.pattern(ctx)?;
            return Ok(());
        }
        self.write_saved()
    }

    /// `field_patterns = ".." | field_pattern , [ "," , [ field_patterns ] ] ;`
    pub fn field_patterns(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"..") {
            self.take()?;
            return self.write(b":rest true");
        }
        self.field_pattern(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.at(b"..") || self.kind() == Kind::Identifier {
                self.write(b", ")?;
                self.link()?;
                self.field_patterns(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `literal_pattern = [ "-" ] , literal , [ "..=" , [ "-" ] , literal ] ;`
    pub fn literal_pattern(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        let neg = if self.at(b"-") {
            self.take()?;
            true
        } else {
            false
        };
        if !self.starts_literal() {
            return Err(self.expected(&[b"a literal"]));
        }
        self.write_literal_signed(neg)?;
        if self.at(b"..=") {
            self.take()?;
            self.out.insert(mark, b"(range-inclusive ")?;
            self.write(b" ")?;
            let neg2 = if self.at(b"-") {
                self.take()?;
                true
            } else {
                false
            };
            if !self.starts_literal() {
                return Err(self.expected(&[b"a literal"]));
            }
            self.write_literal_signed(neg2)?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `pattern = alternative , { "|" , alternative } ;`
    pub fn pattern(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.enter()?;
        let mark = self.out.mark();
        self.alternative(ctx)?;
        if self.at(b"|") {
            self.out.insert(mark, b"(or ")?;
            while self.at(b"|") {
                self.take()?;
                self.write(b" ")?;
                self.alternative(ctx)?;
            }
            self.write(b")")?;
        }
        self.leave();
        Ok(())
    }

    /// `patterns = pattern , [ "," , [ patterns ] ] ;`
    pub fn patterns(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.pattern(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.starts_pattern() {
                self.write(b" ")?;
                self.link()?;
                self.patterns(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `structure = "{" , [ field_patterns ] , "}" ;`
    pub fn structure(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"{")?;
        self.out.insert(mark, b"(")?;
        self.write(b" {")?;
        if self.at(b"..") || self.kind() == Kind::Identifier {
            self.field_patterns(ctx)?;
        }
        self.expect(b"}")?;
        self.write(b"})")
    }

    /// `tuple_pattern = "(" , [ patterns ] , ")" ;`
    pub fn tuple_pattern(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"(")?;
        if self.starts_pattern() {
            let mark = self.out.mark();
            self.pattern(ctx)?;
            if !self.at(b",") {
                return self.expect(b")");
            }
            self.out.insert(mark, b"[")?;
            self.take()?;
            if self.starts_pattern() {
                self.write(b" ")?;
                self.patterns(ctx)?;
            }
            self.expect(b")")?;
            return self.write(b"]");
        }
        self.write(b"[")?;
        self.expect(b")")?;
        self.write(b"]")
    }

    /// `variant_pattern = "(" , [ patterns ] , ")" ;`
    pub fn variant_pattern(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"(")?;
        self.out.insert(mark, b"(")?;
        if self.starts_pattern() {
            self.write(b" ")?;
            self.patterns(ctx)?;
        }
        self.expect(b")")?;
        self.write(b")")
    }
}
