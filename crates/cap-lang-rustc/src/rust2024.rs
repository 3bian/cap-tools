// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::kind::Kind;
use crate::parser::{NAME, Parser};
use crate::problem::Problem;
use crate::subset::is_asm;
use cap_common::lisp::position::Position;

impl Parser {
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

    pub fn macro_item(&mut self, mark: u64, at: Position) -> Result<(), Problem> {
        self.out.truncate(mark);
        self.path()?;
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

    pub fn union_item(&mut self, mark: u64, at: Position) -> Result<(), Problem> {
        self.take()?;
        self.name()?;
        self.declared_regions(mark)?;
        self.head(mark, at, b"union")?;
        if self.at(b"where") {
            self.where_clause()?;
        }
        self.write(b" [")?;
        self.struct_fields = true;
        self.expect(b"{")?;
        if self.at(b"#") || self.at(b"pub") || self.kind() == Kind::Identifier {
            let r = self.fields();
            self.struct_fields = false;
            r?;
        } else {
            self.struct_fields = false;
        }
        self.expect(b"}")?;
        self.write(b"])")?;
        if self.is_generic(false) {
            self.template_head(mark, true)?;
            self.write(b")")?;
        }
        self.written(true)
    }

    pub fn trait_item(&mut self, mark: u64, at: Position, is_unsafe: bool) -> Result<(), Problem> {
        self.expect(b"trait")?;
        if is_unsafe {
            self.entry(mark, b":unsafe true")?;
        }
        self.name()?;
        self.declared_regions(mark)?;
        if self.at(b":") {
            self.take()?;
            let mut sup = [0u8; 512];
            let sl = self.read_bounds_text(&mut sup)?;
            if sl > 0 {
                let mut entry = [0u8; 530];
                entry[..8].copy_from_slice(b":super [");
                entry[8..8 + sl].copy_from_slice(&sup[..sl]);
                entry[8 + sl] = b']';
                self.entry(mark, &entry[..9 + sl])?;
            }
        }
        if self.at(b"where") {
            self.where_clause()?;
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
        let prev_in_trait = self.in_trait;
        self.in_trait = true;
        self.expect(b"{")?;
        while !self.at(b"}") {
            if self.kind() == Kind::End {
                self.in_trait = prev_in_trait;
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                return Err(self.expected(&[b"`}`"]));
            }
            self.write(b"\n  ")?;
            let r = self.trait_member();
            if r.is_err() {
                self.in_trait = prev_in_trait;
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                return r;
            }
        }
        self.expect(b"}")?;
        self.in_trait = prev_in_trait;
        self.self_type = prev_self;
        self.self_type_length = prev_self_len;
        self.write(b")")?;
        self.written(true)
    }

    pub fn read_bounds_text(&mut self, out: &mut [u8; 512]) -> Result<usize, Problem> {
        let mark = self.out.mark();
        self.bound()?;
        while self.at(b"+") {
            self.take()?;
            if self.starts_bound() {
                self.write(b" ")?;
                self.bound()?;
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

    pub fn starts_bound(&self) -> bool {
        self.starts_path()
            || self.kind() == Kind::Lifetime
            || self.at(b"?")
            || self.at(b"for")
            || self.at(b"use")
            || self.at(b"(")
    }

    fn trait_member(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark)?;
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
                self.generics()?;
                self.generics.own = saved_own;
                self.generics.own_length = saved_len;
                self.generics.own_count = saved_cnt;
            }
            let mut bounds = [0u8; 512];
            let mut bl = 0;
            if self.at(b":") {
                self.take()?;
                bl = self.read_bounds_text(&mut bounds)?;
            }
            if self.at(b"=") {
                self.take()?;
                self.write(b"(deftype ")?;
                self.write(&assoc[..al])?;
                self.write(b" ")?;
                self.type_expression()?;
                self.expect(b";")?;
                return self.write(b")");
            }
            if self.at(b"where") {
                self.where_clause()?;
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
                return self.member_function(mark, false);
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
            self.type_expression()?;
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
                self.expression()?;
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
        self.member_function(mark, false)
    }

    fn member_function(&mut self, mark: u64, in_impl: bool) -> Result<(), Problem> {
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
            self.generics()?;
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
            self.parameters()?;
        }
        self.expect(b")")?;
        self.write(b"] ")?;
        if self.at(b"->") {
            self.take()?;
            let prev = self.in_result;
            self.in_result = true;
            let r = self.type_expression();
            self.in_result = prev;
            r?;
        } else {
            self.write(b"unit")?;
        }
        if self.at(b"where") {
            self.where_clause()?;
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
        let r = self.block(false);
        self.open = saved_open;
        self.indent = saved_indent;
        r?;
        self.write(b")")
    }

    pub fn finish_trait_impl(
        &mut self,
        mark: u64,
        at: Position,
        is_unsafe: bool,
        negative: bool,
        trait_text: &[u8],
    ) -> Result<(), Problem> {
        self.expect(b"for")?;
        let tmark = self.out.mark();
        self.type_expression()?;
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
            let r = self.where_clause();
            self.generics.reading_impl = false;
            r?;
        }
        let prev_self = self.self_type;
        let prev_self_len = self.self_type_length;
        let sl = target_len.min(NAME);
        self.self_type[..sl].copy_from_slice(&target[..sl]);
        self.self_type_length = sl;
        let prev_in = self.in_trait_impl;
        self.in_trait_impl = true;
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
                self.in_trait_impl = prev_in;
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                self.generics.outer_length = 0;
                self.generics.outer_count = 0;
                return Err(self.expected(&[b"`}`"]));
            }
            self.write(b"\n  ")?;
            let r = self.trait_impl_member();
            if r.is_err() {
                self.in_trait_impl = prev_in;
                self.self_type = prev_self;
                self.self_type_length = prev_self_len;
                self.generics.outer_length = 0;
                self.generics.outer_count = 0;
                return r;
            }
        }
        self.expect(b"}")?;
        self.in_trait_impl = prev_in;
        self.self_type = prev_self;
        self.self_type_length = prev_self_len;
        self.generics.outer_length = 0;
        self.generics.outer_count = 0;
        self.write(b")")?;
        self.written(false)
    }

    fn trait_impl_member(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark)?;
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
            self.type_expression()?;
            self.expect(b";")?;
            return self.write(b")");
        }
        if self.at(b"const") {
            self.take()?;
            if self.at(b"fn") || self.at(b"unsafe") || self.at(b"async") {
                self.entry(mark, b":const true")?;
                return self.member_function(mark, true);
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
            self.type_expression()?;
            self.expect(b"=")?;
            self.write(b" ")?;
            self.expression()?;
            self.expect(b";")?;
            return self.write(b")");
        }
        self.member_function(mark, true)
    }

    pub fn unsafe_impl_block(&mut self, mark: u64, at: Position) -> Result<(), Problem> {
        self.expect(b"impl")?;
        if self.at(b"<") {
            self.generics.reading_impl = true;
            let r = self.generics();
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
        self.type_expression()?;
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
        self.finish_trait_impl(mark, at, true, negative, &trait_buf[..tl])
    }

    pub fn dyn_type(&mut self) -> Result<(), Problem> {
        self.expect(b"dyn")?;
        self.write(b"(dyn ")?;
        self.bound()?;
        while self.at(b"+") {
            self.take()?;
            if self.kind() == Kind::Lifetime {
                self.lifetime()?;
                self.write(b" :region ")?;
                self.write_saved()?;
            } else if self.starts_bound() {
                self.write(b" + ")?;
                self.bound()?;
            }
        }
        self.write(b")")
    }

    pub fn impl_trait_type(&mut self) -> Result<(), Problem> {
        self.expect(b"impl")?;
        self.write(b"(impl-trait ")?;
        self.bound()?;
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
                self.bound()?;
            }
        }
        self.write(b")")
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

    pub fn hrtb_type(&mut self) -> Result<(), Problem> {
        self.expect(b"for")?;
        let mut lts = [0u8; 256];
        let ll = self.read_hrtb_lifetimes(&mut lts)?;
        if self.at(b"fn") || self.at(b"unsafe") || self.at(b"extern") {
            return self.qualified_fn_type(&lts[..ll]);
        }
        self.write(b"(for-lifetimes [")?;
        self.write(&lts[..ll])?;
        self.write(b"] ")?;
        self.bound()?;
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

    pub fn qualified_fn_type(&mut self, hrtb: &[u8]) -> Result<(), Problem> {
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
            self.fn_parameters()?;
        }
        self.expect(b")")?;
        self.write(b"] ")?;
        if self.at(b"->") {
            self.take()?;
            self.type_expression()?;
        } else {
            self.write(b"unit")?;
        }
        self.write(b")")
    }

    pub fn qualified_path_type(&mut self) -> Result<(), Problem> {
        self.lexer.angles += 1;
        self.expect(b"<")?;
        self.write(b"(assoc-type ")?;
        self.type_expression()?;
        if self.at(b"as") {
            self.take()?;
            self.write(b" ")?;
            self.path_type()?;
        } else {
            self.write(b" _")?;
        }
        self.expect(b">")?;
        self.lexer.angles -= 1;
        self.expect(b"::")?;
        self.write(b" ")?;
        self.path_segment()?;
        while self.at(b"::") {
            self.take()?;
            self.write(b".")?;
            self.path_segment()?;
        }
        self.write(b")")
    }

    pub fn bound_extended(&mut self) -> Result<(), Problem> {
        if self.at(b"?") {
            self.take()?;
            self.write(b"(unsized ")?;
            self.path()?;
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
            self.bound()?;
            return self.write(b")");
        }
        if self.at(b"use") {
            return self.precise_capture_bound();
        }
        if self.at(b"(") {
            self.take()?;
            self.bound()?;
            return self.expect(b")");
        }
        let mark = self.out.mark();
        self.path()?;
        if self.at(b"<") {
            self.out.insert(mark, b"(")?;
            self.lexer.angles += 1;
            self.take()?;
            self.bound_arguments()?;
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
                self.type_list()?;
            }
            self.expect(b")")?;
            self.write(b"] ")?;
            if self.at(b"->") {
                self.take()?;
                self.type_expression()?;
            } else {
                self.write(b"unit")?;
            }
            self.write(b")")?;
        }
        Ok(())
    }

    pub fn const_generic_argument(&mut self) -> Result<(), Problem> {
        if self.at(b"{") {
            self.take()?;
            let no_struct = self.no_struct;
            let in_cond = self.in_condition;
            self.no_struct = false;
            self.in_condition = false;
            let r = self.expression();
            self.no_struct = no_struct;
            self.in_condition = in_cond;
            r?;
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

    pub fn closure_expression(&mut self, is_async: bool) -> Result<(), Problem> {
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
                self.alternative()?;
                let whole = self.out.since(pm);
                if self.mutable && whole.starts_with(b"(mut ") && !whole[5..].contains(&b'(') {
                    let n = whole.len();
                    self.out.remove(pm + n as u64 - 1, 1);
                    self.out.remove(pm, 5);
                }
                self.write(b" ")?;
                if self.at(b":") {
                    self.take()?;
                    self.type_expression()?;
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
            self.type_expression()?;
        } else {
            self.write(b"_")?;
        }
        self.write(b" ")?;
        if has_ret {
            self.block(true)?;
        } else {
            self.expression()?;
        }
        self.write(b")")
    }

    pub fn for_expression(&mut self) -> Result<(), Problem> {
        self.expect(b"for")?;
        self.write(b"(for-iter ")?;
        self.pattern()?;
        self.expect(b"in")?;
        self.write(b" ")?;
        let no_struct = self.no_struct;
        let in_condition = self.in_condition;
        self.no_struct = true;
        self.in_condition = false;
        let r = self.expression();
        self.no_struct = no_struct;
        self.in_condition = in_condition;
        r?;
        self.block(false)?;
        self.write(b")")
    }

    pub fn async_expression(&mut self) -> Result<(), Problem> {
        self.expect(b"async")?;
        if self.at(b"|") || self.at(b"||") {
            return self.closure_expression(true);
        }
        let mut is_move = false;
        if self.at(b"move") {
            self.take()?;
            if self.at(b"|") || self.at(b"||") {
                return self.closure_expression_moved(true);
            }
            is_move = true;
        }
        self.write(if is_move {
            b"(async-block {:move true}"
        } else {
            b"(async-block"
        })?;
        self.block(false)?;
        self.write(b")")
    }

    fn closure_expression_moved(&mut self, is_async: bool) -> Result<(), Problem> {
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
                self.alternative()?;
                self.write(b" ")?;
                if self.at(b":") {
                    self.take()?;
                    self.type_expression()?;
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
            self.type_expression()?;
        } else {
            self.write(b"_")?;
        }
        self.write(b" ")?;
        if has_ret {
            self.block(true)?;
        } else {
            self.expression()?;
        }
        self.write(b")")
    }

    pub fn gen_expression(&mut self) -> Result<(), Problem> {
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
        self.block(false)?;
        self.write(b")")
    }

    pub fn yield_expression(&mut self) -> Result<(), Problem> {
        self.expect(b"yield")?;
        self.write(b"(yield")?;
        if self.starts_expression() {
            self.write(b" ")?;
            self.expression()?;
        }
        self.write(b")")
    }

    pub fn qualified_path_expression(&mut self) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.lexer.angles += 1;
        self.expect(b"<")?;
        let tmark = self.out.mark();
        self.type_expression()?;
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
            self.path_type()?;
            let s = self.out.since(rmark);
            trl = s.len().min(tr.len());
            tr[..trl].copy_from_slice(&s[..trl]);
            self.out.truncate(rmark);
        }
        self.expect(b">")?;
        self.lexer.angles -= 1;
        self.expect(b"::")?;
        let smark = self.out.mark();
        self.path_segment()?;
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
            let no_struct = self.no_struct;
            let in_cond = self.in_condition;
            self.no_struct = false;
            self.in_condition = false;
            if self.starts_expression() {
                self.write(b" ")?;
                self.arguments()?;
            }
            self.expect(b")")?;
            self.no_struct = no_struct;
            self.in_condition = in_cond;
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

    pub fn macro_call_expression(&mut self, mark: u64) -> Result<(), Problem> {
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
            return self.asm_arguments();
        }
        if is_cfg {
            self.out.truncate(mark);
            self.expect(b"(")?;
            let pmark = self.out.mark();
            self.write(b"[")?;
            self.meta(false)?;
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
        let no_struct = self.no_struct;
        let in_condition = self.in_condition;
        self.no_struct = false;
        self.in_condition = false;
        if close == b"]" && self.starts_expression() {
            let em = self.out.mark();
            self.write(b" ")?;
            self.expression()?;
            if self.at(b";") {
                self.take()?;
                let end = self.out.mark();
                self.expression()?;
                self.write(b" ")?;
                self.out.rotate(em + 1, end);
                self.out.insert(em + 1, b"(repeat ")?;
                self.write(b")")?;
            } else if self.at(b",") {
                self.take()?;
                if self.starts_expression() {
                    self.write(b" ")?;
                    self.arguments()?;
                }
            }
        } else if !self.at(close) {
            if self.starts_expression() {
                self.write(b" ")?;
                self.arguments()?;
            }
            if !self.at(close) {
                self.write(b" \"")?;
                self.capture_stringify(close)?;
                self.write(b"\"")?;
            }
        }
        self.expect(close)?;
        self.no_struct = no_struct;
        self.in_condition = in_condition;
        self.write(b")")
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

    pub fn finish_let_else(&mut self, mark: u64, typed: bool) -> Result<(), Problem> {
        self.expect(b"else")?;
        if typed {
            self.write(b")")?;
        }
        self.out.insert(mark, b"(let-pat ")?;
        self.write(b" ")?;
        self.open += 1;
        let br = self.block(true);
        self.open -= 1;
        br?;
        self.expect(b";")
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
}
