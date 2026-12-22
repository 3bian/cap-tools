// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::parser::MUT;
use crate::problem::Problem;
use crate::scope::Item;
use crate::ty::{TYPE, Ty, UNKNOWN, Writer};
use crate::typing::{NAME, Typing, last_dot};
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};

const PLACE: usize = 1024;
const CONJUNCTS: usize = 64;
const MOVED: usize = 4096;
const ARMS: usize = 1024;

#[derive(Clone, Copy)]
pub struct Place {
    pub bytes: [u8; PLACE],
    pub length: usize,
    pub ty: Ty,
    pub mode: &'static [u8],
}

impl Place {
    pub fn new(text: &[u8], ty: Ty) -> Place {
        let mut p = Place {
            bytes: [0; PLACE],
            length: 0,
            ty,
            mode: b"",
        };
        let n = if text.len() > PLACE {
            PLACE
        } else {
            text.len()
        };
        p.bytes[..n].copy_from_slice(&text[..n]);
        p.length = n;
        p
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    fn around(&self, word: &[u8], rest: &[u8], ty: Ty) -> Place {
        let mut out = [0u8; PLACE];
        let mut w = Writer::new(&mut out);
        w.put(b"(");
        w.put(word);
        w.put(b" ");
        w.put(self.get());
        if !rest.is_empty() {
            w.put(b" ");
            w.put(rest);
        }
        w.put(b")");
        let l = w.length;
        let mut p = Place::new(&out[..l], ty);
        p.mode = self.mode;
        p
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    Any,
    Test,
}

impl Typing {
    fn split_binding(&mut self, vector: u32, body: u32, want: Ty) -> Result<Option<Ty>, Problem> {
        let pattern = self.node(vector)?.first;
        if pattern == NO_NODE || self.split_names.0 > 0 {
            return Ok(None);
        }
        let value = self.next(pattern)?;
        let mut body = body;
        let mut h = [0u8; NAME];
        while body != NO_NODE && self.node(body)?.kind == Kind::List {
            let hl = self.head(body, &mut h)?;
            if &h[..hl] != b"loc" {
                break;
            }
            body = self.next(body)?;
        }
        if value == NO_NODE
            || self.next(value)? != NO_NODE
            || body == NO_NODE
            || self.next(body)? != NO_NODE
        {
            return Ok(None);
        }
        let p = self.node(pattern)?;
        if p.kind != Kind::List || p.bracket != Bracket::Square {
            return Ok(None);
        }
        let lo_node = p.first;
        let hi_node = self.next(lo_node)?;
        if hi_node == NO_NODE || self.next(hi_node)? != NO_NODE {
            return Ok(None);
        }
        let hl = self.head(value, &mut h)?;
        if &h[..hl] != b".split_at_mut" {
            return Ok(None);
        }
        let array = self.child(value, 1)?;
        let at = self.next(array)?;
        if at == NO_NODE || self.next(at)? != NO_NODE {
            return Ok(None);
        }
        let mut lo = [0u8; NAME];
        let ll = self.word(lo_node, &mut lo)?;
        let mut hi = [0u8; NAME];
        let hil = self.word(hi_node, &mut hi)?;
        if ll == 0 || hil == 0 || !self.split_uses(body, &lo[..ll], &hi[..hil], 0)? {
            return Ok(None);
        }
        self.split_lo = lo;
        self.split_hi = hi;
        self.split_names = (ll, hil);
        self.split_array = array;
        self.split_at = at;
        let t = self.expression(body, want);
        self.split_names = (0, 0);
        Ok(Some(t?))
    }

    pub fn binding(&mut self, index: u32, want: Ty) -> Result<Ty, Problem> {
        let vector = self.child(index, 1)?;
        let body = self.next(vector)?;
        let first_at = self.node(vector)?.first;
        let mutable = self.binding_name(first_at)?.1;
        if !mutable && let Some(t) = self.split_binding(vector, body, want)? {
            return Ok(t);
        }
        let mark = self.scope.enter();
        self.write(b"(let [")?;
        let mut at = first_at;
        let mut first = true;
        let base = self.mut_count;
        self.depth += 1;
        while at != NO_NODE {
            let value = self.next(at)?;
            if !first {
                self.write(b", ")?;
            }
            first = false;
            let (pattern, mutable) = self.binding_name(at)?;
            if mutable {
                self.write(MUT)?;
            }
            self.bind_pair(pattern, value, body, want)?;
            at = self.next(value)?;
        }
        self.depth -= 1;
        self.write(b"]")?;
        let mut moved = [0u8; MOVED];
        let ml = self.take_mutable(base, &mut moved)?;
        if ml > 2 {
            self.write(b" (let [")?;
            self.write(&moved[2..ml])?;
            self.write(b"]")?;
        }
        self.depth += 1;
        let t = self.body(body, want)?;
        self.depth -= 1;
        self.write(b")")?;
        if ml > 2 {
            self.write(b")")?;
        }
        self.scope.leave(mark);
        Ok(t)
    }

    fn bind_pair(&mut self, pattern: u32, value: u32, body: u32, want: Ty) -> Result<(), Problem> {
        let p = self.node(pattern)?;
        let mut name = [0u8; NAME];
        let mut nl = 0;
        if p.kind == Kind::Symbol {
            nl = self.word(pattern, &mut name)?;
            if self.node(value)?.kind == Kind::Symbol {
                let mut vn = [0u8; NAME];
                let vnl = self.word(value, &mut vn)?;
                if let Some(dot) = last_dot(&vn[..vnl]) {
                    let o = self.scope.item(&mut self.system, &vn[..dot])?;
                    if o.item == Item::Variant {
                        let fields = self.case_fields(o.ty, &vn[dot + 1..vnl])?;
                        if fields != UNKNOWN {
                            let fx = self.text(fields);
                            if fx.length > 2 {
                                let mut vk = [0u8; NAME + 4];
                                vk[..3].copy_from_slice(b"vc/");
                                vk[3..3 + nl].copy_from_slice(&name[..nl]);
                                let cty = self.tys.intern(&mut self.system, &vn[..vnl])?;
                                self.scope.define(
                                    &mut self.system,
                                    &vk[..3 + nl],
                                    Item::Value,
                                    cty,
                                    0,
                                )?;
                                self.write(&name[..nl])?;
                                self.write(b" unit")?;
                                let unit = self.tys.unit;
                                self.scope.bind(
                                    &mut self.system,
                                    &mut self.tys,
                                    &name[..nl],
                                    unit,
                                )?;
                                return Ok(());
                            }
                        }
                    }
                }
            }
        } else {
            nl += self.fresh(b"p", &mut name);
        }
        self.write(&name[..nl])?;
        self.write(b" ")?;
        let val_mark = self.out.mark();
        let mut t = self.typed(value, UNKNOWN, Some((&name[..nl], body, want)))?;
        if p.kind == Kind::List
            && p.bracket == Bracket::Square
            && t != UNKNOWN
            && self.tys.is(&mut self.system, t, b"tuple")
            && (self.has_default_i32(t) || self.partly_known(t))
        {
            let pre_scope = self.scope.enter();
            let mut pe = p.first;
            let mut pk = 1usize;
            while pe != NO_NODE {
                let pt = self.tys.element(&mut self.system, t, pk)?;
                if pt != UNKNOWN && pt != self.tys.i32_ && !self.partly_known(pt) {
                    let mut bn = self.binding_name(pe)?.0;
                    if self.node(bn)?.kind == Kind::List {
                        let mut ph = [0u8; NAME];
                        let phl = self.head(bn, &mut ph)?;
                        if &ph[..phl] == b"mut" {
                            bn = self.child(bn, 1)?;
                        }
                    }
                    if bn != NO_NODE && self.node(bn)?.kind == Kind::Symbol {
                        let mut en = [0u8; NAME];
                        let enl = self.word(bn, &mut en)?;
                        if enl > 0 && &en[..enl] != b"_" {
                            self.scope
                                .bind(&mut self.system, &mut self.tys, &en[..enl], pt)?;
                        }
                    }
                }
                pe = self.next(pe)?;
                pk += 1;
            }
            let mut refined = [0u8; TYPE];
            let mut w = Writer::new(&mut refined);
            w.put(b"(tuple");
            let mut pat_el = p.first;
            let mut k = 1usize;
            let mut improved = false;
            let mut ok = true;
            while pat_el != NO_NODE {
                let mut cur = self.tys.element(&mut self.system, t, k)?;
                let mut bind_node = pat_el;
                if self.node(pat_el)?.kind == Kind::List {
                    let mut ph = [0u8; NAME];
                    let phl = self.head(pat_el, &mut ph)?;
                    if &ph[..phl] == b"mut" {
                        bind_node = self.child(pat_el, 1)?;
                    }
                }
                if bind_node != NO_NODE
                    && self.node(bind_node)?.kind == Kind::Symbol
                    && (cur == UNKNOWN || cur == self.tys.i32_ || self.partly_known(cur))
                {
                    let mut en = [0u8; NAME];
                    let enl = self.word(bind_node, &mut en)?;
                    if enl > 0 && &en[..enl] != b"_" {
                        let inf = self.infer(&en[..enl], body, want)?;
                        if inf != UNKNOWN
                            && inf != self.integer
                            && !self.partly_known(inf)
                            && inf != cur
                        {
                            cur = inf;
                            improved = true;
                        }
                    }
                }
                if cur == UNKNOWN {
                    ok = false;
                    break;
                }
                w.put(b" ");
                let cx = self.text(cur);
                w.put(cx.get());
                pat_el = self.next(pat_el)?;
                k += 1;
            }
            w.put(b")");
            self.scope.leave(pre_scope);
            if ok && improved {
                let rl = w.length;
                let nt = self.tys.intern(&mut self.system, &refined[..rl])?;
                self.out.truncate(val_mark);
                t = self.typed(value, nt, None)?;
            }
        }
        if p.kind == Kind::Symbol {
            self.scope
                .bind(&mut self.system, &mut self.tys, &name[..nl], t)?;
            if nl > 0
                && nl + 2 <= NAME
                && name[0].is_ascii_uppercase()
                && let Some(num) = self.eval_const_int(value, 0)?
            {
                let mut digits = [0u8; 32];
                let mut dw = Writer::new(&mut digits);
                dw.number(num);
                let dl = dw.length;
                let v = self.tys.intern(&mut self.system, &digits[..dl])?;
                let mut key = [0u8; NAME];
                key[..2].copy_from_slice(b"v/");
                key[2..2 + nl].copy_from_slice(&name[..nl]);
                self.scope
                    .define(&mut self.system, &key[..2 + nl], Item::Value, v, 0)?;
            }
            return Ok(());
        }
        self.scope
            .bind(&mut self.system, &mut self.tys, &name[..nl], t)?;
        let place = Place::new(&name[..nl], t);
        self.bindings(pattern, &place)
    }

    pub fn typed(
        &mut self,
        value: u32,
        want: Ty,
        infer: Option<(&[u8], u32, Ty)>,
    ) -> Result<Ty, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(value, &mut h)?;
        if &h[..hl] == b"the" {
            return self.expression(value, want);
        }
        let mark = self.out.mark();
        let mut t = self.expression(value, want)?;
        if let Some((name, body, wanted)) = infer
            && wanted != UNKNOWN
            && (t == UNKNOWN || self.partly_known(t))
        {
            let target = if self.is_body_value(name, body)? {
                wanted
            } else {
                self.wrapped_value(name, body, wanted)?
            };
            if target != UNKNOWN
                && ((t != UNKNOWN && self.same_head(t, target))
                    || (t == UNKNOWN && self.made_as(mark, target)))
            {
                self.out.truncate(mark);
                t = self.expression(value, target)?;
            }
        }
        if let Some((name, body, _)) = infer
            && (t == UNKNOWN || self.partly_known(t) || self.has_default_i32(t))
        {
            let is_none = self.out.since(mark) == b"(make (option _))";
            let a = self.infer_value_type(name, body, t, is_none)?;
            if a != UNKNOWN && !self.partly_known(a) {
                let compat = if is_none {
                    self.tys.is(&mut self.system, a, b"option")
                } else if t == UNKNOWN {
                    true
                } else {
                    self.same_head(t, a)
                };
                if compat {
                    self.out.truncate(mark);
                    t = self.expression(value, a)?;
                }
            }
        }
        if t == self.integer {
            t = match infer {
                Some((name, body, wanted)) => self.infer(name, body, wanted)?,
                None => UNKNOWN,
            };
            if t == UNKNOWN {
                t = self.tys.i32_;
            }
        }
        if t == UNKNOWN || t == self.tys.never {
            return Ok(t);
        }
        let x = self.text(t);
        let mut q = [0u8; TYPE];
        let ql = self.qualified(x.get(), &mut q)?;
        let mut head = [0u8; TYPE + 8];
        head[..5].copy_from_slice(b"(the ");
        head[5..5 + ql].copy_from_slice(&q[..ql]);
        head[5 + ql] = b' ';
        self.out.insert(mark, &head[..6 + ql])?;
        self.write(b")")?;
        Ok(t)
    }

    fn merge_result(&mut self, a: Ty, b: Ty) -> Result<Ty, Problem> {
        if a == UNKNOWN
            || b == UNKNOWN
            || !self.tys.is(&mut self.system, a, b"result")
            || !self.tys.is(&mut self.system, b, b"result")
        {
            return Ok(UNKNOWN);
        }
        let a_ok = self.tys.element(&mut self.system, a, 1)?;
        let a_err = self.tys.element(&mut self.system, a, 2)?;
        let b_ok = self.tys.element(&mut self.system, b, 1)?;
        let b_err = self.tys.element(&mut self.system, b, 2)?;
        let ok = if a_ok != UNKNOWN && !self.partly_known(a_ok) {
            a_ok
        } else {
            b_ok
        };
        let err = if a_err != UNKNOWN && !self.partly_known(a_err) {
            a_err
        } else {
            b_err
        };
        if ok == UNKNOWN || err == UNKNOWN || self.partly_known(ok) || self.partly_known(err) {
            return Ok(UNKNOWN);
        }
        let ox = self.text(ok);
        let ex = self.text(err);
        let mut out = [0u8; TYPE];
        let mut w = Writer::new(&mut out);
        w.put(b"(result ");
        w.put(ox.get());
        w.put(b" ");
        w.put(ex.get());
        w.put(b")");
        let ol = w.length;
        self.tys.intern(&mut self.system, &out[..ol])
    }

    fn merge_tuple(&mut self, a: Ty, b: Ty) -> Result<Ty, Problem> {
        if a == UNKNOWN
            || b == UNKNOWN
            || !self.tys.is(&mut self.system, a, b"tuple")
            || !self.tys.is(&mut self.system, b, b"tuple")
        {
            return Ok(UNKNOWN);
        }
        let ax = self.text(a);
        let bx = self.text(b);
        let ac = crate::ty::count(ax.get());
        let bc = crate::ty::count(bx.get());
        if ac != bc || ac < 2 {
            return Ok(UNKNOWN);
        }
        let mut out = [0u8; TYPE];
        let mut w = Writer::new(&mut out);
        w.put(b"(tuple");
        let mut changed = false;
        let mut k = 1usize;
        while k < ac {
            let ae = self.tys.element(&mut self.system, a, k)?;
            let be = self.tys.element(&mut self.system, b, k)?;
            let a_weak = ae == UNKNOWN || ae == self.tys.i32_ || self.partly_known(ae);
            let b_weak = be == UNKNOWN || be == self.tys.i32_ || self.partly_known(be);
            let chosen = if a_weak && !b_weak {
                changed = true;
                be
            } else {
                ae
            };
            if chosen == UNKNOWN {
                return Ok(UNKNOWN);
            }
            w.put(b" ");
            let cx = self.text(chosen);
            w.put(cx.get());
            k += 1;
        }
        w.put(b")");
        if !changed {
            return Ok(UNKNOWN);
        }
        let ol = w.length;
        self.tys.intern(&mut self.system, &out[..ol])
    }

    fn has_default_i32(&mut self, t: Ty) -> bool {
        if t == UNKNOWN || t == self.tys.i32_ || t == self.integer {
            return false;
        }
        let x = self.text(t);
        let b = x.get();
        if !b.starts_with(b"(tuple ")
            && !b.starts_with(b"(array ")
            && !b.starts_with(b"(option ")
            && !b.starts_with(b"(result ")
        {
            return false;
        }
        let mut i = 0;
        while i + 3 <= b.len() {
            if &b[i..i + 3] == b"i32" && (i == 0 || b" (".contains(&b[i - 1])) {
                let end = i + 3 == b.len() || b" )".contains(&b[i + 3]);
                if end {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    fn infer_value_type(
        &mut self,
        name: &[u8],
        body: u32,
        init: Ty,
        is_none: bool,
    ) -> Result<Ty, Problem> {
        let mut at = body;
        while at != NO_NODE {
            let t = self.infer_value_in(name, at, 0, body, init, is_none)?;
            if t != UNKNOWN {
                return Ok(t);
            }
            at = self.next(at)?;
        }
        Ok(UNKNOWN)
    }

    fn infer_value_in(
        &mut self,
        name: &[u8],
        index: u32,
        depth: u32,
        root: u32,
        init: Ty,
        is_none: bool,
    ) -> Result<Ty, Problem> {
        if depth > 64 || self.node(index)?.kind != Kind::List {
            return Ok(UNKNOWN);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let word = &h[..hl];
        if word == b"set!" {
            let target = self.child(index, 1)?;
            let val = if target == NO_NODE {
                NO_NODE
            } else {
                self.next(target)?
            };
            if target != NO_NODE && val != NO_NODE {
                if self.is(target, name)? {
                    let mut vt = self.type_only(val, UNKNOWN).unwrap_or(UNKNOWN);
                    if (vt == UNKNOWN || self.partly_known(vt))
                        && self.node(val)?.kind == Kind::List
                    {
                        let mut vh = [0u8; NAME];
                        let vhl = self.head(val, &mut vh)?;
                        if &vh[..vhl] == b"Some" {
                            let arg = self.child(val, 1)?;
                            if arg != NO_NODE && self.node(arg)?.kind == Kind::Symbol {
                                let mut an = [0u8; NAME];
                                let al = self.word(arg, &mut an)?;
                                if al >= 2 {
                                    let bv = self.bound_value(arg, root, 0)?;
                                    if bv != NO_NODE {
                                        let inner = self.type_only(bv, UNKNOWN).unwrap_or(UNKNOWN);
                                        if inner != UNKNOWN
                                            && inner != self.integer
                                            && !self.partly_known(inner)
                                        {
                                            vt = self.tys.wrap(
                                                &mut self.system,
                                                b"option",
                                                inner,
                                                b"",
                                            )?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    if vt != UNKNOWN
                        && vt != self.integer
                        && !self.partly_known(vt)
                        && (!is_none || self.tys.is(&mut self.system, vt, b"option"))
                    {
                        return Ok(vt);
                    }
                    if init != UNKNOWN
                        && vt != UNKNOWN
                        && self.tys.is(&mut self.system, init, b"result")
                        && self.tys.is(&mut self.system, vt, b"result")
                    {
                        let a_ok = self.tys.element(&mut self.system, init, 1)?;
                        let a_err = self.tys.element(&mut self.system, init, 2)?;
                        let b_ok = self.tys.element(&mut self.system, vt, 1)?;
                        let b_err = self.tys.element(&mut self.system, vt, 2)?;
                        let ok = if a_ok != UNKNOWN && !self.partly_known(a_ok) {
                            a_ok
                        } else {
                            b_ok
                        };
                        let err = if a_err != UNKNOWN && !self.partly_known(a_err) {
                            a_err
                        } else {
                            b_err
                        };
                        if ok != UNKNOWN
                            && err != UNKNOWN
                            && !self.partly_known(ok)
                            && !self.partly_known(err)
                        {
                            let ox = self.text(ok);
                            let ex = self.text(err);
                            let mut out = [0u8; TYPE];
                            let mut w = Writer::new(&mut out);
                            w.put(b"(result ");
                            w.put(ox.get());
                            w.put(b" ");
                            w.put(ex.get());
                            w.put(b")");
                            let ol = w.length;
                            return self.tys.intern(&mut self.system, &out[..ol]);
                        }
                    }
                } else if init != UNKNOWN
                    && self.tys.is(&mut self.system, init, b"array")
                    && self.node(target)?.kind == Kind::List
                {
                    let mut th = [0u8; NAME];
                    let thl = self.head(target, &mut th)?;
                    if &th[..thl] == b"index" {
                        let arr = self.child(target, 1)?;
                        if arr != NO_NODE && self.is(arr, name)? {
                            let vt = self.type_only(val, UNKNOWN).unwrap_or(UNKNOWN);
                            if vt != UNKNOWN && vt != self.integer && !self.partly_known(vt) {
                                let len_ty = self.tys.element(&mut self.system, init, 2)?;
                                if len_ty != UNKNOWN {
                                    let vx = self.text(vt);
                                    let lx = self.text(len_ty);
                                    let mut out = [0u8; TYPE];
                                    let mut w = Writer::new(&mut out);
                                    w.put(b"(array ");
                                    w.put(vx.get());
                                    w.put(b" ");
                                    w.put(lx.get());
                                    w.put(b")");
                                    let ol = w.length;
                                    return self.tys.intern(&mut self.system, &out[..ol]);
                                }
                            }
                        }
                    }
                }
            }
        }
        let mut at = self.child(index, 1)?;
        let mut k = 0;
        while at != NO_NODE {
            let mut matched = false;
            let mut borrowed = false;
            if word == b"return" && k == 0 && self.result != UNKNOWN {
                let found = self.infer_in_expected(at, name, self.result, 0)?;
                if found != UNKNOWN {
                    return Ok(found);
                }
            }
            if word == b"set!" && k == 1 {
                let target = self.child(index, 1)?;
                if target != NO_NODE {
                    let tt = self.type_only(target, UNKNOWN).unwrap_or(UNKNOWN);
                    if tt != UNKNOWN && tt != self.integer {
                        let found = self.infer_in_expected(at, name, tt, 0)?;
                        if found != UNKNOWN {
                            return Ok(found);
                        }
                    }
                }
            }
            if self.is(at, name)? {
                matched = true;
            } else if self.node(at)?.kind == Kind::List {
                let mut ah = [0u8; NAME];
                let ahl = self.head(at, &mut ah)?;
                if &ah[..ahl] == b"borrow" || &ah[..ahl] == b"borrow-mut" {
                    let inner = self.child(at, 1)?;
                    if inner != NO_NODE && self.is(inner, name)? {
                        matched = true;
                        borrowed = true;
                    }
                }
            }
            if matched {
                let pt = self.call_param_type(index, word, k)?;
                if pt != UNKNOWN {
                    let cand = if borrowed && self.tys.is(&mut self.system, pt, b"lease") {
                        self.tys.element(&mut self.system, pt, 2)?
                    } else if borrowed
                        && (self.tys.is(&mut self.system, pt, b"slice")
                            || self.tys.is(&mut self.system, pt, b"slice-mut"))
                        && init != UNKNOWN
                        && self.tys.is(&mut self.system, init, b"array")
                    {
                        let et = self.tys.element(&mut self.system, pt, 1)?;
                        let lt = self.tys.element(&mut self.system, init, 2)?;
                        if et != UNKNOWN && lt != UNKNOWN && !self.partly_known(et) {
                            let ex = self.text(et);
                            let lx = self.text(lt);
                            let mut out = [0u8; TYPE];
                            let mut w = Writer::new(&mut out);
                            w.put(b"(array ");
                            w.put(ex.get());
                            w.put(b" ");
                            w.put(lx.get());
                            w.put(b")");
                            let ol = w.length;
                            self.tys.intern(&mut self.system, &out[..ol])?
                        } else {
                            UNKNOWN
                        }
                    } else if !borrowed {
                        pt
                    } else {
                        UNKNOWN
                    };
                    if cand != UNKNOWN
                        && cand != self.integer
                        && !self.partly_known(cand)
                        && (!is_none || self.tys.is(&mut self.system, cand, b"option"))
                    {
                        return Ok(cand);
                    }
                }
            }
            at = self.next(at)?;
            k += 1;
        }
        if init != UNKNOWN
            && self.tys.is(&mut self.system, init, b"array")
            && (word == b"and"
                || word == b"or"
                || word == b"xor"
                || word == b"eq"
                || word == b"ne"
                || word == b"lt"
                || word == b"le"
                || word == b"gt"
                || word == b"ge"
                || word == b"add.trap"
                || word == b"sub.trap"
                || word == b"mul.trap")
        {
            let elem_ty = self.tys.element(&mut self.system, init, 1)?;
            if elem_ty != UNKNOWN && self.tys.is(&mut self.system, elem_ty, b"tuple") {
                let a0 = self.child(index, 1)?;
                let a1 = if a0 == NO_NODE {
                    NO_NODE
                } else {
                    self.next(a0)?
                };
                let mut fidx: usize = 0;
                let mut found_f = false;
                let mut other = NO_NODE;
                let mut side = 0;
                while side < 2 && !found_f {
                    let cand = if side == 0 { a0 } else { a1 };
                    let peer = if side == 0 { a1 } else { a0 };
                    if cand != NO_NODE && self.node(cand)?.kind == Kind::List {
                        let mut ch = [0u8; NAME];
                        let chl = self.head(cand, &mut ch)?;
                        if &ch[..chl] == b"field" {
                            let recv = self.child(cand, 1)?;
                            let fld = if recv == NO_NODE {
                                NO_NODE
                            } else {
                                self.next(recv)?
                            };
                            if recv != NO_NODE
                                && fld != NO_NODE
                                && self.node(recv)?.kind == Kind::List
                            {
                                let mut rh = [0u8; NAME];
                                let rhl = self.head(recv, &mut rh)?;
                                if &rh[..rhl] == b"index" {
                                    let arr = self.child(recv, 1)?;
                                    if arr != NO_NODE && self.is(arr, name)? {
                                        let mut fw = [0u8; NAME];
                                        let fwl = self.word(fld, &mut fw)?;
                                        if fwl == 1 && fw[0].is_ascii_digit() {
                                            fidx = (fw[0] - b'0') as usize;
                                            found_f = true;
                                            other = peer;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    side += 1;
                }
                if found_f && other != NO_NODE {
                    let ot = self.type_only(other, UNKNOWN).unwrap_or(UNKNOWN);
                    if ot != UNKNOWN && ot != self.integer && self.is_integer(ot) {
                        let ex = self.text(elem_ty);
                        let ec = crate::ty::count(ex.get());
                        let len_ty = self.tys.element(&mut self.system, init, 2)?;
                        if len_ty != UNKNOWN && fidx + 1 < ec {
                            let mut out = [0u8; TYPE];
                            let mut w = Writer::new(&mut out);
                            w.put(b"(array (tuple");
                            let mut ei = 1usize;
                            while ei < ec {
                                w.put(b" ");
                                let t_i = if ei == fidx + 1 {
                                    ot
                                } else {
                                    self.tys.element(&mut self.system, elem_ty, ei)?
                                };
                                let tx = self.text(t_i);
                                w.put(tx.get());
                                ei += 1;
                            }
                            w.put(b") ");
                            let lx = self.text(len_ty);
                            w.put(lx.get());
                            w.put(b")");
                            let ol = w.length;
                            return self.tys.intern(&mut self.system, &out[..ol]);
                        }
                    }
                }
            }
        }
        if word == b"let" {
            let vector = self.child(index, 1)?;
            let let_body = if vector == NO_NODE {
                NO_NODE
            } else {
                self.next(vector)?
            };
            if vector != NO_NODE {
                let scope = self.scope.enter();
                let mut shadowed = false;
                let mut p = self.node(vector)?.first;
                while p != NO_NODE {
                    let val = self.next(p)?;
                    if val == NO_NODE {
                        break;
                    }
                    let t = self.infer_value_in(name, val, depth + 1, root, init, is_none)?;
                    if t != UNKNOWN {
                        self.scope.leave(scope);
                        return Ok(t);
                    }
                    let (pat, _) = self.binding_name(p)?;
                    let mut vt = self.type_only(val, UNKNOWN).unwrap_or(UNKNOWN);
                    if vt == self.integer
                        && depth < 16
                        && self.node(pat)?.kind == Kind::Symbol
                        && let_body != NO_NODE
                    {
                        let mut vn = [0u8; NAME];
                        let vnl = self.word(pat, &mut vn)?;
                        if vnl > 0 && &vn[..vnl] != name {
                            let inf = self.infer(&vn[..vnl], let_body, UNKNOWN)?;
                            if inf != UNKNOWN && inf != self.integer {
                                vt = inf;
                            }
                        }
                    }
                    if self.bind_pattern_types(pat, vt, name, 0)? {
                        shadowed = true;
                        break;
                    }
                    p = self.next(val)?;
                }
                if !shadowed {
                    let mut b = let_body;
                    while b != NO_NODE {
                        let t = self.infer_value_in(name, b, depth + 1, root, init, is_none)?;
                        if t != UNKNOWN {
                            self.scope.leave(scope);
                            return Ok(t);
                        }
                        b = self.next(b)?;
                    }
                }
                self.scope.leave(scope);
                return Ok(UNKNOWN);
            }
        }
        if word == b"if" || word == b"while" {
            let cond = self.child(index, 1)?;
            let then = if cond == NO_NODE {
                NO_NODE
            } else {
                self.next(cond)?
            };
            let mut conjuncts = [NO_NODE; CONJUNCTS];
            let mut count = 0;
            if cond != NO_NODE {
                self.conjuncts(cond, &mut conjuncts, &mut count)?;
            }
            if self.has_let(&conjuncts[..count])? {
                let scope = self.scope.enter();
                let mut shadowed = false;
                let mut ci = 0;
                while ci < count {
                    let cnode = conjuncts[ci];
                    if self.is_let(cnode)? {
                        let pat = self.child(cnode, 1)?;
                        let e = if pat == NO_NODE {
                            NO_NODE
                        } else {
                            self.next(pat)?
                        };
                        if e != NO_NODE {
                            if self.is(e, name)?
                                && (is_none
                                    || (init != UNKNOWN
                                        && self.tys.is(&mut self.system, init, b"option")))
                                && self.node(pat)?.kind == Kind::List
                            {
                                let mut ph = [0u8; NAME];
                                let phl = self.head(pat, &mut ph)?;
                                if &ph[..phl] == b"Some" && then != NO_NODE {
                                    let inner = self.child(pat, 1)?;
                                    let (inner, _) = self.binding_name(inner)?;
                                    if inner != NO_NODE && self.node(inner)?.kind == Kind::Symbol {
                                        let mut pn = [0u8; NAME];
                                        let pnl = self.word(inner, &mut pn)?;
                                        if pnl > 0 && &pn[..pnl] != b"_" {
                                            let pt = self.infer(&pn[..pnl], then, UNKNOWN)?;
                                            if pt != UNKNOWN
                                                && pt != self.integer
                                                && pt != self.tys.i32_
                                                && !self.partly_known(pt)
                                            {
                                                let opt = self.tys.wrap(
                                                    &mut self.system,
                                                    b"option",
                                                    pt,
                                                    b"",
                                                )?;
                                                self.scope.leave(scope);
                                                return Ok(opt);
                                            }
                                        }
                                    }
                                }
                            }
                            let t = self.infer_value_in(name, e, depth + 1, root, init, is_none)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                            let et = self.type_only(e, UNKNOWN).unwrap_or(UNKNOWN);
                            if self.bind_pattern_types(pat, et, name, 0)? {
                                shadowed = true;
                                break;
                            }
                        }
                    } else {
                        let t = self.infer_value_in(name, cnode, depth + 1, root, init, is_none)?;
                        if t != UNKNOWN {
                            self.scope.leave(scope);
                            return Ok(t);
                        }
                    }
                    ci += 1;
                }
                if !shadowed && then != NO_NODE {
                    if word == b"while" {
                        let mut b = then;
                        while b != NO_NODE {
                            let t = self.infer_value_in(name, b, depth + 1, root, init, is_none)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                            b = self.next(b)?;
                        }
                    } else {
                        let t = self.infer_value_in(name, then, depth + 1, root, init, is_none)?;
                        if t != UNKNOWN {
                            self.scope.leave(scope);
                            return Ok(t);
                        }
                    }
                }
                self.scope.leave(scope);
                if word == b"if" && then != NO_NODE {
                    let otherwise = self.next(then)?;
                    if otherwise != NO_NODE {
                        let t =
                            self.infer_value_in(name, otherwise, depth + 1, root, init, is_none)?;
                        if t != UNKNOWN {
                            return Ok(t);
                        }
                    }
                }
                return Ok(UNKNOWN);
            }
        }
        if word == b"match" {
            let scrut = self.child(index, 1)?;
            if scrut != NO_NODE {
                let t = self.infer_value_in(name, scrut, depth + 1, root, init, is_none)?;
                if t != UNKNOWN {
                    return Ok(t);
                }
                let et = self.type_only(scrut, UNKNOWN).unwrap_or(UNKNOWN);
                let mut arm = self.next(scrut)?;
                while arm != NO_NODE {
                    let pat = self.child(arm, 0)?;
                    let mut body = if pat == NO_NODE {
                        NO_NODE
                    } else {
                        self.next(pat)?
                    };
                    let mut guard = NO_NODE;
                    if body != NO_NODE && self.is(body, b":if")? {
                        guard = self.next(body)?;
                        body = if guard == NO_NODE {
                            NO_NODE
                        } else {
                            self.next(guard)?
                        };
                    }
                    let scope = self.scope.enter();
                    let shadowed = if pat != NO_NODE {
                        self.bind_pattern_types(pat, et, name, 0)?
                    } else {
                        false
                    };
                    if !shadowed {
                        if guard != NO_NODE {
                            let t =
                                self.infer_value_in(name, guard, depth + 1, root, init, is_none)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                        }
                        if body != NO_NODE {
                            let t =
                                self.infer_value_in(name, body, depth + 1, root, init, is_none)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                        }
                    }
                    self.scope.leave(scope);
                    arm = self.next(arm)?;
                }
                return Ok(UNKNOWN);
            }
        }
        let mut c = self.node(index)?.first;
        while c != NO_NODE {
            let t = self.infer_value_in(name, c, depth + 1, root, init, is_none)?;
            if t != UNKNOWN {
                return Ok(t);
            }
            c = self.next(c)?;
        }
        Ok(UNKNOWN)
    }

    fn bind_pattern_types(
        &mut self,
        pat: u32,
        ty: Ty,
        target: &[u8],
        depth: u32,
    ) -> Result<bool, Problem> {
        if pat == NO_NODE || depth > 32 {
            return Ok(false);
        }
        let (pat, _) = self.binding_name(pat)?;
        let n = self.node(pat)?;
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME];
            let wl = self.word(pat, &mut w)?;
            if wl == 0 || &w[..wl] == b"_" || &w[..wl] == b".." || self.names_value(&w[..wl])? {
                return Ok(false);
            }
            if &w[..wl] == target {
                return Ok(true);
            }
            if ty != UNKNOWN && ty != self.integer {
                self.scope
                    .bind(&mut self.system, &mut self.tys, &w[..wl], ty)?;
            }
            return Ok(false);
        }
        if n.kind != Kind::List {
            return Ok(false);
        }
        if n.bracket == Bracket::Square {
            let r = if ty != UNKNOWN {
                self.resolve(ty)?
            } else {
                UNKNOWN
            };
            let is_tuple = r != UNKNOWN && self.tys.is(&mut self.system, r, b"tuple");
            let mut el = n.first;
            let mut k = 1usize;
            while el != NO_NODE {
                let et = if is_tuple {
                    self.tys.element(&mut self.system, r, k)?
                } else {
                    UNKNOWN
                };
                if self.bind_pattern_types(el, et, target, depth + 1)? {
                    return Ok(true);
                }
                el = self.next(el)?;
                k += 1;
            }
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(pat, &mut h)?;
        let head = &h[..hl];
        if head == b"mut" || head == b"ref" || head == b"ref-mut" {
            let inner = self.child(pat, 1)?;
            let inner_ty = if head == b"ref" && ty != UNKNOWN {
                self.tys.wrap(&mut self.system, b"lease read", ty, b"")?
            } else if head == b"ref-mut" && ty != UNKNOWN {
                self.tys.wrap(&mut self.system, b"lease write", ty, b"")?
            } else {
                ty
            };
            return self.bind_pattern_types(inner, inner_ty, target, depth + 1);
        }
        if head == b"or" {
            let first = self.child(pat, 1)?;
            return self.bind_pattern_types(first, ty, target, depth + 1);
        }
        let mut mode: &[u8] = b"";
        let mut base = if ty != UNKNOWN {
            self.resolve(ty)?
        } else {
            UNKNOWN
        };
        if base != UNKNOWN && self.tys.is(&mut self.system, base, b"lease") {
            let bx = self.text(base);
            if let Some((a, b)) = crate::ty::element(bx.get(), 1) {
                mode = if &bx.get()[a..b] == b"write" {
                    b"write"
                } else {
                    b"read"
                };
            }
            let inner = self.tys.element(&mut self.system, base, 2)?;
            if inner != UNKNOWN {
                base = self.resolve(inner)?;
            }
        }
        if head == b"Some" || head == b"Ok" || head == b"Err" {
            let inner_pat = self.child(pat, 1)?;
            let mut inner_ty = UNKNOWN;
            if base != UNKNOWN {
                if (head == b"Some" && self.tys.is(&mut self.system, base, b"option"))
                    || (head == b"Ok" && self.tys.is(&mut self.system, base, b"result"))
                {
                    inner_ty = self.tys.element(&mut self.system, base, 1)?;
                } else if head == b"Err" && self.tys.is(&mut self.system, base, b"result") {
                    inner_ty = self.tys.element(&mut self.system, base, 2)?;
                }
            }
            if !mode.is_empty() && inner_ty != UNKNOWN {
                let wrap_head = if mode == b"write" {
                    b"lease write" as &[u8]
                } else {
                    b"lease read"
                };
                inner_ty = self.tys.wrap(&mut self.system, wrap_head, inner_ty, b"")?;
            }
            return self.bind_pattern_types(inner_pat, inner_ty, target, depth + 1);
        }
        if base != UNKNOWN {
            let bh = self.head_of(base);
            let e = self.scope.item(&mut self.system, bh.get())?;
            if e.item == Item::Variant {
                let case_name = match last_dot(head) {
                    Some(dot) => &head[dot + 1..],
                    None => head,
                };
                let fields = self.case_fields(e.ty, case_name)?;
                if fields != UNKNOWN {
                    let mut p = self.child(pat, 1)?;
                    let mut k = 0usize;
                    while p != NO_NODE {
                        let pn = self.node(p)?;
                        if pn.kind == Kind::List && pn.bracket == Bracket::Curly {
                            let mut kv = pn.first;
                            while kv != NO_NODE {
                                let pv = self.next(kv)?;
                                if pv == NO_NODE {
                                    break;
                                }
                                let mut kw = [0u8; NAME];
                                let kl = self.word(kv, &mut kw)?;
                                let fname = if kl > 0 && kw[0] == b':' {
                                    &kw[1..kl]
                                } else {
                                    &kw[..kl]
                                };
                                let mut fty = self.field_type(fields, fname)?;
                                if !mode.is_empty() && fty != UNKNOWN {
                                    let wrap_head = if mode == b"write" {
                                        b"lease write" as &[u8]
                                    } else {
                                        b"lease read"
                                    };
                                    fty = self.tys.wrap(&mut self.system, wrap_head, fty, b"")?;
                                }
                                if self.bind_pattern_types(pv, fty, target, depth + 1)? {
                                    return Ok(true);
                                }
                                kv = self.next(pv)?;
                            }
                            break;
                        }
                        let mut kbuf = [0u8; 16];
                        let mut kw = Writer::new(&mut kbuf);
                        kw.number(k as u64);
                        let kl = kw.length;
                        let mut fty = self.field_type(fields, &kbuf[..kl])?;
                        if !mode.is_empty() && fty != UNKNOWN {
                            let wrap_head = if mode == b"write" {
                                b"lease write" as &[u8]
                            } else {
                                b"lease read"
                            };
                            fty = self.tys.wrap(&mut self.system, wrap_head, fty, b"")?;
                        }
                        if self.bind_pattern_types(p, fty, target, depth + 1)? {
                            return Ok(true);
                        }
                        p = self.next(p)?;
                        k += 1;
                    }
                    return Ok(false);
                }
            }
        }
        Ok(false)
    }

    fn partly_known(&mut self, t: Ty) -> bool {
        let x = self.text(t);
        let b = x.get();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'_' && (i == 0 || b" (".contains(&b[i - 1])) {
                let end = i + 1 == b.len() || b" )".contains(&b[i + 1]);
                if end {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    fn made_as(&mut self, mark: u64, b: Ty) -> bool {
        let y = self.head_of(b);
        let h = y.get();
        let t = self.out.since(mark);
        !h.is_empty()
            && t.len() > 7 + h.len()
            && t.starts_with(b"(make (")
            && t[7..].starts_with(h)
            && t[7 + h.len()] == b' '
    }

    fn same_head(&mut self, a: Ty, b: Ty) -> bool {
        let x = self.head_of(a);
        let y = self.head_of(b);
        x.length > 0 && x.get() == y.get()
    }

    fn is_body_value(&mut self, name: &[u8], body: u32) -> Result<bool, Problem> {
        let mut last = body;
        while last != NO_NODE {
            let n = self.next(last)?;
            if n == NO_NODE {
                break;
            }
            last = n;
        }
        let mut nesting = 0;
        while last != NO_NODE && nesting < 64 && self.node(last)?.kind == Kind::List {
            let mut h = [0u8; NAME];
            let hl = self.head(last, &mut h)?;
            if &h[..hl] != b"let" && &h[..hl] != b"begin" {
                break;
            }
            let mut inner = self.child(last, 1)?;
            while inner != NO_NODE {
                let n = self.next(inner)?;
                if n == NO_NODE {
                    break;
                }
                inner = n;
            }
            last = inner;
            nesting += 1;
        }
        if last != NO_NODE && self.is(last, name)? {
            return Ok(true);
        }
        let mut at = body;
        while at != NO_NODE {
            if self.returns(name, at, 0)? {
                return Ok(true);
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    fn wrapped_value(&mut self, name: &[u8], body: u32, wanted: Ty) -> Result<Ty, Problem> {
        let mut last = body;
        while last != NO_NODE {
            let n = self.next(last)?;
            if n == NO_NODE {
                break;
            }
            last = n;
        }
        let mut nesting = 0;
        while last != NO_NODE && nesting < 64 && self.node(last)?.kind == Kind::List {
            let mut h = [0u8; NAME];
            let hl = self.head(last, &mut h)?;
            if &h[..hl] != b"let" && &h[..hl] != b"begin" {
                break;
            }
            let mut inner = self.child(last, 1)?;
            while inner != NO_NODE {
                let n = self.next(inner)?;
                if n == NO_NODE {
                    break;
                }
                inner = n;
            }
            last = inner;
            nesting += 1;
        }
        if last == NO_NODE || self.node(last)?.kind != Kind::List {
            return Ok(UNKNOWN);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(last, &mut h)?;
        let case = &h[..hl];
        let outer = if case == b"Ok" {
            b"result" as &[u8]
        } else if case == b"Some" {
            b"option"
        } else {
            return Ok(UNKNOWN);
        };
        let v = self.child(last, 1)?;
        if v == NO_NODE || self.next(v)? != NO_NODE || !self.is(v, name)? {
            return Ok(UNKNOWN);
        }
        if !self.tys.is(&mut self.system, wanted, outer) {
            return Ok(UNKNOWN);
        }
        self.tys.element(&mut self.system, wanted, 1)
    }

    fn returns(&mut self, name: &[u8], at: u32, depth: u32) -> Result<bool, Problem> {
        if depth > 64 || self.node(at)?.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(at, &mut h)?;
        if &h[..hl] == b"return" {
            let v = self.child(at, 1)?;
            if v != NO_NODE && self.is(v, name)? {
                return Ok(true);
            }
        }
        let mut c = self.node(at)?.first;
        while c != NO_NODE {
            if self.returns(name, c, depth + 1)? {
                return Ok(true);
            }
            c = self.next(c)?;
        }
        Ok(false)
    }

    fn infer(&mut self, name: &[u8], body: u32, want: Ty) -> Result<Ty, Problem> {
        let mut last = body;
        while last != NO_NODE {
            let n = self.next(last)?;
            if n == NO_NODE {
                break;
            }
            last = n;
        }
        let mut nesting = 0;
        while last != NO_NODE && nesting < 64 && self.node(last)?.kind == Kind::List {
            let mut h = [0u8; NAME];
            let hl = self.head(last, &mut h)?;
            if &h[..hl] != b"let" && &h[..hl] != b"begin" {
                break;
            }
            let mut inner = self.child(last, 1)?;
            while inner != NO_NODE {
                let n = self.next(inner)?;
                if n == NO_NODE {
                    break;
                }
                inner = n;
            }
            last = inner;
            nesting += 1;
        }
        if last != NO_NODE && want != UNKNOWN {
            let exp = self.infer_in_expected(last, name, want, 0)?;
            if exp != UNKNOWN {
                return Ok(exp);
            }
            let wrapped = self.wrapped_value(name, body, want)?;
            if wrapped != UNKNOWN && self.is_integer(wrapped) {
                return Ok(wrapped);
            }
        }
        let mut at = body;
        while at != NO_NODE {
            let t = self.infer_in(name, at, 0, body)?;
            if t != UNKNOWN {
                return Ok(t);
            }
            at = self.next(at)?;
        }
        Ok(UNKNOWN)
    }

    fn infer_in_expected(
        &mut self,
        node: u32,
        name: &[u8],
        expected: Ty,
        depth: u32,
    ) -> Result<Ty, Problem> {
        if node == NO_NODE || expected == UNKNOWN || depth > 32 {
            return Ok(UNKNOWN);
        }
        let r = self.resolve(expected)?;
        if self.is_integer(r) && (self.is(node, name)? || self.in_arithmetic(node, name, 0)?) {
            return Ok(r);
        }
        if self.node(node)?.kind != Kind::List {
            return Ok(UNKNOWN);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(node, &mut h)?;
        let word = &h[..hl];
        if word == b"Ok" && self.tys.is(&mut self.system, r, b"result") {
            let inner = self.child(node, 1)?;
            let et = self.tys.element(&mut self.system, r, 1)?;
            return self.infer_in_expected(inner, name, et, depth + 1);
        }
        if word == b"Err" && self.tys.is(&mut self.system, r, b"result") {
            let inner = self.child(node, 1)?;
            let et = self.tys.element(&mut self.system, r, 2)?;
            return self.infer_in_expected(inner, name, et, depth + 1);
        }
        if word == b"Some" && self.tys.is(&mut self.system, r, b"option") {
            let inner = self.child(node, 1)?;
            let et = self.tys.element(&mut self.system, r, 1)?;
            return self.infer_in_expected(inner, name, et, depth + 1);
        }
        if word == b"make" && self.tys.is(&mut self.system, r, b"tuple") {
            let mut el = self.child(node, 2)?;
            let mut k = 1usize;
            while el != NO_NODE {
                let et = self.tys.element(&mut self.system, r, k)?;
                let found = self.infer_in_expected(el, name, et, depth + 1)?;
                if found != UNKNOWN {
                    return Ok(found);
                }
                el = self.next(el)?;
                k += 1;
            }
            return Ok(UNKNOWN);
        }
        if word == b"let" || word == b"begin" {
            let mut inner = self.child(node, 1)?;
            while inner != NO_NODE {
                let n = self.next(inner)?;
                if n == NO_NODE {
                    return self.infer_in_expected(inner, name, r, depth + 1);
                }
                inner = n;
            }
        } else if word == b"if" {
            let then = self.child(node, 2)?;
            if then != NO_NODE {
                let found = self.infer_in_expected(then, name, r, depth + 1)?;
                if found != UNKNOWN {
                    return Ok(found);
                }
                let otherwise = self.next(then)?;
                if otherwise != NO_NODE {
                    return self.infer_in_expected(otherwise, name, r, depth + 1);
                }
            }
        } else if word == b"match" {
            let scrut = self.child(node, 1)?;
            let mut arm = if scrut == NO_NODE {
                NO_NODE
            } else {
                self.next(scrut)?
            };
            while arm != NO_NODE {
                let pat = self.child(arm, 0)?;
                let mut body = if pat == NO_NODE {
                    NO_NODE
                } else {
                    self.next(pat)?
                };
                if body != NO_NODE && self.is(body, b":if")? {
                    let g = self.next(body)?;
                    body = if g == NO_NODE { NO_NODE } else { self.next(g)? };
                }
                if body != NO_NODE {
                    let found = self.infer_in_expected(body, name, r, depth + 1)?;
                    if found != UNKNOWN {
                        return Ok(found);
                    }
                }
                arm = self.next(arm)?;
            }
        }
        Ok(UNKNOWN)
    }

    fn in_if_value(&mut self, index: u32, name: &[u8], depth: u32) -> Result<bool, Problem> {
        if index == NO_NODE || depth > 8 || self.node(index)?.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if &h[..hl] != b"if" {
            return Ok(false);
        }
        let then = self.child(index, 2)?;
        if then == NO_NODE {
            return Ok(false);
        }
        if self.is(then, name)?
            || self.in_arithmetic(then, name, 0)?
            || self.in_if_value(then, name, depth + 1)?
        {
            return Ok(true);
        }
        let otherwise = self.next(then)?;
        Ok(otherwise != NO_NODE
            && (self.is(otherwise, name)?
                || self.in_arithmetic(otherwise, name, 0)?
                || self.in_if_value(otherwise, name, depth + 1)?))
    }

    fn in_arithmetic(&mut self, index: u32, name: &[u8], depth: u32) -> Result<bool, Problem> {
        if depth > 16 || self.node(index)?.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let head = &h[..hl];
        let arithmetic = head.starts_with(b"add.")
            || head.starts_with(b"sub.")
            || head.starts_with(b"mul.")
            || head.starts_with(b"div")
            || head.starts_with(b"rem");
        if !arithmetic {
            return Ok(false);
        }
        let mut at = self.child(index, 1)?;
        while at != NO_NODE {
            if self.is(at, name)? || self.in_arithmetic(at, name, depth + 1)? {
                return Ok(true);
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    fn infer_in(&mut self, name: &[u8], index: u32, depth: u32, root: u32) -> Result<Ty, Problem> {
        let n = self.node(index)?;
        if n.kind != Kind::List || depth > 64 {
            return Ok(UNKNOWN);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        let word = &h[..hl];
        if word == b"let" {
            let vector = self.child(index, 1)?;
            let let_body = if vector == NO_NODE {
                NO_NODE
            } else {
                self.next(vector)?
            };
            if vector != NO_NODE && let_body != NO_NODE {
                let scope = self.scope.enter();
                let mut shadowed = false;
                let mut p = self.node(vector)?.first;
                while p != NO_NODE {
                    let val = self.next(p)?;
                    if val == NO_NODE {
                        break;
                    }
                    let (pat, _) = self.binding_name(p)?;
                    if self.node(pat)?.kind == Kind::Symbol
                        && (self.is(val, name)?
                            || self.in_arithmetic(val, name, 0)?
                            || self.in_if_value(val, name, 0)?)
                    {
                        let mut other = [0u8; NAME];
                        let ol = self.word(pat, &mut other)?;
                        if ol > 0 {
                            let mut b = let_body;
                            while b != NO_NODE {
                                let t = self.infer_in(&other[..ol], b, depth + 1, let_body)?;
                                if t != UNKNOWN {
                                    self.scope.leave(scope);
                                    return Ok(t);
                                }
                                b = self.next(b)?;
                            }
                        }
                    } else if self.node(pat)?.kind == Kind::List
                        && self.node(pat)?.bracket == Bracket::Square
                        && self.node(val)?.kind == Kind::List
                    {
                        let mut vh = [0u8; NAME];
                        let vhl = self.head(val, &mut vh)?;
                        if &vh[..vhl] == b"make" {
                            let mut pat_el = self.node(pat)?.first;
                            let mut val_el = self.child(val, 2)?;
                            while pat_el != NO_NODE && val_el != NO_NODE {
                                let mut bnode = self.binding_name(pat_el)?.0;
                                if self.node(bnode)?.kind == Kind::List {
                                    let mut ph = [0u8; NAME];
                                    let phl = self.head(bnode, &mut ph)?;
                                    if &ph[..phl] == b"mut" {
                                        bnode = self.child(bnode, 1)?;
                                    }
                                }
                                if bnode != NO_NODE
                                    && self.node(bnode)?.kind == Kind::Symbol
                                    && self.is(val_el, name)?
                                {
                                    let mut other = [0u8; NAME];
                                    let ol = self.word(bnode, &mut other)?;
                                    if ol > 0 && &other[..ol] != name {
                                        let mut b = let_body;
                                        while b != NO_NODE {
                                            let t = self.infer_in(
                                                &other[..ol],
                                                b,
                                                depth + 1,
                                                let_body,
                                            )?;
                                            if t != UNKNOWN {
                                                self.scope.leave(scope);
                                                return Ok(t);
                                            }
                                            b = self.next(b)?;
                                        }
                                    }
                                }
                                pat_el = self.next(pat_el)?;
                                val_el = self.next(val_el)?;
                            }
                        }
                    }
                    let t = self.infer_in(name, val, depth + 1, root)?;
                    if t != UNKNOWN {
                        self.scope.leave(scope);
                        return Ok(t);
                    }
                    let mut vt = self.type_only(val, UNKNOWN).unwrap_or(UNKNOWN);
                    if vt == self.integer && depth < 12 && self.node(pat)?.kind == Kind::Symbol {
                        let mut vn = [0u8; NAME];
                        let vnl = self.word(pat, &mut vn)?;
                        if vnl > 0 && &vn[..vnl] != name {
                            let inf = self.infer(&vn[..vnl], let_body, UNKNOWN)?;
                            if inf != UNKNOWN && inf != self.integer {
                                vt = inf;
                            }
                        }
                    }
                    if self.bind_pattern_types(pat, vt, name, 0)? {
                        shadowed = true;
                        break;
                    }
                    p = self.next(val)?;
                }
                if !shadowed {
                    let mut b = let_body;
                    while b != NO_NODE {
                        let t = self.infer_in(name, b, depth + 1, let_body)?;
                        if t != UNKNOWN {
                            self.scope.leave(scope);
                            return Ok(t);
                        }
                        b = self.next(b)?;
                    }
                }
                self.scope.leave(scope);
                return Ok(UNKNOWN);
            }
        }
        if word == b"if" || word == b"while" {
            let cond = self.child(index, 1)?;
            let then = if cond == NO_NODE {
                NO_NODE
            } else {
                self.next(cond)?
            };
            let mut conjuncts = [NO_NODE; CONJUNCTS];
            let mut count = 0;
            if cond != NO_NODE {
                self.conjuncts(cond, &mut conjuncts, &mut count)?;
            }
            if self.has_let(&conjuncts[..count])? {
                let scope = self.scope.enter();
                let mut shadowed = false;
                let mut ci = 0;
                while ci < count {
                    let cnode = conjuncts[ci];
                    if self.is_let(cnode)? {
                        let pat = self.child(cnode, 1)?;
                        let e = if pat == NO_NODE {
                            NO_NODE
                        } else {
                            self.next(pat)?
                        };
                        if e != NO_NODE {
                            let t = self.infer_in(name, e, depth + 1, root)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                            let et = self.type_only(e, UNKNOWN).unwrap_or(UNKNOWN);
                            if self.bind_pattern_types(pat, et, name, 0)? {
                                shadowed = true;
                                break;
                            }
                        }
                    } else {
                        let t = self.infer_in(name, cnode, depth + 1, root)?;
                        if t != UNKNOWN {
                            self.scope.leave(scope);
                            return Ok(t);
                        }
                    }
                    ci += 1;
                }
                if !shadowed && then != NO_NODE {
                    if word == b"while" {
                        let mut b = then;
                        while b != NO_NODE {
                            let t = self.infer_in(name, b, depth + 1, root)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                            b = self.next(b)?;
                        }
                    } else {
                        let t = self.infer_in(name, then, depth + 1, root)?;
                        if t != UNKNOWN {
                            self.scope.leave(scope);
                            return Ok(t);
                        }
                    }
                }
                self.scope.leave(scope);
                if word == b"if" && then != NO_NODE {
                    let otherwise = self.next(then)?;
                    if otherwise != NO_NODE {
                        let t = self.infer_in(name, otherwise, depth + 1, root)?;
                        if t != UNKNOWN {
                            return Ok(t);
                        }
                    }
                }
                return Ok(UNKNOWN);
            }
        }
        if word == b"match" {
            let scrut = self.child(index, 1)?;
            if scrut != NO_NODE {
                let t = self.infer_in(name, scrut, depth + 1, root)?;
                if t != UNKNOWN {
                    return Ok(t);
                }
                let et = self.type_only(scrut, UNKNOWN).unwrap_or(UNKNOWN);
                let mut arm = self.next(scrut)?;
                while arm != NO_NODE {
                    let pat = self.child(arm, 0)?;
                    let mut body = if pat == NO_NODE {
                        NO_NODE
                    } else {
                        self.next(pat)?
                    };
                    let mut guard = NO_NODE;
                    if body != NO_NODE && self.is(body, b":if")? {
                        guard = self.next(body)?;
                        body = if guard == NO_NODE {
                            NO_NODE
                        } else {
                            self.next(guard)?
                        };
                    }
                    let scope = self.scope.enter();
                    let shadowed = if pat != NO_NODE {
                        self.bind_pattern_types(pat, et, name, 0)?
                    } else {
                        false
                    };
                    if !shadowed {
                        if guard != NO_NODE {
                            let t = self.infer_in(name, guard, depth + 1, root)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                        }
                        if body != NO_NODE {
                            let t = self.infer_in(name, body, depth + 1, root)?;
                            if t != UNKNOWN {
                                self.scope.leave(scope);
                                return Ok(t);
                            }
                        }
                    }
                    self.scope.leave(scope);
                    arm = self.next(arm)?;
                }
                return Ok(UNKNOWN);
            }
        }
        let operator = word == b"set!"
            || word == b"eq"
            || word == b"ne"
            || word == b"lt"
            || word == b"le"
            || word == b"gt"
            || word == b"ge"
            || word == b"add.trap"
            || word == b"sub.trap"
            || word == b"mul.trap"
            || word == b"div.trap"
            || word == b"rem.trap"
            || word == b"and"
            || word == b"or"
            || word == b"xor"
            || word == b".min"
            || word == b".max"
            || word == b".wrapping_add"
            || word == b".wrapping_sub"
            || word == b".saturating_add"
            || word == b".saturating_sub"
            || word == b".checked_add"
            || word == b".checked_sub";
        let mut at = n.first;
        if at != NO_NODE {
            at = self.next(at)?;
        }
        let mut k = 0;
        let mut uses = false;
        while at != NO_NODE {
            if word == b"index" && k == 1 && self.ranges_over(at, name)? {
                return Ok(self.tys.usize_);
            }
            if !self.is(at, name)? && self.in_arithmetic(at, name, 0)? {
                if operator {
                    uses = true;
                }
                if word == b"index" && k == 1 {
                    return Ok(self.tys.usize_);
                }
                let t = self.call_param_type(index, word, k)?;
                if t != UNKNOWN && self.is_integer(t) {
                    return Ok(t);
                }
            }
            if word == b"make" && k == 1 {
                let t = self.child(index, 1)?;
                let made = self.type_of_type(t)?;
                let r = self.resolve(made)?;
                if self.node(at)?.kind == Kind::List && self.node(at)?.bracket == Bracket::Curly {
                    let rt = self.text(r);
                    let e = self.scope.item(&mut self.system, rt.get())?;
                    if e.item == Item::Record {
                        let mut kv = self.node(at)?.first;
                        while kv != NO_NODE {
                            let fv = self.next(kv)?;
                            if fv == NO_NODE {
                                break;
                            }
                            if self.is(fv, name)? {
                                let mut kw = [0u8; NAME];
                                let kl = self.word(kv, &mut kw)?;
                                let fname = if kl > 0 && kw[0] == b':' {
                                    &kw[1..kl]
                                } else {
                                    &kw[..kl]
                                };
                                let fty = self.record_field_type(rt.get(), e.ty, fname)?;
                                if fty != UNKNOWN && self.is_integer(fty) {
                                    return Ok(fty);
                                }
                            }
                            kv = self.next(fv)?;
                        }
                    }
                }
                let part = if self.is(at, name)? && self.tys.is(&mut self.system, r, b"option") {
                    1
                } else if self.node(at)?.kind == Kind::List
                    && self.node(at)?.bracket == Bracket::Square
                    && self.tys.is(&mut self.system, r, b"result")
                {
                    let key = self.node(at)?.first;
                    let value = if key == NO_NODE {
                        NO_NODE
                    } else {
                        self.next(key)?
                    };
                    if value != NO_NODE && self.is(value, name)? {
                        if self.is(key, b":ok")? { 1 } else { 2 }
                    } else {
                        0
                    }
                } else {
                    0
                };
                if part > 0 {
                    let t = self.tys.element(&mut self.system, r, part)?;
                    if t != UNKNOWN && self.is_integer(t) {
                        return Ok(t);
                    }
                }
            }
            if word == b"return" && k == 0 && self.result != UNKNOWN {
                let found = self.infer_in_expected(at, name, self.result, 0)?;
                if found != UNKNOWN {
                    return Ok(found);
                }
            }
            if word == b"set!" && k == 1 {
                let target = self.child(index, 1)?;
                if target != NO_NODE {
                    let tt = self.type_only(target, UNKNOWN).unwrap_or(UNKNOWN);
                    if tt != UNKNOWN && tt != self.integer {
                        let found = self.infer_in_expected(at, name, tt, 0)?;
                        if found != UNKNOWN {
                            return Ok(found);
                        }
                    }
                }
            }
            if self.is(at, name)? {
                uses = true;
                if word == b"index" && k == 1 {
                    return Ok(self.tys.usize_);
                }
                if word == b"return" {
                    return Ok(self.result);
                }
                if word == b"set!" && k == 1 {
                    let target = self.child(index, 1)?;
                    if target != NO_NODE {
                        let tt = self.type_only(target, UNKNOWN)?;
                        if tt != UNKNOWN && tt != self.integer && self.is_integer(tt) {
                            return Ok(tt);
                        }
                    }
                }
                let t = self.call_param_type(index, word, k)?;
                if t != UNKNOWN && self.is_integer(t) {
                    return Ok(t);
                }
            } else if self.node(at)?.kind == Kind::List {
                let mut ah = [0u8; NAME];
                let ahl = self.head(at, &mut ah)?;
                if &ah[..ahl] == b"borrow" || &ah[..ahl] == b"borrow-mut" {
                    let inner = self.child(at, 1)?;
                    if inner != NO_NODE && self.is(inner, name)? {
                        let pt = self.call_param_type(index, word, k)?;
                        if pt != UNKNOWN && self.tys.is(&mut self.system, pt, b"lease") {
                            let et = self.tys.element(&mut self.system, pt, 2)?;
                            if et != UNKNOWN && et != self.integer && self.is_integer(et) {
                                return Ok(et);
                            }
                        }
                    }
                }
            }
            at = self.next(at)?;
            k += 1;
        }
        if uses && operator {
            let mut at = self.next(n.first)?;
            while at != NO_NODE {
                if !self.is(at, name)? && !self.in_arithmetic(at, name, 0)? {
                    let c = self.node(at)?;
                    if c.kind != Kind::Integer || suffixed(self, at)? {
                        let mut t = self.type_only(at, UNKNOWN)?;
                        if t == UNKNOWN && c.kind == Kind::Symbol {
                            let value = self.bound_value(at, root, 0)?;
                            if value != NO_NODE {
                                t = self.type_only(value, UNKNOWN)?;
                            }
                        }
                        if t != UNKNOWN && t != self.integer && self.is_integer(t) {
                            return Ok(t);
                        }
                    }
                }
                at = self.next(at)?;
            }
        }
        let mut at = n.first;
        while at != NO_NODE {
            let t = self.infer_in(name, at, depth + 1, root)?;
            if t != UNKNOWN {
                return Ok(t);
            }
            at = self.next(at)?;
        }
        Ok(UNKNOWN)
    }

    fn call_param_type(&mut self, call: u32, word: &[u8], k: usize) -> Result<Ty, Problem> {
        let mut e = self.scope.item(&mut self.system, word)?;
        if e.item != Item::Function && !word.starts_with(b".") {
            let mut buf = [0u8; NAME];
            let mut bl = 0;
            let il = self.imported_name(word, &mut buf)?;
            if il > 0 {
                bl = il;
            } else {
                let mut full = [0u8; 512];
                if let Some(rl) = self.resolved_path(word, &mut full)
                    && rl <= NAME
                {
                    buf[..rl].copy_from_slice(&full[..rl]);
                    bl = rl;
                } else {
                    let ql = self.through_module(word, &mut buf)?;
                    if ql > 0 {
                        bl = ql;
                    }
                }
            }
            if bl > 0 {
                e = self.scope.item(&mut self.system, &buf[..bl])?;
                if e.item != Item::Function {
                    let mut rk = [0u8; NAME + 4];
                    if bl + 3 <= rk.len() {
                        rk[..3].copy_from_slice(b"rx/");
                        rk[3..3 + bl].copy_from_slice(&buf[..bl]);
                        let re = self.scope.item(&mut self.system, &rk[..3 + bl])?;
                        if re.item == Item::Value && re.ty != UNKNOWN {
                            let rx = self.text(re.ty);
                            e = self.scope.item(&mut self.system, rx.get())?;
                        }
                    }
                }
            }
        }
        if e.item != Item::Function && word.len() > 1 && word[0] == b'.' && k >= 1 {
            let receiver = self.child(call, 1)?;
            if receiver != NO_NODE {
                let rt = self.type_only(receiver, UNKNOWN)?;
                if rt != UNKNOWN {
                    let r = self.resolve(rt)?;
                    let named = self.tys.through(&mut self.system, r)?;
                    let b = self.base(rt)?;
                    let mut h = self.head_of(named);
                    let mut found = self.lookup_method(&h, &word[1..])?;
                    if found.0.item != Item::Function && named != b {
                        h = self.head_of(b);
                        found = self.lookup_method(&h, &word[1..])?;
                    }
                    if found.0.item == Item::Function {
                        e = found.0;
                    }
                }
            }
        }
        if e.item == Item::Function {
            let x = self.text(e.ty);
            if let Some((a, b)) = crate::ty::element(x.get(), 2 * k + 1) {
                let mut part = [0u8; TYPE];
                part[..b - a].copy_from_slice(&x.get()[a..b]);
                return self.tys.intern(&mut self.system, &part[..b - a]);
            }
        }
        Ok(UNKNOWN)
    }

    fn ranges_over(&mut self, index: u32, name: &[u8]) -> Result<bool, Problem> {
        if self.node(index)?.kind != Kind::List {
            return Ok(false);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if !h[..hl].starts_with(b"range") {
            return Ok(false);
        }
        let mut at = self.child(index, 1)?;
        while at != NO_NODE {
            if self.is(at, name)? || self.in_arithmetic(at, name, 0)? {
                return Ok(true);
            }
            at = self.next(at)?;
        }
        Ok(false)
    }

    fn bound_value(&mut self, symbol: u32, root: u32, depth: u32) -> Result<u32, Problem> {
        let mut t = [0u8; NAME];
        let l = self.word(symbol, &mut t)?;
        let mut at = root;
        while at != NO_NODE && depth < 64 {
            let n = self.node(at)?;
            if n.kind == Kind::List {
                let mut h = [0u8; NAME];
                let hl = self.head(at, &mut h)?;
                if &h[..hl] == b"let" {
                    let vector = self.child(at, 1)?;
                    let mut p = self.node(vector)?.first;
                    while p != NO_NODE {
                        let v = self.next(p)?;
                        let (name, _) = self.binding_name(p)?;
                        if self.is(name, &t[..l])? {
                            return Ok(v);
                        }
                        p = if v == NO_NODE { NO_NODE } else { self.next(v)? };
                    }
                }
                let found = self.bound_value(symbol, n.first, depth + 1)?;
                if found != NO_NODE {
                    return Ok(found);
                }
            }
            at = self.next(at)?;
        }
        Ok(NO_NODE)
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

    fn names_value(&mut self, name: &[u8]) -> Result<bool, Problem> {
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

    fn record_name(&mut self, name: &[u8]) -> Result<bool, Problem> {
        let e = self.scope.item(&mut self.system, name)?;
        Ok(e.item == Item::Record)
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
                let mut w = Writer::new(&mut index);
                w.number(k as u64);
                let il = w.length;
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
                        let mut w = Writer::new(&mut key);
                        w.number(k);
                        let kl = w.length;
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

    fn element_place(&mut self, place: &Place, k: u64) -> Result<Place, Problem> {
        let t = self.tys.element(&mut self.system, place.ty, 1)?;
        let mut index = [0u8; 24];
        let mut w = Writer::new(&mut index);
        w.number(k);
        let il = w.length;
        Ok(place.around(b"index", &index[..il], t))
    }

    fn case_keyword(&mut self, name: &[u8]) -> Result<(), Problem> {
        let case = match last_dot(name) {
            Some(d) => &name[d + 1..],
            None => name,
        };
        self.write(b":")?;
        self.write(case)
    }

    fn result_value(&mut self, place: &Place, word: &[u8]) -> Result<Place, Problem> {
        let ok = word == b"Ok";
        let t = self
            .tys
            .element(&mut self.system, place.ty, if ok { 1 } else { 2 })?;
        Ok(place.around(b"field", if ok { b"ok.0" } else { b"err.0" }, t))
    }

    fn payload(&mut self, place: &Place) -> Result<Place, Problem> {
        let mut name = [0u8; NAME];
        let nl = self.fresh(b"v", &mut name);
        let mut t = self.tys.element(&mut self.system, place.ty, 1)?;
        let mut out = [0u8; PLACE];
        let mut w = Writer::new(&mut out);
        w.put(b"(if-some [");
        w.put(&name[..nl]);
        w.put(b" ");
        if !place.mode.is_empty() {
            w.put(if place.mode == b"write" {
                b"(borrow-mut "
            } else {
                b"(borrow "
            });
            w.put(place.get());
            w.put(b")");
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
            w.put(place.get());
        }
        w.put(b"] ");
        w.put(&name[..nl]);
        w.put(b" (unreachable))");
        let l = w.length;
        Ok(Place::new(&out[..l], t))
    }

    fn is_variant_case(&mut self, name: &[u8]) -> Result<bool, Problem> {
        if let Some(dot) = last_dot(name) {
            let o = self.scope.item(&mut self.system, &name[..dot])?;
            return Ok(o.item == Item::Variant);
        }
        Ok(false)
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

    fn member(
        &mut self,
        place: &Place,
        case: &[u8],
        key: &[u8],
        fields: Ty,
    ) -> Result<Place, Problem> {
        let t = self.field_type(fields, key)?;
        let mut f = [0u8; NAME * 2];
        let mut w = Writer::new(&mut f);
        if !case.is_empty() {
            w.put(case);
            w.put(b".");
        }
        w.put(key);
        let l = w.length;
        Ok(place.around(b"field", &f[..l], t))
    }

    fn bindings(&mut self, pattern: u32, place: &Place) -> Result<(), Problem> {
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
                let mut w = Writer::new(&mut index);
                w.number(k as u64);
                let il = w.length;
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
                        let mut w = Writer::new(&mut key);
                        w.number(k);
                        let kl = w.length;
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

    fn take_mutable(&mut self, base: usize, moved: &mut [u8; MOVED]) -> Result<usize, Problem> {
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

    fn conjuncts(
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

    fn has_let(&mut self, conjuncts: &[u32]) -> Result<bool, Problem> {
        let mut i = 0;
        while i < conjuncts.len() {
            if self.is_let(conjuncts[i])? {
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    fn is_let(&mut self, c: u32) -> Result<bool, Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(c, &mut h)?;
        Ok(&h[..hl] == b"let?")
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
                let mut w = Writer::new(&mut lt);
                w.put(b"(lease ");
                w.put(mode);
                w.put(b" ");
                w.put(et.get());
                w.put(b")");
                let ll = w.length;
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

    fn otherwise(&mut self, otherwise: u32, t: Ty, want: Ty) -> Result<(), Problem> {
        if otherwise != NO_NODE {
            self.line()?;
            self.expression(otherwise, if t != self.tys.never { t } else { want })?;
        }
        Ok(())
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
                let mut w = Writer::new(&mut head);
                w.put(b"(if-some [");
                w.put(&name[..nl]);
                w.put(if is_write {
                    b" (borrow-mut (deref "
                } else {
                    b" (borrow (deref "
                });
                let hl = w.length;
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
            let mut w = Writer::new(&mut head);
            w.put(b"(if-some [");
            w.put(&name[..nl]);
            w.put(b" ");
            let hl = w.length;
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
}

impl Typing {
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
        let p = match crate::ty::element(params.get(), 1) {
            Some((x, y)) => {
                let mut part = [0u8; TYPE];
                part[..y - x].copy_from_slice(&params.get()[x..y]);
                self.tys.intern(&mut self.system, &part[..y - x])?
            }
            None => return Ok(None),
        };
        if crate::ty::element(params.get(), 2).is_some() || self.resolve(p)? != a {
            return Ok(None);
        }
        let ok = self.tys.element(&mut self.system, b, 1)?;
        let x = self.text(ok);
        let y = self.text(to_error);
        let mut rt = [0u8; TYPE];
        let mut w = Writer::new(&mut rt);
        w.put(b"(result ");
        w.put(x.get());
        w.put(b" ");
        w.put(y.get());
        w.put(b")");
        let rl = w.length;
        let result = self.tys.intern(&mut self.system, &rt[..rl])?;
        let mut v = [0u8; NAME];
        let vl = self.fresh(b"r", &mut v);
        let mut head = [0u8; NAME + TYPE + 32];
        let mut w = Writer::new(&mut head);
        w.put(b"(? (let [");
        w.put(&v[..vl]);
        w.put(b" (the ");
        let bt = self.text(b);
        w.put(bt.get());
        w.put(b" ");
        let hl = w.length;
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
}

fn suffixed(t: &mut Typing, index: u32) -> Result<bool, Problem> {
    let mut w = [0u8; NAME];
    let l = t.word(index, &mut w)?;
    Ok(!crate::typing::suffix(&w[..l]).is_empty())
}
