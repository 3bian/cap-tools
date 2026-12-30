// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::export::lower::{self, Lowering};
use cap_common::export::{nodes, place};
use cap_common::lisp::forms;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::shape;
use cap_common::system::access::Access;
use cap_common::text::text_buf::TextBuf;
use cap_common::text::words::one_of;

use crate::parser::subset::{is_asm, is_offset_of};
use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, count, element, put, put_decimal};

use super::{DEPTH, NAME, Typing, last_dot, nodes_error, suffix};

const ARITHMETIC: [&[u8]; 12] = [
    b"add.trap",
    b"sub.trap",
    b"mul.trap",
    b"div.trap",
    b"rem.trap",
    b"shl.trap",
    b"shr.trap",
    b"and",
    b"or",
    b"xor",
    b"add.wrap",
    b"sub.wrap",
];

const BLOCKS: [&[u8]; 13] = [
    b"let",
    b"let-pat",
    b"begin",
    b"unsafe",
    b"loop",
    b"while",
    b"for-iter",
    b"if",
    b"match",
    b"async-block",
    b"gen-block",
    b"?",
    b"return",
];

impl Typing {
    fn arithmetic(&mut self, index: u32, word: &[u8], want: Ty) -> Result<Ty, Problem> {
        let first = self.child(index, 1)?;
        let second = self.next(first)?;
        let mark = self.out.mark();
        let a = self.expression(first, want)?;
        self.write(b" ")?;
        let shift = word == b"shl.trap" || word == b"shr.trap";
        let known = a != UNKNOWN && a != self.integer;
        let b_mark = self.out.mark();
        let b = self.expression(
            second,
            if shift {
                UNKNOWN
            } else if known {
                a
            } else {
                want
            },
        )?;
        if shift && known && b != UNKNOWN && b != self.integer && b != a {
            let mut prefix = [0u8; 48];
            let mut pw = TextBuf::new(&mut prefix);
            put(&mut pw, b"(cast ");
            let at = self.text(a);
            put(&mut pw, at.get());
            put(&mut pw, b" ");
            let pl = pw.len();
            self.out.insert(b_mark, &prefix[..pl])?;
            self.write(b")")?;
        }
        self.write(b")")?;
        let t = if known || shift {
            a
        } else if b != UNKNOWN && b != self.integer {
            b
        } else if want != UNKNOWN {
            want
        } else {
            a
        };
        let signed = self.tys.integer(&mut self.system, t).1;
        let is_float = t != UNKNOWN
            && (self.tys.is(&mut self.system, t, b"f32")
                || self.tys.is(&mut self.system, t, b"f64"));
        let mut head = [0u8; 32];
        let mut w = TextBuf::new(&mut head);
        put(&mut w, b"(");
        put(&mut w, if is_float {
            match word {
                b"add.trap" => b"fadd",
                b"sub.trap" => b"fsub",
                b"mul.trap" => b"fmul",
                b"div.trap" => b"fdiv",
                b"rem.trap" => b"frem",
                _ => word,
            }
        } else if word == b"shr.trap" && signed {
            b"sar.trap"
        } else {
            word
        });
        put(&mut w, b" ");
        let l = w.len();
        self.out.insert(mark, &head[..l])?;
        Ok(t)
    }

    fn array_lease_as_slice(&mut self, mark: u64, t: Ty, w: Ty, want: Ty) -> Result<Ty, Problem> {
        let wanted = self.tys.element(&mut self.system, w, 2)?;
        let wanted = self.resolve(wanted)?;
        if !self.tys.is(&mut self.system, wanted, b"lease") {
            let r = self.resolve(t)?;
            if self.tys.is(&mut self.system, r, b"lease") {
                let inner = self.tys.element(&mut self.system, r, 2)?;
                let inner = self.resolve(inner)?;
                if self.tys.is(&mut self.system, inner, b"lease") {
                    self.out.insert(mark, b"(deref ")?;
                    self.write(b")")?;
                    return Ok(want);
                }
            }
        }
        if !self.tys.is(&mut self.system, wanted, b"slice") {
            return Ok(t);
        }
        let kind = self.tys.element(&mut self.system, w, 1)?;
        let lend: &[u8] = if self.text(kind).get() == b"write" {
            b"(borrow-mut "
        } else {
            b"(borrow "
        };
        let r = self.resolve(t)?;
        if self.tys.is(&mut self.system, r, b"slice") {
            self.out.insert(mark, lend)?;
            self.write(b")")?;
            return Ok(want);
        }
        if !self.tys.is(&mut self.system, r, b"lease") {
            return Ok(t);
        }
        let inner = self.tys.element(&mut self.system, r, 2)?;
        let inner = self.resolve(inner)?;
        if !self.tys.is(&mut self.system, inner, b"array") {
            return Ok(t);
        }
        let written = self.out.since(mark);
        let head = if written.starts_with(b"(borrow-mut ") {
            12
        } else if written.starts_with(b"(borrow ") {
            8
        } else {
            0
        };
        let length = written.len() as u64;
        if head > 0 && written[written.len() - 1] == b')' {
            self.out.insert(mark + length - 1, b" 0)")?;
            self.out.insert(mark + head, b"(subslice ")?;
        } else {
            self.out.insert(mark, b"(subslice ")?;
            self.out.insert(mark, lend)?;
            self.write(b" 0))")?;
        }
        Ok(want)
    }

    pub fn body(&mut self, first: u32, want: Ty) -> Result<Ty, Problem> {
        let mut at = first;
        let mut ty = self.tys.unit;
        while at != NO_NODE {
            let next = self.next(at)?;
            self.line()?;
            ty = self.expression(at, if next == NO_NODE { want } else { UNKNOWN })?;
            at = next;
        }
        Ok(ty)
    }

    pub(super) fn byte_array(&mut self, n: u64, lease: bool) -> Result<Ty, Problem> {
        let mut x = [0u8; 64];
        let mut w = TextBuf::new(&mut x);
        put(&mut w, if lease {
            b"(lease read (array u8 " as &[u8]
        } else {
            b"(array u8 "
        });
        put_decimal(&mut w, n);
        put(&mut w, if lease { b"))" as &[u8] } else { b")" });
        let l = w.len();
        self.tys.intern(&mut self.system, &x[..l])
    }

    fn comparison(&mut self, index: u32, word: &[u8]) -> Result<Ty, Problem> {
        let first = self.child(index, 1)?;
        let second = self.next(first)?;
        let mark = self.out.mark();
        self.write(b"(")?;
        self.write(word)?;
        self.write(b" ")?;
        let a = self.expression(first, UNKNOWN)?;
        let is_eq = word == b"eq" || word == b"ne";
        let is_ord = word == b"lt" || word == b"le" || word == b"gt" || word == b"ge";
        if (is_eq || is_ord) && self.dry == 0 {
            let r = self.resolve(a)?;
            let inner = if self.tys.is(&mut self.system, r, b"lease") {
                let i = self.tys.element(&mut self.system, r, 2)?;
                self.resolve(i)?
            } else {
                r
            };
            let byte_slice = (self.tys.is(&mut self.system, inner, b"slice")
                || self.tys.is(&mut self.system, inner, b"array"))
                && {
                    let e = self.tys.element(&mut self.system, inner, 1)?;
                    self.text(e).get() == b"u8"
                };
            let string = self.tys.is(&mut self.system, inner, b"str");
            if byte_slice || string {
                let lease = self.tys.intern(&mut self.system, b"(slice u8)")?;
                let text = self.tys.intern(&mut self.system, b"str")?;
                self.out.truncate(mark);
                if is_ord {
                    self.write(b"(")?;
                    self.write(word)?;
                    self.write(b" (rust/slice.cmp ")?;
                    self.library_use(b"rust/slice.cmp")?;
                } else {
                    if word == b"ne" {
                        self.write(b"(not ")?;
                    }
                    self.write(b"(rust/slice.eq ")?;
                    self.library_use(b"rust/slice.eq")?;
                }
                if string {
                    let mut k = 0;
                    let mut operand = first;
                    while k < 2 {
                        self.write(if k == 0 { b"(bytes " } else { b" (bytes " })?;
                        let at = self.out.mark();
                        let t = self.expression(operand, text)?;
                        if t != UNKNOWN && self.tys.is(&mut self.system, t, b"lease") {
                            self.out.insert(at, b"(deref ")?;
                            self.write(b")")?;
                        }
                        self.write(b")")?;
                        operand = second;
                        k += 1;
                    }
                } else {
                    self.expression(first, lease)?;
                    self.write(b" ")?;
                    self.expression(second, lease)?;
                }
                if is_ord {
                    self.write(b") 0)")?;
                } else {
                    self.write(b")")?;
                    if word == b"ne" {
                        self.write(b")")?;
                    }
                }
                return Ok(self.tys.bool_);
            }
            if is_ord && self.tys.is(&mut self.system, inner, b"tuple") {
                let ix = self.text(inner);
                let arity = crate::tys::count(ix.get());
                if arity >= 2 {
                    let arity = arity - 1;
                    self.out.truncate(mark);
                    let mut av = [0u8; NAME];
                    let avl = self.fresh(b"a", &mut av);
                    let mut bv = [0u8; NAME];
                    let bvl = self.fresh(b"b", &mut bv);
                    self.write(b"(let [")?;
                    self.write(&av[..avl])?;
                    self.write(b" ")?;
                    self.expression(first, inner)?;
                    self.write(b", ")?;
                    self.write(&bv[..bvl])?;
                    self.write(b" ")?;
                    self.expression(second, inner)?;
                    self.write(b"] ")?;
                    let strict = if word == b"le" {
                        b"lt" as &[u8]
                    } else if word == b"ge" {
                        b"gt"
                    } else {
                        word
                    };
                    let mut k = 0usize;
                    while k + 1 < arity {
                        let mut kbuf = [0u8; 16];
                        let mut kw = TextBuf::new(&mut kbuf);
                        put_decimal(&mut kw, k as u64);
                        let kl = kw.len();
                        self.write(b"(if (ne (field ")?;
                        self.write(&av[..avl])?;
                        self.write(b" ")?;
                        self.write(&kbuf[..kl])?;
                        self.write(b") (field ")?;
                        self.write(&bv[..bvl])?;
                        self.write(b" ")?;
                        self.write(&kbuf[..kl])?;
                        self.write(b")) (")?;
                        self.write(strict)?;
                        self.write(b" (field ")?;
                        self.write(&av[..avl])?;
                        self.write(b" ")?;
                        self.write(&kbuf[..kl])?;
                        self.write(b") (field ")?;
                        self.write(&bv[..bvl])?;
                        self.write(b" ")?;
                        self.write(&kbuf[..kl])?;
                        self.write(b")) ")?;
                        k += 1;
                    }
                    let mut kbuf = [0u8; 16];
                    let mut kw = TextBuf::new(&mut kbuf);
                    put_decimal(&mut kw, (arity - 1) as u64);
                    let kl = kw.len();
                    self.write(b"(")?;
                    self.write(word)?;
                    self.write(b" (field ")?;
                    self.write(&av[..avl])?;
                    self.write(b" ")?;
                    self.write(&kbuf[..kl])?;
                    self.write(b") (field ")?;
                    self.write(&bv[..bvl])?;
                    self.write(b" ")?;
                    self.write(&kbuf[..kl])?;
                    self.write(b")")?;
                    let mut close = 0;
                    while close < arity {
                        self.write(b")")?;
                        close += 1;
                    }
                    self.write(b")")?;
                    return Ok(self.tys.bool_);
                }
            }
        }
        self.write(b" ")?;
        self.expression(second, a)?;
        self.write(b")")?;
        Ok(self.tys.bool_)
    }

    pub fn expression(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let mark = self.out.mark();
        let t = self.expression_as_written(index, want)?;
        let bytes = self.node(index)?.kind == Kind::Bytes || {
            let mut h = [0u8; NAME];
            let hl = self.head(index, &mut h)?;
            &h[..hl] == b"include_bytes!" || &h[..hl] == b"include-bytes"
        };
        if bytes && self.dry == 0 && want == UNKNOWN && self.node(index)?.kind == Kind::Bytes {
            self.out.insert(mark, b"(borrow ")?;
            self.write(b")")?;
            return Ok(t);
        }
        if bytes && self.dry == 0 && want != UNKNOWN {
            let w = self.resolve(want)?;
            if self.tys.is(&mut self.system, w, b"slice") {
                if self.node(index)?.kind == Kind::Bytes && self.ascii(index)? {
                    self.out.truncate(mark);
                    self.write(b"(bytes ")?;
                    self.text_literal(index)?;
                    self.write(b")")?;
                    return Ok(want);
                }
                self.out.insert(mark, b"(subslice ")?;
                self.write(b" 0)")?;
                return Ok(want);
            }
            if self.tys.is(&mut self.system, w, b"lease") {
                let inner = self.tys.element(&mut self.system, w, 2)?;
                let inner = self.resolve(inner)?;
                if self.tys.is(&mut self.system, inner, b"slice") {
                    if self.node(index)?.kind == Kind::Bytes && self.ascii(index)? {
                        self.out.truncate(mark);
                        self.text_literal(index)?;
                        return Ok(want);
                    }
                    self.out.insert(mark, b"(borrow (subslice ")?;
                    self.write(b" 0))")?;
                    return Ok(want);
                }
                if self.tys.is(&mut self.system, inner, b"array") {
                    self.out.insert(mark, b"(borrow ")?;
                    self.write(b")")?;
                    return Ok(want);
                }
            }
        }
        self.slice_of_lease(mark, t, want)
    }

    fn expression_as_written(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        if self.nest > DEPTH {
            return Err(Problem::Full);
        }
        let n = self.node(index)?;
        match n.kind {
            Kind::Integer => {
                self.copy(index)?;
                let mut t = [0u8; NAME];
                let l = self.word(index, &mut t)?;
                let s = suffix(&t[..l]);
                if !s.is_empty() {
                    let mut x = [0u8; 8];
                    x[..s.len()].copy_from_slice(s);
                    return self.tys.intern(&mut self.system, &x[..s.len()]);
                }
                if want != UNKNOWN && self.is_integer(want) {
                    return Ok(want);
                }
                Ok(self.integer)
            }
            Kind::Decimal => {
                self.copy(index)?;
                let mut t = [0u8; NAME];
                let l = self.word(index, &mut t)?;
                let s = suffix(&t[..l]);
                if s == b"f32" {
                    return self.tys.intern(&mut self.system, b"f32");
                }
                if s == b"f64" {
                    return self.tys.intern(&mut self.system, b"f64");
                }
                if want != UNKNOWN {
                    let r = self.resolve(want)?;
                    if self.tys.is(&mut self.system, r, b"f32")
                        || self.tys.is(&mut self.system, r, b"f64")
                    {
                        return Ok(r);
                    }
                }
                self.tys.intern(&mut self.system, b"f64")
            }
            Kind::Boolean => {
                self.copy(index)?;
                Ok(self.tys.bool_)
            }
            Kind::Character => {
                self.copy(index)?;
                self.tys.intern(&mut self.system, b"char32")
            }
            Kind::Text => {
                self.copy(index)?;
                self.tys.intern(&mut self.system, b"str")
            }
            Kind::Bytes => {
                self.copy(index)?;
                let mut x = [0u8; 64];
                let mut w = TextBuf::new(&mut x);
                put(&mut w, b"(lease read (array u8 ");
                put_decimal(&mut w, n.text_length);
                put(&mut w, b"))");
                let l = w.len();
                self.tys.intern(&mut self.system, &x[..l])
            }
            Kind::Symbol => self.symbol(index, want),
            Kind::List => {
                let mut h = [0u8; NAME];
                let hl = self.head(index, &mut h)?;
                let block = one_of(&h[..hl], &BLOCKS);
                self.nest += 1;
                if !block {
                    self.inline += 1;
                }
                let t = self.list(index, want);
                if !block {
                    self.inline -= 1;
                }
                self.nest -= 1;
                t
            }
        }
    }

    fn field(&mut self, index: u32) -> Result<Ty, Problem> {
        let first = self.child(index, 1)?;
        let f = self.next(first)?;
        self.write(b"(field ")?;
        let t = self.expression(first, UNKNOWN)?;
        self.write(b" ")?;
        let b = self.base(t)?;
        let mut name = [0u8; NAME];
        let nl = self.word(f, &mut name)?;
        if self.tys.is(&mut self.system, b, b"tuple") {
            self.write(&name[..nl])?;
            self.write(b")")?;
            let mut k = 0usize;
            let mut i = 0;
            while i < nl {
                k = k * 10 + (name[i] - b'0') as usize;
                i += 1;
            }
            return self.tys.element(&mut self.system, b, k + 1);
        }
        let h = self.head_of(b);
        let e = self.scope.item(&mut self.system, h.get())?;
        let mut key = [0u8; NAME];
        key[..nl].copy_from_slice(&name[..nl]);
        let kl = nl;
        self.write(&key[..kl])?;
        self.write(b")")?;
        if e.item == Item::Record {
            return self.record_field_type(h.get(), e.ty, &key[..kl]);
        }
        Ok(UNKNOWN)
    }

    fn file_size(&mut self, path: u32) -> Result<Option<u64>, Problem> {
        let mut name = [0u8; NAME];
        let nl = self.word(path, &mut name)?;
        let mut full = [0u8; 2048];
        let mut w = TextBuf::new(&mut full);
        if nl > 0 && name[0] != b'/' && self.folder_length > 0 {
            put(&mut w, &self.folder[..self.folder_length]);
            put(&mut w, b"/");
        }
        put(&mut w, &name[..nl]);
        let l = w.len();
        let file = match self.system.open(&full[..l], Access::Read) {
            Ok(f) => f,
            Err(_) => return Ok(None),
        };
        let mut total = 0u64;
        let mut buffer = [0u8; 4096];
        loop {
            let got = match self.system.read(file, &mut buffer) {
                Ok(n) => n,
                Err(_) => 0,
            };
            if got == 0 {
                break;
            }
            total += got as u64;
        }
        self.system.close(file);
        Ok(Some(total))
    }

    fn function_type(&mut self, params: Ty, result: Ty) -> Result<Ty, Problem> {
        let x = self.text(params);
        let r = self.text(result);
        let mut out = [0u8; TYPE];
        let mut w = TextBuf::new(&mut out);
        put(&mut w, b"(fn [");
        let n = count(x.get());
        let mut k = 1;
        while k < n {
            if k > 1 {
                put(&mut w, b" ");
            }
            if let Some((a, b)) = element(x.get(), k) {
                put(&mut w, &x.get()[a..b]);
            }
            k += 2;
        }
        put(&mut w, b"] ");
        put(&mut w, if r.length == 0 { b"_" } else { r.get() });
        put(&mut w, b")");
        let l = w.len();
        self.tys.intern(&mut self.system, &out[..l])
    }

    fn has_value_break(&mut self, index: u32, depth: u32) -> Result<bool, Problem> {
        if index == NO_NODE || depth > 64 || self.node(index)?.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let word = &h[..hl];
        if word == b"loop" || word == b"while" || word == b"for-iter" {
            return Ok(false);
        }
        if word == b"break" {
            return Ok(self.child(index, 1)? != NO_NODE);
        }
        let mut c = self.node(index)?.first;
        while c != NO_NODE {
            if self.has_value_break(c, depth + 1)? {
                return Ok(true);
            }
            c = self.next(c)?;
        }
        Ok(false)
    }

    fn include_bytes(&mut self, path: u32) -> Result<Ty, Problem> {
        let size = self.file_size(path)?;
        self.write(b"(include-bytes ")?;
        self.copy(path)?;
        self.write(b")")?;
        match size {
            Some(n) => self.byte_array(n, false),
            None => {
                let mut name = [0u8; NAME];
                let nl = self.word(path, &mut name)?;
                self.outside(&[
                    b"`include_bytes!` names a file that cannot be read: ",
                    &name[..nl],
                ]);
                Ok(UNKNOWN)
            }
        }
    }

    pub(super) fn included(&mut self, value: u32) -> Result<Option<u64>, Problem> {
        if value == NO_NODE || self.node(value)?.kind != Kind::List {
            return Ok(None);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(value, &mut h)?;
        if &h[..hl] != b"include_bytes!" {
            return Ok(None);
        }
        let path = self.child(value, 1)?;
        self.file_size(path)
    }

    fn index(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        if self.ranged(index)? {
            let write = want != UNKNOWN && self.tys.is(&mut self.system, want, b"slice-mut");
            return self.subslice(index, write, want);
        }
        let mut first = self.child(index, 1)?;
        let mut i = self.next(first)?;
        let (ll, hl) = self.split_names;
        if ll > 0 && self.node(first)?.kind == Kind::Symbol {
            let mut w = [0u8; NAME];
            let wl = self.word(first, &mut w)?;
            if w[..wl] == self.split_lo[..ll] {
                first = self.split_array;
            } else if w[..wl] == self.split_hi[..hl] {
                first = self.split_array;
                i = self.split_at;
            }
        }
        self.write(b"(index ")?;
        let t = self.expression(first, UNKNOWN)?;
        self.write(b" ")?;
        let it = self.expression(i, self.tys.usize_)?;
        self.write(b")")?;
        let b = self.base(t)?;
        let element = self.tys.element(&mut self.system, b, 1)?;
        if self.tys.is(&mut self.system, it, b"range") {
            return self.tys.wrap(&mut self.system, b"slice", element, b"");
        }
        Ok(element)
    }

    fn list(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let word = &h[..hl];
        let first = self.child(index, 1)?;
        match word {
            b"let" => self.binding(index, want),
            b"begin" => {
                self.write(b"(begin")?;
                let t = self.body(first, want)?;
                self.write(b")")?;
                Ok(t)
            }
            b"import" => {
                self.block_renames(index)?;
                if self.next(index)? == NO_NODE {
                    self.write(b"unit")?;
                }
                Ok(self.tys.unit)
            }
            b"loc" => {
                self.copy(index)?;
                Ok(self.tys.unit)
            }
            b"unsafe" => {
                self.write(b"(unsafe ")?;
                let mut at = first;
                if self.is_map(at)? {
                    self.copy(at)?;
                    at = self.next(at)?;
                }
                self.depth += 1;
                let t = self.body(at, want)?;
                self.depth -= 1;
                self.write(b")")?;
                Ok(t)
            }
            b"loop" => self.loop_expr(first, want),
            b"while" => {
                let saved_len = self.loop_slot_len;
                self.loop_slot_len = 0;
                let t = self.while_(index);
                self.loop_slot_len = saved_len;
                t
            }
            b"for-iter" => self.for_iter_expr(index),
            b"if" => self.if_(index, want),
            b"match" => self.match_(index, want),
            b"let-pat" => self.let_pat_expr(index, want),
            b"lambda" => self.lambda_expr(index, want),
            b"async-block" => self.async_block_expr(index, want),
            b"await" => self.await_expr(index, want),
            b"gen-block" => self.gen_block_expr(index),
            b"yield" => self.yield_expr(index),
            b"trait-call" => self.trait_call_expr(index),
            b"const-param-ref" => {
                self.copy(index)?;
                Ok(UNKNOWN)
            }
            b"?" => self.try_(index),
            b"break" if first != NO_NODE && self.loop_slot_len > 0 => {
                let mut slot = [0u8; NAME];
                let sl = self.loop_slot_len;
                slot[..sl].copy_from_slice(&self.loop_slot[..sl]);
                let w = self.loop_slot_ty;
                self.write(b"(begin (set! ")?;
                self.write(&slot[..sl])?;
                self.write(b" ")?;
                let vmark = self.out.mark();
                let mut et = self.expression(first, w)?;
                if et == self.integer {
                    et = if w != UNKNOWN && self.is_integer(w) {
                        w
                    } else {
                        self.tys.i32_
                    };
                }
                if self.loop_slot_ty == UNKNOWN && et != UNKNOWN && et != self.tys.never {
                    self.loop_slot_ty = et;
                }
                let ty = if self.loop_slot_ty != UNKNOWN {
                    self.loop_slot_ty
                } else {
                    et
                };
                if ty != UNKNOWN {
                    let tx = self.text(ty);
                    let mut q = [0u8; TYPE];
                    let ql = self.qualified(tx.get(), &mut q)?;
                    let mut head = [0u8; TYPE + 18];
                    head[..14].copy_from_slice(b"(make (option ");
                    head[14..14 + ql].copy_from_slice(&q[..ql]);
                    head[14 + ql..16 + ql].copy_from_slice(b") ");
                    self.out.insert(vmark, &head[..16 + ql])?;
                    self.write(b")")?;
                }
                self.write(b") (break))")?;
                Ok(self.tys.never)
            }
            b"break" | b"return" => {
                self.write(b"(")?;
                self.write(word)?;
                if first != NO_NODE {
                    self.write(b" ")?;
                    let w = if word == b"return" {
                        self.result
                    } else {
                        UNKNOWN
                    };
                    self.expression(first, w)?;
                }
                self.write(b")")?;
                Ok(self.tys.never)
            }
            b"continue" => {
                self.write(b"(continue)")?;
                Ok(self.tys.never)
            }
            b"set!" => {
                self.write(b"(set! ")?;
                let place = self.expression(first, UNKNOWN)?;
                self.write(b" ")?;
                let value = self.next(first)?;
                self.expression(value, place)?;
                self.write(b")")?;
                Ok(self.tys.unit)
            }
            b"not" => {
                self.write(b"(not ")?;
                let t = self.expression(first, want)?;
                self.write(b")")?;
                Ok(t)
            }
            b"cast" => {
                let t = self.type_of_type(first)?;
                self.write(b"(cast ")?;
                self.write_type(t)?;
                self.write(b" ")?;
                let e = self.next(first)?;
                self.expression(e, UNKNOWN)?;
                self.write(b")")?;
                Ok(t)
            }
            b"the" => {
                let t = self.type_of_type(first)?;
                self.write(b"(the ")?;
                self.write_type(t)?;
                self.write(b" ")?;
                let e = self.next(first)?;
                self.expression(e, t)?;
                self.write(b")")?;
                Ok(t)
            }
            b"borrow" | b"borrow-mut" | b"addr-of" => {
                if word != b"addr-of" && self.ranged(first)? {
                    return self.subslice(first, word == b"borrow-mut", want);
                }
                if word == b"borrow" && want != UNKNOWN {
                    let w = self.resolve(want)?;
                    if self.is_integer(w) || w == self.tys.bool_ {
                        return self.expression(first, want);
                    }
                }
                self.write(b"(")?;
                self.write(word)?;
                self.write(b" ")?;
                let inner_want = if want != UNKNOWN {
                    let w = self.resolve(want)?;
                    if self.tys.is(&mut self.system, w, b"slice")
                        || self.tys.is(&mut self.system, w, b"slice-mut")
                    {
                        let mut fh = [0u8; NAME];
                        let fhl = self.head(first, &mut fh)?;
                        if &fh[..fhl] == b"make" || &fh[..fhl] == b"repeat" {
                            let elem = self.tys.element(&mut self.system, w, 1)?;
                            if elem != UNKNOWN {
                                self.tys.wrap(&mut self.system, b"array", elem, b" _")?
                            } else {
                                UNKNOWN
                            }
                        } else {
                            UNKNOWN
                        }
                    } else {
                        self.tys.element(&mut self.system, want, 2)?
                    }
                } else {
                    UNKNOWN
                };
                let t = self.expression(first, inner_want)?;
                self.write(b")")?;
                match word {
                    b"borrow" => self.tys.wrap(&mut self.system, b"lease read", t, b""),
                    b"borrow-mut" => self.tys.wrap(&mut self.system, b"lease write", t, b""),
                    _ => self.tys.wrap(&mut self.system, b"ptr", t, b""),
                }
            }
            b"deref" => {
                let mark = self.out.mark();
                self.write(b"(deref ")?;
                let t = self.expression(first, UNKNOWN)?;
                self.write(b")")?;
                let t = self.resolve(t)?;
                if self.tys.is(&mut self.system, t, b"slice")
                    || self.tys.is(&mut self.system, t, b"slice-mut")
                {
                    self.out.truncate(mark);
                    return self.expression(first, want);
                }
                if self.tys.is(&mut self.system, t, b"lease") {
                    return self.tys.element(&mut self.system, t, 2);
                }
                if self.tys.is(&mut self.system, t, b"ptr") {
                    return self.tys.element(&mut self.system, t, 1);
                }
                Ok(UNKNOWN)
            }
            b"field" => self.field(index),
            b"index" => self.index(index, want),
            b"make" => self.make(index, want),
            b"repeat" => {
                let count_node = first;
                let value = self.next(first)?;
                let element_want = if want != UNKNOWN {
                    self.tys.element(&mut self.system, want, 1)?
                } else {
                    UNKNOWN
                };
                let mut c = [0u8; 512];
                let mut cl = {
                    let mut word = [0u8; NAME];
                    let wl = self.word(count_node, &mut word)?;
                    c[..wl].copy_from_slice(&word[..wl]);
                    wl
                };
                let mut full = [0u8; 512];
                if let Some(fl) = self.resolved_path(&c[..cl], &mut full) {
                    c[..fl].copy_from_slice(&full[..fl]);
                    cl = fl;
                    self.import_qualified(&full[..fl])?;
                } else if cl <= NAME {
                    let mut name = [0u8; NAME];
                    name[..cl].copy_from_slice(&c[..cl]);
                    let mut q = [0u8; NAME];
                    let ql = self.through_module(&name[..cl], &mut q)?;
                    if ql > 0 {
                        c[..ql].copy_from_slice(&q[..ql]);
                        cl = ql;
                        self.import_qualified(&q[..ql])?;
                    }
                }
                let mut v = [0u8; NAME];
                let vl = self.word(value, &mut v)?;
                let zero = vl > 0 && v[0] == b'0' && (vl == 1 || !v[1].is_ascii_digit());
                let mark = self.out.mark();
                self.write(b"(repeat ")?;
                let count_mark = self.out.mark();
                let local_or_expr = self.node(count_node)?.kind == Kind::List
                    || (cl > 0
                        && self
                            .scope
                            .lookup(&mut self.system, &mut self.tys, &c[..cl])?
                            .is_some());
                if local_or_expr && let Some(num) = self.eval_const_int(count_node, 0)? {
                    let mut dw = TextBuf::new(&mut c);
                    put_decimal(&mut dw, num);
                    cl = dw.len();
                    self.write(&c[..cl])?;
                } else {
                    self.expression(count_node, self.tys.usize_)?;
                }
                if cl == 0 {
                    let s = self.out.since(count_mark);
                    let n = s.len().min(c.len());
                    c[..n].copy_from_slice(&s[..n]);
                    cl = n;
                }
                self.write(b" ")?;
                let et = self.expression(value, element_want)?;
                self.write(b")")?;
                if zero && cl > 0 {
                    self.out.truncate(mark);
                    let et = if et == self.integer {
                        if element_want != UNKNOWN {
                            element_want
                        } else {
                            self.tys.i32_
                        }
                    } else {
                        et
                    };
                    self.write(b"(make (array ")?;
                    self.write_type(et)?;
                    self.write(b" ")?;
                    self.write(&c[..cl])?;
                    self.write(b"))")?;
                }
                let et = if et == self.integer {
                    if element_want != UNKNOWN {
                        element_want
                    } else {
                        self.tys.i32_
                    }
                } else {
                    et
                };
                let x = self.text(et);
                let mut out = [0u8; TYPE];
                let mut w = TextBuf::new(&mut out);
                put(&mut w, b"(array ");
                put(&mut w, if x.length == 0 { b"_" } else { x.get() });
                put(&mut w, b" ");
                put(&mut w, &c[..cl]);
                put(&mut w, b")");
                let l = w.len();
                self.tys.intern(&mut self.system, &out[..l])
            }
            b"range"
            | b"range-from"
            | b"range-to"
            | b"range-inclusive"
            | b"range-to-inclusive"
            | b"range-full" => {
                self.write(b"(")?;
                self.write(word)?;
                let mut at = first;
                let mut t = UNKNOWN;
                while at != NO_NODE {
                    self.write(b" ")?;
                    let x = self.expression(at, if t == UNKNOWN { self.tys.usize_ } else { t })?;
                    if t == UNKNOWN {
                        t = x;
                    }
                    at = self.next(at)?;
                }
                self.write(b")")?;
                if t == UNKNOWN || t == self.integer {
                    t = self.tys.usize_;
                }
                self.tys.wrap(&mut self.system, b"range", t, b"")
            }
            b"include_bytes!" => self.include_bytes(first),
            b"meta" => self.origin_form(index, want),
            _ if hl > 1 && word[hl - 1] == b'!' && is_offset_of(&word[..hl - 1]) => {
                self.offset_of(first)
            }
            _ if hl > 1 && word[hl - 1] == b'!' && is_asm(&word[..hl - 1]) => self.asm(first),
            _ if hl > 1 && word[hl - 1] == b'!' => {
                let mut mw = [0u8; NAME];
                mw[..hl].copy_from_slice(word);
                if let Some(t) = self.builtin_macro_expr(&mw[..hl], first)? {
                    return Ok(t);
                }
                self.call(index, want)
            }
            _ if hl > 1 && word[0] == b'.' => {
                let mut m = [0u8; NAME];
                m[..hl - 1].copy_from_slice(&word[1..]);
                self.method(index, &m[..hl - 1], want)
            }
            _ if one_of(word, &ARITHMETIC) => self.arithmetic(index, word, want),
            _ if forms::group(word) == Some(&b"compare"[..]) => self.comparison(index, word),
            _ => self.call(index, want),
        }
    }

    fn loop_expr(&mut self, first: u32, want: Ty) -> Result<Ty, Problem> {
        let mut has_val = false;
        let mut at = first;
        while at != NO_NODE && !has_val {
            if self.has_value_break(at, 0)? {
                has_val = true;
            }
            at = self.next(at)?;
        }
        if !has_val {
            let saved_len = self.loop_slot_len;
            self.loop_slot_len = 0;
            self.write(b"(loop")?;
            let r = self.body(first, UNKNOWN);
            self.loop_slot_len = saved_len;
            r?;
            self.write(b")")?;
            return Ok(if want != UNKNOWN { want } else { UNKNOWN });
        }
        let saved_slot = self.loop_slot;
        let saved_len = self.loop_slot_len;
        let saved_ty = self.loop_slot_ty;
        let mut slot = [0u8; NAME];
        let sl = self.fresh(b"l", &mut slot);
        self.loop_slot[..sl].copy_from_slice(&slot[..sl]);
        self.loop_slot_len = sl;
        self.loop_slot_ty = want;
        let mark = self.out.mark();
        self.write(b"(loop")?;
        let body_res = self.body(first, UNKNOWN);
        let res_ty = self.loop_slot_ty;
        self.loop_slot = saved_slot;
        self.loop_slot_len = saved_len;
        self.loop_slot_ty = saved_ty;
        body_res?;
        self.write(b")")?;
        let final_ty = if res_ty != UNKNOWN { res_ty } else { want };
        if final_ty != UNKNOWN {
            let tx = self.text(final_ty);
            let mut q = [0u8; TYPE];
            let ql = self.qualified(tx.get(), &mut q)?;
            let mut prefix = [0u8; TYPE + NAME + 32];
            let mut w = TextBuf::new(&mut prefix);
            put(&mut w, b"(let [^:mut ");
            put(&mut w, &slot[..sl]);
            put(&mut w, b" (make (option ");
            put(&mut w, &q[..ql]);
            put(&mut w, b"))] ");
            let pl = w.len();
            self.out.insert(mark, &prefix[..pl])?;
            let mut v = [0u8; NAME];
            let vl = self.fresh(b"v", &mut v);
            self.write(b" (if-some [")?;
            self.write(&v[..vl])?;
            self.write(b" ")?;
            self.write(&slot[..sl])?;
            self.write(b"] ")?;
            self.write(&v[..vl])?;
            self.write(b" (unreachable)))")?;
            return Ok(final_ty);
        }
        Ok(UNKNOWN)
    }

    fn make(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let t = self.child(index, 1)?;
        let n = self.node(t)?;
        if n.kind == Kind::Symbol {
            let mut name = [0u8; NAME];
            let nl = self.word(t, &mut name)?;
            let map = self.next(t)?;
            if let Some(dot) = last_dot(&name[..nl]) {
                let o = self.scope.item(&mut self.system, &name[..dot])?;
                if o.item == Item::Variant {
                    let fields = self.case_fields(o.ty, &name[dot + 1..nl])?;
                    self.write(b"(make ")?;
                    self.write(&name[..dot])?;
                    self.write(b" [:")?;
                    self.write(&name[dot + 1..nl])?;
                    if map != NO_NODE && self.node(map)?.first != NO_NODE {
                        self.write(b" ")?;
                        self.record_map(map, b"", fields)?;
                    }
                    self.write(b"])")?;
                    return self.tys.intern(&mut self.system, &name[..dot]);
                }
            }
            let ty = self.type_of_type(t)?;
            let ty = if ty == UNKNOWN {
                self.tys.intern(&mut self.system, &name[..nl])?
            } else {
                ty
            };
            let mut g = [0u8; NAME];
            let gl = self.generic_struct(&name[..nl], &mut g)?;
            let ty = if gl > 0 {
                self.template_literal(&g[..gl], ty, want, map)?
            } else {
                ty
            };
            let r = self.resolve(ty)?;
            let rt = self.text(r);
            let e = self.scope.item(&mut self.system, rt.get())?;
            let written = self.text(ty);
            let mut q = [0u8; TYPE];
            let ql = self.qualified(written.get(), &mut q)?;
            self.write(b"(make ")?;
            self.write(&q[..ql])?;
            self.write(b" ")?;
            if e.item == Item::Record {
                self.record_map(map, rt.get(), e.ty)?;
            } else {
                self.record_map(map, b"", UNKNOWN)?;
            }
            self.write(b")")?;
            return Ok(ty);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(t, &mut h)?;
        let mut types = [UNKNOWN; 64];
        let mut count_types = 0;
        let mut at = self.next(t)?;
        let array = &h[..hl] == b"array";
        let want = if want != UNKNOWN {
            self.resolve(want)?
        } else {
            want
        };
        let mut element_want = UNKNOWN;
        if array && want != UNKNOWN {
            element_want = self.tys.element(&mut self.system, want, 1)?;
        }
        let mark = self.out.mark();
        let mut k = 0;
        while at != NO_NODE {
            self.write(b" ")?;
            let w = if array {
                element_want
            } else if want != UNKNOWN {
                self.tys.element(&mut self.system, want, k + 1)?
            } else {
                UNKNOWN
            };
            let et = self.expression(at, w)?;
            if count_types < 64 {
                types[count_types] = if (et == self.integer || et == UNKNOWN) && w != UNKNOWN {
                    w
                } else {
                    et
                };
                count_types += 1;
            }
            if array && element_want == UNKNOWN && et != self.integer {
                element_want = et;
            }
            at = self.next(at)?;
            k += 1;
        }
        self.write(b")")?;
        let mut out = [0u8; TYPE];
        let mut w = TextBuf::new(&mut out);
        if array {
            let size = self.child(t, 2)?;
            let mut c = [0u8; NAME];
            let cl = self.word(size, &mut c)?;
            put(&mut w, b"(array ");
            if element_want == UNKNOWN && count_types > 0 && types[0] == self.integer {
                element_want = self.tys.i32_;
            }
            let x = self.text(element_want);
            put(&mut w, if x.length == 0 { b"_" } else { x.get() });
            put(&mut w, b" ");
            let mut full = [0u8; 512];
            match self.resolved_path(&c[..cl], &mut full) {
                Some(fl) => {
                    put(&mut w, &full[..fl]);
                    self.import_qualified(&full[..fl])?;
                }
                None => {
                    let mut q = [0u8; NAME];
                    let ql = self.through_module(&c[..cl], &mut q)?;
                    if ql > 0 {
                        put(&mut w, &q[..ql]);
                        self.import_qualified(&q[..ql])?;
                    } else {
                        put(&mut w, &c[..cl]);
                    }
                }
            }
            put(&mut w, b")");
        } else {
            put(&mut w, b"(tuple");
            let mut i = 0;
            while i < count_types {
                put(&mut w, b" ");
                let ti = if types[i] == self.integer {
                    self.tys.i32_
                } else {
                    types[i]
                };
                let x = self.text(ti);
                put(&mut w, if x.length == 0 { b"_" } else { x.get() });
                i += 1;
            }
            put(&mut w, b")");
        }
        let l = w.len();
        let mut head = [0u8; TYPE + 8];
        head[..6].copy_from_slice(b"(make ");
        head[6..6 + l].copy_from_slice(&out[..l]);
        self.out.insert(mark, &head[..6 + l])?;
        self.tys.intern(&mut self.system, &out[..l])
    }

    fn none(&mut self, want: Ty) -> Result<Ty, Problem> {
        if want != UNKNOWN && self.tys.is(&mut self.system, want, b"option") {
            self.write(b"(make ")?;
            self.write_type(want)?;
            self.write(b")")?;
            return Ok(want);
        }
        self.write(b"(make (option _))")?;
        Ok(UNKNOWN)
    }

    fn origin_form(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let o = match nodes::origin(&mut self.system, &mut self.nodes, index) {
            Ok(o) => o,
            Err(e) => return Err(nodes_error(e)),
        };
        let (from, form) = match o {
            Some(o) => o,
            None => return self.call(index, want),
        };
        let mut h = [0u8; NAME];
        let hl = self.word(form, &mut h)?;
        let head = &h[..hl];
        let note = match nodes::origin_span(&mut self.system, &mut self.nodes, index) {
            Ok(s) => s,
            Err(e) => return Err(nodes_error(e)),
        };
        self.lowered_fact(index, note, from, head)?;
        let inner = match shape::form_inner(&mut self.system, &mut self.nodes, index) {
            Ok(i) => i,
            Err(e) => return Err(nodes_error(e)),
        };
        if let Some(l) = lower::find(head)
            && l.from == from
            && let Some(t) = self.restored(l, inner, want)?
        {
            return Ok(t);
        }
        let mut meta = [0u8; lower::NOTE_LENGTH];
        let n = lower::origin_meta(from, head, &mut meta);
        self.write(&meta[..n])?;
        self.expression(inner, want)
    }

    fn ranged(&mut self, index: u32) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if &h[..hl] != b"index" {
            return Ok(false);
        }
        let i = self.child(index, 2)?;
        let hl = self.head(i, &mut h)?;
        Ok(hl >= 5 && &h[..5] == b"range")
    }

    fn record_map(&mut self, map: u32, record: &[u8], fields: Ty) -> Result<(), Problem> {
        self.write(b"{")?;
        let mut at = if map == NO_NODE {
            NO_NODE
        } else {
            self.node(map)?.first
        };
        let mut first = true;
        while at != NO_NODE {
            if !first {
                self.write(b", ")?;
            }
            first = false;
            let mut key = [0u8; NAME];
            let kl = self.word(at, &mut key)?;
            self.write(&key[..kl])?;
            self.write(b" ")?;
            let value = self.next(at)?;
            let ft = if kl > 1 && &key[..kl] != b":.." && (fields != UNKNOWN || !record.is_empty())
            {
                self.record_field_type(record, fields, &key[1..kl])?
            } else {
                UNKNOWN
            };
            self.expression(value, ft)?;
            at = self.next(value)?;
        }
        self.write(b"}")
    }

    fn restored(&mut self, l: Lowering, f: u32, want: Ty) -> Result<Option<Ty>, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(f, &mut h)?;
        let x = self.child(f, 1)?;
        let masked = self.next(x)?;
        let mut m = [0u8; NAME];
        let ml = self.head(masked, &mut m)?;
        let y = self.child(masked, 1)?;
        let mask = self.next(y)?;
        if hl == 0
            || &m[..ml] != b"and"
            || self.next(masked)? != NO_NODE
            || mask == NO_NODE
            || self.next(mask)? != NO_NODE
        {
            return Ok(None);
        }
        let mask = match nodes::integer(&mut self.system, &mut self.nodes, mask) {
            Ok(Some(v)) => v,
            Ok(None) => return Ok(None),
            Err(e) => return Err(nodes_error(e)),
        };
        let t = self.type_only(x, want)?;
        let (integer, signed) = self.tys.integer(&mut self.system, t);
        if !integer {
            return Ok(None);
        }
        let to: &[u8] = if &h[..hl] == b"shr.trap" && signed {
            b"sar.trap"
        } else {
            &h[..hl]
        };
        let mut th = [0u8; 64];
        let tl = self.tys.head(&mut self.system, t, &mut th);
        if !lower::restores(l, to, mask, place::type_bits(&th[..tl], self.address)) {
            return Ok(None);
        }
        self.write(b"(")?;
        self.write(l.head)?;
        self.write(b" ")?;
        let a = self.expression(x, want)?;
        self.write(b" ")?;
        self.expression(y, UNKNOWN)?;
        self.write(b")")?;
        Ok(Some(a))
    }

    fn slice_of_lease(&mut self, mark: u64, t: Ty, want: Ty) -> Result<Ty, Problem> {
        if want == UNKNOWN || t == UNKNOWN || self.dry > 0 {
            return Ok(t);
        }
        let w = self.resolve(want)?;
        if self.tys.is(&mut self.system, w, b"lease") {
            return self.array_lease_as_slice(mark, t, w, want);
        }
        let want_mut = self.tys.is(&mut self.system, w, b"slice-mut");
        if !want_mut && !self.tys.is(&mut self.system, w, b"slice") {
            return Ok(t);
        }
        if self.tys.element(&mut self.system, w, 1)? == UNKNOWN {
            return Ok(t);
        }
        let r = self.resolve(t)?;
        if self.tys.is(&mut self.system, r, b"array") {
            if want_mut {
                self.out.insert(mark, b"(subslice (borrow-mut ")?;
                self.write(b") 0)")?;
            } else {
                self.out.insert(mark, b"(subslice ")?;
                self.write(b" 0)")?;
            }
            return Ok(want);
        }
        if !self.tys.is(&mut self.system, r, b"lease") {
            return Ok(t);
        }
        let inner = self.tys.element(&mut self.system, r, 2)?;
        let inner = self.resolve(inner)?;
        if !self.tys.is(&mut self.system, inner, b"slice")
            && !self.tys.is(&mut self.system, inner, b"slice-mut")
            && !self.tys.is(&mut self.system, inner, b"array")
        {
            return Ok(t);
        }
        let written = self.out.since(mark);
        if !want_mut && written.starts_with(b"(borrow ") && written[written.len() - 1] == b')' {
            let length = written.len() as u64;
            self.out.remove(mark + length - 1, 1);
            self.out.remove(mark, 8);
        }
        self.out.insert(mark, b"(subslice ")?;
        self.write(b" 0)")?;
        Ok(want)
    }

    fn subslice(&mut self, index: u32, write: bool, want: Ty) -> Result<Ty, Problem> {
        let first = self.child(index, 1)?;
        let range = self.next(first)?;
        let mut h = [0u8; NAME];
        let hl = self.head(range, &mut h)?;
        let kind = &h[..hl];
        self.write(b"(subslice ")?;
        let source = self.out.mark();
        let src_want = if want != UNKNOWN && self.node(first)?.kind == Kind::List {
            let mut fh = [0u8; NAME];
            let fhl = self.head(first, &mut fh)?;
            if &fh[..fhl] == b"make" || &fh[..fhl] == b"repeat" {
                let w = self.resolve(want)?;
                if self.tys.is(&mut self.system, w, b"slice")
                    || self.tys.is(&mut self.system, w, b"slice-mut")
                {
                    let elem = self.tys.element(&mut self.system, w, 1)?;
                    if elem != UNKNOWN {
                        self.tys.wrap(&mut self.system, b"array", elem, b" _")?
                    } else {
                        UNKNOWN
                    }
                } else {
                    UNKNOWN
                }
            } else {
                UNKNOWN
            }
        } else {
            UNKNOWN
        };
        let t = self.expression(first, src_want)?;
        let st = self.resolve(t)?;
        let writable = self.writable_source(st)?;
        if write && !writable {
            self.out.insert(source, b"(borrow-mut ")?;
            self.write(b")")?;
        }
        let a = self.child(range, 1)?;
        let b = if a == NO_NODE { NO_NODE } else { self.next(a)? };
        let usize_ = self.tys.usize_;
        match kind {
            b"range" | b"range-inclusive" => {
                self.write(b" ")?;
                self.expression(a, usize_)?;
                self.write(b" ")?;
                if kind == b"range-inclusive" {
                    self.write(b"(add.trap ")?;
                    self.expression(b, usize_)?;
                    self.write(b" 1)")?;
                } else {
                    self.expression(b, usize_)?;
                }
            }
            b"range-from" => {
                self.write(b" ")?;
                self.expression(a, usize_)?;
            }
            b"range-to" | b"range-to-inclusive" => {
                self.write(b" 0 ")?;
                if kind == b"range-to-inclusive" {
                    self.write(b"(add.trap ")?;
                    self.expression(a, usize_)?;
                    self.write(b" 1)")?;
                } else {
                    self.expression(a, usize_)?;
                }
            }
            _ => self.write(b" 0")?,
        }
        self.write(b")")?;
        let base = self.base(t)?;
        let element = self.tys.element(&mut self.system, base, 1)?;
        let word: &[u8] = if write || writable {
            b"slice-mut"
        } else {
            b"slice"
        };
        self.tys.wrap(&mut self.system, word, element, b"")
    }

    fn symbol(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let mut t = [0u8; NAME];
        let mut l = self.word(index, &mut t)?;
        if &t[..l] == b"unit"
            && want == self.tys.unit
            && let Some(lt) = self
                .scope
                .lookup(&mut self.system, &mut self.tys, b"unit")?
            && lt != self.tys.unit
        {
            self.write(b"(begin)")?;
            return Ok(self.tys.unit);
        }
        if self
            .scope
            .lookup(&mut self.system, &mut self.tys, &t[..l])?
            .is_none()
        {
            let mut r = [0u8; NAME];
            let rl = self.imported_name(&t[..l], &mut r)?;
            if rl > 0 {
                t = r;
                l = rl;
            }
        }
        if t[..l].starts_with(b"crate.")
            || t[..l].starts_with(b"super.")
            || t[..l].starts_with(b"self.")
        {
            let mut full_res = [0u8; 512];
            if let Some(rl) = self.resolved_path(&t[..l], &mut full_res)
                && rl <= NAME
            {
                let own = self.own_prefix(&full_res[..rl]);
                let nl = rl - own;
                t[..nl].copy_from_slice(&full_res[own..rl]);
                l = nl;
            }
        }
        let mut q = [0u8; NAME];
        let mut own = [0u8; NAME];
        let ol = if self
            .scope
            .lookup(&mut self.system, &mut self.tys, &t[..l])?
            .is_none()
        {
            self.own_path(&t[..l], &mut own)?
        } else {
            0
        };
        let ql = if ol > 0 {
            q = own;
            ol
        } else {
            self.through_module(&t[..l], &mut q)?
        };
        if ol == 0 && ql > 0 && self.through_foreign {
            let mut f = [0u8; NAME];
            f[..ql].copy_from_slice(&q[..ql]);
            self.import_qualified(&f[..ql])?;
        }
        let name = if ql > 0 { &q[..ql] } else { &t[..l] };
        if self.dry == 0
            && ol == 0
            && ql == 0
            && name.len() > 2
            && name[0].is_ascii_lowercase()
            && name.contains(&b'.')
            && !name.starts_with(b"core.")
            && !name.starts_with(b"std.")
            && self.own_prefix(name) == 0
        {
            let mut first_end = 0;
            while first_end < name.len() && name[first_end] != b'.' {
                first_end += 1;
            }
            let seg = &name[..first_end];
            let prim = cap_common::text::words::one_of(
                seg,
                &[
                    b"u8", b"u16", b"u32", b"u64", b"u128", b"usize", b"i8", b"i16", b"i32",
                    b"i64", b"i128", b"isize", b"f32", b"f64", b"bool", b"char", b"str",
                ],
            );
            if !prim && !self.marked(b"n/", seg)? {
                let mut f = [0u8; NAME];
                let fl = name.len().min(NAME);
                f[..fl].copy_from_slice(&name[..fl]);
                self.import_qualified(&f[..fl])?;
            }
        }
        if let Some(ty) = self.scope.lookup(&mut self.system, &mut self.tys, name)? {
            self.write(name)?;
            return Ok(ty);
        }
        if name == b"unit" {
            self.write(name)?;
            return Ok(self.tys.unit);
        }
        if name == b"None" {
            return self.none(want);
        }
        let e = self.scope.item(&mut self.system, name)?;
        match e.item {
            Item::Value if e.extra == 1 => {
                self.write(b"(borrow ")?;
                self.write(name)?;
                self.write(b")")?;
                return Ok(e.ty);
            }
            Item::Value => {
                self.write(name)?;
                return Ok(e.ty);
            }
            Item::Function => {
                self.write(name)?;
                return self.function_type(e.ty, e.extra);
            }
            Item::Record => {
                self.write(b"(make ")?;
                self.write(name)?;
                self.write(b" {})")?;
                return self.tys.intern(&mut self.system, name);
            }
            _ => {}
        }
        if let Some(dot) = last_dot(name) {
            let owner = &name[..dot];
            let case = &name[dot + 1..];
            let o = self.scope.item(&mut self.system, owner)?;
            if o.item == Item::Enum {
                self.write(name)?;
                return self.tys.intern(&mut self.system, owner);
            }
            if o.item == Item::Variant {
                self.write(b"(make ")?;
                self.write(owner)?;
                self.write(b" [:")?;
                self.write(case)?;
                self.write(b"])")?;
                return self.tys.intern(&mut self.system, owner);
            }
            if one_of(
                owner,
                &[
                    b"u8", b"u16", b"u32", b"u64", b"u128", b"usize", b"i8", b"i16", b"i32",
                    b"i64", b"i128", b"isize",
                ],
            ) {
                if case == b"MAX" || case == b"MIN" {
                    self.write(name)?;
                    return self.tys.intern(&mut self.system, owner);
                }
                if case == b"BITS" {
                    self.write(name)?;
                    return self.tys.intern(&mut self.system, b"u32");
                }
            }
        }
        self.write(name)?;
        Ok(UNKNOWN)
    }

    pub fn type_only(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let mark = self.out.mark();
        let temp = self.temp;
        let failed = self.failed;
        self.dry += 1;
        let t = self.expression(index, want);
        self.dry -= 1;
        self.temp = temp;
        self.failed = failed;
        self.out.truncate(mark);
        t
    }

    fn writable_source(&mut self, t: Ty) -> Result<bool, Problem> {
        if t == UNKNOWN {
            return Ok(false);
        }
        let mut h = [0u8; 64];
        let n = self.tys.head(&mut self.system, t, &mut h);
        if &h[..n] == b"slice-mut" {
            return Ok(true);
        }
        if &h[..n] != b"lease" {
            return Ok(false);
        }
        let kind = self.tys.element(&mut self.system, t, 1)?;
        Ok(self.text(kind).get() == b"write")
    }
}
