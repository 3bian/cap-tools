// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::text::text_buf::TextBuf;

use crate::parser::MUT;
use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, put, put_decimal};

use super::place::{PLACE, Place};
use super::{NAME, Typing, last_dot};

const ARMS: usize = 1024;
pub(super) const CONJUNCTS: usize = 64;
pub(super) const MOVED: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Any,
    Test,
}

impl Typing {
    pub(super) fn bindings(&mut self, pattern: u32, place: &Place) -> Result<(), Problem> {
        let n = self.node(pattern)?;
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME];
            let l = self.word(pattern, &mut t)?;
            let name = &t[..l];
            if name == b"_" || name == b".." || self.names_value(name)? {
                return Ok(());
            }
            return self.entry(name, place);
        }
        if n.kind != Kind::List {
            return Ok(());
        }
        let mut h = [0u8; NAME];
        let hl = self.head(pattern, &mut h)?;
        let word = &h[..hl];
        if n.bracket == Bracket::Square {
            let place = self.looked_through(pattern, place)?;
            let mut at = n.first;
            let mut k = 0;
            while at != NO_NODE {
                let element = self.tys.element(&mut self.system, place.ty, k + 1)?;
                let mut index = [0u8; 8];
                let mut w = TextBuf::new(&mut index);
                put_decimal(&mut w, k as u64);
                let il = w.len();
                let sub = place.around(b"field", &index[..il], element);
                self.bindings(at, &sub)?;
                at = self.next(at)?;
                k += 1;
            }
            return Ok(());
        }
        if word == b"array" {
            let place = self.looked_through(pattern, place)?;
            let mut at = self.next(n.first)?;
            let mut k = 0;
            while at != NO_NODE {
                let sub = self.element_place(&place, k)?;
                self.bindings(at, &sub)?;
                at = self.next(at)?;
                k += 1;
            }
            return Ok(());
        }
        match word {
            b"or" => {
                if self.binds_any(pattern)? {
                    self.outside(&[b"an `|` pattern that binds names is not converted yet"]);
                }
                Ok(())
            }
            b"range-inclusive" => Ok(()),
            b"mut" => {
                let name_node = self.child(pattern, 1)?;
                let mut t = [0u8; NAME];
                let l = self.word(name_node, &mut t)?;
                if self.mut_count == self.mut_entries.len() {
                    return Err(Problem::Full);
                }
                let from = self.out.mark();
                self.entry(&t[..l], place)?;
                self.out.insert(from + 2, MUT)?;
                self.mut_entries[self.mut_count] = (from, self.out.mark());
                self.mut_count += 1;
                Ok(())
            }
            b"ref" | b"ref-mut" => {
                let name_node = self.child(pattern, 1)?;
                let mut t = [0u8; NAME];
                let l = self.word(name_node, &mut t)?;
                let mutable = word == b"ref-mut";
                let mut p = *place;
                p.mode = if mutable { b"write" } else { b"read" };
                self.entry(&t[..l], &p)
            }
            b"borrow" | b"borrow-mut" => {
                let inner = self.child(pattern, 1)?;
                let t = self.tys.element(&mut self.system, place.ty, 2)?;
                let mut sub = place.around(b"deref", b"", t);
                sub.mode = b"";
                self.bindings(inner, &sub)
            }
            b"Some" => {
                let place = self.looked_through(pattern, place)?;
                let inner = self.child(pattern, 1)?;
                if self.binds_any(inner)? {
                    let sub = self.payload(&place)?;
                    return self.bindings(inner, &sub);
                }
                Ok(())
            }
            b"Ok" | b"Err" => {
                let place = self.looked_through(pattern, place)?;
                let inner = self.child(pattern, 1)?;
                let sub = self.result_value(&place, word)?;
                self.bindings(inner, &sub)
            }
            _ => {
                let place = self.looked_through(pattern, place)?;
                let mut name = [0u8; NAME];
                name[..hl].copy_from_slice(word);
                let name = &name[..hl];
                let (case, fields) = self.case_of(name)?;
                let prefix = if case {
                    match last_dot(name) {
                        Some(d) => &name[d + 1..],
                        None => name,
                    }
                } else {
                    b""
                };
                let mut each = self.next(n.first)?;
                let mut k = 0;
                while each != NO_NODE {
                    let e = self.node(each)?;
                    if e.kind == Kind::List && e.bracket == Bracket::Curly {
                        let mut at = e.first;
                        while at != NO_NODE {
                            let value = self.next(at)?;
                            let mut key = [0u8; NAME];
                            let kl = self.word(at, &mut key)?;
                            if key[0] != b':' {
                                let sub = self.member(&place, prefix, &key[..kl], fields)?;
                                self.bindings(value, &sub)?;
                            }
                            at = self.next(value)?;
                        }
                    } else {
                        let mut key = [0u8; 8];
                        let mut w = TextBuf::new(&mut key);
                        put_decimal(&mut w, k);
                        let kl = w.len();
                        let sub = self.member(&place, prefix, &key[..kl], fields)?;
                        self.bindings(each, &sub)?;
                        k += 1;
                    }
                    each = self.next(each)?;
                }
                Ok(())
            }
        }
    }

    fn binds_any(&mut self, pattern: u32) -> Result<bool, Problem> {
        let n = self.node(pattern)?;
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME];
            let l = self.word(pattern, &mut t)?;
            let name = &t[..l];
            return Ok(!(name == b"_" || name == b".." || self.names_value(name)?));
        }
        if n.kind != Kind::List {
            return Ok(false);
        }
        let mut at = n.first;
        if n.bracket == Bracket::Round {
            let h = self.node(at)?;
            if h.kind == Kind::Symbol {
                at = self.next(at)?;
            }
        }
        while at != NO_NODE {
            let c = self.node(at)?;
            if c.kind == Kind::List && c.bracket == Bracket::Curly {
                let mut k = c.first;
                while k != NO_NODE {
                    let v = self.next(k)?;
                    let mut key = [0u8; NAME];
                    self.word(k, &mut key)?;
                    if key[0] != b':' && v != NO_NODE && self.binds_any(v)? {
                        return Ok(true);
                    }
                    k = self.next(v)?;
                }
            } else if self.binds_any(at)? {
                return Ok(true);
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    fn case_keyword(&mut self, name: &[u8]) -> Result<(), Problem> {
        let case = match last_dot(name) {
            Some(d) => &name[d + 1..],
            None => name,
        };
        self.write(b":")?;
        self.write(case)
    }

    fn case_of(&mut self, name: &[u8]) -> Result<(bool, Ty), Problem> {
        if let Some(dot) = last_dot(name) {
            let o = self.scope.item(&mut self.system, &name[..dot])?;
            if o.item == Item::Variant {
                let f = self.case_fields(o.ty, &name[dot + 1..])?;
                return Ok((true, f));
            }
        }
        let e = self.scope.item(&mut self.system, name)?;
        if e.item == Item::Record {
            return Ok((false, e.ty));
        }
        if last_dot(name).is_some() {
            return Ok((true, UNKNOWN));
        }
        Ok((false, UNKNOWN))
    }

    fn chain(&mut self, arms: &[(u32, u32)], place: &Place, want: Ty) -> Result<Ty, Problem> {
        let chain_mark = self.out.mark();
        if arms.is_empty() {
            self.write(b"(unreachable)")?;
            return Ok(self.tys.never);
        }
        let pattern = arms[0].1;
        let head = self.child(arms[0].0, 0)?;
        let mut body = self.next(head)?;
        let mut guard = NO_NODE;
        if self.is(body, b":if")? {
            guard = self.next(body)?;
            body = self.next(guard)?;
        }
        let scope = self.scope.enter();
        let catch_all = self.shape(pattern)? == Shape::Any && guard == NO_NODE;
        if catch_all {
            let lets = self.open_bindings(pattern, place)?;
            if lets > 0 {
                self.depth += 1;
                self.line()?;
            }
            let t = self.expression(body, want)?;
            if lets > 0 {
                let mut k = 0;
                while k < lets {
                    self.write(b")")?;
                    k += 1;
                }
                self.depth -= 1;
            }
            self.scope.leave(scope);
            return Ok(t);
        }
        self.write(b"(if ")?;
        let mark = self.out.mark();
        let mut any = false;
        self.test(pattern, place, mark, &mut any)?;
        if guard != NO_NODE {
            if any {
                self.out.insert(mark, b"(if ")?;
                self.write(b" ")?;
            }
            let lets = self.open_bindings(pattern, place)?;
            if lets > 0 {
                self.write(b" ")?;
            }
            self.expression(guard, self.tys.bool_)?;
            if lets > 0 {
                let mut k = 0;
                while k < lets {
                    self.write(b")")?;
                    k += 1;
                }
            }
            if any {
                self.write(b" false)")?;
            }
            self.scope.leave(scope);
        } else if !any {
            self.write(b"true")?;
        }
        self.depth += 1;
        self.line()?;
        let scope = self.scope.enter();
        let lets = self.open_bindings(pattern, place)?;
        if lets > 0 {
            self.depth += 1;
            self.line()?;
        }
        let t = self.expression(body, want)?;
        if lets > 0 {
            let mut k = 0;
            while k < lets {
                self.write(b")")?;
                k += 1;
            }
            self.depth -= 1;
        }
        self.scope.leave(scope);
        self.line()?;
        let imprecise =
            t == UNKNOWN || t == self.integer || self.partly_known(t) || self.has_default_i32(t);
        let next_want = if t != self.tys.never && !imprecise {
            t
        } else {
            want
        };
        let rest = self.chain(&arms[1..], place, next_want)?;
        self.depth -= 1;
        self.write(b")")?;
        if want == UNKNOWN && t != self.tys.never && imprecise {
            let target = if rest != UNKNOWN
                && rest != self.tys.never
                && rest != self.integer
                && !self.partly_known(rest)
                && !self.has_default_i32(rest)
            {
                rest
            } else {
                let m = self.merge_result(t, rest)?;
                if m != UNKNOWN {
                    m
                } else {
                    let mt = self.merge_tuple(t, rest)?;
                    if mt != UNKNOWN {
                        mt
                    } else if (rest == UNKNOWN || self.partly_known(rest))
                        && rest != self.tys.never
                        && !self.partly_known(t)
                        && t != self.integer
                    {
                        t
                    } else {
                        UNKNOWN
                    }
                }
            };
            if target != UNKNOWN {
                self.out.truncate(chain_mark);
                return self.chain(arms, place, target);
            }
        }
        Ok(if t == self.tys.never { rest } else { t })
    }

    pub(super) fn conjuncts(
        &mut self,
        c: u32,
        out: &mut [u32; CONJUNCTS],
        count: &mut usize,
    ) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(c, &mut h)?;
        if &h[..hl] == b"if" {
            let n = self.node(c)?;
            if n.children == 4 {
                let a = self.child(c, 1)?;
                let b = self.next(a)?;
                let f = self.next(b)?;
                let fnode = self.node(f)?;
                if fnode.kind == Kind::Boolean {
                    let mut t = [0u8; NAME];
                    let l = self.word(f, &mut t)?;
                    if &t[..l] == b"false" {
                        self.conjuncts(a, out, count)?;
                        return self.conjuncts(b, out, count);
                    }
                }
            }
        }
        if *count < CONJUNCTS {
            out[*count] = c;
            *count += 1;
        }
        Ok(())
    }

    fn converting_try(&mut self, mark: u64, b: Ty) -> Result<Option<Ty>, Problem> {
        let fr = self.resolve(self.result)?;
        if fr == UNKNOWN || !self.tys.is(&mut self.system, fr, b"result") {
            return Ok(None);
        }
        let from_error = self.tys.element(&mut self.system, b, 2)?;
        let to_error = self.tys.element(&mut self.system, fr, 2)?;
        if from_error == UNKNOWN || to_error == UNKNOWN {
            return Ok(None);
        }
        let a = self.resolve(from_error)?;
        let to = self.resolve(to_error)?;
        if a == to {
            return Ok(None);
        }
        let tt = self.text(to_error);
        if tt.length + 5 > NAME {
            return Ok(None);
        }
        let mut f = [0u8; NAME];
        f[..tt.length].copy_from_slice(tt.get());
        f[tt.length..tt.length + 5].copy_from_slice(b".from");
        let fl = tt.length + 5;
        let e = self.scope.item(&mut self.system, &f[..fl])?;
        if e.item != Item::Function {
            return Ok(None);
        }
        let params = self.text(e.ty);
        let p = match crate::tys::element(params.get(), 1) {
            Some((x, y)) => {
                let mut part = [0u8; TYPE];
                part[..y - x].copy_from_slice(&params.get()[x..y]);
                self.tys.intern(&mut self.system, &part[..y - x])?
            }
            None => return Ok(None),
        };
        if crate::tys::element(params.get(), 2).is_some() || self.resolve(p)? != a {
            return Ok(None);
        }
        let ok = self.tys.element(&mut self.system, b, 1)?;
        let x = self.text(ok);
        let y = self.text(to_error);
        let mut rt = [0u8; TYPE];
        let mut w = TextBuf::new(&mut rt);
        put(&mut w, b"(result ");
        put(&mut w, x.get());
        put(&mut w, b" ");
        put(&mut w, y.get());
        put(&mut w, b")");
        let rl = w.len();
        let result = self.tys.intern(&mut self.system, &rt[..rl])?;
        let mut v = [0u8; NAME];
        let vl = self.fresh(b"r", &mut v);
        let mut head = [0u8; NAME + TYPE + 32];
        let mut w = TextBuf::new(&mut head);
        put(&mut w, b"(? (let [");
        put(&mut w, &v[..vl]);
        put(&mut w, b" (the ");
        let bt = self.text(b);
        put(&mut w, bt.get());
        put(&mut w, b" ");
        let hl = w.len();
        self.out.insert(mark, &head[..hl])?;
        let r_ = &v[..vl];
        self.write(b")] (if (eq (tag ")?;
        self.write(r_)?;
        self.write(b") :ok) (make ")?;
        self.write_type(result)?;
        self.write(b" [:ok (field ")?;
        self.write(r_)?;
        self.write(b" ok.0)]) (make ")?;
        self.write_type(result)?;
        self.write(b" [:err (")?;
        self.write(&f[..fl])?;
        self.write(b" (field ")?;
        self.write(r_)?;
        self.write(b" err.0))]))))")?;
        Ok(Some(self.tys.element(&mut self.system, b, 1)?))
    }

    fn element_place(&mut self, place: &Place, k: u64) -> Result<Place, Problem> {
        let t = self.tys.element(&mut self.system, place.ty, 1)?;
        let mut index = [0u8; 24];
        let mut w = TextBuf::new(&mut index);
        put_decimal(&mut w, k);
        let il = w.len();
        Ok(place.around(b"index", &index[..il], t))
    }

    fn entry(&mut self, name: &[u8], place: &Place) -> Result<(), Problem> {
        self.write(b", ")?;
        self.write(name)?;
        self.write(b" ")?;
        let t = if !place.mode.is_empty() {
            let write = place.mode == b"write";
            self.write(if write { b"(borrow-mut " } else { b"(borrow " })?;
            self.write(place.get())?;
            self.write(b")")?;
            if place.ty == UNKNOWN {
                UNKNOWN
            } else {
                let w: &[u8] = if write { b"lease write" } else { b"lease read" };
                self.tys.wrap(&mut self.system, w, place.ty, b"")?
            }
        } else if place.ty != UNKNOWN {
            self.write(b"(the ")?;
            self.write_type(place.ty)?;
            self.write(b" ")?;
            self.write(place.get())?;
            self.write(b")")?;
            place.ty
        } else {
            self.write(place.get())?;
            UNKNOWN
        };
        self.scope.bind(&mut self.system, &mut self.tys, name, t)
    }

    fn enum_case_of(&mut self, ty: &[u8], case: &[u8]) -> Result<bool, Problem> {
        let d = match crate::typing::last_dot(case) {
            Some(d) => d,
            None => return Ok(false),
        };
        let e = &case[..d];
        let qualified = ty.len() > e.len() && ty.ends_with(e) && ty[ty.len() - e.len() - 1] == b'.';
        if qualified {
            self.write(ty)?;
            self.write(&case[d..])?;
        }
        Ok(qualified)
    }

    pub(super) fn has_let(&mut self, conjuncts: &[u32]) -> Result<bool, Problem> {
        let mut i = 0;
        while i < conjuncts.len() {
            if self.is_let(conjuncts[i])? {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    pub fn if_(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let c = self.child(index, 1)?;
        let then = self.next(c)?;
        let otherwise = self.next(then)?;
        let mut conjuncts = [NO_NODE; CONJUNCTS];
        let mut count = 0;
        self.conjuncts(c, &mut conjuncts, &mut count)?;
        if !self.has_let(&conjuncts[..count])? {
            self.write(b"(if ")?;
            self.inline += 1;
            self.expression(c, self.tys.bool_)?;
            self.inline -= 1;
            self.depth += 1;
            self.line()?;
            let then_mark = self.out.mark();
            let mut t = self.expression(then, if otherwise == NO_NODE { UNKNOWN } else { want })?;
            let mut u = t;
            if otherwise != NO_NODE {
                self.line()?;
                let then_weak = t == UNKNOWN
                    || t == self.integer
                    || self.partly_known(t)
                    || self.has_default_i32(t);
                let else_want = if want != UNKNOWN {
                    want
                } else if t != self.tys.never && !then_weak {
                    t
                } else {
                    UNKNOWN
                };
                u = self.expression(otherwise, else_want)?;
                if want == UNKNOWN && t != self.tys.never && then_weak {
                    let target = if u != UNKNOWN
                        && u != self.tys.never
                        && u != self.integer
                        && !self.partly_known(u)
                        && !self.has_default_i32(u)
                    {
                        u
                    } else {
                        let m = self.merge_result(t, u)?;
                        if m != UNKNOWN {
                            m
                        } else {
                            self.merge_tuple(t, u)?
                        }
                    };
                    if target != UNKNOWN {
                        self.out.truncate(then_mark);
                        t = self.expression(then, target)?;
                        self.line()?;
                        u = self.expression(otherwise, target)?;
                    }
                }
            }
            self.depth -= 1;
            self.write(b")")?;
            if otherwise == NO_NODE {
                return Ok(self.tys.unit);
            }
            if t == self.tys.never || (t == self.integer && u != self.integer && self.is_integer(u))
            {
                return Ok(u);
            }
            return Ok(t);
        }
        let scope = self.scope.enter();
        let t = self.lowered(&conjuncts[..count], then, otherwise, want)?;
        self.scope.leave(scope);
        Ok(t)
    }

    pub(super) fn is_let(&mut self, c: u32) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(c, &mut h)?;
        Ok(&h[..hl] == b"let?")
    }

    fn is_variant_case(&mut self, name: &[u8]) -> Result<bool, Problem> {
        if let Some(dot) = last_dot(name) {
            let o = self.scope.item(&mut self.system, &name[..dot])?;
            return Ok(o.item == Item::Variant);
        }
        Ok(false)
    }

    fn join(&mut self, mark: u64, any: &mut bool) -> Result<bool, Problem> {
        if *any {
            self.out.insert(mark, b"(if ")?;
            self.write(b" ")?;
            return Ok(true);
        }
        Ok(false)
    }

    fn joined(&mut self, wrapped: bool, any: &mut bool) -> Result<(), Problem> {
        if wrapped {
            self.write(b" false)")?;
        }
        *any = true;
        Ok(())
    }

    fn looked_through(&mut self, pattern: u32, place: &Place) -> Result<Place, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(pattern, &mut h)?;
        if &h[..hl] == b"borrow" || &h[..hl] == b"borrow-mut" {
            return Ok(*place);
        }
        let mut p = *place;
        let mut i = 0;
        while i < 8 && self.tys.is(&mut self.system, p.ty, b"lease") {
            let x = self.text(p.ty);
            let write = x.get().starts_with(b"(lease write");
            let t = self.tys.element(&mut self.system, p.ty, 2)?;
            p = p.around(b"deref", b"", t);
            if p.mode.is_empty() || !write {
                p.mode = if write { b"write" } else { b"read" };
            }
            i += 1;
        }
        let t = self.resolve(p.ty)?;
        p.ty = t;
        Ok(p)
    }

    fn loop_body(&mut self, conjuncts: &[u32], body: u32) -> Result<(), Problem> {
        if conjuncts.is_empty() {
            if self.next(body)? == NO_NODE {
                self.expression(body, UNKNOWN)?;
                return Ok(());
            }
            self.write(b"(begin")?;
            self.depth += 1;
            self.body(body, UNKNOWN)?;
            self.depth -= 1;
            return self.write(b")");
        }
        let c = conjuncts[0];
        if !self.is_let(c)? {
            self.write(b"(if ")?;
            self.inline += 1;
            self.expression(c, self.tys.bool_)?;
            self.inline -= 1;
            self.depth += 1;
            self.line()?;
            self.loop_body(&conjuncts[1..], body)?;
            self.line()?;
            self.write(b"(break))")?;
            self.depth -= 1;
            return Ok(());
        }
        let pattern = self.child(c, 1)?;
        let e = self.next(pattern)?;
        let (place, opened) = self.scrutinee(e, pattern, false)?;
        let place = self.looked_through(pattern, &place)?;
        self.write(b"(if ")?;
        let mark = self.out.mark();
        let mut any = false;
        self.test(pattern, &place, mark, &mut any)?;
        if !any {
            self.write(b"true")?;
        }
        self.depth += 1;
        self.line()?;
        let scope = self.scope.enter();
        let lets = self.open_bindings(pattern, &place)?;
        if lets > 0 {
            self.depth += 1;
            self.line()?;
        }
        self.loop_body(&conjuncts[1..], body)?;
        if lets > 0 {
            let mut k = 0;
            while k < lets {
                self.write(b")")?;
                k += 1;
            }
            self.depth -= 1;
        }
        self.scope.leave(scope);
        self.line()?;
        self.write(b"(break))")?;
        self.depth -= 1;
        if opened {
            self.write(b")")?;
            self.depth -= 1;
        }
        Ok(())
    }

    fn lowered(
        &mut self,
        conjuncts: &[u32],
        then: u32,
        otherwise: u32,
        want: Ty,
    ) -> Result<Ty, Problem> {
        if conjuncts.is_empty() {
            return self.expression(then, want);
        }
        let c = conjuncts[0];
        if !self.is_let(c)? {
            self.write(b"(if ")?;
            self.inline += 1;
            self.expression(c, self.tys.bool_)?;
            self.inline -= 1;
            self.depth += 1;
            self.line()?;
            let t = self.lowered(&conjuncts[1..], then, otherwise, want)?;
            self.otherwise(otherwise, t, want)?;
            self.depth -= 1;
            self.write(b")")?;
            return Ok(t);
        }
        let pattern = self.child(c, 1)?;
        let e = self.next(pattern)?;
        let (place, opened) = self.scrutinee(e, pattern, false)?;
        let place = self.looked_through(pattern, &place)?;
        let mut h = [0u8; NAME];
        let hl = self.head(pattern, &mut h)?;
        let inner = if &h[..hl] == b"Some" {
            self.child(pattern, 1)?
        } else {
            NO_NODE
        };
        let t = if inner != NO_NODE
            && self.node(inner)?.kind == Kind::Symbol
            && self.shape(inner)? == Shape::Any
        {
            let mut name = [0u8; NAME];
            let nl = self.word(inner, &mut name)?;
            let mut element = self.tys.element(&mut self.system, place.ty, 1)?;
            self.write(b"(if-some [")?;
            self.write(&name[..nl])?;
            self.write(b" ")?;
            let mode = place.mode;
            if !mode.is_empty() && element != UNKNOWN {
                self.write(if mode == b"write" {
                    b"(borrow-mut "
                } else {
                    b"(borrow "
                })?;
                self.write(place.get())?;
                self.write(b")")?;
                let et = self.text(element);
                let mut lt = [0u8; TYPE];
                let mut w = TextBuf::new(&mut lt);
                put(&mut w, b"(lease ");
                put(&mut w, mode);
                put(&mut w, b" ");
                put(&mut w, et.get());
                put(&mut w, b")");
                let ll = w.len();
                element = self.tys.intern(&mut self.system, &lt[..ll])?;
            } else {
                self.write(place.get())?;
            }
            self.write(b"]")?;
            let scope = self.scope.enter();
            self.scope
                .bind(&mut self.system, &mut self.tys, &name[..nl], element)?;
            self.depth += 1;
            self.line()?;
            let t = self.lowered(&conjuncts[1..], then, otherwise, want)?;
            self.scope.leave(scope);
            self.otherwise(otherwise, t, want)?;
            self.depth -= 1;
            self.write(b")")?;
            t
        } else {
            self.write(b"(if ")?;
            let mark = self.out.mark();
            let mut any = false;
            self.test(pattern, &place, mark, &mut any)?;
            if !any {
                self.write(b"true")?;
            }
            self.depth += 1;
            self.line()?;
            let scope = self.scope.enter();
            let lets = self.open_bindings(pattern, &place)?;
            if lets > 0 {
                self.depth += 1;
                self.line()?;
            }
            let t = self.lowered(&conjuncts[1..], then, otherwise, want)?;
            if lets > 0 {
                let mut k = 0;
                while k < lets {
                    self.write(b")")?;
                    k += 1;
                }
                self.depth -= 1;
            }
            self.scope.leave(scope);
            self.otherwise(otherwise, t, want)?;
            self.depth -= 1;
            self.write(b")")?;
            t
        };
        if opened {
            self.write(b")")?;
            self.depth -= 1;
        }
        Ok(t)
    }

    pub fn match_(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let scrutinee = self.child(index, 1)?;
        let first_arm = self.next(scrutinee)?;
        let scope = self.scope.enter();
        let (place, opened) = self.scrutinee(scrutinee, first_arm, true)?;
        let mut arms = [(NO_NODE, NO_NODE); ARMS];
        let mut count = 0;
        let mut at = first_arm;
        while at != NO_NODE && count < ARMS {
            let p = self.child(at, 0)?;
            let mut h = [0u8; NAME];
            let hl = self.head(p, &mut h)?;
            if &h[..hl] == b"or" && self.binds_any(p)? {
                let mut alternative = self.child(p, 1)?;
                while alternative != NO_NODE && count < ARMS {
                    arms[count] = (at, alternative);
                    count += 1;
                    alternative = self.next(alternative)?;
                }
            } else {
                arms[count] = (at, p);
                count += 1;
            }
            at = self.next(at)?;
        }
        let looked = if count > 0 {
            self.looked_through(arms[0].1, &place)?
        } else {
            place
        };
        let t = if self.switchable(&arms[..count], &looked)? {
            self.switch(&arms[..count], &looked, want)?
        } else {
            self.chain(&arms[..count], &place, want)?
        };
        if opened {
            self.write(b")")?;
            self.depth -= 1;
        }
        self.scope.leave(scope);
        Ok(t)
    }

    fn member(
        &mut self,
        place: &Place,
        case: &[u8],
        key: &[u8],
        fields: Ty,
    ) -> Result<Place, Problem> {
        let t = self.field_type(fields, key)?;
        let mut f = [0u8; NAME * 2];
        let mut w = TextBuf::new(&mut f);
        if !case.is_empty() {
            put(&mut w, case);
            put(&mut w, b".");
        }
        put(&mut w, key);
        let l = w.len();
        Ok(place.around(b"field", &f[..l], t))
    }

    pub(super) fn names_value(&mut self, name: &[u8]) -> Result<bool, Problem> {
        if name == b"None" {
            return Ok(true);
        }
        let e = self.scope.item(&mut self.system, name)?;
        if e.item == Item::Value {
            return Ok(true);
        }
        if last_dot(name).is_some() {
            return Ok(true);
        }
        Ok(name[0].is_ascii_uppercase())
    }

    fn open_bindings(&mut self, pattern: u32, place: &Place) -> Result<u32, Problem> {
        if !self.binds_any(pattern)? {
            return Ok(0);
        }
        let mark = self.out.mark();
        self.write(b"(let [")?;
        let start = self.out.mark();
        let base = self.mut_count;
        self.bindings(pattern, place)?;
        let mut moved = [0u8; MOVED];
        let ml = self.take_mutable(base, &mut moved)?;
        let mut lets = 0;
        if self.out.since(start).len() >= 2 {
            self.out.remove(start, 2);
            self.write(b"]")?;
            lets += 1;
        } else {
            self.out.truncate(mark);
        }
        if ml > 2 {
            if lets > 0 {
                self.write(b" ")?;
            }
            self.write(b"(let [")?;
            self.write(&moved[2..ml])?;
            self.write(b"]")?;
            lets += 1;
        }
        Ok(lets)
    }

    fn otherwise(&mut self, otherwise: u32, t: Ty, want: Ty) -> Result<(), Problem> {
        if otherwise != NO_NODE {
            self.line()?;
            self.expression(otherwise, if t != self.tys.never { t } else { want })?;
        }
        Ok(())
    }

    fn pattern_mentions(
        &mut self,
        node: u32,
        name: &[u8],
        siblings: bool,
        is_arms: bool,
        depth: u32,
    ) -> Result<bool, Problem> {
        if depth > 64 {
            return Ok(false);
        }
        let mut at = node;
        while at != NO_NODE {
            if is_arms {
                let pat = self.child(at, 0)?;
                if pat != NO_NODE && self.pattern_mentions(pat, name, false, false, depth + 1)? {
                    return Ok(true);
                }
            } else {
                let n = self.node(at)?;
                if n.kind == Kind::Symbol {
                    if self.is(at, name)? {
                        return Ok(true);
                    }
                } else if n.first != NO_NODE
                    && self.pattern_mentions(n.first, name, true, false, depth + 1)?
                {
                    return Ok(true);
                }
            }
            if !siblings {
                break;
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    fn payload(&mut self, place: &Place) -> Result<Place, Problem> {
        let mut name = [0u8; NAME];
        let nl = self.fresh(b"v", &mut name);
        let mut t = self.tys.element(&mut self.system, place.ty, 1)?;
        let mut out = [0u8; PLACE];
        let mut w = TextBuf::new(&mut out);
        put(&mut w, b"(if-some [");
        put(&mut w, &name[..nl]);
        put(&mut w, b" ");
        if !place.mode.is_empty() {
            put(&mut w, if place.mode == b"write" {
                b"(borrow-mut "
            } else {
                b"(borrow "
            });
            put(&mut w, place.get());
            put(&mut w, b")");
            if t != UNKNOWN {
                t = self.tys.wrap(
                    &mut self.system,
                    if place.mode == b"write" {
                        b"lease write"
                    } else {
                        b"lease read"
                    },
                    t,
                    b"",
                )?;
            }
        } else {
            put(&mut w, place.get());
        }
        put(&mut w, b"] ");
        put(&mut w, &name[..nl]);
        put(&mut w, b" (unreachable))");
        let l = w.len();
        Ok(Place::new(&out[..l], t))
    }

    fn record_name(&mut self, name: &[u8]) -> Result<bool, Problem> {
        let e = self.scope.item(&mut self.system, name)?;
        Ok(e.item == Item::Record)
    }

    fn result_value(&mut self, place: &Place, word: &[u8]) -> Result<Place, Problem> {
        let ok = word == b"Ok";
        let t = self
            .tys
            .element(&mut self.system, place.ty, if ok { 1 } else { 2 })?;
        Ok(place.around(b"field", if ok { b"ok.0" } else { b"err.0" }, t))
    }

    fn scrutinee(&mut self, e: u32, pattern: u32, is_arms: bool) -> Result<(Place, bool), Problem> {
        let n = self.node(e)?;
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME];
            let l = self.word(e, &mut t)?;
            let shadowed = pattern != NO_NODE
                && self.pattern_mentions(pattern, &t[..l], is_arms, is_arms, 0)?;
            if !shadowed
                && let Some(ty) = self
                    .scope
                    .lookup(&mut self.system, &mut self.tys, &t[..l])?
            {
                return Ok((Place::new(&t[..l], ty), false));
            }
        }
        let mut name = [0u8; NAME];
        let nl = self.fresh(b"m", &mut name);
        self.write(b"(let [")?;
        self.write(&name[..nl])?;
        self.write(b" ")?;
        let ty = self.typed(e, UNKNOWN, None)?;
        self.write(b"]")?;
        self.scope
            .bind(&mut self.system, &mut self.tys, &name[..nl], ty)?;
        self.depth += 1;
        self.line()?;
        Ok((Place::new(&name[..nl], ty), true))
    }

    fn shape(&mut self, pattern: u32) -> Result<Shape, Problem> {
        let n = self.node(pattern)?;
        if n.kind == Kind::Symbol {
            let mut t = [0u8; NAME];
            let l = self.word(pattern, &mut t)?;
            let name = &t[..l];
            if name == b"_" || name == b".." {
                return Ok(Shape::Any);
            }
            if self.names_value(name)? {
                return Ok(Shape::Test);
            }
            return Ok(Shape::Any);
        }
        if n.kind != Kind::List {
            return Ok(Shape::Test);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(pattern, &mut h)?;
        if &h[..hl] == b"ref" || &h[..hl] == b"ref-mut" || &h[..hl] == b"mut" {
            return Ok(Shape::Any);
        }
        if n.bracket == Bracket::Square
            || &h[..hl] == b"borrow"
            || &h[..hl] == b"borrow-mut"
            || &h[..hl] == b"array"
        {
            let mut at = if n.bracket == Bracket::Square {
                n.first
            } else {
                self.next(n.first)?
            };
            while at != NO_NODE {
                if self.shape(at)? == Shape::Test {
                    return Ok(Shape::Test);
                }
                at = self.next(at)?;
            }
            return Ok(Shape::Any);
        }
        if self.record_name(&h[..hl])? {
            let mut at = self.next(n.first)?;
            while at != NO_NODE {
                if self.sub_shape(at)? == Shape::Test {
                    return Ok(Shape::Test);
                }
                at = self.next(at)?;
            }
            return Ok(Shape::Any);
        }
        Ok(Shape::Test)
    }

    fn sub_shape(&mut self, part: u32) -> Result<Shape, Problem> {
        let n = self.node(part)?;
        if n.kind == Kind::List && n.bracket == Bracket::Curly {
            let mut at = n.first;
            while at != NO_NODE {
                let value = self.next(at)?;
                if !self.is(at, b":rest")? && value != NO_NODE && self.shape(value)? == Shape::Test
                {
                    return Ok(Shape::Test);
                }
                at = self.next(value)?;
            }
            return Ok(Shape::Any);
        }
        self.shape(part)
    }

    fn switch(&mut self, arms: &[(u32, u32)], place: &Place, want: Ty) -> Result<Ty, Problem> {
        let switch_mark = self.out.mark();
        let b = self.base(place.ty)?;
        let h = self.head_of(b);
        let e = self.scope.item(&mut self.system, h.get())?;
        let variant = e.item == Item::Variant;
        self.write(b"(switch ")?;
        if variant {
            self.write(b"(tag ")?;
            self.write(place.get())?;
            self.write(b")")?;
        } else {
            self.write(place.get())?;
        }
        self.depth += 1;
        let mut t = UNKNOWN;
        let mut had_unknown = false;
        let mut refined = false;
        let mut defaulted = false;
        let mut i = 0;
        while i < arms.len() {
            let pattern = arms[i].1;
            let head = self.child(arms[i].0, 0)?;
            let body = self.next(head)?;
            self.line()?;
            let scope = self.scope.enter();
            if self.shape(pattern)? == Shape::Any {
                defaulted = true;
                self.write(b"(default")?;
            } else {
                self.write(b"(case ")?;
                let n = self.node(pattern)?;
                let mut word = [0u8; NAME];
                let wl = if n.kind == Kind::List {
                    self.head(pattern, &mut word)?
                } else {
                    self.word(pattern, &mut word)?
                };
                if variant {
                    self.case_keyword(&word[..wl])?;
                } else {
                    let mut full = [0u8; 512];
                    let fl = match self.resolved_path(&word[..wl], &mut full) {
                        Some(n) => n,
                        None => {
                            let mut q = [0u8; NAME];
                            let ql = self.through_module(&word[..wl], &mut q)?;
                            if ql > 0 {
                                full[..ql].copy_from_slice(&q[..ql]);
                                ql
                            } else {
                                0
                            }
                        }
                    };
                    if fl > 0 && fl <= NAME {
                        let resolved = &full[..fl];
                        if !self.enum_case_of(h.get(), resolved)? {
                            self.write(resolved)?;
                            if self.dry == 0
                                && resolved.contains(&b'.')
                                && resolved[0].is_ascii_lowercase()
                            {
                                let mut f = [0u8; NAME];
                                f[..fl].copy_from_slice(resolved);
                                self.import_qualified(&f[..fl])?;
                            }
                        }
                    } else if !self.enum_case_of(h.get(), &word[..wl])? {
                        self.copy(pattern)?;
                    }
                }
            }
            self.depth += 1;
            self.line()?;
            let lets = self.open_bindings(pattern, place)?;
            if lets > 0 {
                self.depth += 1;
                self.line()?;
            }
            let arm_want = if want != UNKNOWN {
                want
            } else if t != UNKNOWN
                && t != self.integer
                && !self.partly_known(t)
                && !self.has_default_i32(t)
            {
                t
            } else {
                UNKNOWN
            };
            let bt = self.expression(body, arm_want)?;
            if lets > 0 {
                let mut k = 0;
                while k < lets {
                    self.write(b")")?;
                    k += 1;
                }
                self.depth -= 1;
            }
            self.depth -= 1;
            self.write(b")")?;
            self.scope.leave(scope);
            if bt != self.tys.never {
                if bt == UNKNOWN {
                    had_unknown = true;
                    if want == UNKNOWN && t != UNKNOWN && !self.partly_known(t) && t != self.integer
                    {
                        refined = true;
                    }
                } else if t == UNKNOWN {
                    t = bt;
                    if had_unknown && want == UNKNOWN {
                        refined = true;
                    }
                } else if want == UNKNOWN
                    && (t == self.integer || self.partly_known(t) || self.has_default_i32(t))
                {
                    if bt != UNKNOWN
                        && bt != self.integer
                        && !self.partly_known(bt)
                        && !self.has_default_i32(bt)
                    {
                        t = bt;
                        refined = true;
                    } else {
                        let merged = self.merge_result(t, bt)?;
                        let merged = if merged != UNKNOWN {
                            merged
                        } else {
                            self.merge_tuple(t, bt)?
                        };
                        if merged != UNKNOWN {
                            t = merged;
                            refined = true;
                        } else if self.partly_known(bt)
                            && !self.partly_known(t)
                            && t != self.integer
                        {
                            refined = true;
                        }
                    }
                }
            }
            i += 1;
        }
        if !variant && !defaulted {
            self.line()?;
            self.write(b"(default (trap))")?;
        }
        self.depth -= 1;
        self.write(b")")?;
        if refined && want == UNKNOWN && t != UNKNOWN {
            self.out.truncate(switch_mark);
            return self.switch(arms, place, t);
        }
        Ok(if t == UNKNOWN { want } else { t })
    }

    fn switchable(&mut self, arms: &[(u32, u32)], place: &Place) -> Result<bool, Problem> {
        if arms.is_empty() {
            return Ok(false);
        }
        let b = self.resolve(place.ty)?;
        let h = self.head_of(b);
        let e = self.scope.item(&mut self.system, h.get())?;
        let variant = e.item == Item::Variant;
        let integral = e.item == Item::Enum || self.is_integer(b);
        if !variant && !integral {
            return Ok(false);
        }
        let p = arms[0].1;
        if self.shape(p)? == Shape::Any {
            return Ok(false);
        }
        let mut i = 0;
        while i < arms.len() {
            let pattern = arms[i].1;
            let head = self.child(arms[i].0, 0)?;
            let guard = self.next(head)?;
            if self.is(guard, b":if")? {
                return Ok(false);
            }
            let n = self.node(pattern)?;
            if self.shape(pattern)? == Shape::Any {
                if i + 1 != arms.len() {
                    return Ok(false);
                }
                i += 1;
                continue;
            }
            if integral {
                if n.kind == Kind::List {
                    return Ok(false);
                }
            } else {
                let mut word = [0u8; NAME];
                let wl = if n.kind == Kind::List {
                    self.head(pattern, &mut word)?
                } else {
                    self.word(pattern, &mut word)?
                };
                if !self.is_variant_case(&word[..wl])? {
                    return Ok(false);
                }
                if n.kind == Kind::List {
                    let mut at = self.next(n.first)?;
                    while at != NO_NODE {
                        if self.sub_shape(at)? == Shape::Test {
                            return Ok(false);
                        }
                        at = self.next(at)?;
                    }
                }
            }
            i += 1;
        }
        Ok(true)
    }

    pub(super) fn take_mutable(&mut self, base: usize, moved: &mut [u8; MOVED]) -> Result<usize, Problem> {
        let mut ml = 0;
        let mut k = base;
        while k < self.mut_count {
            let (from, to) = self.mut_entries[k];
            let n = (to - from) as usize;
            if ml + n > moved.len() {
                return Err(Problem::Full);
            }
            moved[ml..ml + n].copy_from_slice(&self.out.since(from)[..n]);
            ml += n;
            k += 1;
        }
        while k > base {
            k -= 1;
            let (from, to) = self.mut_entries[k];
            self.out.remove(from, (to - from) as usize);
        }
        self.mut_count = base;
        Ok(ml)
    }

    fn test(
        &mut self,
        pattern: u32,
        place: &Place,
        mark: u64,
        any: &mut bool,
    ) -> Result<(), Problem> {
        if self.shape(pattern)? == Shape::Any {
            return Ok(());
        }
        let place = self.looked_through(pattern, place)?;
        let n = self.node(pattern)?;
        if n.kind != Kind::List {
            let mut t = [0u8; NAME];
            let l = self.word(pattern, &mut t)?;
            let name = &t[..l];
            let wrapped = self.join(mark, any)?;
            if name == b"None" {
                self.write(b"(not (some? ")?;
                self.write(place.get())?;
                self.write(b"))")?;
            } else if self.is_variant_case(name)? && !self.is_integer(place.ty) {
                self.write(b"(eq (tag ")?;
                self.write(place.get())?;
                self.write(b") ")?;
                self.case_keyword(name)?;
                self.write(b")")?;
            } else if n.kind == Kind::Text {
                let lease =
                    place.ty != UNKNOWN && self.tys.is(&mut self.system, place.ty, b"lease");
                self.write(if lease {
                    b"(rust/slice.eq (bytes (deref "
                } else {
                    b"(rust/slice.eq (bytes "
                })?;
                self.write(place.get())?;
                self.write(if lease { b")) (bytes " } else { b") (bytes " })?;
                self.copy(pattern)?;
                self.write(b"))")?;
                self.library_use(b"rust/slice.eq")?;
            } else if n.kind == Kind::Bytes {
                let lease =
                    place.ty != UNKNOWN && self.tys.is(&mut self.system, place.ty, b"lease");
                self.write(if lease {
                    b"(rust/slice.eq (deref "
                } else {
                    b"(rust/slice.eq "
                })?;
                self.write(place.get())?;
                self.write(if lease {
                    b") (subslice "
                } else {
                    b" (subslice "
                })?;
                self.copy(pattern)?;
                self.write(b" 0))")?;
                self.library_use(b"rust/slice.eq")?;
            } else {
                self.write(b"(eq ")?;
                self.write(place.get())?;
                self.write(b" ")?;
                if n.kind == Kind::Symbol {
                    self.expression(pattern, place.ty)?;
                } else {
                    self.copy(pattern)?;
                }
                self.write(b")")?;
            }
            return self.joined(wrapped, any);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(pattern, &mut h)?;
        let word = &h[..hl];
        if n.bracket == Bracket::Square {
            let mut at = n.first;
            let mut k = 0;
            while at != NO_NODE {
                let element = self.tys.element(&mut self.system, place.ty, k + 1)?;
                let mut index = [0u8; 8];
                let mut w = TextBuf::new(&mut index);
                put_decimal(&mut w, k as u64);
                let il = w.len();
                let sub = place.around(b"field", &index[..il], element);
                self.test(at, &sub, mark, any)?;
                at = self.next(at)?;
                k += 1;
            }
            return Ok(());
        }
        if word == b"array" {
            let mut at = self.next(n.first)?;
            let mut k = 0;
            while at != NO_NODE {
                let sub = self.element_place(&place, k)?;
                self.test(at, &sub, mark, any)?;
                at = self.next(at)?;
                k += 1;
            }
            return Ok(());
        }
        match word {
            b"or" => {
                let wrapped = self.join(mark, any)?;
                let mut at = self.next(n.first)?;
                let mut count = 0;
                while at != NO_NODE {
                    let next = self.next(at)?;
                    if next != NO_NODE {
                        self.write(b"(if ")?;
                    }
                    let inner = self.out.mark();
                    let mut some = false;
                    self.test(at, &place, inner, &mut some)?;
                    if !some {
                        self.write(b"true")?;
                    }
                    if next != NO_NODE {
                        self.write(b" true ")?;
                        count += 1;
                    }
                    at = next;
                }
                let mut i = 0;
                while i < count {
                    self.write(b")")?;
                    i += 1;
                }
                self.joined(wrapped, any)
            }
            b"range-inclusive" => {
                let low = self.child(pattern, 1)?;
                let high = self.next(low)?;
                let wrapped = self.join(mark, any)?;
                self.write(b"(if (ge ")?;
                self.write(place.get())?;
                self.write(b" ")?;
                self.copy(low)?;
                self.write(b") (le ")?;
                self.write(place.get())?;
                self.write(b" ")?;
                self.copy(high)?;
                self.write(b") false)")?;
                self.joined(wrapped, any)
            }
            b"borrow" | b"borrow-mut" => {
                let inner = self.child(pattern, 1)?;
                let t = self.tys.element(&mut self.system, place.ty, 2)?;
                let mut sub = place.around(b"deref", b"", t);
                sub.mode = b"";
                self.test(inner, &sub, mark, any)
            }
            b"Some" => {
                let wrapped = self.join(mark, any)?;
                self.write(b"(some? ")?;
                self.write(place.get())?;
                self.write(b")")?;
                self.joined(wrapped, any)?;
                let inner = self.child(pattern, 1)?;
                let sub = self.payload(&place)?;
                self.test(inner, &sub, mark, any)
            }
            b"Ok" | b"Err" => {
                let wrapped = self.join(mark, any)?;
                self.write(b"(eq (tag ")?;
                self.write(place.get())?;
                self.write(if word == b"Ok" { b") :ok)" } else { b") :err)" })?;
                self.joined(wrapped, any)?;
                let inner = self.child(pattern, 1)?;
                let sub = self.result_value(&place, word)?;
                self.test(inner, &sub, mark, any)
            }
            _ => {
                let mut name = [0u8; NAME];
                name[..hl].copy_from_slice(word);
                let name = &name[..hl];
                let (case, fields) = self.case_of(name)?;
                if case {
                    let wrapped = self.join(mark, any)?;
                    self.write(b"(eq (tag ")?;
                    self.write(place.get())?;
                    self.write(b") ")?;
                    self.case_keyword(name)?;
                    self.write(b")")?;
                    self.joined(wrapped, any)?;
                }
                let prefix = if case {
                    match last_dot(name) {
                        Some(d) => &name[d + 1..],
                        None => name,
                    }
                } else {
                    b""
                };
                let mut each = self.next(n.first)?;
                let mut k = 0;
                while each != NO_NODE {
                    let e = self.node(each)?;
                    if e.kind == Kind::List && e.bracket == Bracket::Curly {
                        let mut at = e.first;
                        while at != NO_NODE {
                            let value = self.next(at)?;
                            let mut key = [0u8; NAME];
                            let kl = self.word(at, &mut key)?;
                            if key[0] != b':' {
                                let sub = self.member(&place, prefix, &key[..kl], fields)?;
                                self.test(value, &sub, mark, any)?;
                            }
                            at = self.next(value)?;
                        }
                    } else {
                        let mut key = [0u8; 8];
                        let mut w = TextBuf::new(&mut key);
                        put_decimal(&mut w, k);
                        let kl = w.len();
                        let sub = self.member(&place, prefix, &key[..kl], fields)?;
                        self.test(each, &sub, mark, any)?;
                        k += 1;
                    }
                    each = self.next(each)?;
                }
                Ok(())
            }
        }
    }

    pub fn try_(&mut self, index: u32) -> Result<Ty, Problem> {
        let e = self.child(index, 1)?;
        let mark = self.out.mark();
        let t = self.expression(e, UNKNOWN)?;
        let b = self.resolve(t)?;
        let mut name = [0u8; NAME];
        if self.tys.is(&mut self.system, b, b"lease") {
            let inner = self.tys.element(&mut self.system, b, 2)?;
            let inner = self.resolve(inner)?;
            if self.tys.is(&mut self.system, inner, b"option") {
                let mode = self.tys.element(&mut self.system, b, 1)?;
                let is_write = self.text(mode).get() == b"write";
                let elem = self.tys.element(&mut self.system, inner, 1)?;
                let nl = self.fresh(b"v", &mut name);
                let mut head = [0u8; NAME + 40];
                let mut w = TextBuf::new(&mut head);
                put(&mut w, b"(if-some [");
                put(&mut w, &name[..nl]);
                put(&mut w, if is_write {
                    b" (borrow-mut (deref "
                } else {
                    b" (borrow (deref "
                });
                let hl = w.len();
                self.out.insert(mark, &head[..hl])?;
                self.write(b"))] ")?;
                self.write(&name[..nl])?;
                self.write(b" (return (make ")?;
                self.write_type(self.result)?;
                self.write(b")))")?;
                return self.tys.wrap(
                    &mut self.system,
                    if is_write {
                        b"lease write"
                    } else {
                        b"lease read"
                    },
                    elem,
                    b"",
                );
            }
        }
        if self.tys.is(&mut self.system, b, b"option") {
            let nl = self.fresh(b"v", &mut name);
            let mut head = [0u8; NAME + 16];
            let mut w = TextBuf::new(&mut head);
            put(&mut w, b"(if-some [");
            put(&mut w, &name[..nl]);
            put(&mut w, b" ");
            let hl = w.len();
            self.out.insert(mark, &head[..hl])?;
            self.write(b"] ")?;
            self.write(&name[..nl])?;
            self.write(b" (return (make ")?;
            self.write_type(self.result)?;
            self.write(b")))")?;
            return self.tys.element(&mut self.system, b, 1);
        }
        if self.tys.is(&mut self.system, b, b"result") {
            if let Some(t) = self.converting_try(mark, b)? {
                return Ok(t);
            }
            self.out.insert(mark, b"(? ")?;
            self.write(b")")?;
            return self.tys.element(&mut self.system, b, 1);
        }
        self.out.insert(mark, b"(? ")?;
        self.write(b")")?;
        Ok(UNKNOWN)
    }

    pub fn while_(&mut self, index: u32) -> Result<Ty, Problem> {
        let c = self.child(index, 1)?;
        let body = self.next(c)?;
        let mut conjuncts = [NO_NODE; CONJUNCTS];
        let mut count = 0;
        self.conjuncts(c, &mut conjuncts, &mut count)?;
        if !self.has_let(&conjuncts[..count])? {
            self.write(b"(while ")?;
            self.inline += 1;
            self.expression(c, self.tys.bool_)?;
            self.inline -= 1;
            self.depth += 1;
            self.body(body, UNKNOWN)?;
            self.depth -= 1;
            self.write(b")")?;
            return Ok(self.tys.unit);
        }
        self.write(b"(loop")?;
        self.depth += 1;
        self.line()?;
        let scope = self.scope.enter();
        self.loop_body(&conjuncts[..count], body)?;
        self.scope.leave(scope);
        self.depth -= 1;
        self.write(b")")?;
        Ok(self.tys.unit)
    }
}

pub(super) fn suffixed(t: &mut Typing, index: u32) -> Result<bool, Problem> {
    let mut w = [0u8; NAME];
    let l = t.word(index, &mut w)?;
    Ok(!crate::typing::suffix(&w[..l]).is_empty())
}
