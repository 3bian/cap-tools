// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, put, put_decimal};

use super::match_lower::{CONJUNCTS, suffixed};
use super::{NAME, Typing, last_dot};

impl Typing {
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
            if let Some((a, b)) = crate::tys::element(bx.get(), 1) {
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
                        let mut kw = TextBuf::new(&mut kbuf);
                        put_decimal(&mut kw, k as u64);
                        let kl = kw.len();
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
            if let Some((a, b)) = crate::tys::element(x.get(), 2 * k + 1) {
                let mut part = [0u8; TYPE];
                part[..b - a].copy_from_slice(&x.get()[a..b]);
                return self.tys.intern(&mut self.system, &part[..b - a]);
            }
        }
        Ok(UNKNOWN)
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

    pub(super) fn infer(&mut self, name: &[u8], body: u32, want: Ty) -> Result<Ty, Problem> {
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
                            let mut w = TextBuf::new(&mut out);
                            put(&mut w, b"(result ");
                            put(&mut w, ox.get());
                            put(&mut w, b" ");
                            put(&mut w, ex.get());
                            put(&mut w, b")");
                            let ol = w.len();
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
                                    let mut w = TextBuf::new(&mut out);
                                    put(&mut w, b"(array ");
                                    put(&mut w, vx.get());
                                    put(&mut w, b" ");
                                    put(&mut w, lx.get());
                                    put(&mut w, b")");
                                    let ol = w.len();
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
                            let mut w = TextBuf::new(&mut out);
                            put(&mut w, b"(array ");
                            put(&mut w, ex.get());
                            put(&mut w, b" ");
                            put(&mut w, lx.get());
                            put(&mut w, b")");
                            let ol = w.len();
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
                        let ec = crate::tys::count(ex.get());
                        let len_ty = self.tys.element(&mut self.system, init, 2)?;
                        if len_ty != UNKNOWN && fidx + 1 < ec {
                            let mut out = [0u8; TYPE];
                            let mut w = TextBuf::new(&mut out);
                            put(&mut w, b"(array (tuple");
                            let mut ei = 1usize;
                            while ei < ec {
                                put(&mut w, b" ");
                                let t_i = if ei == fidx + 1 {
                                    ot
                                } else {
                                    self.tys.element(&mut self.system, elem_ty, ei)?
                                };
                                let tx = self.text(t_i);
                                put(&mut w, tx.get());
                                ei += 1;
                            }
                            put(&mut w, b") ");
                            let lx = self.text(len_ty);
                            put(&mut w, lx.get());
                            put(&mut w, b")");
                            let ol = w.len();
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

    pub(super) fn infer_value_type(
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

    pub(super) fn is_body_value(&mut self, name: &[u8], body: u32) -> Result<bool, Problem> {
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

    pub(super) fn made_as(&mut self, mark: u64, b: Ty) -> bool {
        let y = self.head_of(b);
        let h = y.get();
        let t = self.out.since(mark);
        !h.is_empty()
            && t.len() > 7 + h.len()
            && t.starts_with(b"(make (")
            && t[7..].starts_with(h)
            && t[7 + h.len()] == b' '
    }

    pub(super) fn partly_known(&mut self, t: Ty) -> bool {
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

    pub(super) fn same_head(&mut self, a: Ty, b: Ty) -> bool {
        let x = self.head_of(a);
        let y = self.head_of(b);
        x.length > 0 && x.get() == y.get()
    }

    pub(super) fn wrapped_value(&mut self, name: &[u8], body: u32, wanted: Ty) -> Result<Ty, Problem> {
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
}
