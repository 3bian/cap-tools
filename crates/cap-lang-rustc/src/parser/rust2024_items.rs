// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;

use crate::kind::Kind;
use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::{NAME, Parser};

impl Parser {
    pub fn finish_trait_impl(
        &mut self,
        mark: u64,
        at: Position,
        is_unsafe: bool,
        negative: bool,
        trait_text: &[u8],
        ctx: ParseCtx,
    ) -> Result<(), Problem> {
        self.expect(b"for")?;
        let tmark = self.out.mark();
        self.type_expression(ctx)?;
        let mut target = [0u8; 512];
        let target_len = {
            let s = self.out.since(tmark);
            let n = s.len().min(target.len());
            target[..n].copy_from_slice(&s[..n]);
            n
        };
        self.out.truncate(tmark);
        if self.at(b"where") {
            self.generics.reading_impl = true;
            let r = self.where_clause(ctx);
            self.generics.reading_impl = false;
            r?;
        }
        let prev_self = self.self_type;
        let prev_self_len = self.self_type_length;
        let sl = target_len.min(NAME);
        self.self_type[..sl].copy_from_slice(&target[..sl]);
        self.self_type_length = sl;
        let inner = ctx.with_in_trait_impl(true);
        self.out.truncate(mark);
        self.write(b"(loc \"")?;
        let fl = self.file_length;
        let mut i = 0;
        while i < fl {
            let b = self.file[i];
            if b == b'"' || b == b'\\' {
                self.write(b"\\")?;
            }
            self.write(&[b])?;
            i += 1;
        }
        self.write(b"\" ")?;
        self.write_number(at.line as u128)?;
        self.write(b" ")?;
        self.write_number(at.column as u128)?;
        self.write(b")\n(impl {:trait ")?;
        self.write(trait_text)?;
        self.write(b", :for ")?;
        self.write(&target[..target_len])?;
        if is_unsafe {
            self.write(b", :unsafe true")?;
        }
        if negative {
            self.write(b", :negative true")?;
        }
        self.write(b"} [")?;
        let outer_len = self.generics.outer_length;
        if outer_len > 0 {
            let outer = self.generics.outer;
            self.write(&outer[..outer_len])?;
        }
        self.write(b"]")?;
        self.expect(b"{")?;
        while !self.at(b"}") {
            if self.kind() == Kind::End {
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                self.generics.outer_length = 0;
                self.generics.outer_count = 0;
                return Err(self.expected(&[b"`}`"]));
            }
            self.write(b"\n  ")?;
            let r = self.trait_impl_member(inner);
            if r.is_err() {
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                self.generics.outer_length = 0;
                self.generics.outer_count = 0;
                return r;
            }
        }
        self.expect(b"}")?;
        self.self_type = prev_self;
        self.self_type_length = prev_self_len;
        self.generics.outer_length = 0;
        self.generics.outer_count = 0;
        self.write(b")")?;
        self.written(false)
    }

    fn global_asm_after_path(&mut self, mark: u64, at: Position) -> Result<(), Problem> {
        let _ = mark;
        self.expect(b"!")?;
        self.expect(b"(")?;
        let mut text = [0u8; 4096];
        let mut tl = 0;
        let mut first = true;
        while !self.at(b")") {
            if self.kind() == Kind::End {
                return Err(self.expected(&[b"`)`"]));
            }
            if !first && self.at(b",") {
                self.take()?;
                if self.at(b")") {
                    break;
                }
            }
            first = false;
            if self.kind() == Kind::Text && !self.lexer.token.byte {
                if tl > 0 && tl < text.len() {
                    text[tl] = b'\n';
                    tl += 1;
                }
                let n = self.lexer.text_length;
                let mut i = 0;
                while i < n && tl < text.len() {
                    text[tl] = self.lexer.text[i];
                    tl += 1;
                    i += 1;
                }
                self.take()?;
            } else {
                self.skip_balanced_arg()?;
            }
        }
        self.expect(b")")?;
        if self.at(b";") {
            self.take()?;
        }
        let _ = at;
        self.write(b"(asm-text \"")?;
        let mut i = 0;
        while i < tl {
            let b = text[i];
            if b == b'"' || b == b'\\' {
                self.write(&[b'\\', b])?;
            } else if b == b'\n' {
                self.write(b"\\n")?;
            } else if b == b'\t' {
                self.write(b"\\t")?;
            } else if b == b'\r' {
                self.write(b"\\r")?;
            } else {
                self.write(&[b])?;
            }
            i += 1;
        }
        self.write(b"\")")?;
        self.written(true)
    }

    fn macro_delimited(&mut self, is_pattern: bool, nested: bool) -> Result<(), Problem> {
        let (open_ch, close): (u8, &[u8]) = if self.at(b"(") {
            self.take()?;
            (b'(', b")")
        } else if self.at(b"[") {
            self.take()?;
            (b'[', b"]")
        } else if self.at(b"{") {
            self.take()?;
            (b'{', b"}")
        } else {
            return Err(self.expected(&[b"`(`, `[` or `{`"]));
        };
        self.enter()?;
        if nested && open_ch == b'{' {
            self.write(b"^{:delim \"{\"} [")?;
        } else if nested && open_ch == b'[' {
            self.write(b"^{:delim \"[\"} [")?;
        } else {
            self.write(b"[")?;
        }
        let mut first = true;
        while !self.at(close) {
            if self.kind() == Kind::End {
                self.leave();
                return Err(self.expected(&[b"closing delimiter"]));
            }
            if !first {
                self.write(b" ")?;
            }
            first = false;
            self.macro_token_item(is_pattern)?;
        }
        self.expect(close)?;
        self.write(b"]")?;
        self.leave();
        Ok(())
    }

    pub fn macro_item(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.out.truncate(mark);
        self.path(ctx)?;
        let mut pname = [0u8; NAME];
        let pl = {
            let s = self.out.since(mark);
            let n = s.len().min(pname.len());
            pname[..n].copy_from_slice(&s[..n]);
            n
        };
        if !self.at(b"!") {
            self.out.truncate(mark);
            return Err(self.expected(&[b"an item"]));
        }
        if &pname[..pl] == b"global_asm" || pname[..pl].ends_with(b".global_asm") {
            self.out.truncate(mark);
            return self.global_asm_after_path(mark, at);
        }
        self.take()?;
        let need_semi = !self.at(b"{");
        self.out.insert(mark, b"(macro-item ")?;
        self.write(b" ")?;
        self.macro_delimited(false, true)?;
        if need_semi {
            self.expect(b";")?;
        }
        self.write(b")")?;
        let _ = at;
        self.written(true)
    }

    pub fn macro_rules_item(&mut self, mark: u64, at: Position) -> Result<(), Problem> {
        self.take()?;
        self.expect(b"!")?;
        self.name()?;
        let close: &[u8] = if self.at(b"{") {
            self.take()?;
            b"}"
        } else if self.at(b"(") {
            self.take()?;
            b")"
        } else if self.at(b"[") {
            self.take()?;
            b"]"
        } else {
            return Err(self.expected(&[b"`{`, `(` or `[`"]));
        };
        let need_semi = close != b"}";
        self.head(mark, at, b"defmacro-rules")?;
        self.write(b" [")?;
        let mut first = true;
        while !self.at(close) {
            if self.kind() == Kind::End {
                return Err(self.expected(&[b"closing delimiter of `macro_rules!`"]));
            }
            if !first {
                self.write(b" ")?;
            }
            first = false;
            self.write(b"[")?;
            self.macro_delimited(true, false)?;
            self.expect(b"=>")?;
            self.write(b" ")?;
            self.macro_delimited(false, false)?;
            self.write(b"]")?;
            if self.at(b";") {
                self.take()?;
            }
        }
        self.expect(close)?;
        if need_semi {
            self.expect(b";")?;
        }
        self.write(b"])")?;
        self.written(true)
    }

    fn macro_token_item(&mut self, is_pattern: bool) -> Result<(), Problem> {
        if self.at(b"$") {
            self.take()?;
            if self.at(b"(") {
                self.take()?;
                let inner_mark = self.out.mark();
                let mut first = true;
                while !self.at(b")") {
                    if self.kind() == Kind::End {
                        return Err(self.expected(&[b"`)` in macro repetition"]));
                    }
                    if !first {
                        self.write(b" ")?;
                    }
                    first = false;
                    self.macro_token_item(is_pattern)?;
                }
                self.expect(b")")?;
                let mut sep = [0u8; 16];
                let mut sl = 0usize;
                if !self.at(b"*") && !self.at(b"+") && !self.at(b"?") {
                    sl = self.lexer.text_length.min(sep.len());
                    sep[..sl].copy_from_slice(&self.lexer.text[..sl]);
                    self.take()?;
                }
                let op: &[u8] = if self.at(b"*") {
                    self.take()?;
                    b"($* "
                } else if self.at(b"+") {
                    self.take()?;
                    b"($+ "
                } else if self.at(b"?") {
                    self.take()?;
                    b"($? "
                } else {
                    return Err(self.expected(&[b"`*`, `+` or `?`"]));
                };
                if sl > 0 {
                    let mut prefix = [0u8; 48];
                    let mut pl = 0usize;
                    let hdr = b"^{:sep \"";
                    prefix[..hdr.len()].copy_from_slice(hdr);
                    pl += hdr.len();
                    let mut i = 0;
                    while i < sl && pl + 2 < prefix.len() {
                        if sep[i] == b'"' || sep[i] == b'\\' {
                            prefix[pl] = b'\\';
                            pl += 1;
                        }
                        prefix[pl] = sep[i];
                        pl += 1;
                        i += 1;
                    }
                    let tail = b"\"} ";
                    prefix[pl..pl + tail.len()].copy_from_slice(tail);
                    pl += tail.len();
                    prefix[pl..pl + op.len()].copy_from_slice(op);
                    pl += op.len();
                    self.out.insert(inner_mark, &prefix[..pl])?;
                } else {
                    self.out.insert(inner_mark, op)?;
                }
                return self.write(b")");
            }
            if self.kind() == Kind::Identifier || self.kind() == Kind::Keyword {
                let mut vname = [0u8; 128];
                let vn = self.lexer.text_length.min(vname.len());
                vname[..vn].copy_from_slice(&self.lexer.text[..vn]);
                self.take()?;
                if is_pattern && self.at(b":") {
                    self.take()?;
                    if self.kind() != Kind::Identifier && self.kind() != Kind::Keyword {
                        return Err(self.expected(&[b"a macro fragment specifier"]));
                    }
                    let mut frag = [0u8; 32];
                    let fl = self.lexer.text_length.min(frag.len());
                    frag[..fl].copy_from_slice(&self.lexer.text[..fl]);
                    self.take()?;
                    self.write(b"($")?;
                    self.write(&vname[..vn])?;
                    self.write(b" :")?;
                    self.write(&frag[..fl])?;
                    return self.write(b")");
                }
                self.write(b"$")?;
                return self.write(&vname[..vn]);
            }
            return self.write(b"\"$\"");
        }
        if self.at(b"(") || self.at(b"[") || self.at(b"{") {
            return self.macro_delimited(is_pattern, true);
        }
        if self.starts_literal() {
            return self.write_literal();
        }
        if self.kind() == Kind::Identifier || self.kind() == Kind::Keyword {
            return self.write_token();
        }
        if self.kind() == Kind::Lifetime {
            let mut lt = [0u8; 128];
            let ll = self.lexer.text_length.min(lt.len());
            lt[..ll].copy_from_slice(&self.lexer.text[..ll]);
            self.take()?;
            self.write(b"\"'")?;
            self.write(&lt[..ll])?;
            return self.write(b"\"");
        }
        let mut p = [0u8; 16];
        let pl = self.lexer.text_length.min(p.len());
        p[..pl].copy_from_slice(&self.lexer.text[..pl]);
        self.take()?;
        self.write(b"\"")?;
        let mut i = 0;
        while i < pl {
            if p[i] == b'"' || p[i] == b'\\' {
                self.write(&[b'\\', p[i]])?;
            } else {
                self.write(&[p[i]])?;
            }
            i += 1;
        }
        self.write(b"\"")
    }

    fn member_function(
        &mut self,
        mark: u64,
        in_impl: bool,
        ctx: ParseCtx,
    ) -> Result<(), Problem> {
        let mut is_async = false;
        let mut is_unsafe = false;
        let mut is_gen = false;
        loop {
            if self.at(b"const") {
                self.take()?;
                self.entry(mark, b":const true")?;
            } else if self.at(b"async") {
                self.take()?;
                is_async = true;
            } else if self.at(b"gen") {
                self.take()?;
                is_gen = true;
            } else if self.at(b"unsafe") {
                self.take()?;
                is_unsafe = true;
            } else if self.at(b"extern") {
                self.take()?;
                if self.kind() == Kind::Text && !self.lexer.token.byte {
                    self.take()?;
                }
                self.entry(mark, b":abi :c")?;
            } else {
                break;
            }
        }
        if is_async {
            self.entry(mark, b":async true")?;
        }
        if is_gen {
            self.entry(mark, b":gen true")?;
        }
        if is_unsafe {
            self.entry(mark, b":unsafe true")?;
        }
        self.expect(b"fn")?;
        self.name()?;
        let mut fname = [0u8; 128];
        let fl = self.saved_length.min(fname.len());
        fname[..fl].copy_from_slice(&self.saved[..fl]);
        let saved_own = self.generics.own;
        let saved_len = self.generics.own_length;
        let saved_cnt = self.generics.own_count;
        if self.at(b"<") {
            self.generics(ctx)?;
        }
        self.generics.own = saved_own;
        self.generics.own_length = saved_len;
        self.generics.own_count = saved_cnt;
        let mut attrs = [0u8; 512];
        let al = {
            let s = self.out.since(mark);
            let n = s.len().min(attrs.len());
            attrs[..n].copy_from_slice(&s[..n]);
            n
        };
        self.out.truncate(mark);
        let head_mark = self.out.mark();
        self.write(b"(defn ")?;
        self.write(&fname[..fl])?;
        if al > 0 {
            self.write(b" {")?;
            self.write(&attrs[..al])?;
            self.write(b"}")?;
        }
        self.mutables_length = 0;
        self.write(b" [")?;
        self.expect(b"(")?;
        if self.at(b"&")
            || self.at(b"self")
            || self.at(b"mut")
            || self.at(b"_")
            || self.kind() == Kind::Identifier
        {
            self.parameters(ctx)?;
        }
        self.expect(b")")?;
        self.write(b"] ")?;
        if self.at(b"->") {
            self.take()?;
            self.type_expression(ctx.with_in_result(true))?;
        } else {
            self.write(b"unit")?;
        }
        if self.at(b"where") {
            self.where_clause(ctx)?;
        }
        if self.at(b";") {
            self.take()?;
            self.out.remove(head_mark + 1, 4);
            self.out.insert(head_mark + 1, b"declare")?;
            return self.write(b")");
        }
        let saved_indent = self.indent;
        self.indent = 1;
        let saved_open = self.open;
        self.open += 1;
        let _ = in_impl;
        let r = self.block(false, ctx);
        self.open = saved_open;
        self.indent = saved_indent;
        r?;
        self.write(b")")
    }

    pub fn read_bounds_text(
        &mut self,
        out: &mut [u8; 512],
        ctx: ParseCtx,
    ) -> Result<usize, Problem> {
        let mark = self.out.mark();
        self.bound(ctx)?;
        while self.at(b"+") {
            self.take()?;
            if self.starts_bound() {
                self.write(b" ")?;
                self.bound(ctx)?;
            }
        }
        let len = {
            let text = self.out.since(mark);
            let n = text.len().min(out.len());
            out[..n].copy_from_slice(&text[..n]);
            n
        };
        self.out.truncate(mark);
        Ok(len)
    }

    fn skip_balanced_arg(&mut self) -> Result<(), Problem> {
        let mut depth: u32 = 0;
        loop {
            if self.kind() == Kind::End {
                return Ok(());
            }
            if depth == 0 && (self.at(b",") || self.at(b")")) {
                return Ok(());
            }
            if self.at(b"(") || self.at(b"[") || self.at(b"{") {
                depth += 1;
            } else if self.at(b")") || self.at(b"]") || self.at(b"}") {
                depth = depth.saturating_sub(1);
            }
            self.take()?;
        }
    }

    pub fn starts_bound(&self) -> bool {
        self.starts_path()
            || self.kind() == Kind::Lifetime
            || self.at(b"?")
            || self.at(b"for")
            || self.at(b"use")
            || self.at(b"(")
    }

    fn trait_impl_member(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        if self.at(b"pub") {
            self.visibility(mark)?;
        }
        if self.at(b"type") {
            self.out.truncate(mark);
            self.take()?;
            self.name()?;
            let mut assoc = [0u8; 128];
            let al = self.saved_length.min(assoc.len());
            assoc[..al].copy_from_slice(&self.saved[..al]);
            self.expect(b"=")?;
            self.write(b"(deftype ")?;
            self.write(&assoc[..al])?;
            self.write(b" ")?;
            self.type_expression(ctx)?;
            self.expect(b";")?;
            return self.write(b")");
        }
        if self.at(b"const") {
            self.take()?;
            if self.at(b"fn") || self.at(b"unsafe") || self.at(b"async") {
                self.entry(mark, b":const true")?;
                return self.member_function(mark, true, ctx);
            }
            self.out.truncate(mark);
            self.name()?;
            let mut cname = [0u8; 128];
            let cl = self.saved_length.min(cname.len());
            cname[..cl].copy_from_slice(&self.saved[..cl]);
            self.expect(b":")?;
            self.write(b"(def ^:const ")?;
            self.write(&cname[..cl])?;
            self.write(b" ")?;
            self.type_expression(ctx)?;
            self.expect(b"=")?;
            self.write(b" ")?;
            self.expression(ctx)?;
            self.expect(b";")?;
            return self.write(b")");
        }
        self.member_function(mark, true, ctx)
    }

    pub fn trait_item(
        &mut self,
        mark: u64,
        at: Position,
        is_unsafe: bool,
        ctx: ParseCtx,
    ) -> Result<(), Problem> {
        self.expect(b"trait")?;
        if is_unsafe {
            self.entry(mark, b":unsafe true")?;
        }
        self.name()?;
        self.declared_regions(mark, ctx)?;
        if self.at(b":") {
            self.take()?;
            let mut sup = [0u8; 512];
            let sl = self.read_bounds_text(&mut sup, ctx)?;
            if sl > 0 {
                let mut entry = [0u8; 530];
                entry[..8].copy_from_slice(b":super [");
                entry[8..8 + sl].copy_from_slice(&sup[..sl]);
                entry[8 + sl] = b']';
                self.entry(mark, &entry[..9 + sl])?;
            }
        }
        if self.at(b"where") {
            self.where_clause(ctx)?;
        }
        self.head(mark, at, b"trait")?;
        self.write(b" [")?;
        let own_len = self.generics.own_length;
        if own_len > 0 {
            let own = self.generics.own;
            self.write(&own[..own_len])?;
        }
        self.write(b"]")?;
        let prev_self = self.self_type;
        let prev_self_len = self.self_type_length;
        self.self_type[..4].copy_from_slice(b"Self");
        self.self_type_length = 4;
        let inner = ctx.with_in_trait(true);
        self.expect(b"{")?;
        while !self.at(b"}") {
            if self.kind() == Kind::End {
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                return Err(self.expected(&[b"`}`"]));
            }
            self.write(b"\n  ")?;
            let r = self.trait_member(inner);
            if r.is_err() {
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                return r;
            }
        }
        self.expect(b"}")?;
        self.self_type = prev_self;
        self.self_type_length = prev_self_len;
        self.write(b")")?;
        self.written(true)
    }

    fn trait_member(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        if self.at(b"type") {
            self.out.truncate(mark);
            self.take()?;
            self.name()?;
            let mut assoc = [0u8; 128];
            let al = self.saved_length.min(assoc.len());
            assoc[..al].copy_from_slice(&self.saved[..al]);
            if self.at(b"<") {
                let saved_own = self.generics.own;
                let saved_len = self.generics.own_length;
                let saved_cnt = self.generics.own_count;
                self.generics(ctx)?;
                self.generics.own = saved_own;
                self.generics.own_length = saved_len;
                self.generics.own_count = saved_cnt;
            }
            let mut bounds = [0u8; 512];
            let mut bl = 0;
            if self.at(b":") {
                self.take()?;
                bl = self.read_bounds_text(&mut bounds, ctx)?;
            }
            if self.at(b"=") {
                self.take()?;
                self.write(b"(deftype ")?;
                self.write(&assoc[..al])?;
                self.write(b" ")?;
                self.type_expression(ctx)?;
                self.expect(b";")?;
                return self.write(b")");
            }
            if self.at(b"where") {
                self.where_clause(ctx)?;
            }
            self.expect(b";")?;
            self.write(b"(declare-type ")?;
            self.write(&assoc[..al])?;
            if bl > 0 {
                self.write(b" {:bounds [")?;
                self.write(&bounds[..bl])?;
                self.write(b"]}")?;
            }
            return self.write(b")");
        }
        if self.at(b"const") {
            self.take()?;
            if self.at(b"fn") || self.at(b"unsafe") || self.at(b"async") {
                self.entry(mark, b":const true")?;
                return self.member_function(mark, false, ctx);
            }
            self.out.truncate(mark);
            self.name()?;
            let mut cname = [0u8; 128];
            let cl = self.saved_length.min(cname.len());
            cname[..cl].copy_from_slice(&self.saved[..cl]);
            self.expect(b":")?;
            if self.at(b"=") {
                return Err(self.expected(&[b"a type"]));
            }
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
            if self.at(b"=") {
                self.take()?;
                self.write(b"(def ^:const ")?;
                self.write(&cname[..cl])?;
                self.write(b" ")?;
                self.write(&ty[..tl])?;
                self.write(b" ")?;
                self.expression(ctx)?;
                self.expect(b";")?;
                return self.write(b")");
            }
            self.expect(b";")?;
            self.write(b"(declare ")?;
            self.write(&cname[..cl])?;
            self.write(b" {:const true} [] ")?;
            self.write(&ty[..tl])?;
            return self.write(b")");
        }
        self.member_function(mark, false, ctx)
    }

    pub fn union_item(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.take()?;
        self.name()?;
        self.declared_regions(mark, ctx)?;
        self.head(mark, at, b"union")?;
        if self.at(b"where") {
            self.where_clause(ctx)?;
        }
        self.write(b" [")?;
        self.expect(b"{")?;
        if self.at(b"#") || self.at(b"pub") || self.kind() == Kind::Identifier {
            self.fields(ctx.with_struct_fields(true))?;
        }
        self.expect(b"}")?;
        self.write(b"])")?;
        if self.is_generic(false) {
            self.template_head(mark, true)?;
            self.write(b")")?;
        }
        self.written(true)
    }

    pub fn unsafe_impl_block(
        &mut self,
        mark: u64,
        at: Position,
        ctx: ParseCtx,
    ) -> Result<(), Problem> {
        self.expect(b"impl")?;
        if self.at(b"<") {
            self.generics.reading_impl = true;
            let r = self.generics(ctx);
            self.generics.reading_impl = false;
            r?;
        }
        let negative = if self.at(b"!") {
            self.take()?;
            true
        } else {
            false
        };
        let tmark = self.out.mark();
        self.type_expression(ctx)?;
        let mut trait_buf = [0u8; 512];
        let tl = {
            let s = self.out.since(tmark);
            let n = s.len().min(trait_buf.len());
            trait_buf[..n].copy_from_slice(&s[..n]);
            n
        };
        self.out.truncate(tmark);
        let is_global_alloc = !negative
            && (&trait_buf[..tl] == b"GlobalAlloc" || trait_buf[..tl].ends_with(b".GlobalAlloc"));
        if is_global_alloc && self.at(b"for") {
            self.generics.outer_length = 0;
            self.generics.outer_count = 0;
            self.left_out(
                at,
                b"an implementation of `GlobalAlloc` (Cap has no `alloc` crate)",
            );
            self.out.truncate(mark);
            return self.skip_item();
        }
        self.finish_trait_impl(mark, at, true, negative, &trait_buf[..tl], ctx)
    }
}
