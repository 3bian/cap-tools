// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::Parser;

impl Parser {
    /// `block = "{" , [ statements ] , "}" ;`
    pub fn block(&mut self, value: bool, ctx: ParseCtx) -> Result<(), Problem> {
        self.enter()?;
        self.expect(b"{")?;
        let inner = ctx.bracketed();
        self.indent += 1;
        let mark = self.out.mark();
        let outer_loc = self.first_loc;
        self.first_loc = None;
        let bare = self.bare_block;
        self.bare_block = false;
        self.tail = false;
        let mut count = if self.starts_statement() {
            self.located_statements(inner)?
        } else {
            0
        };
        if value
            && count == 2
            && (self.tail || bare)
            && let Some((at, length)) = self.first_loc
        {
            self.out.remove(at, length as usize);
            count = 1;
        }
        self.tail = false;
        self.first_loc = outer_loc;
        self.indent -= 1;
        if value {
            if count == 0 {
                self.write(b"unit")?;
            } else if count > 1 {
                if mark > 0 && self.out.byte(mark - 1) == b'\n' {
                    self.out.insert(mark - 1, b" (begin")?;
                } else {
                    self.out.insert(mark, b"(begin")?;
                }
                self.write(b")")?;
            }
        }
        self.expect(b"}")?;
        self.leave();
        Ok(())
    }

    /// `const_statement = "const" , identifier , ":" , type_expression , "=" , expression , ";" ;`
    pub fn const_statement(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"const")?;
        self.name()?;
        self.write(b"(let [")?;
        self.write_saved()?;
        self.expect(b":")?;
        self.write(b" (the ")?;
        self.type_expression(ctx)?;
        self.write(b" ")?;
        self.expect(b"=")?;
        self.expression(ctx)?;
        self.expect(b";")?;
        self.write(b")]")
    }

    /// `let_statement = "let" , pattern , [ ":" , type_expression ] , "=" , expression , ";" ;`
    pub fn let_statement(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.expect(b"let")?;
        self.mutable = false;
        let at = self.out.mark();
        self.pattern(ctx)?;
        let whole = self.out.since(at);
        let mutable = self.mutable && whole.starts_with(b"(mut ") && !whole[5..].contains(&b'(');
        if mutable {
            let n = self.out.since(at).len();
            self.out.remove(at + n as u64 - 1, 1);
            self.out.remove(at, 5);
        }
        let typed = self.at(b":");
        if typed {
            self.take()?;
            self.write(b" (the ")?;
            self.type_expression(ctx)?;
        }
        self.write(b" ")?;
        self.expect(b"=")?;
        self.open += 1;
        let er = self.expression(ctx);
        self.open -= 1;
        er?;
        if self.at(b"else") {
            return self.finish_let_else(mark, typed, ctx);
        }
        if typed {
            self.write(b")")?;
        }
        self.write(b"]")?;
        self.expect(b";")?;
        self.out
            .insert(mark, if mutable { b"(let [^:mut " } else { b"(let [" })
    }

    /// `statements = { attribute } , ( let_statement , [ statements ] | const_statement , [ statements ] | use_statement , [ statements ] | ";" , [ statements ] | block_expression , ( tail , [ ";" , [ statements ] ] | [ statements ] ) | expression , [ ";" , [ statements ] ] ) ;`
    pub fn statements(&mut self, ctx: ParseCtx) -> Result<u32, Problem> {
        let attr_mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(attr_mark, ctx)?;
        }
        self.out.truncate(attr_mark);
        if self.at(b"let") {
            self.out.line(self.indent)?;
            self.let_statement(ctx)?;
            self.statement_done()?;
            let mut tail = false;
            if self.starts_statement() {
                self.indent += 1;
                self.link()?;
                self.located_statements(ctx)?;
                self.unlink();
                self.indent -= 1;
                tail = self.tail;
            }
            self.write(b")")?;
            self.statement_done()?;
            self.tail = tail;
            Ok(1)
        } else if self.at(b"const") {
            self.out.line(self.indent)?;
            self.const_statement(ctx)?;
            self.statement_done()?;
            if self.starts_statement() {
                self.indent += 1;
                self.link()?;
                self.located_statements(ctx)?;
                self.unlink();
                self.indent -= 1;
            }
            self.write(b")")?;
            self.statement_done()?;
            Ok(1)
        } else if self.at(b"use") {
            self.out.line(self.indent)?;
            self.use_statement(ctx)?;
            if self.starts_statement() {
                self.link()?;
                let more = self.located_statements(ctx)?;
                self.unlink();
                return Ok(1 + more);
            }
            Ok(1)
        } else if self.at(b";") {
            self.take()?;
            if self.starts_statement() {
                self.link()?;
                let more = self.located_statements(ctx)?;
                self.unlink();
                return Ok(more);
            }
            Ok(0)
        } else if self.starts_block_expression() {
            self.out.line(self.indent)?;
            let mark = self.out.mark();
            self.open += 1;
            self.bare_block = self.at(b"{");
            self.block_expression(ctx)?;
            if self.at(b"?") || self.at(b".") {
                self.tail(mark, ctx)?;
                self.open -= 1;
                if self.at(b";") {
                    self.take()?;
                    self.statement_done()?;
                    if self.starts_statement() {
                        self.link()?;
                        let more = self.located_statements(ctx)?;
                        self.unlink();
                        return Ok(1 + more);
                    }
                    return Ok(1);
                }
                self.statement_done()?;
                self.tail = true;
                return Ok(1);
            }
            self.open -= 1;
            self.statement_done()?;
            if self.starts_statement() {
                self.link()?;
                let more = self.located_statements(ctx)?;
                self.unlink();
                return Ok(1 + more);
            }
            self.tail = true;
            Ok(1)
        } else if self.starts_expression() {
            self.out.line(self.indent)?;
            self.expression(ctx)?;
            if self.at(b";") {
                self.take()?;
                self.statement_done()?;
                if self.starts_statement() {
                    self.link()?;
                    let more = self.located_statements(ctx)?;
                    self.unlink();
                    return Ok(1 + more);
                }
                return Ok(1);
            }
            self.statement_done()?;
            self.tail = true;
            Ok(1)
        } else {
            Err(self.expected(&[b"a statement"]))
        }
    }

    /// `tail = ( "?" | "." , member ) , { "?" | "." , member } ;`
    pub fn tail(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        loop {
            if self.at(b"?") {
                self.take()?;
                self.out.insert(mark, b"(? ")?;
                self.write(b")")?;
            } else if self.at(b".") {
                self.take()?;
                self.member(mark, ctx)?;
            } else {
                return Err(self.expected(&[b"`?` or `.`"]));
            }
            if !self.at(b"?") && !self.at(b".") {
                return Ok(());
            }
        }
    }

    /// `use_statement = "use" , use_path , ";" ;`
    pub fn use_statement(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"use")?;
        let silent = self.out.silent;
        self.out.silent = false;
        let mark = self.out.mark();
        self.write(b"(import ")?;
        self.use_path(ctx)?;
        self.expect(b";")?;
        self.write(b")")?;
        if self.first {
            let text = self.out.since(mark);
            let at = self.hoisted_length;
            let l = text.len() - 1;
            let mark_text = b" {:block true, :private true})\n";
            if at + l + mark_text.len() > self.hoisted.len() {
                self.out.silent = silent;
                return Err(Problem::Full);
            }
            self.hoisted[at..at + l].copy_from_slice(&text[..l]);
            self.hoisted[at + l..at + l + mark_text.len()].copy_from_slice(mark_text);
            self.hoisted_length = at + l + mark_text.len();
        }
        if silent {
            self.out.truncate(mark);
        }
        self.out.silent = silent;
        Ok(())
    }
}
