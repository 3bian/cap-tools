// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::Token;
use crate::parse::parser::Parser;

use super::state::{NONE, Range};

pub(crate) const BEGIN: &[u8] = b"__cap_begin_";
pub(crate) const END: &[u8] = b"__cap_end_";
pub(crate) const RANGE: &[u8] = b"__cap_range_";

impl Parser {
    pub(crate) fn cpp_range_for(&mut self, system: &mut System) -> Result<bool, Error> {
        let at = self.t;
        let start = self.cpp_record(system)?;
        let mut depth = 0u32;
        let mut colon = u64::MAX;
        let mut semicolon_count = 0u32;
        let mut first_semi = u64::MAX;
        loop {
            if self.t.kind == Kind::End {
                self.cpp_stop();
                return Err(self.expected(b"`)`"));
            }
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if depth == 0 && self.is(b";") {
                if semicolon_count == 0 {
                    first_semi = self.cpp.last;
                }
                semicolon_count += 1;
            } else if depth == 0 && self.is(b":") && colon == u64::MAX {
                let first_colon = self.cpp.last;
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    continue;
                }
                colon = first_colon;
                continue;
            }
            self.advance(system)?;
        }
        let close = self.cpp.last;
        self.advance(system)?;
        let header = self.cpp_range(start);
        let has_init = semicolon_count == 1 && first_semi < colon;
        if colon == u64::MAX || (semicolon_count > 0 && !has_init) {
            self.cpp_replay(system, header.start, header.end, NONE)?;
            return Ok(false);
        }
        let (_, after_colon) = self.cpp_load_kept(system, colon)?;
        let (init_range, decl_start) = if has_init {
            let (_, after_semi) = self.cpp_load_kept(system, first_semi)?;
            (
                Range {
                    start: header.start,
                    end: after_semi,
                },
                after_semi,
            )
        } else {
            (Range::new(), header.start)
        };
        let declaration = Range {
            start: decl_start,
            end: colon,
        };
        let range = Range {
            start: after_colon,
            end: close,
        };
        let mut number = [0u8; 20];
        self.cpp.ranges += 1;
        let digits = cap_common::text::number::decimal(self.cpp.ranges, &mut number);
        let n = &number[..digits];
        self.scope.enter(&at)?;
        self.cpp_enter()?;
        self.write(system, b"(begin")?;
        if has_init {
            let made_init = self.cpp.tokens()?.length();
            self.range_copy(system, init_range)?;
            self.range_item(system, made_init)?;
        }
        let made = self.cpp.tokens()?.length();
        let braced_range = {
            let kept = self.cpp_keep_spelling();
            let is_brace = match self.cpp_load(system, range.start) {
                Ok((t, _)) => t.kind == Kind::Punctuator && &self.pp.text[..t.length] == b"{",
                Err(_) => false,
            };
            self.cpp_restore_spelling(&kept);
            is_brace
        };
        if braced_range {
            let kept = self.cpp_keep_spelling();
            let mut last_ident = u64::MAX;
            let mut scan = declaration.start;
            while scan < declaration.end {
                match self.cpp_load(system, scan) {
                    Ok((t, next)) => {
                        if t.kind == Kind::Identifier {
                            last_ident = scan;
                        }
                        scan = next;
                    }
                    Err(_) => break,
                }
            }
            self.cpp_restore_spelling(&kept);
            let mut wrote_type = false;
            if last_ident != u64::MAX {
                let kept2 = self.cpp_keep_spelling();
                let mut cur = declaration.start;
                while cur < last_ident {
                    if let Ok((t, next)) = self.cpp_load(system, cur) {
                        let skip = t.kind == Kind::Punctuator
                            && (&self.pp.text[..t.length] == b"&"
                                || &self.pp.text[..t.length] == b"&&");
                        if !skip {
                            self.cpp_save(system, &t)?;
                            wrote_type = true;
                        }
                        cur = next;
                    } else {
                        break;
                    }
                }
                self.cpp_restore_spelling(&kept2);
            }
            if !wrote_type {
                self.cpp_save_word(system, &at, b"int", b"")?;
            }
            self.cpp_save_word(system, &at, RANGE, n)?;
            self.cpp_save_punctuator(system, &at, b"[")?;
            self.cpp_save_punctuator(system, &at, b"]")?;
            self.cpp_save_punctuator(system, &at, b"=")?;
            self.range_copy(system, range)?;
            self.cpp_save_punctuator(system, &at, b";")?;
        } else {
            self.cpp_save_word(system, &at, b"auto", b"")?;
            self.cpp_save_punctuator(system, &at, b"&")?;
            self.cpp_save_word(system, &at, RANGE, n)?;
            self.cpp_save_punctuator(system, &at, b"=")?;
            self.range_copy(system, range)?;
            self.cpp_save_punctuator(system, &at, b";")?;
        }
        self.cpp.local_mark = b", :cpp/range-for true";
        self.range_item(system, made)?;
        let v = self.cpp.variable_count;
        let is_array = if v > 0 && self.cpp.variables[v - 1].ty.1 > self.cpp.variables[v - 1].ty.0 {
            let mut tb = super::support::Line::new();
            if self
                .cpp_get(system, self.cpp.variables[v - 1].ty, &mut tb)
                .is_ok()
            {
                let mut tl = super::lisp::Lisp::new();
                if let Some(mut root) = tl.read(tb.get()) {
                    let mut steps = 0usize;
                    while steps < 8 {
                        if tl.is(root, b"lease") {
                            root = tl.nth(root, 2);
                        } else if tl.is(root, b"rref")
                            || tl.is(root, b"const")
                            || tl.is(root, b"volatile")
                        {
                            root = tl.nth(root, 1);
                        } else if tl.is(root, b"attributes") {
                            root = tl.nth(root, 2);
                        } else {
                            break;
                        }
                        steps += 1;
                    }
                    tl.is(root, b"array")
                        || self.cpp_reach(&tl, root).1 == super::state::Reach::Array
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        };
        let class = v > 0
            && self.cpp.variables[v - 1].class != NONE
            && self.cpp.variables[v - 1].reach != super::state::Reach::Array
            && !is_array;
        let made = self.cpp.tokens()?.length();
        self.cpp_save_word(system, &at, b"auto", b"")?;
        self.cpp_save_word(system, &at, BEGIN, n)?;
        self.cpp_save_punctuator(system, &at, b"=")?;
        if class {
            self.range_call(system, &at, n, b"begin")?;
        } else {
            self.range_sizeof(system, &at, n, true)?;
            self.cpp_save_punctuator(system, &at, b"-")?;
            self.range_sizeof(system, &at, n, true)?;
        }
        self.cpp_save_punctuator(system, &at, b";")?;
        self.range_item(system, made)?;
        if class {
            let made = self.cpp.tokens()?.length();
            self.cpp_save_word(system, &at, b"auto", b"")?;
            self.cpp_save_word(system, &at, END, n)?;
            self.cpp_save_punctuator(system, &at, b"=")?;
            self.range_call(system, &at, n, b"end")?;
            self.cpp_save_punctuator(system, &at, b";")?;
            self.range_item(system, made)?;
        }
        self.write(system, b"\n")?;
        self.scope.enter(&at)?;
        self.write(system, b"(for (begin) ")?;
        let made = self.cpp.tokens()?.length();
        self.cpp_save_word(system, &at, BEGIN, n)?;
        if class {
            self.cpp_save_punctuator(system, &at, b"!=")?;
            self.cpp_save_word(system, &at, END, n)?;
        } else {
            self.cpp_save_punctuator(system, &at, b"<")?;
            self.range_sizeof(system, &at, n, false)?;
            self.cpp_save_punctuator(system, &at, b"/")?;
            self.range_sizeof(system, &at, n, true)?;
        }
        self.cpp_save_punctuator(system, &at, b";")?;
        self.range_expression(system, made)?;
        self.write(system, b" ")?;
        let made = self.cpp.tokens()?.length();
        self.cpp_save_punctuator(system, &at, b"++")?;
        self.cpp_save_word(system, &at, BEGIN, n)?;
        self.cpp_save_punctuator(system, &at, b";")?;
        self.range_expression(system, made)?;
        self.write(system, b" (begin")?;
        self.scope.enter(&at)?;
        self.cpp_enter()?;
        let made = self.cpp.tokens()?.length();
        self.range_copy(system, declaration)?;
        self.cpp_save_punctuator(system, &at, b"=")?;
        if class {
            self.cpp_save_punctuator(system, &at, b"*")?;
            self.cpp_save_word(system, &at, BEGIN, n)?;
        } else {
            self.cpp_save_word(system, &at, RANGE, n)?;
            self.cpp_save_punctuator(system, &at, b"[")?;
            self.cpp_save_word(system, &at, BEGIN, n)?;
            self.cpp_save_punctuator(system, &at, b"]")?;
        }
        self.cpp_save_punctuator(system, &at, b";")?;
        self.range_item(system, made)?;
        self.write(system, b"\n")?;
        self.statement(system)?;
        self.cpp_leave(system)?;
        self.scope.leave(system)?;
        self.write(system, b"))")?;
        self.scope.leave(system)?;
        self.cpp_leave(system)?;
        self.write(system, b")")?;
        self.scope.leave(system)?;
        Ok(true)
    }

    fn range_call(
        &mut self,
        system: &mut System,
        like: &Token,
        n: &[u8],
        name: &[u8],
    ) -> Result<(), Error> {
        self.cpp_save_word(system, like, RANGE, n)?;
        self.cpp_save_punctuator(system, like, b".")?;
        self.cpp_save_word(system, like, name, b"")?;
        self.cpp_save_punctuator(system, like, b"(")?;
        self.cpp_save_punctuator(system, like, b")")
    }

    fn range_copy(&mut self, system: &mut System, r: Range) -> Result<(), Error> {
        let kept = self.cpp_keep_spelling();
        let mut at = r.start;
        let mut result = Ok(());
        while at < r.end && result.is_ok() {
            result = match self.cpp_load(system, at) {
                Ok((t, next)) => {
                    at = next;
                    self.cpp_save(system, &t)
                }
                Err(e) => Err(e),
            };
        }
        self.cpp_restore_spelling(&kept);
        result
    }

    fn range_element(&mut self, system: &mut System, like: &Token, n: &[u8]) -> Result<(), Error> {
        self.cpp_save_word(system, like, RANGE, n)?;
        self.cpp_save_punctuator(system, like, b"[")?;
        let mut t = *like;
        t.kind = Kind::Number;
        self.cpp_save_spelled(system, &mut t, b"0")?;
        self.cpp_save_punctuator(system, like, b"]")
    }

    fn range_expression(&mut self, system: &mut System, made: u64) -> Result<(), Error> {
        let end = self.cpp.tokens()?.length();
        self.cpp_replay(system, made, end, NONE)?;
        self.cpp_full_open()?;
        self.expression(system)?;
        self.cpp_full_close(system, false)?;
        self.expect(system, b";")
    }

    fn range_item(&mut self, system: &mut System, made: u64) -> Result<(), Error> {
        let end = self.cpp.tokens()?.length();
        self.cpp_replay(system, made, end, NONE)?;
        self.write(system, b"\n")?;
        self.loc(system)?;
        self.cpp.item = self.mark();
        self.declaration(system)?;
        self.flush(system)
    }

    fn range_sizeof(
        &mut self,
        system: &mut System,
        like: &Token,
        n: &[u8],
        element: bool,
    ) -> Result<(), Error> {
        self.cpp_save_word(system, like, b"sizeof", b"")?;
        self.cpp_save_punctuator(system, like, b"(")?;
        if element {
            self.range_element(system, like, n)?;
        } else {
            self.cpp_save_word(system, like, RANGE, n)?;
        }
        self.cpp_save_punctuator(system, like, b")")
    }
}
