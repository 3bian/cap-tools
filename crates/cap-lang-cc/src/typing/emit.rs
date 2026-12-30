// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind as Atom;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_infer::text::{Name, Text};

use crate::typing::cpp::{OWN, READ, WRITE};
use crate::typing::declarations::Meaning;
use crate::typing::fault::Fault;
use crate::typing::source::{child, get, head, is_head, is_map, literal, lookup, next, symbol};
use crate::typing::types::{
    BOOL, F32, F64, F128, I8, I16, I32, I64, I128, Kind, NO_LENGTH, U8, U16, U32, U64, U128, USIZE,
    VA_LIST, VOID,
};

use super::Typing;

impl Typing {
    pub fn constant_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<i128>, Fault> {
        if index == NO_NODE {
            return Ok(None);
        }
        let n = get(system, nodes, index)?;
        if n.kind == Atom::Integer {
            return literal(system, nodes, index);
        }
        if n.kind == Atom::Boolean {
            return Ok(Some(if n.value != 0 { 1 } else { 0 }));
        }
        if n.kind == Atom::Symbol {
            let s = match symbol(system, nodes, index)? {
                Some(s) => s,
                None => return Ok(None),
            };
            if let Some(l) = self.local(&s) {
                return Ok(l.const_value);
            }
            if let Some(e) = self.decls.find(system, &s)?
                && (e.meaning == Meaning::Constant || e.meaning == Meaning::ConstGlobal)
            {
                return Ok(Some(e.value as i128));
            }
            if !self.current_record.is_empty() {
                let rec = self.current_record.get();
                let mut end = rec.len();
                loop {
                    let mut cand = Text::new();
                    cand.put(&rec[..end]);
                    cand.put(b".");
                    cand.put(s.get());
                    if let Some(cn) = Name::from(cand.get())
                        && let Some(e) = self.decls.find(system, &cn)?
                        && (e.meaning == Meaning::Constant || e.meaning == Meaning::ConstGlobal)
                    {
                        return Ok(Some(e.value as i128));
                    }
                    let mut depth = 0u32;
                    let mut cut = 0usize;
                    let mut p = end;
                    while p > 0 {
                        p -= 1;
                        if rec[p] == b'>' {
                            depth += 1;
                        } else if rec[p] == b'<' {
                            depth = depth.saturating_sub(1);
                        } else if rec[p] == b'.' && depth == 0 {
                            cut = p;
                            break;
                        }
                    }
                    if cut == 0 {
                        break;
                    }
                    end = cut;
                }
            }
            return Ok(None);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(None),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        if h.is(b"the") {
            let t = self.ctype(system, nodes, a)?;
            if !self.types.is_integer(t) {
                return Ok(None);
            }
            return Ok(match literal(system, nodes, b)? {
                Some(v) => Some(self.wrap(t, v)),
                None => None,
            });
        }
        if h.is(b"call") {
            if let Some(n) = self.builtin_name(system, nodes, index)? {
                return self.builtin_constant(system, nodes, &n, index);
            }
            if !self.cpp
                && let Some(callee) = symbol(system, nodes, a)?
                && let Some(cv) = self.find_const_fn(&callee)
            {
                let mut pure_args = true;
                let mut arg = b;
                while arg != NO_NODE {
                    if !self.pure(system, nodes, arg)? {
                        pure_args = false;
                        break;
                    }
                    arg = next(system, nodes, arg)?;
                }
                if pure_args {
                    return Ok(Some(cv));
                }
            }
            if self.cpp
                && let Some(callee) = symbol(system, nodes, a)?
                && let Some(v) = self.cpp_numeric_limits_constant(callee.get())
            {
                return Ok(Some(v));
            }
            return Ok(None);
        }
        if h.is(b"generic") {
            let s = self.select(system, nodes, index)?;
            return self.constant_value(system, nodes, s);
        }
        if h.is(b"types-compatible?") {
            let x = self.ctype(system, nodes, a)?;
            let y = self.ctype(system, nodes, b)?;
            return Ok(Some(if self.same_generic_type(x, y) { 1 } else { 0 }));
        }
        if h.is(b"offsetof") {
            let mut t = self.ctype(system, nodes, a)?;
            let mut offset: i128 = 0;
            let mut d = b;
            while d != NO_NODE {
                if let Some(f) = symbol(system, nodes, d)? {
                    match self.field_offset(system, t, &f, 0)? {
                        Some((fty, foff)) => {
                            offset += foff as i128;
                            t = fty;
                        }
                        None => return Ok(None),
                    }
                } else if is_head(system, nodes, d, b"at")? {
                    let e = self.types.get(t);
                    if e.kind != Kind::Array && e.kind != Kind::Fam {
                        return Ok(None);
                    }
                    let inner = e.inner;
                    let x = child(system, nodes, d, 1)?;
                    let i = match self.constant_value(system, nodes, x)? {
                        Some(i) => i,
                        None => return Ok(None),
                    };
                    offset += i * self.types.get(inner).size as i128;
                    t = inner;
                } else {
                    return Ok(None);
                }
                d = next(system, nodes, d)?;
            }
            return Ok(Some(offset));
        }
        if h.is(b"sizeof") || h.is(b"alignof") {
            let t = match self.type_or_expression(system, nodes, a)? {
                Some(t) => t,
                None => return Ok(None),
            };
            let e = self.types.get(t);
            if !e.complete || (h.is(b"sizeof") && e.kind == Kind::Vla) {
                return Ok(None);
            }
            return Ok(Some(if h.is(b"sizeof") { e.size } else { e.align } as i128));
        }
        if h.is(b"cast") {
            let t = self.ctype(system, nodes, a)?;
            if !self.types.is_integer(t) && !self.types.is_pointer(t) {
                return Ok(None);
            }
            return Ok(match self.constant_value(system, nodes, b)? {
                Some(v) => {
                    if self.types.is_pointer(t) {
                        Some(self.wrap(USIZE, v))
                    } else {
                        Some(self.wrap(t, v))
                    }
                }
                None => None,
            });
        }
        if h.is(b"neg") || h.is(b"pos") || h.is(b"not") {
            let t = self.type_of(system, nodes, index)?;
            return Ok(match self.constant_value(system, nodes, a)? {
                Some(v) => {
                    let r = if h.is(b"neg") {
                        -v
                    } else if h.is(b"pos") {
                        v
                    } else {
                        !v
                    };
                    self.checked(t, r)
                }
                None => None,
            });
        }
        if h.is(b"if") {
            let c = next(system, nodes, b)?;
            return Ok(match self.constant_value(system, nodes, a)? {
                Some(0) => self.constant_value(system, nodes, c)?,
                Some(_) => self.constant_value(system, nodes, b)?,
                None => None,
            });
        }
        if h.is(b"elvis") {
            return Ok(match self.constant_value(system, nodes, a)? {
                Some(0) => self.constant_value(system, nodes, b)?,
                Some(v) => Some(v),
                None => None,
            });
        }
        let xa = self.constant_value(system, nodes, a)?;
        if h.is(b"and-then") {
            if xa == Some(0) {
                return Ok(Some(0));
            }
            if xa.is_none()
                && self.constant_value(system, nodes, b)? == Some(0)
                && self.pure(system, nodes, a)?
            {
                return Ok(Some(0));
            }
        }
        if h.is(b"or-else") {
            if let Some(v) = xa
                && v != 0
            {
                return Ok(Some(1));
            }
            if xa.is_none()
                && let Some(v) = self.constant_value(system, nodes, b)?
                && v != 0
                && self.pure(system, nodes, a)?
            {
                return Ok(Some(1));
            }
        }
        if !self.strict_ice && (h.is(b"and") || h.is(b"mul")) {
            if xa == Some(0) && self.pure(system, nodes, b)? {
                return Ok(Some(0));
            }
            if xa.is_none()
                && self.constant_value(system, nodes, b)? == Some(0)
                && self.pure(system, nodes, a)?
            {
                return Ok(Some(0));
            }
        }
        if h.is(b"sub")
            && xa.is_none()
            && let Some((sa, oa)) = self.symbolic_address_offset(system, nodes, a)?
            && let Some((sb, ob)) = self.symbolic_address_offset(system, nodes, b)?
            && sa == sb
        {
            let ta = self.type_of(system, nodes, a)?;
            let ta = self.decay(ta)?;
            let elem = if self.types.is_pointer(ta) {
                let s = self.types.get(self.types.get(ta).inner).size;
                if s == 0 { 1 } else { s as i128 }
            } else {
                1
            };
            return Ok(Some((oa - ob) / elem));
        }
        let x = match xa {
            Some(v) => v,
            None => return Ok(None),
        };
        let y = match self.constant_value(system, nodes, b)? {
            Some(v) => v,
            None => return Ok(None),
        };
        let t = self.type_of(system, nodes, index)?;
        let w = h.get();
        let ta = self.type_of(system, nodes, a)?;
        let tb = self.type_of(system, nodes, b)?;
        let (x, y) = match w {
            b"and-then" | b"or-else" => (x, y),
            b"shl" | b"shr" => {
                let p = self.promote(ta);
                (self.wrap(p, x), y)
            }
            _ => {
                let cmp = match w {
                    b"lt" | b"le" | b"gt" | b"ge" | b"eq" | b"ne" => true,
                    _ => false,
                };
                if cmp
                    && (self.types.is_integer(ta) || self.types.is_pointer(ta))
                    && (self.types.is_integer(tb) || self.types.is_pointer(tb))
                    && (self.types.is_pointer(ta) || self.types.is_pointer(tb))
                {
                    (self.wrap(USIZE, x), self.wrap(USIZE, y))
                } else {
                    if !self.types.is_integer(ta) || !self.types.is_integer(tb) {
                        return Ok(None);
                    }
                    let c = self.common(ta, tb);
                    (self.wrap(c, x), self.wrap(c, y))
                }
            }
        };
        let r = match w {
            b"add" => x + y,
            b"sub" => x - y,
            b"mul" => match x.checked_mul(y) {
                Some(v) => v,
                None => return Ok(None),
            },
            b"div" if y != 0 => x / y,
            b"rem" if y != 0 => x % y,
            b"shl" if y >= 0 && y < 64 => match x.checked_shl(y as u32) {
                Some(v) => v,
                None => return Ok(None),
            },
            b"shr" if y >= 0 && y < 128 => x >> y,
            b"and" => x & y,
            b"or" => x | y,
            b"xor" => x ^ y,
            b"lt" => (x < y) as i128,
            b"le" => (x <= y) as i128,
            b"gt" => (x > y) as i128,
            b"ge" => (x >= y) as i128,
            b"eq" => (x == y) as i128,
            b"ne" => (x != y) as i128,
            b"and-then" => (x != 0 && y != 0) as i128,
            b"or-else" => (x != 0 || y != 0) as i128,
            _ => return Ok(None),
        };
        let compare = match w {
            b"lt" | b"le" | b"gt" | b"ge" | b"eq" | b"ne" | b"and-then" | b"or-else" => true,
            _ => false,
        };
        if compare {
            return Ok(Some(r));
        }
        if w == b"shl" || self.flags.wrapv {
            return Ok(Some(self.wrap(t, r)));
        }
        Ok(self.checked(t, r))
    }

    pub fn ctype(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Fault> {
        if index == NO_NODE {
            return Err(self.uncovered(&[b"a missing type"]));
        }
        if let Some(s) = symbol(system, nodes, index)? {
            return self.base(system, &s);
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Err(self.uncovered(&[b"a type that is not a name or a list"])),
        };
        let inner = child(system, nodes, index, 1)?;
        if h.is(b"ptr") {
            let t = self.ctype(system, nodes, inner)?;
            if self.quiet && !self.cpp {
                let target = self.types.plain(t);
                let te = self.types.get(target);
                if (te.kind == Kind::Record || te.kind == Kind::Union)
                    && !te.complete
                    && te.name != self.current_record
                {
                    self.types.mark_forward(target);
                }
            }
            return self.types.pointer(t);
        }
        if h.is(b"const") || h.is(b"restrict") || h.is(b"sealed-cap") {
            return self.ctype(system, nodes, inner);
        }
        if h.is(b"volatile") {
            let t = self.ctype(system, nodes, inner)?;
            return self.types.volatile(t);
        }
        if h.is(b"atomic") {
            let t = self.ctype(system, nodes, inner)?;
            return match self.types.atomic(t) {
                Some(a) => Ok(a),
                None => Err(self.uncovered(&[b"`_Atomic` on a type that is not a 1-, 2-, 4- or 8-byte integer, `bool` or pointer"])),
            };
        }
        if h.is(b"complex") {
            let t = self.ctype(system, nodes, inner)?;
            if self.types.get(self.types.plain(t)).kind != Kind::Float {
                return Err(self.uncovered(&[b"`_Complex` on a non-floating type"]));
            }
            return self.types.complex(t);
        }
        if h.is(b"imaginary") {
            let t = self.ctype(system, nodes, inner)?;
            if self.types.get(self.types.plain(t)).kind != Kind::Float {
                return Err(self.uncovered(&[b"`_Imaginary` on a non-floating type"]));
            }
            return self.types.imaginary(t);
        }
        if h.is(b"fam") {
            let t = self.ctype(system, nodes, inner)?;
            if !self.types.get(t).complete {
                return Err(self.uncovered(&[b"flexible array member of incomplete type"]));
            }
            return self.types.fam(t);
        }
        if h.is(b"vla") {
            let t = self.ctype(system, nodes, inner)?;
            if !self.types.get(t).complete {
                return Err(self.uncovered(&[b"a variable-length array of an incomplete type"]));
            }
            let n = next(system, nodes, inner)?;
            let mut len_name = Name::new();
            if n != NO_NODE
                && let Some(s) = symbol(system, nodes, n)?
                && !s.is(b"*")
            {
                len_name = s;
            }
            return self.types.vla(t, len_name.get());
        }
        if h.is(b"attributes") {
            let map = inner;
            let ty = next(system, nodes, map)?;
            if is_map(system, nodes, map)? && self.function_attributes_only(system, nodes, map)? {
                return self.ctype(system, nodes, ty);
            }
            if is_map(system, nodes, map)? && self.callback_attribute(system, nodes, map)? {
                let t = self.ctype(system, nodes, ty)?;
                return self.types.callback(t);
            }
            if is_map(system, nodes, map)? {
                let own = lookup(system, nodes, map, b":cap/own")?;
                let lease = lookup(system, nodes, map, b":cap/lease")?;
                let owner = if own != NO_NODE {
                    Some(OWN)
                } else if lease != NO_NODE {
                    match symbol(system, nodes, lease)? {
                        Some(m) if m.is(b"read") => Some(READ),
                        Some(m) if m.is(b"write") => Some(WRITE),
                        _ => {
                            return Err(self.uncovered(&[b"`cap::lease` other than read or write"]));
                        }
                    }
                } else {
                    None
                };
                if let Some(o) = owner
                    && is_head(system, nodes, ty, b"ptr")?
                {
                    let to = child(system, nodes, ty, 1)?;
                    let t = self.ctype(system, nodes, to)?;
                    return self.types.owner(t, o);
                }
            }
            return Err(self.uncovered(&[b"attributes on a type"]));
        }
        if h.is(b"array") {
            let t = self.ctype(system, nodes, inner)?;
            let n = next(system, nodes, inner)?;
            if n == NO_NODE {
                return self.types.array(t, NO_LENGTH);
            }
            if let Some(s) = symbol(system, nodes, n)?
                && s.is(b"*")
            {
                if !self.types.get(t).complete {
                    return Err(self.uncovered(&[b"a variable-length array of an incomplete type"]));
                }
                return self.types.vla(t, b"_");
            }
            return match self.constant_value(system, nodes, n)? {
                Some(k) if k >= 0 => {
                    if !self.types.get(t).complete {
                        return Err(self.uncovered(&[b"an array of an incomplete type"]));
                    }
                    self.types.array(t, k as u64)
                }
                Some(_) => Err(self.uncovered(&[b"an array of negative length"])),
                None => {
                    if !self.types.get(t).complete {
                        return Err(
                            self.uncovered(&[b"a variable-length array of an incomplete type"])
                        );
                    }
                    let mut len_name = Name::new();
                    if let Some(s) = symbol(system, nodes, n)? {
                        len_name = s;
                    }
                    self.types.vla(t, len_name.get())
                }
            };
        }
        if h.is(b"fn") {
            let mut p = inner;
            let mut unprototyped = false;
            if is_map(system, nodes, p)? {
                unprototyped = lookup(system, nodes, p, b":unprototyped")? != NO_NODE;
                p = next(system, nodes, p)?;
            }
            let r = next(system, nodes, p)?;
            return self.signature(system, nodes, p, r, unprototyped);
        }
        if h.is(b"typeof") {
            return self.type_of(system, nodes, inner);
        }
        if self.cpp && h.is(b"member-type") {
            return Ok(VOID);
        }
        if let Some(t) = self.cpp_type(system, nodes, &h, inner)? {
            return Ok(t);
        }
        Err(self.uncovered(&[b"type `", h.get(), b"`"]))
    }

    pub fn is_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if let Some(s) = symbol(system, nodes, index)? {
            let w = s.get();
            let builtin = match w {
                b"void"
                | b"_Bool"
                | b"bool"
                | b"char"
                | b"signed-char"
                | b"unsigned-char"
                | b"short"
                | b"unsigned-short"
                | b"int"
                | b"unsigned"
                | b"long"
                | b"unsigned-long"
                | b"long-long"
                | b"unsigned-long-long"
                | b"__int128"
                | b"unsigned-__int128"
                | b"__intcap"
                | b"unsigned-__intcap"
                | b"float"
                | b"double"
                | b"long-double"
                | b"__builtin_va_list" => true,
                _ => false,
            };
            if builtin {
                return Ok(true);
            }
            if (w.len() > 7 && &w[..7] == b"struct.") || (w.len() > 6 && &w[..6] == b"union.") {
                return Ok(true);
            }
            if self.local(&s).is_some() {
                return Ok(false);
            }
            return Ok(match self.decls.find(system, &s)? {
                Some(e) => e.meaning == Meaning::Typedef,
                None => self.cpp,
            });
        }
        if let Some(h) = head(system, nodes, index)? {
            return Ok(match h.get() {
                b"ptr" | b"const" | b"volatile" | b"restrict" | b"sealed-cap" | b"atomic"
                | b"complex" | b"imaginary" | b"array" | b"vla" | b"fam" | b"fn" | b"typeof"
                | b"attributes" => true,
                b"own" | b"lease" | b"rref" | b"member-ptr" | b"member-fn-ptr" | b"coro-handle" => {
                    self.cpp
                }
                _ => false,
            });
        }
        Ok(false)
    }

    pub fn type_or_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<u32>, Fault> {
        if self.is_type(system, nodes, index)? {
            return Ok(Some(self.ctype(system, nodes, index)?));
        }
        Ok(Some(self.type_of(system, nodes, index)?))
    }

    fn base(&mut self, system: &mut System, s: &Name) -> Result<u32, Fault> {
        {
            let a = self.types.aliases();
            let mut k = 0;
            while k < a.len() {
                if s.is(a[k].2) {
                    return Ok(a[k].3);
                }
                k += 1;
            }
            let c = self.types.characters();
            k = 0;
            while self.cpp && k < c.len() {
                if s.is(c[k].2) {
                    return Ok(c[k].3);
                }
                k += 1;
            }
        }
        let long = self.types.long(true);
        let ulong = self.types.long(false);
        let t = match s.get() {
            b"void" => VOID,
            b"std.nullptr_t" | b"std.__1.nullptr_t" | b"nullptr_t" => self.types.pointer(VOID)?,
            b"_Bool" | b"bool" => BOOL,
            b"char" => self.types.char(),
            b"signed-char" => I8,
            b"unsigned-char" => U8,
            b"short" => I16,
            b"unsigned-short" => U16,
            b"int" => I32,
            b"unsigned" => U32,
            b"long" => long,
            b"unsigned-long" => ulong,
            b"long-long" => I64,
            b"unsigned-long-long" => U64,
            b"__int128" => I128,
            b"unsigned-__int128" => U128,
            b"__intcap" => crate::typing::types::INTCAP,
            b"unsigned-__intcap" => crate::typing::types::UINTCAP,
            b"float" => F32,
            b"double" => F64,
            b"long-double" => F128,
            b"__builtin_va_list" => VA_LIST,
            b"__auto_type" => return Err(self.uncovered(&[b"`__auto_type` here"])),
            _ => {
                let w = s.get();
                if w.len() > 7 && &w[..7] == b"struct." {
                    let t = self.types.tagged(Kind::Record, s)?;
                    if self.quiet {
                        if self.in_header() {
                            self.mark_type_header(t);
                        } else {
                            self.mark_type_main(t);
                        }
                    }
                    return Ok(t);
                }
                if w.len() > 6 && &w[..6] == b"union." {
                    let t = self.types.tagged(Kind::Union, s)?;
                    if self.quiet {
                        if self.in_header() {
                            self.mark_type_header(t);
                        } else {
                            self.mark_type_main(t);
                        }
                    }
                    return Ok(t);
                }
                match self.decls.find(system, s)? {
                    Some(e) if e.meaning == Meaning::Typedef => e.ty,
                    _ if w.len() > 5 && &w[..5] == b"enum." => U32,
                    _ if self.cpp => {
                        if let Some(u) = self.types.find_tagged(Kind::Union, s) {
                            return Ok(u);
                        }
                        let t = self.types.tagged(Kind::Record, s)?;
                        if self.quiet {
                            if self.in_header() {
                                self.mark_type_header(t);
                            } else {
                                self.mark_type_main(t);
                            }
                        }
                        return Ok(t);
                    }
                    _ => return Err(self.uncovered(&[b"type `", w, b"`"])),
                }
            }
        };
        Ok(t)
    }

    pub(super) fn cpp_numeric_limits_constant(&self, name: &[u8]) -> Option<i128> {
        let rest = if name.starts_with(b"cxx/_ZNSt3__114numeric_limitsI") {
            &name[b"cxx/_ZNSt3__114numeric_limitsI".len()..]
        } else if name.starts_with(b"cxx/_ZNSt14numeric_limitsI") {
            &name[b"cxx/_ZNSt14numeric_limitsI".len()..]
        } else {
            return None;
        };
        if rest.len() < 2 {
            return None;
        }
        let code = rest[0];
        let suffix = &rest[1..];
        let is_max = suffix == b"E3maxEv";
        let is_min = suffix == b"E3minEv" || suffix == b"E6lowestEv";
        if !is_max && !is_min {
            return None;
        }
        let long_bits = (self.types.target.long * 8) as u32;
        let (bits, signed): (u32, bool) = match code {
            b'b' => return Some(if is_max { 1 } else { 0 }),
            b'c' => (8, self.types.target.char_signed),
            b'a' => (8, true),
            b'h' => (8, false),
            b's' => (16, true),
            b't' => (16, false),
            b'i' => (32, true),
            b'j' => (32, false),
            b'l' => (long_bits, true),
            b'm' => (long_bits, false),
            b'x' => (64, true),
            b'y' => (64, false),
            _ => return None,
        };
        if signed {
            let max = (1i128 << (bits - 1)) - 1;
            let min = -(1i128 << (bits - 1));
            Some(if is_max { max } else { min })
        } else {
            let max = (1i128 << bits) - 1;
            Some(if is_max { max } else { 0 })
        }
    }

    pub(crate) fn field_offset(
        &mut self,
        system: &mut System,
        record: u32,
        name: &Name,
        depth: usize,
    ) -> Result<Option<(u32, u64)>, Fault> {
        if let Some(field) = self.decls.field(system, record, name)? {
            return Ok(Some((field.ty, field.offset as u64)));
        }
        if depth >= 12 {
            return Ok(None);
        }
        let mut n = 0u32;
        while let Some(sub) = self.decls.nth_field(system, record, n)? {
            if sub.name.get().starts_with(b"__anon_")
                && let Some((ty, off)) = self.field_offset(system, sub.ty, name, depth + 1)?
            {
                return Ok(Some((ty, sub.offset as u64 + off)));
            }
            n += 1;
        }
        Ok(None)
    }

    pub(crate) fn known_condition(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<Option<bool>, Fault> {
        if index == NO_NODE || depth >= 16 {
            return Ok(None);
        }
        if let Some(cv) = self.constant_value(system, nodes, index)? {
            return Ok(Some(cv != 0));
        }
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(None),
        };
        let a = child(system, nodes, index, 1)?;
        let b = next(system, nodes, a)?;
        match h.get() {
            b"eq" => {
                if self.constant_value(system, nodes, b)? == Some(0) {
                    return Ok(match self.known_condition(system, nodes, a, depth + 1)? {
                        Some(v) => Some(!v),
                        None => None,
                    });
                }
                if self.constant_value(system, nodes, a)? == Some(0) {
                    return Ok(match self.known_condition(system, nodes, b, depth + 1)? {
                        Some(v) => Some(!v),
                        None => None,
                    });
                }
                Ok(None)
            }
            b"ne" => {
                if self.constant_value(system, nodes, b)? == Some(0) {
                    return self.known_condition(system, nodes, a, depth + 1);
                }
                if self.constant_value(system, nodes, a)? == Some(0) {
                    return self.known_condition(system, nodes, b, depth + 1);
                }
                Ok(None)
            }
            b"and-then" => {
                let ka = self.known_condition(system, nodes, a, depth + 1)?;
                if ka == Some(false) {
                    return Ok(Some(false));
                }
                let kb = self.known_condition(system, nodes, b, depth + 1)?;
                if kb == Some(false) {
                    return Ok(Some(false));
                }
                if ka == Some(true) && kb == Some(true) {
                    return Ok(Some(true));
                }
                Ok(None)
            }
            b"or-else" => {
                let ka = self.known_condition(system, nodes, a, depth + 1)?;
                if ka == Some(true) {
                    return Ok(Some(true));
                }
                let kb = self.known_condition(system, nodes, b, depth + 1)?;
                if kb == Some(true) {
                    return Ok(Some(true));
                }
                if ka == Some(false) && kb == Some(false) {
                    return Ok(Some(false));
                }
                Ok(None)
            }
            b"and" => {
                if self.known_condition(system, nodes, a, depth + 1)? == Some(false)
                    || self.known_condition(system, nodes, b, depth + 1)? == Some(false)
                {
                    return Ok(Some(false));
                }
                Ok(None)
            }
            b"cast" => {
                let t = self.ctype(system, nodes, a)?;
                if self.types.is_integer(t) || self.types.is_pointer(t) {
                    let kb = self.known_condition(system, nodes, b, depth + 1)?;
                    if kb == Some(false) {
                        return Ok(Some(false));
                    }
                    if kb == Some(true) && self.types.get(t).kind == Kind::Bool {
                        return Ok(Some(true));
                    }
                }
                Ok(None)
            }
            b"call" => {
                if let Some(callee) = symbol(system, nodes, a)? {
                    if callee.is(b"__builtin_expect") && b != NO_NODE {
                        return self.known_condition(system, nodes, b, depth + 1);
                    }
                    if let Some(cv) = self.find_const_fn(&callee) {
                        return Ok(Some(cv != 0));
                    }
                }
                Ok(None)
            }
            b"if" => {
                let c = next(system, nodes, b)?;
                match self.known_condition(system, nodes, a, depth + 1)? {
                    Some(true) => self.known_condition(system, nodes, b, depth + 1),
                    Some(false) => self.known_condition(system, nodes, c, depth + 1),
                    None => Ok(None),
                }
            }
            _ => Ok(None),
        }
    }
}

fn asm_directive<'a>(line: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    if line.len() > name.len()
        && line.starts_with(name)
        && (line[name.len()] == b' ' || line[name.len()] == b'\t')
    {
        Some(trim_ascii(&line[name.len()..]))
    } else {
        None
    }
}

pub(super) fn asm_line_form(line: &[u8], out: &mut [u8]) -> Option<usize> {
    let mut w = 0;
    let unary: [(&[u8], &[u8]); 6] = [
        (b".globl", b".globl"),
        (b".global", b".globl"),
        (b".weak", b".weak"),
        (b".local", b".local"),
        (b".hidden", b".hidden"),
        (b".protected", b".protected"),
    ];
    let mut ui = 0;
    while ui < unary.len() {
        let (spelled, form) = unary[ui];
        if let Some(a) = asm_directive(line, spelled) {
            if !is_symbol_text(a) {
                return None;
            }
            put_slice(out, b" (", &mut w)?;
            put_slice(out, form, &mut w)?;
            put_slice(out, b" ", &mut w)?;
            put_slice(out, a, &mut w)?;
            put_slice(out, b")", &mut w)?;
            return Some(w);
        }
        ui += 1;
    }
    let aligns: [&[u8]; 3] = [b".align", b".balign", b".p2align"];
    let mut ai = 0;
    while ai < aligns.len() {
        if let Some(a) = asm_directive(line, aligns[ai]) {
            if !is_unsigned_digits(a) {
                return None;
            }
            put_slice(out, b" (", &mut w)?;
            put_slice(out, aligns[ai], &mut w)?;
            put_slice(out, b" ", &mut w)?;
            put_slice(out, a, &mut w)?;
            put_slice(out, b")", &mut w)?;
            return Some(w);
        }
        ai += 1;
    }
    if let Some(rest) = asm_directive(line, b".type") {
        let comma = find_byte(rest, b',')?;
        let sym = trim_ascii(&rest[..comma]);
        let kind = trim_ascii(&rest[comma + 1..]);
        let kind = if !kind.is_empty() && (kind[0] == b'@' || kind[0] == b'%') {
            &kind[1..]
        } else {
            kind
        };
        if !is_symbol_text(sym) || !is_symbol_text(kind) {
            return None;
        }
        put_slice(out, b" (.type ", &mut w)?;
        put_slice(out, sym, &mut w)?;
        put_slice(out, b" :", &mut w)?;
        put_slice(out, kind, &mut w)?;
        put_slice(out, b")", &mut w)?;
        return Some(w);
    }
    let (a, b) = if let Some(rest) = match asm_directive(line, b".set") {
        Some(r) => Some(r),
        None => asm_directive(line, b".equ"),
    } {
        let comma = find_byte(rest, b',')?;
        (trim_ascii(&rest[..comma]), trim_ascii(&rest[comma + 1..]))
    } else {
        let eq = find_byte(line, b'=')?;
        (trim_ascii(&line[..eq]), trim_ascii(&line[eq + 1..]))
    };
    if !is_symbol_text(a) || !is_symbol_text(b) {
        return None;
    }
    put_slice(out, b" (.set ", &mut w)?;
    put_slice(out, a, &mut w)?;
    put_slice(out, b" ", &mut w)?;
    put_slice(out, b, &mut w)?;
    put_slice(out, b")", &mut w)?;
    Some(w)
}

pub(super) fn asm_section_header(
    line: &[u8],
    name_out: &mut [u8],
    attrs_out: &mut [u8],
) -> Option<(usize, usize)> {
    let mut nw = 0;
    let mut aw = 0;
    if line == b".text" {
        put_slice(name_out, b".text", &mut nw)?;
        put_slice(attrs_out, b":flags \"ax\"", &mut aw)?;
        return Some((nw, aw));
    }
    if line == b".data" {
        put_slice(name_out, b".data", &mut nw)?;
        put_slice(attrs_out, b":flags \"aw\"", &mut aw)?;
        return Some((nw, aw));
    }
    if line == b".rodata" {
        put_slice(name_out, b".rodata", &mut nw)?;
        put_slice(attrs_out, b":flags \"a\"", &mut aw)?;
        return Some((nw, aw));
    }
    if line == b".bss" {
        put_slice(name_out, b".bss", &mut nw)?;
        put_slice(attrs_out, b":flags \"aw\", :type \"nobits\"", &mut aw)?;
        return Some((nw, aw));
    }
    let rest = asm_directive(line, b".section")?;
    let (name_raw, tail) = match find_byte(rest, b',') {
        Some(c) => (trim_ascii(&rest[..c]), Some(trim_ascii(&rest[c + 1..]))),
        None => (rest, None),
    };
    let name = if name_raw.len() >= 2 && name_raw[0] == b'"' && name_raw[name_raw.len() - 1] == b'"'
    {
        &name_raw[1..name_raw.len() - 1]
    } else {
        name_raw
    };
    if !is_symbol_text(name) {
        return None;
    }
    put_slice(name_out, name, &mut nw)?;
    if let Some(after) = tail {
        let (flags_raw, type_raw) = match find_byte(after, b',') {
            Some(c) => (trim_ascii(&after[..c]), Some(trim_ascii(&after[c + 1..]))),
            None => (after, None),
        };
        if flags_raw.len() >= 2 && flags_raw[0] == b'"' && flags_raw[flags_raw.len() - 1] == b'"' {
            put_slice(attrs_out, b":flags ", &mut aw)?;
            put_slice(attrs_out, flags_raw, &mut aw)?;
        }
        if let Some(ty) = type_raw {
            let ty = if !ty.is_empty() && (ty[0] == b'@' || ty[0] == b'%') {
                &ty[1..]
            } else {
                ty
            };
            if is_symbol_text(ty) {
                if aw > 0 {
                    put_slice(attrs_out, b", ", &mut aw)?;
                }
                put_slice(attrs_out, b":type \"", &mut aw)?;
                put_slice(attrs_out, ty, &mut aw)?;
                put_slice(attrs_out, b"\"", &mut aw)?;
            }
        }
    }
    Some((nw, aw))
}

pub(super) fn cap_name(name: &Name) -> Name {
    let w = name.get();
    let renamed = w == b"defun"
        || w == b"module"
        || w == b"defconst"
        || w == b"defglobal"
        || w == b"let-mut"
        || w == b"with-region"
        || w == b"region-alloc"
        || w == b"ghost"
        || w == b"old"
        || w == b"new"
        || w == b"with-provider"
        || w == b"fail"
        || w == b"handle"
        || w == b"spawn";
    if !renamed && !cap_common::lisp::forms::is_head(w) {
        return *name;
    }
    let mut t = Text::new();
    t.put(b"c/");
    t.put(name.get());
    match Name::from(t.get()) {
        Some(n) => n,
        None => *name,
    }
}

pub(super) fn const_name(system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(u32, bool), Fault> {
    let n = get(system, nodes, at)?;
    if n.kind != Atom::List || n.quote != Quote::Meta || n.children != 3 {
        return Ok((at, false));
    }
    let meta = next(system, nodes, n.first)?;
    match symbol(system, nodes, meta)? {
        Some(s) if s.is(b":const") => Ok((next(system, nodes, meta)?, true)),
        _ => Ok((at, false)),
    }
}

fn find_byte(s: &[u8], needle: u8) -> Option<usize> {
    let mut i = 0;
    while i < s.len() {
        if s[i] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub(super) fn fnv1a_name(s: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut i = 0;
    while i < s.len() {
        h ^= s[i] as u64;
        h = h.wrapping_mul(0x100000001b3);
        i += 1;
    }
    h
}

pub(super) fn foreign_name(name: &Name) -> Name {
    if name.get().starts_with(b"c/") || name.get().starts_with(b"cxx/") {
        return *name;
    }
    let mut t = Text::new();
    t.put(b"c/");
    t.put(name.get());
    match Name::from(t.get()) {
        Some(n) => n,
        None => *name,
    }
}

pub(crate) fn has_bytes(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

pub(super) fn is_deduced(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<bool, Fault> {
    if t == NO_NODE {
        return Ok(false);
    }
    if is_head(system, nodes, t, b"lease")? {
        let inner = child(system, nodes, t, 2)?;
        return crate::typing::statements::is_auto_shape(system, nodes, inner);
    }
    crate::typing::statements::is_auto_shape(system, nodes, t)
}

pub(super) fn is_restrict(system: &mut System, nodes: &mut Nodes, mut index: u32) -> Result<bool, Fault> {
    let mut depth = 0;
    while index != NO_NODE && depth < 16 {
        let h = match head(system, nodes, index)? {
            Some(h) => h,
            None => return Ok(false),
        };
        if h.is(b"restrict") || h.is(b"sealed-cap") {
            return Ok(true);
        }
        if h.is(b"const") || h.is(b"volatile") || h.is(b"atomic") {
            index = child(system, nodes, index, 1)?;
        } else if h.is(b"attributes") {
            index = child(system, nodes, index, 2)?;
        } else {
            return Ok(false);
        }
        depth += 1;
    }
    Ok(false)
}

pub(super) fn is_symbol_text(t: &[u8]) -> bool {
    if t.is_empty() || t[0].is_ascii_digit() {
        return false;
    }
    let mut i = 0;
    while i < t.len() {
        let b = t[i];
        if !(b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'$') {
            return false;
        }
        i += 1;
    }
    true
}

fn is_unsigned_digits(s: &[u8]) -> bool {
    if s.is_empty() {
        return false;
    }
    let mut i = 0;
    while i < s.len() {
        if !s[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    true
}

#[allow(clippy::match_like_matches_macro)]
pub(super) fn matches_advisory_type_attr(w: &[u8]) -> bool {
    match w {
        b"warn_unused_result"
        | b"nodiscard"
        | b"unused"
        | b"maybe_unused"
        | b"deprecated"
        | b"cold"
        | b"hot"
        | b"pure"
        | b"const"
        | b"malloc"
        | b"returns_nonnull"
        | b"nonnull"
        | b"always_inline"
        | b"noinline"
        | b"nocaprelocs"
        | b"no_instrument_function"
        | b"no_profile_instrument_function"
        | b"no_sanitize"
        | b"no_sanitize_address"
        | b"no_sanitize_coverage"
        | b"no_sanitize_thread"
        | b"no_sanitize_undefined"
        | b"disable_sanitizer_instrumentation"
        | b"noclone"
        | b"noipa"
        | b"flatten"
        | b"assume_aligned"
        | b"alloc_size"
        | b"alloc_align"
        | b"optimize"
        | b"gnu_inline"
        | b"__gnu_inline__"
        | b"constructor"
        | b"destructor"
        | b"access"
        | b"__access__"
        | b"tls_model"
        | b"__tls_model__"
        | b"returns_twice"
        | b"section"
        | b"weak"
        | b"used"
        | b"retain"
        | b"noreturn"
        | b"format"
        | b"leaf"
        | b"nothrow"
        | b"nonstring"
        | b"may_alias"
        | b"btf_type_tag"
        | b"cheri_no_subobject_bounds"
        | b"cheri_no_provenance"
        | b"cheri_subobject_bounds_use_remaining_size"
        | b"address_space"
        | b"noderef"
        | b"force"
        | b"nocast"
        | b"counted_by"
        | b"__counted_by__"
        | b"sized_by"
        | b"__sized_by__"
        | b"ended_by"
        | b"__ended_by__"
        | b"counted_by_or_null"
        | b"__counted_by_or_null__"
        | b"sized_by_or_null"
        | b"__sized_by_or_null__"
        | b"lifetimebound"
        | b"__lifetimebound__"
        | b"lifetime_capture_by"
        | b"__lifetime_capture_by__"
        | b"noescape"
        | b"__noescape__"
        | b"owner"
        | b"__owner__"
        | b"cleanup"
        | b"__cleanup__"
        | b"consumable"
        | b"__consumable__"
        | b"param_typestate"
        | b"__param_typestate__"
        | b"return_typestate"
        | b"__return_typestate__"
        | b"callable_when"
        | b"__callable_when__"
        | b"uninitialized"
        | b"aligned"
        | b"packed"
        | b"no_stack_protector" => true,
        _ => false,
    }
}

pub(super) fn only_constexpr(attrs: &[u8]) -> bool {
    let c: &[u8] = b", :cpp/constexpr \"constexpr\"";
    let p: &[u8] = b", :private true";
    if attrs == c {
        return true;
    }
    attrs.len() == c.len() + p.len()
        && ((attrs.starts_with(c) && attrs.ends_with(p))
            || (attrs.starts_with(p) && attrs.ends_with(c)))
}

fn put_slice(out: &mut [u8], s: &[u8], w: &mut usize) -> Option<()> {
    if *w + s.len() > out.len() {
        return None;
    }
    out[*w..*w + s.len()].copy_from_slice(s);
    *w += s.len();
    Some(())
}

pub(super) fn quoted_attr_value<'a>(attrs: &'a [u8], key: &[u8]) -> Option<&'a [u8]> {
    let mut i = 0usize;
    while i + key.len() < attrs.len() {
        if &attrs[i..i + key.len()] == key {
            let start = i + key.len();
            let mut end = start;
            while end < attrs.len() && attrs[end] != b'"' {
                end += 1;
            }
            if end < attrs.len() && end > start {
                return Some(&attrs[start..end]);
            }
            return None;
        }
        i += 1;
    }
    None
}

pub(super) fn trim_ascii(t: &[u8]) -> &[u8] {
    let mut a = 0;
    let mut b = t.len();
    while a < b && (t[a] == b' ' || t[a] == b'\t') {
        a += 1;
    }
    while b > a && (t[b - 1] == b' ' || t[b - 1] == b'\t') {
        b -= 1;
    }
    &t[a..b]
}
