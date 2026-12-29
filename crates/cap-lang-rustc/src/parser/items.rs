// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;
use cap_common::text::words;

use crate::edition::Edition;
use crate::kind::Kind;
use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::{CASES, NAME, Parser};

const INTEGERS: [&[u8]; 12] = [
    b"u8", b"u16", b"u32", b"u64", b"u128", b"usize", b"i8", b"i16", b"i32", b"i64", b"i128",
    b"isize",
];

const UNSAFE_ATTRIBUTES: [&[u8]; 3] = [b"no_mangle", b"export_name", b"link_section"];

impl Parser {
    /// `attribute = "#" , "[" , ( "unsafe" , "(" , meta , ")" | meta ) , "]" ;`
    pub fn attribute(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"#")?;
        self.expect(b"[")?;
        let before = self.out.mark();
        self.entry(mark, b"")?;
        let start = self.out.mark();
        if self.at(b"unsafe") {
            self.take()?;
            self.expect(b"(")?;
            self.meta(true, ctx)?;
            self.expect(b")")?;
        } else {
            if self.edition == Edition::Rust2024 && self.kind() == Kind::Identifier {
                let mut i = 0;
                while i < UNSAFE_ATTRIBUTES.len() {
                    if self.lexer.text() == UNSAFE_ATTRIBUTES[i] {
                        return Err(self.fail(&[
                            b"edition 2024 needs `#[unsafe(",
                            UNSAFE_ATTRIBUTES[i],
                            b")]`",
                        ]));
                    }
                    i += 1;
                }
            }
            self.meta(true, ctx)?;
        }
        self.outside_attribute(start);
        let text = self.out.since(start);
        if text.len() > 9 && &text[..8] == b":repr [:" && text[text.len() - 1] == b']' {
            let inner = &text[8..text.len() - 1];
            let mut i = 0;
            let mut found = 0;
            while i < INTEGERS.len() {
                if INTEGERS[i] == inner {
                    found = i + 1;
                }
                i += 1;
            }
            if found > 0 {
                let t = INTEGERS[found - 1];
                self.repr[..t.len()].copy_from_slice(t);
                self.repr_length = t.len();
            }
        }
        self.configured(mark, before, start)?;
        self.expect(b"]")
    }

    /// `bound = path , [ "<" , bound_arguments , ">" ] ;`
    pub fn bound(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.bound_extended(ctx)
    }

    /// `bound_argument = type_expression , [ "=" , type_expression ] ;`
    pub fn bound_argument(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.kind() == Kind::Lifetime {
            self.lifetime()?;
            self.write(b":region ")?;
            return self.write_saved();
        }
        if self.starts_literal() || self.at(b"-") || self.at(b"{") {
            return self.const_generic_argument(ctx);
        }
        let mark = self.out.mark();
        self.type_expression(ctx)?;
        if self.at(b"=") {
            return self.associated_binding(mark, ctx);
        }
        Ok(())
    }

    /// `bound_arguments = bound_argument , [ "," , [ bound_arguments ] ] ;`
    pub fn bound_arguments(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.write(b" ")?;
        self.bound_argument(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.kind() == Kind::Lifetime
                || self.starts_type()
                || self.starts_literal()
                || self.at(b"{")
            {
                self.link()?;
                self.bound_arguments(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `const_item = "const" , ( "unsafe" , function | function | identifier , ":" , type_expression , "=" , expression , ";" ) ;`
    pub fn const_item(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"const")?;
        if self.at(b"unsafe") {
            self.take()?;
            self.entry(mark, b":const true")?;
            self.entry(mark, b":unsafe true")?;
            self.unsafe_fn = true;
            return self.function(mark, at, ctx);
        }
        if self.at(b"fn") {
            self.entry(mark, b":const true")?;
            return self.function(mark, at, ctx);
        }
        self.name()?;
        self.out.truncate(mark);
        self.head(mark, at, b"def ^:const")?;
        self.expect(b":")?;
        self.write(b" ")?;
        self.type_expression(ctx)?;
        self.expect(b"=")?;
        self.write(b" ")?;
        self.expression(ctx)?;
        self.expect(b";")?;
        self.write(b")")?;
        self.written(true)
    }

    /// `discriminant = [ "-" ] , integer ;`
    pub fn discriminant(&mut self) -> Result<i128, Problem> {
        let negative = self.at(b"-");
        if negative {
            self.take()?;
        }
        if self.kind() != Kind::Number {
            return Err(self.expected(&[b"an integer"]));
        }
        let v = self.lexer.token.value;
        if v > i128::MAX as u128 {
            return Err(self.fail(&[b"discriminant out of range"]));
        }
        self.take()?;
        if negative {
            Ok(-(v as i128))
        } else {
            Ok(v as i128)
        }
    }

    /// `enum_item = "enum" , identifier , [ generics ] , [ where_clause ] , "{" , [ variants ] , "}" ;`
    pub fn enum_item(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"enum")?;
        self.name()?;
        self.declared_regions(mark, ctx)?;
        self.head(mark, at, b"variant")?;
        if self.at(b"where") {
            self.where_clause(ctx)?;
        }
        let cases = self.out.mark();
        self.write(b" [")?;
        self.expect(b"{")?;
        self.case_count = 0;
        if self.at(b"#") || self.kind() == Kind::Identifier {
            self.variants(ctx)?;
        }
        self.expect(b"}")?;
        let mut data = false;
        let mut i = 0;
        while i < self.case_count {
            if self.cases[i] == u64::MAX {
                data = true;
            }
            i += 1;
        }
        let mut value: i128 = -1;
        let mut k = 0;
        while k < self.case_count {
            value = if self.explicit[k] {
                self.values[k]
            } else {
                value + 1
            };
            self.values[k] = value;
            k += 1;
        }
        let mut k = self.case_count;
        while k > 0 {
            k -= 1;
            if self.cases[k] == u64::MAX {
                continue;
            }
            if data {
                self.out.insert(self.cases[k], b" []")?;
            } else {
                let v = self.values[k];
                let end = self.out.mark();
                self.write(b" ")?;
                self.write_signed(v)?;
                self.out.rotate(self.cases[k], end);
            }
        }
        if !data {
            let end = self.out.mark();
            self.write(b" ")?;
            if self.repr_length > 0 {
                let n = self.repr_length;
                let mut i = 0;
                while i < n {
                    let b = [self.repr[i]];
                    self.write(&b)?;
                    i += 1;
                }
            } else {
                self.write(b"isize")?;
            }
            self.out.rotate(cases, end);
            let mut w = mark;
            while self.out.byte(w) != b'\n' {
                w += 1;
            }
            self.out.remove(w + 2, 7);
            self.out.insert(w + 2, b"enum")?;
        }
        self.write(b"])")?;
        if self.is_generic(false) {
            self.template_head(mark, true)?;
            self.write(b")")?;
        }
        self.written(true)
    }

    /// `extern_block = "extern" , string , "{" , { extern_function } , "}" ;`
    pub fn extern_block(&mut self, mark: u64, unsafe_: bool, ctx: ParseCtx) -> Result<(), Problem> {
        let at = self.lexer.token.start;
        self.expect(b"extern")?;
        if !unsafe_ && self.at(b"crate") {
            self.take()?;
            self.name()?;
            if self.at(b"as") {
                self.take()?;
                return Err(
                    self.fail(&[b"`extern crate .. as ..` is not in the covered Rust subset"])
                );
            }
            self.expect(b";")?;
            self.out.truncate(mark);
            return Ok(());
        }
        if self.kind() != Kind::Text || self.lexer.token.byte {
            return Err(self.expected(&[b"an ABI string"]));
        }
        self.abi.clear();
        let n = self.lexer.text_length.min(self.abi.capacity());
        let mut i = 0;
        while i < n {
            let _ = self.abi.push(self.lexer.text[i].to_ascii_lowercase());
            i += 1;
        }
        self.take()?;
        if self.at(b"fn") {
            if !self.abi.equals(b"c") {
                return Err(self.outside(&[b"a function with an ABI other than \"C\""]));
            }
            self.private_item = !self.item_public;
            self.entry(mark, b":abi :c")?;
            if unsafe_ {
                self.entry(mark, b":unsafe true")?;
                self.unsafe_fn = true;
            }
            return self.function(mark, at, ctx);
        }
        self.out.truncate(mark);
        if !unsafe_ && self.edition == Edition::Rust2024 {
            return Err(self.fail(&[b"edition 2024 needs `unsafe extern`"]));
        }
        self.expect(b"{")?;
        while self.at(b"#") || self.at(b"pub") || self.at(b"fn") {
            self.extern_function(ctx)?;
        }
        self.expect(b"}")
    }

    /// `extern_function = { attribute } , [ visibility ] , "fn" , identifier , "(" , [ parameters ] , ")" , [ "->" , type_expression ] , ";" ;`
    pub fn extern_function(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let at = self.lexer.token.start;
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        if self.at(b"pub") && self.visibility(mark)? {
            self.entry(mark, b":rust/pub :pub")?;
        }
        if self.configured_out() {
            self.out.truncate(mark);
            return self.skip_item();
        }
        self.expect(b"fn")?;
        self.entry(mark, b":abi :")?;
        let abi = self.abi;
        self.write(abi.as_slice())?;
        self.name()?;
        self.head(mark, at, b"extern")?;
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
        self.result(ctx)?;
        self.expect(b";")?;
        self.write(b")")?;
        self.written(true)
    }

    /// `field = { attribute } , [ visibility ] , identifier , ":" , type_expression ;`
    pub fn field(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        if self.at(b"pub") {
            self.visibility(mark)?;
        } else if ctx.struct_fields {
            self.entry(mark, b":private true")?;
        }
        if self.configured_out() {
            self.defer(&[b"`#[cfg]` on a field is not followed (the field is kept)"]);
        }
        let middle = self.out.mark();
        self.name()?;
        self.write_saved()?;
        self.expect(b":")?;
        self.write(b" ")?;
        let ty = self.out.mark();
        self.type_expression(ctx)?;
        if self.own_field {
            self.own_field = false;
            self.owned(ty)?;
        }
        self.attributes_after(mark, middle)
    }

    /// `fields = field , [ "," , [ fields ] ] ;`
    pub fn fields(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.field(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.at(b"#") || self.at(b"pub") || self.kind() == Kind::Identifier {
                self.write(b", ")?;
                self.link()?;
                self.fields(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `file = { inner_attribute } , { item } ;`
    pub fn file(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.write(b":edition ")?;
        self.write(self.edition.name())?;
        while self.at(b"#!") {
            self.inner_attribute(mark, ctx)?;
        }
        let start = self.out.mark();
        self.write(b"(ns ")?;
        let n = self.module_length;
        let mut i = 0;
        while i < n {
            let b = [self.module[i]];
            self.write(&b)?;
            i += 1;
        }
        self.write(b" {")?;
        self.out.rotate(mark, start);
        self.write(b"})")?;
        self.written(true)?;
        while self.starts_item() {
            self.item(ctx)?;
        }
        if self.kind() != Kind::End {
            if let Some(p) = self.outside_item() {
                return Err(p);
            }
            return Err(self.expected(&[b"an item"]));
        }
        let n = self.test_main_length;
        if n == 0 {
            return Ok(());
        }
        let name = self.test_main;
        if self.first {
            self.write(b"(declare main [] unit)")?;
            return self.written(true);
        }
        self.write(b"(defn main [] unit\n  (")?;
        self.write(&name[..n])?;
        self.write(b"))")?;
        self.written(false)
    }

    /// `function = "fn" , identifier , [ generics ] , "(" , [ parameters ] , ")" , [ "->" , type_expression ] , [ where_clause ] , block ;`
    pub fn function(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"fn")?;
        self.name()?;
        if self.test_attribute {
            self.test_attribute = false;
            let scope = self.scope;
            let saved = self.saved;
            let (sl, n) = (self.scope_length, self.saved_length);
            let ignore: &[u8] = if self.ignore_attribute {
                b" ignore"
            } else {
                b""
            };
            let panics: &[u8] = if self.should_panic_attribute {
                b" should_panic"
            } else {
                b""
            };
            self.list(&[b"test ", &scope[..sl], &saved[..n], ignore, panics]);
        }
        if self.scope_length == 0 && &self.saved[..self.saved_length] == b"main" {
            self.private_item = false;
        }
        if self.test_build && self.scope_length == 0 && &self.saved[..self.saved_length] == b"main"
        {
            let r: &[u8] = b"main_replaced_by_test";
            self.saved[..r.len()].copy_from_slice(r);
            self.saved_length = r.len();
        }
        let word: &[u8] = if self.first { b"declare" } else { b"defn" };
        self.head(mark, at, word)?;
        self.mutables_length = 0;
        if self.at(b"<") {
            self.generics(ctx)?;
        } else {
            self.clear_own_generics();
        }
        let generic = self.is_generic(true);
        if generic && self.first {
            self.drop_generic_declaration(mark);
        }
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
        self.result(ctx)?;
        if self.at(b"where") {
            self.where_clause(ctx)?;
        }
        if generic && !self.first {
            self.template_head(mark, false)?;
        }
        let wrap = self.unsafe_fn && self.edition == Edition::Rust2021;
        self.unsafe_fn = false;
        if self.first {
            self.write(b")")?;
            self.written(true)?;
            self.out.silent = true;
            self.indent = 0;
            self.hoisted_length = 0;
            self.block(false, ctx)?;
            self.out.silent = false;
            self.written(true)?;
            let n = self.hoisted_length;
            self.hoisted_length = 0;
            let mut i = 0;
            while i < n {
                let b = [self.hoisted[i]];
                if b[0] == b'\n' {
                    self.written(true)?;
                } else {
                    self.write(&b)?;
                }
                i += 1;
            }
            return Ok(());
        }
        self.indent = 0;
        let lets = self.mutables_length > 0;
        if lets {
            self.out.line(1)?;
            self.write(b"(let [")?;
            let n = self.mutables_length;
            let mut i = 0;
            while i < n {
                let b = [self.mutables[i]];
                self.write(&b)?;
                i += 1;
            }
            self.write(b"]")?;
            self.indent += 1;
        }
        if wrap {
            self.out.line(self.indent + 1)?;
            self.write(b"(unsafe {:safety \"the body of an unsafe fn (edition 2021)\"}")?;
            self.indent += 1;
        }
        self.block(false, ctx)?;
        if wrap {
            self.write(b")")?;
        }
        if lets {
            self.write(b")")?;
        }
        self.write(b")")?;
        if generic {
            self.write(b")")?;
        }
        self.written(false)
    }

    /// `generics = "<" , [ lifetimes ] , [ type_parameters ] , ">" ;`
    pub fn generics(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if !self.at(b"<") {
            return Err(self.expected(&[b"`<`"]));
        }
        self.lexer.angles += 1;
        self.take()?;
        if !self.generics.reading_impl {
            self.clear_own_generics();
        }
        if self.kind() == Kind::Lifetime {
            self.lifetimes()?;
        }
        if self.kind() == Kind::Identifier || self.at(b"const") {
            self.type_parameters(ctx)?;
        }
        if !self.at(b">") {
            return Err(self.expected(&[b"`>`"]));
        }
        self.lexer.angles -= 1;
        self.take()
    }

    /// `impl_block = "impl" , [ generics ] , identifier , [ generic_arguments ] , [ where_clause ] , "{" , { impl_item } , "}" ;`
    pub fn impl_block(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        let at = self.lexer.token.start;
        self.out.truncate(mark);
        self.expect(b"impl")?;
        if self.at(b"<") {
            self.generics.reading_impl = true;
            let r = self.generics(ctx);
            self.generics.reading_impl = false;
            r?;
        }
        if self.at(b"!") {
            self.take()?;
            let tmark = self.out.mark();
            self.type_expression(ctx)?;
            let mut tr = [0u8; 512];
            let tl = {
                let s = self.out.since(tmark);
                let n = s.len().min(tr.len());
                tr[..n].copy_from_slice(&s[..n]);
                n
            };
            self.out.truncate(tmark);
            return self.finish_trait_impl(mark, at, false, true, &tr[..tl], ctx);
        }
        let is_ident = self.kind() == Kind::Identifier;
        let tmark = self.out.mark();
        self.type_expression(ctx)?;
        let mut first_buf = [0u8; 512];
        let fl = {
            let s = self.out.since(tmark);
            let n = s.len().min(first_buf.len());
            first_buf[..n].copy_from_slice(&s[..n]);
            n
        };
        self.out.truncate(tmark);
        let drop = is_ident && &first_buf[..fl] == b"Drop" && self.at(b"for");
        if self.at(b"for") && !drop {
            return self.finish_trait_impl(mark, at, false, false, &first_buf[..fl], ctx);
        }
        if drop {
            self.take()?;
            self.name()?;
            if self.at(b"<") {
                let start = self.out.mark();
                self.lifetimes_only = true;
                self.generic_arguments(ctx)?;
                self.lifetimes_only = false;
                self.generics.instance = false;
                self.out.truncate(start);
            }
        } else {
            let name_slice: &[u8] = if first_buf[..fl].starts_with(b"(instance ") {
                let mut e = 10;
                while e < fl && first_buf[e] != b' ' && first_buf[e] != b')' {
                    e += 1;
                }
                &first_buf[10..e]
            } else if fl > 1 && first_buf[0] == b'(' {
                let mut e = 1;
                while e < fl && first_buf[e] != b' ' && first_buf[e] != b')' {
                    e += 1;
                }
                &first_buf[1..e]
            } else {
                &first_buf[..fl]
            };
            let n = name_slice.len().min(NAME);
            self.saved[..n].copy_from_slice(&name_slice[..n]);
            self.saved_length = n;
        }
        let item_ctx = ctx.with_drop_impl(drop);
        let n = self.saved_length;
        self.self_type[..n].copy_from_slice(&self.saved[..n]);
        self.self_type_length = n;
        let scope = self.scope_length;
        self.push_scope()?;
        if self.at(b"where") {
            self.generics.reading_impl = true;
            let r = self.where_clause(ctx);
            self.generics.reading_impl = false;
            r?;
        }
        self.expect(b"{")?;
        while self.at(b"#")
            || self.at(b"pub")
            || self.at(b"const")
            || self.at(b"async")
            || self.at(b"gen")
            || self.at(b"unsafe")
            || self.at(b"fn")
        {
            self.impl_item(item_ctx)?;
        }
        self.expect(b"}")?;
        self.scope_length = scope;
        self.self_type_length = 0;
        self.generics.outer_length = 0;
        self.generics.outer_count = 0;
        Ok(())
    }

    /// `impl_item = { attribute } , [ visibility ] , ( const_item | "unsafe" , function | function ) ;`
    pub fn impl_item(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let at = self.lexer.token.start;
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        let public = self.at(b"pub");
        if public {
            self.visibility(mark)?;
        }
        if self.configured_out() {
            self.out.truncate(mark);
            return self.skip_item();
        }
        self.private_item = !public && !ctx.drop_impl;
        if ctx.drop_impl {
            if !self.at(b"fn") {
                return Err(self.expected(&[b"`fn drop(&mut self)`"]));
            }
            self.entry(mark, b":rust/drop true")?;
        }
        if self.at(b"const") {
            self.const_item(mark, at, ctx)
        } else if self.at(b"async") {
            self.take()?;
            self.entry(mark, b":async true")?;
            if self.at(b"unsafe") {
                self.take()?;
                self.entry(mark, b":unsafe true")?;
                self.unsafe_fn = true;
            }
            self.function(mark, at, ctx)
        } else if self.at(b"gen") {
            self.take()?;
            self.entry(mark, b":gen true")?;
            self.function(mark, at, ctx)
        } else if self.at(b"unsafe") {
            self.take()?;
            self.entry(mark, b":unsafe true")?;
            self.unsafe_fn = true;
            self.function(mark, at, ctx)
        } else if self.at(b"fn") {
            self.function(mark, at, ctx)
        } else {
            Err(self.expected(&[b"`const`, `unsafe` or `fn`"]))
        }
    }

    /// `inner_attribute = "#!" , "[" , meta , "]" ;`
    pub fn inner_attribute(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"#!")?;
        self.expect(b"[")?;
        self.entry(mark, b"")?;
        self.meta(true, ctx)?;
        self.expect(b"]")
    }

    /// `item = { attribute } , [ visibility ] , ( use_declaration | module | const_item | static_item | type_alias | struct_item | enum_item | impl_block | unsafe_item | extern_block | function ) ;`
    pub fn item(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let at = self.lexer.token.start;
        let mark = self.out.mark();
        self.repr_length = 0;
        self.test_attribute = false;
        self.ignore_attribute = false;
        self.should_panic_attribute = false;
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        let public = self.at(b"pub");
        self.item_public = public;
        let plain = public && self.visibility(mark)?;
        if self.configured_out() {
            self.out.truncate(mark);
            return self.skip_item();
        }
        {
            let attrs = self.out.since(mark);
            let hook = if words::find(attrs, b":panic_handler").is_some() {
                Some(&b"a `#[panic_handler]` function (a Cap panic traps)"[..])
            } else if words::find(attrs, b":global_allocator").is_some() {
                Some(&b"a `#[global_allocator]` static (Cap has no `alloc` crate)"[..])
            } else {
                None
            };
            if let Some(what) = hook {
                self.left_out(at, what);
                self.out.truncate(mark);
                return self.skip_item();
            }
        }
        self.private_item = !public
            && !(self.at(b"use") || self.at(b"mod") || self.at(b"impl") || self.at(b"extern"));
        if self.at(b"use") {
            self.use_declaration(mark, plain, ctx)
        } else if self.at(b"mod") {
            self.module(mark, ctx)
        } else if self.at(b"const") {
            self.const_item(mark, at, ctx)
        } else if self.at(b"static") {
            self.static_item(mark, at, ctx)
        } else if self.at(b"type") {
            self.type_alias(mark, at, ctx)
        } else if self.at(b"struct") {
            self.struct_item(mark, at, ctx)
        } else if self.at(b"enum") {
            self.enum_item(mark, at, ctx)
        } else if self.at(b"trait") {
            self.trait_item(mark, at, false, ctx)
        } else if self.at(b"impl") {
            self.impl_block(mark, ctx)
        } else if self.at(b"unsafe") {
            self.unsafe_item(mark, at, ctx)
        } else if self.at(b"async") {
            self.take()?;
            self.entry(mark, b":async true")?;
            if self.at(b"unsafe") {
                self.take()?;
                self.entry(mark, b":unsafe true")?;
                self.unsafe_fn = true;
            }
            self.function(mark, at, ctx)
        } else if self.at(b"gen") {
            self.take()?;
            self.entry(mark, b":gen true")?;
            self.function(mark, at, ctx)
        } else if self.at(b"extern") {
            self.extern_block(mark, false, ctx)
        } else if self.at(b"fn") {
            self.function(mark, at, ctx)
        } else if self.kind() == Kind::Identifier && self.lexer.text() == b"macro_rules" {
            self.macro_rules_item(mark, at)
        } else if self.kind() == Kind::Identifier && self.lexer.text() == b"union" {
            self.union_item(mark, at, ctx)
        } else if let Some(p) = self.outside_item() {
            Err(p)
        } else if self.kind() == Kind::Identifier {
            self.macro_item(mark, at, ctx)
        } else {
            Err(self.expected(&[b"an item"]))
        }
    }

    /// `lifetimes = lifetime , [ "," , [ lifetimes ] ] ;`
    pub fn lifetimes(&mut self) -> Result<(), Problem> {
        self.lifetime()?;
        let n = self.saved_length;
        let sep = if !self.regions.is_empty() { 1 } else { 0 };
        if sep + n <= self.regions.remaining() {
            if sep > 0 {
                let _ = self.regions.push(b' ');
            }
            let _ = self.regions.append(&self.saved[..n]);
        }
        if self.at(b",") {
            self.take()?;
            if self.kind() == Kind::Lifetime {
                self.link()?;
                self.lifetimes()?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `meta = path , [ meta_input ] ;`
    pub fn meta(&mut self, top: bool, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.write(b":")?;
        self.path(ctx.with_in_meta(true))?;
        if self.at(b"(") || self.at(b"=") {
            if top {
                self.write(b" ")?;
                self.meta_input(ctx)?;
            } else {
                self.out.insert(mark, b"[")?;
                self.write(b" ")?;
                self.meta_input(ctx)?;
                self.write(b"]")?;
            }
        } else if top {
            self.write(b" true")?;
        }
        Ok(())
    }

    /// `meta_input = "(" , [ meta_list ] , ")" | "=" , literal ;`
    pub fn meta_input(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"(") {
            self.take()?;
            self.write(b"[")?;
            if self.starts_path() {
                self.meta_list(ctx)?;
            }
            self.expect(b")")?;
            self.write(b"]")
        } else if self.at(b"=") {
            self.take()?;
            self.literal()
        } else {
            Err(self.expected(&[b"`(` or `=`"]))
        }
    }

    /// `meta_list = meta , [ "," , [ meta_list ] ] ;`
    pub fn meta_list(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.meta(false, ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.starts_path() {
                self.write(b" ")?;
                self.link()?;
                self.meta_list(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `module = "mod" , identifier , ( ";" | "{" , { item } , "}" ) ;`
    pub fn module(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        let mut path = [0u8; NAME];
        let mut path_length = 0;
        if let Some((a, b)) = self.path_attribute(mark) {
            let l = if b - a > NAME { NAME } else { b - a };
            path[..l].copy_from_slice(&self.out.since(mark)[a..a + l]);
            path_length = l;
        }
        self.out.truncate(mark);
        self.expect(b"mod")?;
        self.name()?;
        if self.at(b";") {
            self.take()?;
            let scope = self.scope;
            let saved = self.saved;
            let (sl, n) = (self.scope_length, self.saved_length);
            self.list(&[
                b"mod ",
                &scope[..sl],
                &saved[..n],
                b" ",
                &path[..path_length],
            ]);
            self.write(b"(import self.")?;
            let n = self.saved_length;
            let mut i = 0;
            while i < n {
                let b = [self.saved[i]];
                self.write(&b)?;
                i += 1;
            }
            self.write(b" [])")?;
            return self.written(true);
        }
        if !self.at(b"{") {
            return Err(self.expected(&[b"`;` or `{`"]));
        }
        self.take()?;
        let scope = self.scope_length;
        self.push_scope()?;
        while self.starts_item() {
            self.item(ctx)?;
        }
        self.scope_length = scope;
        if !self.at(b"}")
            && let Some(p) = self.outside_item()
        {
            return Err(p);
        }
        self.expect(b"}")
    }

    /// `parameter = self_parameter | "mut" , ( "self" | typed_parameter ) | typed_parameter ;`
    pub fn parameter(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"self") || self.at(b"&") {
            self.self_parameter()
        } else if self.at(b"mut") {
            self.take()?;
            if self.at(b"self") {
                self.take()?;
                self.write(b"self ")?;
                self.write_self_type()?;
                self.saved[..4].copy_from_slice(b"self");
                self.saved_length = 4;
                self.mutable_saved()
            } else {
                self.typed_parameter(true, ctx)
            }
        } else if self.kind() == Kind::Identifier || self.at(b"_") {
            self.typed_parameter(false, ctx)
        } else {
            Err(self.expected(&[b"a parameter"]))
        }
    }

    /// `parameters = parameter , [ "," , [ parameters ] ] ;`
    pub fn parameters(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.parameter(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.at(b"&")
                || self.at(b"self")
                || self.at(b"mut")
                || self.at(b"_")
                || self.kind() == Kind::Identifier
            {
                self.write(b", ")?;
                self.link()?;
                self.parameters(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `self_parameter = "self" | "&" , [ lifetime ] , [ "mut" ] , "self" ;`
    pub fn self_parameter(&mut self) -> Result<(), Problem> {
        if self.at(b"self") {
            self.take()?;
            self.write(b"self ")?;
            return self.write_self_type();
        }
        self.expect(b"&")?;
        let region = self.kind() == Kind::Lifetime;
        if region {
            self.lifetime()?;
        }
        let write = self.at(b"mut");
        if write {
            self.take()?;
        }
        self.expect(b"self")?;
        self.write(if write {
            b"self (lease write "
        } else {
            b"self (lease read "
        })?;
        self.write_self_type()?;
        if region {
            self.write(b" :region ")?;
            self.write_saved()?;
        }
        self.write(b")")
    }

    /// `static_item = "static" , [ "mut" ] , identifier , ":" , type_expression , "=" , expression , ";" ;`
    pub fn static_item(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"static")?;
        if self.at(b"mut") {
            self.take()?;
            self.entry(mark, b":mut true")?;
        }
        self.name()?;
        self.head(mark, at, b"def")?;
        self.expect(b":")?;
        self.write(b" ")?;
        self.type_expression(ctx)?;
        self.expect(b"=")?;
        self.write(b" ")?;
        self.expression(ctx)?;
        self.expect(b";")?;
        self.write(b")")?;
        self.written(false)
    }

    /// `struct_item = "struct" , identifier , [ generics ] , [ where_clause ] , ( "{" , [ fields ] , "}" | "(" , [ tuple_fields ] , ")" , ";" | ";" ) ;`
    pub fn struct_item(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"struct")?;
        self.name()?;
        self.declared_regions(mark, ctx)?;
        self.head(mark, at, b"record")?;
        if self.at(b"where") {
            self.where_clause(ctx)?;
        }
        self.write(b" [")?;
        self.struct_body(ctx.with_struct_fields(true))?;
        self.write(b"])")?;
        if self.is_generic(false) {
            self.template_head(mark, true)?;
            self.write(b")")?;
        }
        self.written(true)
    }

    /// `tuple_field = { attribute } , [ visibility ] , type_expression ;`
    pub fn tuple_field(&mut self, index: u32, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        if self.at(b"pub") {
            self.visibility(mark)?;
        } else if ctx.struct_fields {
            self.entry(mark, b":private true")?;
        }
        if self.configured_out() {
            self.defer(&[b"`#[cfg]` on a field is not followed (the field is kept)"]);
        }
        let middle = self.out.mark();
        self.write_number(index as u128)?;
        self.write(b" ")?;
        self.type_expression(ctx)?;
        self.attributes_after(mark, middle)
    }

    /// `tuple_fields = tuple_field , [ "," , [ tuple_fields ] ] ;`
    pub fn tuple_fields(&mut self, index: u32, ctx: ParseCtx) -> Result<(), Problem> {
        self.tuple_field(index, ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.at(b"#") || self.at(b"pub") || self.starts_type() {
                self.write(b", ")?;
                self.link()?;
                self.tuple_fields(index + 1, ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `type_alias = "type" , identifier , "=" , type_expression , ";" ;`
    pub fn type_alias(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"type")?;
        self.name()?;
        if self.at(b"<") {
            let saved = self.saved;
            let saved_len = self.saved_length;
            self.generics(ctx)?;
            self.saved = saved;
            self.saved_length = saved_len;
        }
        if self.at(b"where") {
            self.where_clause(ctx)?;
        }
        self.out.truncate(mark);
        self.head(mark, at, b"deftype")?;
        self.expect(b"=")?;
        self.write(b" ")?;
        self.type_expression(ctx)?;
        self.expect(b";")?;
        self.write(b")")?;
        self.written(true)
    }

    /// `type_parameter = identifier , [ ":" , bound , { "+" , bound } ] , [ "=" , type_expression ] ;`
    pub fn type_parameter(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.keep_type_parameter(ctx)
    }

    /// `type_parameters = type_parameter , [ "," , [ type_parameters ] ] ;`
    pub fn type_parameters(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if let Some(p) = self.outside_generics() {
            return Err(p);
        }
        self.type_parameter(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.kind() == Kind::Identifier || self.at(b"const") {
                self.link()?;
                self.type_parameters(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `typed_parameter = ( identifier | "_" ) , ":" , type_expression ;`
    pub fn typed_parameter(&mut self, mutable: bool, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"_") {
            self.take()?;
            self.saved[0] = b'_';
            self.saved_length = 1;
        } else {
            self.name()?;
        }
        if mutable {
            self.mutable_saved()?;
        }
        self.write_saved()?;
        let owned = self.owns(&self.saved[..self.saved_length]);
        self.expect(b":")?;
        self.write(b" ")?;
        let ty = self.out.mark();
        self.type_expression(ctx)?;
        if owned {
            self.owned(ty)?;
        }
        Ok(())
    }

    /// `unsafe_item = "unsafe" , ( extern_block | function ) ;`
    pub fn unsafe_item(&mut self, mark: u64, at: Position, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"unsafe")?;
        if self.at(b"trait") {
            return self.trait_item(mark, at, true, ctx);
        }
        if self.at(b"impl") {
            return self.unsafe_impl_block(mark, at, ctx);
        }
        if self.at(b"extern") {
            self.extern_block(mark, true, ctx)
        } else if self.at(b"async") {
            self.take()?;
            self.entry(mark, b":unsafe true")?;
            self.entry(mark, b":async true")?;
            self.unsafe_fn = true;
            self.function(mark, at, ctx)
        } else if self.at(b"fn") {
            self.entry(mark, b":unsafe true")?;
            self.unsafe_fn = true;
            self.function(mark, at, ctx)
        } else if let Some(p) = self.outside_item() {
            Err(p)
        } else {
            Err(self.expected(&[b"`extern`, `trait`, `impl` or `fn`"]))
        }
    }

    /// `use_declaration = "use" , use_path , ";" ;`
    pub fn use_declaration(&mut self, mark: u64, public: bool, ctx: ParseCtx) -> Result<(), Problem> {
        self.out.truncate(mark);
        self.expect(b"use")?;
        self.write(b"(import ")?;
        self.use_path(ctx)?;
        self.expect(b";")?;
        if !public {
            self.write(b" {:private true}")?;
        }
        self.write(b")")?;
        self.written(true)
    }

    /// `use_name = path_segment , [ "as" , identifier ] ;`
    pub fn use_name(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.outside_segment();
        self.path_segment(ctx)?;
        if self.at(b"as") {
            self.take()?;
            self.name()?;
            self.write(b" :as ")?;
            self.write_saved()?;
        }
        Ok(())
    }

    /// `use_names = use_name , [ "," , [ use_names ] ] ;`
    pub fn use_names(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.use_name(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.starts_path() {
                self.write(b" ")?;
                self.link()?;
                self.use_names(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `use_path = path_segment , [ "::" , use_rest | "as" , identifier ] ;`
    pub fn use_path(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.outside_segment();
        self.path_segment(ctx)?;
        if self.at(b"::") {
            self.take()?;
            return self.use_rest(ctx);
        }
        if self.out.byte(mark - 1) != b'.' {
            if self.at(b"as") {
                self.take()?;
                self.name()?;
                self.write(b" :as ")?;
                self.write_saved()?;
            }
            return self.write(b" []");
        }
        self.out.remove(mark - 1, 1);
        self.out.insert(mark - 1, b" [")?;
        if self.at(b"as") {
            self.take()?;
            self.name()?;
            self.write(b" :as ")?;
            self.write_saved()?;
        }
        self.write(b"]")
    }

    /// `use_rest = use_path | "*" | "{" , [ use_names ] , "}" ;`
    pub fn use_rest(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"*") {
            self.take()?;
            self.write(b" [*]")
        } else if self.at(b"{") {
            self.take()?;
            self.write(b" [")?;
            if self.starts_path() {
                self.use_names(ctx)?;
            }
            self.expect(b"}")?;
            self.write(b"]")
        } else if self.starts_path() {
            self.write(b".")?;
            self.use_path(ctx)
        } else {
            Err(self.expected(&[b"a name, `*` or `{`"]))
        }
    }

    /// `variant = { attribute } , identifier , [ "(" , [ tuple_fields ] , ")" | "{" , [ fields ] , "}" | "=" , discriminant ] ;`
    pub fn variant(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        while self.at(b"#") {
            self.attribute(mark, ctx)?;
        }
        if self.configured_out() {
            self.defer(&[b"`#[cfg]` on an enum case is not followed (the case is kept)"]);
        }
        self.out.truncate(mark);
        if self.case_count == CASES {
            let at = self.lexer.token.start;
            return Err(self
                .lexer
                .report
                .problem(b"R010", at, 0, &[b"too many enum cases"]));
        }
        let k = self.case_count;
        self.case_count += 1;
        self.explicit[k] = false;
        self.name()?;
        self.write_saved()?;
        self.cases[k] = self.out.mark();
        if self.at(b"(") {
            self.take()?;
            self.cases[k] = u64::MAX;
            self.write(b" [")?;
            if self.at(b"#") || self.at(b"pub") || self.starts_type() {
                self.tuple_fields(0, ctx.with_struct_fields(false))?;
            }
            self.expect(b")")?;
            self.write(b"]")?;
        } else if self.at(b"{") {
            self.take()?;
            self.cases[k] = u64::MAX;
            self.write(b" [")?;
            if self.at(b"#") || self.at(b"pub") || self.kind() == Kind::Identifier {
                self.fields(ctx.with_struct_fields(false))?;
            }
            self.expect(b"}")?;
            self.write(b"]")?;
        } else if self.at(b"=") {
            self.take()?;
            self.values[k] = self.discriminant()?;
            self.explicit[k] = true;
        }
        Ok(())
    }

    /// `variants = variant , [ "," , [ variants ] ] ;`
    pub fn variants(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.variant(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.at(b"#") || self.kind() == Kind::Identifier {
                self.write(b", ")?;
                self.link()?;
                self.variants(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `visibility = "pub" , [ "(" , ( "crate" | "super" | "self" ) , ")" ] ;`
    pub fn visibility(&mut self, mark: u64) -> Result<bool, Problem> {
        self.expect(b"pub")?;
        if self.at(b"(") {
            self.take()?;
            if self.at(b"crate") || self.at(b"super") || self.at(b"self") {
                self.entry(mark, b":rust/pub :")?;
                self.write_token()?;
            } else {
                return Err(self.expected(&[b"`crate`, `super` or `self`"]));
            }
            self.expect(b")")?;
            return Ok(false);
        }
        Ok(true)
    }

    /// `where_clause = "where" , where_predicates ;`
    pub fn where_clause(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"where")?;
        self.where_predicates(ctx)
    }

    /// `where_predicate = identifier , ":" , bound , { "+" , bound } ;`
    pub fn where_predicate(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.keep_where_predicate(ctx)
    }

    /// `where_predicates = where_predicate , [ "," , [ where_predicates ] ] ;`
    pub fn where_predicates(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.where_predicate(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.starts_type() || self.kind() == Kind::Lifetime || self.at(b"for") {
                self.link()?;
                self.where_predicates(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }
}
