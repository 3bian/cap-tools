// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::kind::Kind;
use crate::parser::Parser;
use crate::problem::Problem;

pub const PARAMETERS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Generics {
    pub own: [u8; PARAMETERS],
    pub own_length: usize,
    pub own_count: usize,
    pub outer: [u8; PARAMETERS],
    pub outer_length: usize,
    pub outer_count: usize,
    pub reading_impl: bool,
    pub instance: bool,
}

pub const BOUNDS: usize = 512;

impl Generics {
    pub fn new() -> Generics {
        Generics {
            own: [0; PARAMETERS],
            own_length: 0,
            own_count: 0,
            outer: [0; PARAMETERS],
            outer_length: 0,
            outer_count: 0,
            reading_impl: false,
            instance: false,
        }
    }

    fn put(&mut self, text: &[u8]) -> bool {
        let (buffer, length) = if self.reading_impl {
            (&mut self.outer, &mut self.outer_length)
        } else {
            (&mut self.own, &mut self.own_length)
        };
        if *length + text.len() > PARAMETERS {
            return false;
        }
        buffer[*length..*length + text.len()].copy_from_slice(text);
        *length += text.len();
        true
    }
}

fn add_where(
    buffer: &mut [u8; PARAMETERS],
    length: &mut usize,
    name: &[u8],
    bounds: &[u8],
) -> bool {
    let element: &[u8] = b"(typename ";
    let n = *length;
    let mut i = 0;
    while i + element.len() + name.len() < n {
        let a = i + element.len();
        let b = a + name.len();
        if &buffer[i..a] == element
            && &buffer[a..b] == name
            && (buffer[b] == b' ' || buffer[b] == b')')
        {
            let (at, before, after): (usize, &[u8], &[u8]) = if buffer[b] == b')' {
                (b, b" {:rust/where ", b"}")
            } else {
                (b + 2, b":rust/where ", b", ")
            };
            let extra = before.len() + bounds.len() + after.len();
            if n + extra > PARAMETERS {
                return false;
            }
            buffer.copy_within(at..n, at + extra);
            buffer[at..at + before.len()].copy_from_slice(before);
            buffer[at + before.len()..at + before.len() + bounds.len()].copy_from_slice(bounds);
            buffer[at + before.len() + bounds.len()..at + extra].copy_from_slice(after);
            *length = n + extra;
            return true;
        }
        i += 1;
    }
    false
}

impl Parser {
    fn bounds_vector(&mut self, out: &mut [u8; BOUNDS]) -> Result<usize, Problem> {
        let mark = self.out.mark();
        self.write(b"[")?;
        self.bound()?;
        while self.at(b"+") {
            self.take()?;
            self.write(b" ")?;
            self.bound()?;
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

    pub fn associated_binding(&mut self, mark: u64) -> Result<(), Problem> {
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
        self.type_expression()?;
        self.write(b"}")
    }

    pub fn clear_own_generics(&mut self) {
        self.generics.own_length = 0;
        self.generics.own_count = 0;
    }

    pub fn keep_type_parameter(&mut self) -> Result<(), Problem> {
        if self.at(b"const") {
            return self.keep_const_parameter();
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
            bl = self.bounds_vector(&mut bounds)?;
        }
        let mut default = [0u8; BOUNDS];
        let mut dl = 0;
        if self.at(b"=") {
            self.take()?;
            let mark = self.out.mark();
            self.type_expression()?;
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

    pub fn keep_const_parameter(&mut self) -> Result<(), Problem> {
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
        self.type_expression()?;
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
            self.const_generic_argument()?;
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

    pub fn keep_where_predicate(&mut self) -> Result<(), Problem> {
        if self.kind() == Kind::Lifetime {
            self.lifetime()?;
            self.expect(b":")?;
            let mut bounds = [0u8; BOUNDS];
            let _ = self.bounds_vector(&mut bounds)?;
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
        self.type_expression()?;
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
        let bl = self.bounds_vector(&mut bounds)?;
        if simple && !name[..n].contains(&b'(') && !name[..n].contains(&b'.') {
            let g = &mut self.generics;
            let own = !g.reading_impl
                && add_where(&mut g.own, &mut g.own_length, &name[..n], &bounds[..bl]);
            if own || add_where(&mut g.outer, &mut g.outer_length, &name[..n], &bounds[..bl]) {
                return Ok(());
            }
        }
        Ok(())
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

    pub fn is_generic(&self, function: bool) -> bool {
        self.generics.own_count > 0 || (function && self.generics.outer_count > 0)
    }

    pub fn drop_generic_declaration(&mut self, mark: u64) {
        let start = self.item_start(mark);
        self.out.truncate(start);
        self.out.silent = true;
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
}
