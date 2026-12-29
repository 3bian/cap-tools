// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::text::text_buf::TextBuf;

use crate::parser::MUT;
use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, put, put_decimal};

use super::match_lower::MOVED;
use super::place::Place;
use super::{NAME, Typing, last_dot};

impl Typing {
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
            let mut w = TextBuf::new(&mut refined);
            put(&mut w, b"(tuple");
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
                put(&mut w, b" ");
                let cx = self.text(cur);
                put(&mut w, cx.get());
                pat_el = self.next(pat_el)?;
                k += 1;
            }
            put(&mut w, b")");
            self.scope.leave(pre_scope);
            if ok && improved {
                let rl = w.len();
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
                let mut dw = TextBuf::new(&mut digits);
                put_decimal(&mut dw, num);
                let dl = dw.len();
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

    pub(super) fn has_default_i32(&mut self, t: Ty) -> bool {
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

    pub(super) fn merge_result(&mut self, a: Ty, b: Ty) -> Result<Ty, Problem> {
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
        let mut w = TextBuf::new(&mut out);
        put(&mut w, b"(result ");
        put(&mut w, ox.get());
        put(&mut w, b" ");
        put(&mut w, ex.get());
        put(&mut w, b")");
        let ol = w.len();
        self.tys.intern(&mut self.system, &out[..ol])
    }

    pub(super) fn merge_tuple(&mut self, a: Ty, b: Ty) -> Result<Ty, Problem> {
        if a == UNKNOWN
            || b == UNKNOWN
            || !self.tys.is(&mut self.system, a, b"tuple")
            || !self.tys.is(&mut self.system, b, b"tuple")
        {
            return Ok(UNKNOWN);
        }
        let ax = self.text(a);
        let bx = self.text(b);
        let ac = crate::tys::count(ax.get());
        let bc = crate::tys::count(bx.get());
        if ac != bc || ac < 2 {
            return Ok(UNKNOWN);
        }
        let mut out = [0u8; TYPE];
        let mut w = TextBuf::new(&mut out);
        put(&mut w, b"(tuple");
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
            put(&mut w, b" ");
            let cx = self.text(chosen);
            put(&mut w, cx.get());
            k += 1;
        }
        put(&mut w, b")");
        if !changed {
            return Ok(UNKNOWN);
        }
        let ol = w.len();
        self.tys.intern(&mut self.system, &out[..ol])
    }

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
}
