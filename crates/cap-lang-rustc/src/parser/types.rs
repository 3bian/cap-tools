// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::kind::Kind;
use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::{Parser, ffi_primitive, is_escaped_head};

impl Parser {
    /// `array_type = "[" , type_expression , [ ";" , expression ] , "]" ;`
    pub fn array_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.expect(b"[")?;
        let inner = ctx.bracketed();
        self.type_expression(inner)?;
        if self.at(b";") {
            self.take()?;
            self.out.insert(mark, b"(array ")?;
            self.write(b" ")?;
            self.expression(inner)?;
        } else {
            self.out.insert(mark, b"(slice ")?;
        }
        self.expect(b"]")?;
        self.write(b")")
    }

    /// `fn_parameter = [ ( identifier | "_" ) , ":" ] , type_expression ;`
    pub fn fn_parameter(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"_") {
            self.take()?;
            self.expect(b":")?;
            return self.type_expression(ctx);
        }
        let mark = self.out.mark();
        let named = self.kind() == Kind::Identifier;
        self.type_expression(ctx)?;
        if named && self.at(b":") {
            self.out.truncate(mark);
            self.take()?;
            self.type_expression(ctx)?;
        }
        Ok(())
    }

    /// `fn_parameters = fn_parameter , [ "," , [ fn_parameters ] ] ;`
    pub fn fn_parameters(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.fn_parameter(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.starts_type() || self.at(b"_") {
                self.write(b" ")?;
                self.link()?;
                self.fn_parameters(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `function_type = "fn" , "(" , [ fn_parameters ] , ")" , [ "->" , type_expression ] ;`
    pub fn function_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"fn")?;
        self.write(b"(fn [")?;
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

    /// `generic_arguments = "<" , [ generic_list ] , ">" ;`
    pub fn generic_arguments(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if !self.at(b"<") {
            return Err(self.expected(&[b"`<`"]));
        }
        self.lexer.angles += 1;
        self.take()?;
        if self.kind() == Kind::Lifetime
            || self.starts_type()
            || self.starts_literal()
            || self.at(b"-")
            || self.at(b"{")
        {
            self.generic_list(ctx)?;
        }
        if !self.at(b">") {
            return Err(self.expected(&[b"`>`"]));
        }
        self.lexer.angles -= 1;
        self.take()
    }

    /// `generic_list = ( lifetime | type_expression ) , [ "," , [ generic_list ] ] ;`
    pub fn generic_list(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let item_start = self.out.mark();
        if self.kind() == Kind::Lifetime {
            self.lifetime()?;
            if &self.saved[..self.saved_length] != b"_" {
                self.write(b":region ")?;
                self.write_saved()?;
            } else if ctx.in_result {
                self.write(b":region _")?;
            }
        } else if self.starts_literal() || self.at(b"-") || self.at(b"{") {
            if self.lifetimes_only {
                self.generics.instance = true;
            }
            self.const_generic_argument(ctx)?;
        } else {
            if self.lifetimes_only {
                self.generics.instance = true;
            }
            self.type_expression(ctx)?;
            if self.at(b"=") {
                self.associated_binding(item_start, ctx)?;
            }
        }
        let wrote = self.out.mark() > item_start;
        if self.at(b",") {
            self.take()?;
            if self.kind() == Kind::Lifetime
                || self.starts_type()
                || self.starts_literal()
                || self.at(b"-")
                || self.at(b"{")
            {
                if wrote {
                    self.write(b" ")?;
                }
                self.link()?;
                self.generic_list(ctx)?;
                self.unlink();
            }
        }
        Ok(())
    }

    /// `path = path_segment , { "::" , ( path_segment | generic_arguments ) } ;`
    pub fn path(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        let mut args_end: Option<u64> = None;
        self.outside_segment();
        self.path_segment(ctx)?;
        while self.at(b"::") {
            self.take()?;
            if self.at(b"<") {
                if args_end.is_none() {
                    self.out.insert(mark, b"(instance ")?;
                    args_end = Some(self.out.mark());
                }
                self.write(b" ")?;
                let instance = self.generics.instance;
                self.generic_arguments(ctx)?;
                self.generics.instance = instance;
                if !self.at(b"::") {
                    return self.write(b")");
                }
                continue;
            }
            self.outside_segment();
            if let Some(pos) = args_end {
                let seg_mark = self.out.mark();
                self.write(b".")?;
                self.path_segment(ctx)?;
                let sl = self.out.mark() - seg_mark;
                self.out.rotate(pos, seg_mark);
                args_end = Some(pos + sl);
                continue;
            }
            self.write(b".")?;
            self.path_segment(ctx)?;
            if let Some(p) = ffi_primitive(self.out.since(mark)) {
                self.out.truncate(mark);
                self.write(p)?;
            }
        }
        if args_end.is_some() {
            return self.write(b")");
        }
        Ok(())
    }

    /// `path_segment = identifier | "self" | "super" | "crate" | "Self" ;`
    pub fn path_segment(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.raw_segment {
            self.raw_segment = false;
            self.write(b"raw")
        } else if self.at(b"Self") {
            self.take()?;
            self.write_self_type()
        } else if self.kind() == Kind::Identifier {
            let n = self.lexer.text_length;
            let rename = is_escaped_head(&self.lexer.text[..n])
                && !ctx.in_meta
                && !self.in_std_path()
                && !self.after_type_segment();
            self.write_token()?;
            if rename && !self.at(b"::") && !self.at(b"!") {
                self.write(b"_")?;
            }
            Ok(())
        } else if self.at(b"self") || self.at(b"super") || self.at(b"crate") {
            self.write_token()
        } else {
            Err(self.expected(&[b"a name"]))
        }
    }

    /// `path_type = path , [ generic_arguments ] ;`
    pub fn path_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.path(ctx)?;
        if self.out.since(mark) == b"Option" {
            self.out.truncate(mark);
            self.write(b"option")?;
        } else if self.out.since(mark) == b"char" {
            self.out.truncate(mark);
            self.write(b"char32")?;
        }
        if self.at(b"<") {
            let lifetimes_only = self.lifetimes_only;
            self.lifetimes_only = self.lifetimes_only_for(mark);
            self.out.insert(mark, b"(")?;
            self.write(b" ")?;
            let arguments = self.out.mark();
            let instance = self.generics.instance;
            self.generics.instance = false;
            self.generic_arguments(ctx)?;
            self.lifetimes_only = lifetimes_only;
            let typed = self.generics.instance;
            self.generics.instance = instance;
            if self.out.since(arguments).is_empty()
                || (!typed && Parser::only_elided_regions(self.out.since(arguments)))
            {
                self.out.truncate(arguments - 1);
                self.out.remove(mark, 1);
            } else {
                let end = self.out.mark();
                if end > arguments && self.out.byte(end - 1) == b' ' {
                    self.out.truncate(end - 1);
                }
                self.write(b")")?;
                if typed {
                    self.out.insert(mark + 1, b"instance ")?;
                }
            }
        }
        Ok(())
    }

    /// `pointer_type = "*" , ( "const" | "mut" ) , type_expression ;`
    pub fn pointer_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"*")?;
        if self.at(b"const") || self.at(b"mut") {
            self.take()?;
        } else {
            return Err(self.expected(&[b"`const` or `mut`"]));
        }
        self.write(b"(ptr ")?;
        self.type_expression(ctx)?;
        self.write(b")")
    }

    /// `reference_type = ( "&" | "&&" ) , [ lifetime ] , [ "mut" ] , type_expression ;`
    pub fn reference_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        let double = self.at(b"&&");
        if double {
            self.take()?;
        } else {
            self.expect(b"&")?;
        }
        if self.kind() == Kind::Lifetime {
            self.lifetime()?;
            self.write(b" :region ")?;
            self.write_saved()?;
        }
        let write = self.at(b"mut");
        let head: &[u8] = if write {
            self.take()?;
            b"(lease write"
        } else {
            b"(lease read"
        };
        self.out.insert(mark, head)?;
        let region = mark + head.len() as u64;
        let end = self.out.mark();
        let mut region_text = [0u8; 64];
        let region_length = (end - region) as usize;
        if region_length <= region_text.len() {
            region_text[..region_length].copy_from_slice(&self.out.since(region)[..region_length]);
        }
        self.write(b" ")?;
        let bare_slice = self.at(b"[");
        self.type_expression(ctx)?;
        let t_length = self.out.mark() - end - 1;
        if !write && self.out.since(end + 1) == b"str" && region_length <= region_text.len() {
            self.out.truncate(mark);
            if region_length == 0 {
                self.write(b"str")?;
            } else {
                self.write(b"(str")?;
                self.write(&region_text[..region_length])?;
                self.write(b")")?;
            }
            if double {
                self.out.insert(mark, b"(lease read ")?;
                self.write(b")")?;
            }
            return Ok(());
        }
        self.out.rotate(region, end);
        let t_at = region + 1;
        if bare_slice && self.out.since(t_at).starts_with(b"(slice ") {
            self.out.remove(t_at + t_length - 1, 1);
            self.out.remove(mark, head.len() + 1);
            if write {
                self.out.insert(mark + 6, b"-mut")?;
            }
        }
        self.write(b")")?;
        if double {
            self.out.insert(mark, b"(lease read ")?;
            self.write(b")")?;
        }
        Ok(())
    }

    /// `tuple_type = "(" , [ type_list ] , ")" ;`
    pub fn tuple_type(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        let mark = self.out.mark();
        self.expect(b"(")?;
        let (count, trailing) = if self.starts_type() {
            self.type_list(ctx)?
        } else {
            (0, false)
        };
        self.expect(b")")?;
        if count == 0 {
            self.write(b"unit")
        } else if count == 1 && !trailing {
            Ok(())
        } else {
            self.out.insert(mark, b"(tuple ")?;
            self.write(b")")
        }
    }

    /// `type_expression = path_type | reference_type | pointer_type | array_type | tuple_type | function_type | "!" ;`
    pub fn type_expression(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.enter()?;
        if self.starts_path() {
            self.path_type(ctx)?;
        } else if self.at(b"&") || self.at(b"&&") {
            self.reference_type(ctx)?;
        } else if self.at(b"*") {
            self.pointer_type(ctx)?;
        } else if self.at(b"[") {
            self.array_type(ctx)?;
        } else if self.at(b"(") {
            self.tuple_type(ctx)?;
        } else if self.at(b"fn") {
            self.function_type(ctx)?;
        } else if self.at(b"unsafe") || self.at(b"extern") {
            self.qualified_fn_type(b"", ctx)?;
        } else if self.at(b"dyn") {
            self.dyn_type(ctx)?;
        } else if self.at(b"impl") {
            self.impl_trait_type(ctx)?;
        } else if self.at(b"for") {
            self.hrtb_type(ctx)?;
        } else if self.at(b"<") {
            self.qualified_path_type(ctx)?;
        } else if self.at(b"_") {
            self.take()?;
            self.write(b"_")?;
        } else if self.at(b"!") {
            self.take()?;
            self.write(b"never")?;
        } else if let Some(p) = self.outside_type() {
            return Err(p);
        } else {
            return Err(self.expected(&[b"a type"]));
        }
        self.leave();
        Ok(())
    }

    /// `type_list = type_expression , [ "," , [ type_list ] ] ;`
    pub fn type_list(&mut self, ctx: ParseCtx) -> Result<(u32, bool), Problem> {
        self.type_expression(ctx)?;
        if self.at(b",") {
            self.take()?;
            if self.starts_type() {
                self.write(b" ")?;
                self.link()?;
                let (count, trailing) = self.type_list(ctx)?;
                self.unlink();
                return Ok((count + 1, trailing));
            }
            return Ok((1, true));
        }
        Ok((1, false))
    }
}
