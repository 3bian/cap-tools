// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::generics::{BOUNDS, PARAMETERS};
use crate::kind::Kind;
use crate::parse_ctx::ParseCtx;
use crate::problem::Problem;

use super::Parser;

impl Parser {
    pub fn associated_binding(&mut self, mark: u64, ctx: ParseCtx) -> Result<(), Problem> {
        let mut name = [0u8; 256];
        let n = {
            let text = self.out.since(mark);
            let mut ok = !text.is_empty() && text.len() <= name.len();
            let mut i = 0;
            while ok && i < text.len() {
                ok = text[i].is_ascii_alphanumeric() || text[i] == b'_';
                i += 1;
            }
            if ok {
                name[..text.len()].copy_from_slice(text);
                text.len()
            } else {
                0
            }
        };
        if n == 0 {
            return Err(self.outside(&[b"an associated type binding not named by an identifier"]));
        }
        self.take()?;
        self.out.truncate(mark);
        if mark >= 2 && self.out.since(mark - 2) == b"} " {
            self.out.truncate(mark - 2);
            self.write(b", :")?;
        } else {
            self.write(b"{:")?;
        }
        self.write(&name[..n])?;
        self.write(b" ")?;
        self.type_expression(ctx)?;
        self.write(b"}")
    }

    fn bounds_vector(&mut self, out: &mut [u8; BOUNDS], ctx: ParseCtx) -> Result<usize, Problem> {
        let mark = self.out.mark();
        self.write(b"[")?;
        self.bound(ctx)?;
        while self.at(b"+") {
            self.take()?;
            self.write(b" ")?;
            self.bound(ctx)?;
        }
        self.write(b"]")?;
        let n = {
            let text = self.out.since(mark);
            if text.len() > BOUNDS {
                0
            } else {
                out[..text.len()].copy_from_slice(text);
                text.len()
            }
        };
        self.out.truncate(mark);
        if n == 0 {
            return Err(self.outside(&[b"a type parameter's bounds longer than 512 bytes"]));
        }
        Ok(n)
    }

    pub fn clear_own_generics(&mut self) {
        self.generics.own_length = 0;
        self.generics.own_count = 0;
    }

    pub fn drop_generic_declaration(&mut self, mark: u64) {
        let start = self.item_start(mark);
        self.out.truncate(start);
        self.out.silent = true;
    }

    pub fn is_generic(&self, function: bool) -> bool {
        self.generics.own_count > 0 || (function && self.generics.outer_count > 0)
    }

    fn item_start(&self, mark: u64) -> u64 {
        let text = self.out.since(mark);
        if !text.starts_with(b"(loc ") {
            return mark;
        }
        let mut i = 0;
        while i < text.len() && text[i] != b'\n' {
            i += 1;
        }
        mark + i as u64 + 1
    }

    pub fn keep_const_parameter(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        self.expect(b"const")?;
        if self.kind() != Kind::Identifier {
            return Err(self.expected(&[b"a const parameter name"]));
        }
        let mut name = [0u8; 256];
        let n = self.lexer.text_length.min(name.len());
        name[..n].copy_from_slice(&self.lexer.text[..n]);
        self.take()?;
        self.expect(b":")?;
        let tmark = self.out.mark();
        self.type_expression(ctx)?;
        let mut ty = [0u8; BOUNDS];
        let tl = {
            let text = self.out.since(tmark);
            let l = text.len().min(BOUNDS);
            ty[..l].copy_from_slice(&text[..l]);
            l
        };
        self.out.truncate(tmark);
        let mut default = [0u8; BOUNDS];
        let mut dl = 0;
        if self.at(b"=") {
            self.take()?;
            let dmark = self.out.mark();
            self.const_generic_argument(ctx)?;
            {
                let text = self.out.since(dmark);
                let l = text.len().min(BOUNDS);
                default[..l].copy_from_slice(&text[..l]);
                dl = l;
            }
            self.out.truncate(dmark);
        }
        let first = if self.generics.reading_impl {
            self.generics.outer_count == 0
        } else {
            self.generics.own_count == 0
        };
        let mut fits = self.generics.put(if first { b"" } else { b" " })
            && self.generics.put(b"(const-param ")
            && self.generics.put(&name[..n])
            && self.generics.put(b" ")
            && self.generics.put(&ty[..tl]);
        let has_map = dl > 0 || self.generics.reading_impl;
        if has_map {
            fits = fits && self.generics.put(b" {");
            if dl > 0 {
                fits = fits && self.generics.put(b":default ") && self.generics.put(&default[..dl]);
                if self.generics.reading_impl {
                    fits = fits && self.generics.put(b", ");
                }
            }
            if self.generics.reading_impl {
                fits = fits && self.generics.put(b":rust/impl true");
            }
            fits = fits && self.generics.put(b"}");
        }
        fits = fits && self.generics.put(b")");
        if !fits {
            return Err(self.outside(&[b"type parameters longer than 1024 bytes"]));
        }
        if self.generics.reading_impl {
            self.generics.outer_count += 1;
        } else {
            self.generics.own_count += 1;
        }
        Ok(())
    }

    pub fn keep_type_parameter(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.at(b"const") {
            return self.keep_const_parameter(ctx);
        }
        if self.kind() != Kind::Identifier {
            return Err(self.expected(&[b"a type parameter"]));
        }
        let mut name = [0u8; 256];
        let n = self.lexer.text_length.min(name.len());
        name[..n].copy_from_slice(&self.lexer.text[..n]);
        self.take()?;
        let mut bounds = [0u8; BOUNDS];
        let mut bl = 0;
        if self.at(b":") {
            self.take()?;
            bl = self.bounds_vector(&mut bounds, ctx)?;
        }
        let mut default = [0u8; BOUNDS];
        let mut dl = 0;
        if self.at(b"=") {
            self.take()?;
            let mark = self.out.mark();
            self.type_expression(ctx)?;
            {
                let text = self.out.since(mark);
                if text.len() <= BOUNDS {
                    default[..text.len()].copy_from_slice(text);
                    dl = text.len();
                }
            }
            self.out.truncate(mark);
            if dl == 0 {
                return Err(self.outside(&[b"a default type longer than 512 bytes"]));
            }
        }
        let first = if self.generics.reading_impl {
            self.generics.outer_count == 0
        } else {
            self.generics.own_count == 0
        };
        let impl_key: &[u8] = if self.generics.reading_impl {
            b":rust/impl true"
        } else {
            b""
        };
        let entries: [(&[u8], &[u8]); 3] = [
            (b":rust/bounds ", &bounds[..bl]),
            (b":default ", &default[..dl]),
            (impl_key, b""),
        ];
        let mut fits = self.generics.put(if first { b"" } else { b" " })
            && self.generics.put(b"(typename ")
            && self.generics.put(&name[..n]);
        let mut written = 0;
        let mut k = 0;
        while k < entries.len() {
            let (key, value) = entries[k];
            if !key.is_empty() && (!value.is_empty() || k == 2) {
                fits = fits
                    && self.generics.put(if written == 0 { b" {" } else { b", " })
                    && self.generics.put(key)
                    && self.generics.put(value);
                written += 1;
            }
            k += 1;
        }
        if written > 0 {
            fits = fits && self.generics.put(b"}");
        }
        fits = fits && self.generics.put(b")");
        if !fits {
            return Err(self.outside(&[b"type parameters longer than 1024 bytes"]));
        }
        if self.generics.reading_impl {
            self.generics.outer_count += 1;
        } else {
            self.generics.own_count += 1;
        }
        Ok(())
    }

    pub fn keep_where_predicate(&mut self, ctx: ParseCtx) -> Result<(), Problem> {
        if self.kind() == Kind::Lifetime {
            self.lifetime()?;
            self.expect(b":")?;
            let mut bounds = [0u8; BOUNDS];
            let _ = self.bounds_vector(&mut bounds, ctx)?;
            return Ok(());
        }
        let mut hrtb = false;
        if self.at(b"for") {
            self.take()?;
            let mut lts = [0u8; 256];
            let _ = self.read_hrtb_lifetimes(&mut lts)?;
            hrtb = true;
        }
        let mark = self.out.mark();
        let simple = !hrtb && self.kind() == Kind::Identifier;
        self.type_expression(ctx)?;
        let mut name = [0u8; 256];
        let n = {
            let s = self.out.since(mark);
            let l = s.len().min(name.len());
            name[..l].copy_from_slice(&s[..l]);
            l
        };
        self.out.truncate(mark);
        self.expect(b":")?;
        let mut bounds = [0u8; BOUNDS];
        let bl = self.bounds_vector(&mut bounds, ctx)?;
        if simple && !name[..n].contains(&b'(') && !name[..n].contains(&b'.') {
            let _ = self.generics.add_where(&name[..n], &bounds[..bl]);
        }
        Ok(())
    }

    pub fn template_head(&mut self, mark: u64, class: bool) -> Result<(), Problem> {
        let start = self.item_start(mark);
        let mut text = [0u8; 2 * PARAMETERS + 512];
        let mut tl = 0;
        {
            let item = self.out.since(start);
            let mut a = 0;
            while a < item.len() && item[a] != b' ' {
                a += 1;
            }
            a += 1;
            let mut b = a;
            while b < item.len() && item[b] != b' ' && item[b] != b'\n' {
                b += 1;
            }
            let b = if b > item.len() { item.len() } else { b };
            let a = if a > b { b } else { a };
            let name = &item[a..b];
            let mut owner_end = name.len();
            let mut i = 0;
            while i < name.len() {
                if name[i] == b'.' {
                    owner_end = i;
                }
                i += 1;
            }
            let member = !class && self.generics.outer_count > 0 && owner_end < name.len();
            let pieces: [&[u8]; 5] = [
                b"(template ",
                name,
                if class {
                    b" {:kind :class} ["
                } else if member {
                    b" {:kind :member, :of "
                } else {
                    b" {:kind :function} ["
                },
                if member { &name[..owner_end] } else { b"" },
                if member { b"} [" } else { b"" },
            ];
            let mut k = 0;
            while k < pieces.len() {
                let p = pieces[k];
                if tl + p.len() > text.len() {
                    return Err(self.outside(&[b"a generic item's name longer than 512 bytes"]));
                }
                text[tl..tl + p.len()].copy_from_slice(p);
                tl += p.len();
                k += 1;
            }
        }
        let outer = if class { 0 } else { self.generics.outer_length };
        text[tl..tl + outer].copy_from_slice(&self.generics.outer[..outer]);
        tl += outer;
        if outer > 0 && self.generics.own_length > 0 {
            text[tl] = b' ';
            tl += 1;
        }
        let own = self.generics.own_length;
        text[tl..tl + own].copy_from_slice(&self.generics.own[..own]);
        tl += own;
        text[tl..tl + 2].copy_from_slice(b"] ");
        tl += 2;
        self.out.insert(start, &text[..tl])
    }

    pub fn write_impl_parameter_names(&mut self) -> Result<(), Problem> {
        let outer = self.generics.outer;
        let n = self.generics.outer_length;
        let mut i = 0;
        while i < n {
            let skip = if outer[i..n].starts_with(b"(typename ") {
                10
            } else if outer[i..n].starts_with(b"(const-param ") {
                13
            } else {
                0
            };
            if skip > 0 {
                let a = i + skip;
                let mut b = a;
                while b < n && outer[b] != b' ' && outer[b] != b')' {
                    b += 1;
                }
                self.out.token(b" ")?;
                self.out.token(&outer[a..b])?;
                i = b;
            } else {
                i += 1;
            }
        }
        Ok(())
    }
}
