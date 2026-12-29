// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::kind::Kind;
use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::Parser;
use super::subset::is_asm;

impl Parser {
    pub fn async_expression(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"async")?;
        if self.at(b"|") || self.at(b"||") {
            return self.closure_expression(true, ctx);
        }
        let mut is_move = false;
        if self.at(b"move") {
            self.take()?;
            if self.at(b"|") || self.at(b"||") {
                return self.closure_expression_moved(true, ctx);
            }
            is_move = true;
        }
        self.write(if is_move {
            b"(async-block {:move true}"
        } else {
            b"(async-block"
        })?;
        self.block(false, ctx)?;
        self.write(b")")
    }

    pub fn bound_extended(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"?") {
            self.take()?;
            self.write(b"(unsized ")?;
            self.path(ctx)?;
            return self.write(b")");
        }
        if self.kind() == Kind::Lifetime {
            self.lifetime()?;
            self.write(b":region ")?;
            return self.write_saved();
        }
        if self.at(b"for") {
            self.take()?;
            let mut lts = [0u8; 256];
            let ll = self.read_hrtb_lifetimes(&mut lts)?;
            self.write(b"(for-lifetimes [")?;
            self.write(&lts[..ll])?;
            self.write(b"] ")?;
            self.bound(ctx)?;
            return self.write(b")");
        }
        if self.at(b"use") {
            return self.precise_capture_bound();
        }
        if self.at(b"(") {
            self.take()?;
            self.bound(ctx)?;
            return self.expect(b")");
        }
        let mark = self.out.mark();
        self.path(ctx)?;
        if self.at(b"<") {
            self.out.insert(mark, b"(")?;
            self.lexer.angles += 1;
            self.take()?;
            self.bound_arguments(ctx)?;
            if !self.at(b">") {
                return Err(self.expected(&[b"`>`"]));
            }
            self.lexer.angles -= 1;
            self.take()?;
            self.write(b")")?;
        } else if self.at(b"(") {
            self.out.insert(mark, b"(")?;
            self.take()?;
            self.write(b" [")?;
            if self.starts_type() {
                self.type_list(ctx)?;
            }
            self.expect(b")")?;
            self.write(b"] ")?;
            if self.at(b"->") {
                self.take()?;
                self.type_expression(ctx)?;
            } else {
                self.write(b"unit")?;
            }
            self.write(b")")?;
        }
        Ok(())
    }

    fn capture_stringify(&mut self, close: &[u8]) -> Result<(), Problem> {
        let mut depth: u32 = 0;
        let mut first = true;
        loop {
            if self.kind() == Kind::End {
                return Err(self.expected(&[b"closing delimiter"]));
            }
            if depth == 0 && self.at(close) {
                return Ok(());
            }
            if !first {
                self.write(b" ")?;
            }
            first = false;
            if self.at(b"(") || self.at(b"[") || self.at(b"{") {
                depth += 1;
            } else if self.at(b")") || self.at(b"]") || self.at(b"}") {
                depth = depth.saturating_sub(1);
            }
            let k = self.kind();
            if k == Kind::Number {
                self.write_number(self.lexer.token.value)?;
                let n = self.lexer.text_length;
                let mut i = 0;
                while i < n {
                    let b = [self.lexer.text[i]];
                    self.write(&b)?;
                    i += 1;
                }
            } else if k == Kind::Text {
                self.write(b"\\\"")?;
                let n = self.lexer.text_length;
                let mut i = 0;
                while i < n {
                    let b = self.lexer.text[i];
                    if b == b'"' || b == b'\\' {
                        self.write(b"\\\\")?;
                        self.write(&[b])?;
                    } else if b == b'\n' {
                        self.write(b"\\n")?;
                    } else {
                        self.write(&[b])?;
                    }
                    i += 1;
                }
                self.write(b"\\\"")?;
            } else {
                let n = self.lexer.text_length;
                let mut i = 0;
                while i < n {
                    let b = self.lexer.text[i];
                    if b == b'"' || b == b'\\' {
                        self.write(&[b'\\', b])?;
                    } else {
                        self.write(&[b])?;
                    }
                    i += 1;
                }
            }
            self.take()?;
        }
    }

    pub fn closure_expression(&mut self, is_async: bool, ctx: ParseCtx) -> Result<(), Problem> {
        let mut is_move = false;
        if self.at(b"move") {
            self.take()?;
            is_move = true;
        }
        self.write(b"(lambda ")?;
        if is_move || is_async {
            self.write(b"{")?;
            if is_move {
                self.write(b":move true")?;
            }
            if is_async {
                if is_move {
                    self.write(b", ")?;
                }
                self.write(b":async true")?;
            }
            self.write(b"} [")?;
        } else {
            self.write(b"[] [")?;
        }
        if self.at(b"||") {
            self.take()?;
        } else {
            self.expect(b"|")?;
            let mut first = true;
            while !self.at(b"|") {
                if self.kind() == Kind::End {
                    return Err(self.expected(&[b"`|`"]));
                }
                if !first {
                    self.write(b", ")?;
                }
                first = false;
                let pm = self.out.mark();
                self.mutable = false;
                self.alternative(ctx)?;
                let whole = self.out.since(pm);
                if self.mutable && whole.starts_with(b"(mut ") && !whole[5..].contains(&b'(') {
                    let n = whole.len();
                    self.out.remove(pm + n as u64 - 1, 1);
                    self.out.remove(pm, 5);
                }
                self.write(b" ")?;
                if self.at(b":") {
                    self.take()?;
                    self.type_expression(ctx)?;
                } else {
                    self.write(b"_")?;
                }
                if self.at(b",") {
                    self.take()?;
                } else {
                    break;
                }
            }
            self.expect(b"|")?;
        }
        self.write(b"] ")?;
        let has_ret = self.at(b"->");
        if has_ret {
            self.take()?;
            self.type_expression(ctx)?;
        } else {
            self.write(b"_")?;
        }
        self.write(b" ")?;
        if has_ret {
            self.block(true, ctx)?;
        } else {
            self.expression(ctx)?;
        }
        self.write(b")")
    }

    fn closure_expression_moved(&mut self, is_async: bool, ctx: ParseCtx) -> Result<(), Problem> {
        self.write(if is_async {
            b"(lambda {:move true, :async true} ["
        } else {
            b"(lambda {:move true} ["
        })?;
        if self.at(b"||") {
            self.take()?;
        } else {
            self.expect(b"|")?;
            let mut first = true;
            while !self.at(b"|") {
                if self.kind() == Kind::End {
                    return Err(self.expected(&[b"`|`"]));
                }
                if !first {
                    self.write(b", ")?;
                }
                first = false;
                self.alternative(ctx)?;
                self.write(b" ")?;
                if self.at(b":") {
                    self.take()?;
                    self.type_expression(ctx)?;
                } else {
                    self.write(b"_")?;
                }
                if self.at(b",") {
                    self.take()?;
                } else {
                    break;
                }
            }
            self.expect(b"|")?;
        }
        self.write(b"] ")?;
        let has_ret = self.at(b"->");
        if has_ret {
            self.take()?;
            self.type_expression(ctx)?;
        } else {
            self.write(b"_")?;
        }
        self.write(b" ")?;
        if has_ret {
            self.block(true, ctx)?;
        } else {
            self.expression(ctx)?;
        }
        self.write(b")")
    }

    pub fn const_generic_argument(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"{") {
            self.take()?;
            self.expression(ctx.bracketed())?;
            return self.expect(b"}");
        }
        if self.at(b"-") {
            self.take()?;
            if !self.starts_literal() {
                return Err(self.expected(&[b"a literal"]));
            }
            return self.write_literal_signed(true);
        }
        self.literal()
    }

    pub fn dyn_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"dyn")?;
        self.write(b"(dyn ")?;
        self.bound(ctx)?;
        while self.at(b"+") {
            self.take()?;
            if self.kind() == Kind::Lifetime {
                self.lifetime()?;
                self.write(b" :region ")?;
                self.write_saved()?;
            } else if self.starts_bound() {
                self.write(b" + ")?;
                self.bound(ctx)?;
            }
        }
        self.write(b")")
    }

    pub fn finish_let_else(&mut self, mark: u64, typed: bool, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"else")?;
        if typed {
            self.write(b")")?;
        }
        self.out.insert(mark, b"(let-pat ")?;
        self.write(b" ")?;
        self.open += 1;
        let br = self.block(true, ctx);
        self.open -= 1;
        br?;
        self.expect(b";")
    }

    pub fn for_expression(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"for")?;
        self.write(b"(for-iter ")?;
        self.pattern(ctx)?;
        self.expect(b"in")?;
        self.write(b" ")?;
        self.expression(ctx.bracketed().scrutinee())?;
        self.block(false, ctx)?;
        self.write(b")")
    }

    pub fn gen_expression(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"gen")?;
        let is_move = if self.at(b"move") {
            self.take()?;
            true
        } else {
            false
        };
        self.write(if is_move {
            b"(gen-block {:move true}"
        } else {
            b"(gen-block"
        })?;
        self.block(false, ctx)?;
        self.write(b")")
    }

    pub fn hrtb_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"for")?;
        let mut lts = [0u8; 256];
        let ll = self.read_hrtb_lifetimes(&mut lts)?;
        if self.at(b"fn") || self.at(b"unsafe") || self.at(b"extern") {
            return self.qualified_fn_type(&lts[..ll], ctx);
        }
        self.write(b"(for-lifetimes [")?;
        self.write(&lts[..ll])?;
        self.write(b"] ")?;
        self.bound(ctx)?;
        self.write(b")")
    }

    pub fn impl_trait_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"impl")?;
        self.write(b"(impl-trait ")?;
        self.bound(ctx)?;
        while self.at(b"+") {
            self.take()?;
            if self.at(b"use") {
                self.write(b" ")?;
                self.precise_capture_bound()?;
            } else if self.kind() == Kind::Lifetime {
                self.lifetime()?;
                self.write(b" :region ")?;
                self.write_saved()?;
            } else if self.starts_bound() {
                self.write(b" + ")?;
                self.bound(ctx)?;
            }
        }
        self.write(b")")
    }

    pub fn macro_call_expression(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        let mut mname = [0u8; 128];
        let mn = {
            let s = self.out.since(mark);
            let n = s.len().min(mname.len());
            mname[..n].copy_from_slice(&s[..n]);
            n
        };
        let asm = is_asm(&mname[..mn]);
        let is_stringify = &mname[..mn] == b"stringify" || mname[..mn].ends_with(b".stringify");
        let is_cfg = &mname[..mn] == b"cfg" || mname[..mn].ends_with(b".cfg");
        self.take()?;
        if asm {
            self.write(b"!")?;
            self.out.insert(mark, b"(")?;
            return self.asm_arguments(ctx);
        }
        if is_cfg {
            self.out.truncate(mark);
            self.expect(b"(")?;
            let pmark = self.out.mark();
            self.write(b"[")?;
            self.meta(false, ctx)?;
            self.write(b"]")?;
            let holds = {
                let pred = self.out.since(pmark);
                crate::cfg::holds(pred, &self.cfg[..self.cfg_length])
            };
            self.out.truncate(mark);
            self.expect(b")")?;
            return self.write(if holds { b"true" } else { b"false" });
        }
        let close: &[u8] = if self.at(b"(") {
            self.take()?;
            b")"
        } else if self.at(b"[") {
            self.take()?;
            b"]"
        } else if self.at(b"{") {
            self.take()?;
            b"}"
        } else {
            return Err(self.expected(&[b"`(`, `[` or `{`"]));
        };
        if is_stringify {
            self.write(b"! \"")?;
            self.out.insert(mark, b"(")?;
            self.capture_stringify(close)?;
            self.expect(close)?;
            return self.write(b"\")");
        }
        self.write(b"!")?;
        self.out.insert(mark, b"(")?;
        let inner = ctx.bracketed();
        if close == b"]" && self.starts_expression() {
            let em = self.out.mark();
            self.write(b" ")?;
            self.expression(inner)?;
            if self.at(b";") {
                self.take()?;
                let end = self.out.mark();
                self.expression(inner)?;
                self.write(b" ")?;
                self.out.rotate(em + 1, end);
                self.out.insert(em + 1, b"(repeat ")?;
                self.write(b")")?;
            } else if self.at(b",") {
                self.take()?;
                if self.starts_expression() {
                    self.write(b" ")?;
                    self.arguments(inner)?;
                }
            }
        } else if !self.at(close) {
            if self.starts_expression() {
                self.write(b" ")?;
                self.arguments(inner)?;
            }
            if !self.at(close) {
                self.write(b" \"")?;
                self.capture_stringify(close)?;
                self.write(b"\"")?;
            }
        }
        self.expect(close)?;
        self.write(b")")
    }

    pub fn only_elided_regions(text: &[u8]) -> bool {
        if text.is_empty() {
            return true;
        }
        let mut i = 0;
        let mut saw = false;
        while i < text.len() {
            while i < text.len() && text[i] == b' ' {
                i += 1;
            }
            if i >= text.len() {
                break;
            }
            if text[i..].starts_with(b":region _") && (i + 9 == text.len() || text[i + 9] == b' ') {
                saw = true;
                i += 9;
            } else {
                return false;
            }
        }
        saw
    }

    pub fn precise_capture_bound(&mut self) -> Result<(), Problem> {
        self.expect(b"use")?;
        self.lexer.angles += 1;
        self.expect(b"<")?;
        self.write(b":use [")?;
        let mut first = true;
        while !self.at(b">") {
            if self.kind() == Kind::End {
                self.lexer.angles -= 1;
                return Err(self.expected(&[b"`>`"]));
            }
            if !first {
                self.write(b" ")?;
            }
            first = false;
            if self.kind() == Kind::Lifetime {
                self.lifetime()?;
                self.write_saved()?;
            } else if self.at(b"Self") {
                self.take()?;
                self.write_self_type()?;
            } else {
                self.name()?;
                self.write_saved()?;
            }
            if self.at(b",") {
                self.take()?;
            } else {
                break;
            }
        }
        self.expect(b">")?;
        self.lexer.angles -= 1;
        self.write(b"]")
    }

    pub fn qualified_fn_type(&mut self, hrtb: &[u8], ctx: ParseCtx) -> Result<(), Problem> {
        let mut is_unsafe = false;
        let mut has_abi = false;
        let mut abi_buf = [0u8; 32];
        let mut abi_len = 0;
        if self.at(b"unsafe") {
            self.take()?;
            is_unsafe = true;
        }
        if self.at(b"extern") {
            self.take()?;
            has_abi = true;
            if self.kind() == Kind::Text && !self.lexer.token.byte {
                abi_len = self.lexer.text_length.min(abi_buf.len());
                let mut i = 0;
                while i < abi_len {
                    abi_buf[i] = self.lexer.text[i].to_ascii_lowercase();
                    i += 1;
                }
                self.take()?;
            } else {
                abi_buf[0] = b'c';
                abi_len = 1;
            }
        }
        self.expect(b"fn")?;
        self.write(b"(fn ")?;
        if !hrtb.is_empty() || is_unsafe || has_abi {
            self.write(b"{")?;
            let mut wrote = false;
            if !hrtb.is_empty() {
                self.write(b":for [")?;
                self.write(hrtb)?;
                self.write(b"]")?;
                wrote = true;
            }
            if is_unsafe {
                if wrote {
                    self.write(b", ")?;
                }
                self.write(b":unsafe true")?;
                wrote = true;
            }
            if has_abi {
                if wrote {
                    self.write(b", ")?;
                }
                self.write(b":abi :")?;
                self.write(&abi_buf[..abi_len])?;
            }
            self.write(b"} ")?;
        }
        self.write(b"[")?;
        self.expect(b"(")?;
        if self.starts_type() || self.at(b"_") {
            self.fn_parameters(ctx)?;
        }
        self.expect(b")")?;
        self.write(b"] ")?;
        if self.at(b"->") {
            self.take()?;
            self.type_expression(ctx)?;
        } else {
            self.write(b"unit")?;
        }
        self.write(b")")
    }

    pub fn qualified_path_expression(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.lexer.angles += 1;
        self.expect(b"<")?;
        let tmark = self.out.mark();
        self.type_expression(ctx)?;
        let mut ty = [0u8; 256];
        let tl = {
            let s = self.out.since(tmark);
            let n = s.len().min(ty.len());
            ty[..n].copy_from_slice(&s[..n]);
            n
        };
        self.out.truncate(tmark);
        let mut tr = [0u8; 256];
        let mut trl = 0;
        if self.at(b"as") {
            self.take()?;
            let rmark = self.out.mark();
            self.path_type(ctx)?;
            let s = self.out.since(rmark);
            trl = s.len().min(tr.len());
            tr[..trl].copy_from_slice(&s[..trl]);
            self.out.truncate(rmark);
        }
        self.expect(b">")?;
        self.lexer.angles -= 1;
        self.expect(b"::")?;
        let smark = self.out.mark();
        self.path_segment(ctx)?;
        let mut item = [0u8; 128];
        let il = {
            let s = self.out.since(smark);
            let n = s.len().min(item.len());
            item[..n].copy_from_slice(&s[..n]);
            n
        };
        self.out.truncate(mark);
        if self.at(b"(") {
            self.take()?;
            self.write(b"(trait-call ")?;
            if trl > 0 {
                self.write(&tr[..trl])?;
            } else {
                self.write(&ty[..tl])?;
            }
            self.write(b" ")?;
            self.write(&item[..il])?;
            if self.starts_expression() {
                self.write(b" ")?;
                self.arguments(ctx.bracketed())?;
            }
            self.expect(b")")?;
            return self.write(b")");
        }
        self.write(b"(assoc-type ")?;
        self.write(&ty[..tl])?;
        self.write(b" ")?;
        if trl > 0 {
            self.write(&tr[..trl])?;
        } else {
            self.write(b"_")?;
        }
        self.write(b" ")?;
        self.write(&item[..il])?;
        self.write(b")")
    }

    pub fn qualified_path_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.lexer.angles += 1;
        self.expect(b"<")?;
        self.write(b"(assoc-type ")?;
        self.type_expression(ctx)?;
        if self.at(b"as") {
            self.take()?;
            self.write(b" ")?;
            self.path_type(ctx)?;
        } else {
            self.write(b" _")?;
        }
        self.expect(b">")?;
        self.lexer.angles -= 1;
        self.expect(b"::")?;
        self.write(b" ")?;
        self.path_segment(ctx)?;
        while self.at(b"::") {
            self.take()?;
            self.write(b".")?;
            self.path_segment(ctx)?;
        }
        self.write(b")")
    }

    pub fn read_hrtb_lifetimes(&mut self, out: &mut [u8; 256]) -> Result<usize, Problem> {
        self.lexer.angles += 1;
        self.expect(b"<")?;
        let mut len = 0;
        while self.kind() == Kind::Lifetime {
            self.lifetime()?;
            let n = self.saved_length;
            let sep = if len > 0 { 1 } else { 0 };
            if len + sep + n <= out.len() {
                if sep > 0 {
                    out[len] = b' ';
                }
                out[len + sep..len + sep + n].copy_from_slice(&self.saved[..n]);
                len += sep + n;
            }
            if self.at(b",") {
                self.take()?;
            } else {
                break;
            }
        }
        self.expect(b">")?;
        self.lexer.angles -= 1;
        Ok(len)
    }

    pub fn yield_expression(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"yield")?;
        self.write(b"(yield")?;
        if self.starts_expression() {
            self.write(b" ")?;
            self.expression(ctx)?;
        }
        self.write(b")")
    }
}
