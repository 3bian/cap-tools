// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::text::text_buf::TextBuf;

use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, put, put_decimal};

use super::{NAME, Text, Typing, first_dot};

impl Typing {
    pub fn base(&mut self, t: Ty) -> Result<Ty, Problem> {
        let t = self.resolve(t)?;
        let t = self.tys.through(&mut self.system, t)?;
        self.resolve(t)
    }

    fn canon_type(&mut self, index: u32, w: &mut TextBuf) -> Result<(), Problem> {
        let n = self.node(index)?;
        if n.kind != Kind::List {
            let mut t = [0u8; NAME];
            let tl = if n.kind == Kind::Symbol {
                self.word(index, &mut t)?
            } else {
                0
            };
            if &t[..tl] == b"str" {
                put(w, b"str");
                return Ok(());
            }
            if tl > 0 {
                let mut tt = [0u8; NAME];
                tt[..tl].copy_from_slice(&t[..tl]);
                if let Some(held) = self.atomic_type(&tt[..tl])? {
                    put(w, b"(atom ");
                    put(w, held);
                    put(w, b")");
                    return Ok(());
                }
            }
            if self.refixing && tl > 0 && t[0].is_ascii_uppercase() && !t[..tl].contains(&b'.') {
                let mut tt = [0u8; NAME];
                tt[..tl].copy_from_slice(&t[..tl]);
                let y = self.renamed_from_origin(&tt[..tl])?;
                if y != UNKNOWN {
                    let x = self.text(y);
                    put(w, x.get());
                    return Ok(());
                }
            }
            if self.in_contract
                && tl > 0
                && tl + 3 <= NAME
                && t[0].is_ascii_uppercase()
                && !t[..tl].contains(&b'.')
            {
                let mut ca = [0u8; NAME];
                ca[..3].copy_from_slice(b"ca/");
                ca[3..3 + tl].copy_from_slice(&t[..tl]);
                let ae = self.scope.item(&mut self.system, &ca[..3 + tl])?;
                if ae.item == Item::Value && ae.extra == self.contract_index && ae.ty != UNKNOWN {
                    let full = self.text(ae.ty);
                    put(w, full.get());
                    return Ok(());
                }
                let mut c = [0u8; NAME];
                c[..2].copy_from_slice(b"c/");
                c[2..2 + tl].copy_from_slice(&t[..tl]);
                let e = self.scope.item(&mut self.system, &c[..2 + tl])?;
                if e.item == Item::Value && e.extra == self.contract_index && e.ty != UNKNOWN {
                    let m = self.text(e.ty);
                    put(w, m.get());
                    put(w, b".");
                    put(w, &t[..tl]);
                    return Ok(());
                }
                c[..2].copy_from_slice(b"k/");
                let k = self.scope.item(&mut self.system, &c[..2 + tl])?;
                if k.item == Item::Value && k.extra == self.contract_index && self.origin != UNKNOWN
                {
                    let m = self.text(self.origin);
                    put(w, m.get());
                    put(w, b".");
                    put(w, &t[..tl]);
                    return Ok(());
                }
            }
            let mut q = [0u8; NAME];
            let ql = if tl > 0 {
                let mut tt = [0u8; NAME];
                tt[..tl].copy_from_slice(&t[..tl]);
                self.through_module(&tt[..tl], &mut q)?
            } else {
                0
            };
            if ql > 0 {
                put(w, &q[..ql]);
                return Ok(());
            }
            let last = match super::last_dot(&t[..tl]) {
                Some(d) => d + 1,
                None => 0,
            };
            let ql = if last < tl && t[last].is_ascii_uppercase() {
                let mut tt = [0u8; NAME];
                tt[..tl].copy_from_slice(&t[..tl]);
                self.own_path(&tt[..tl], &mut q)?
            } else {
                0
            };
            if ql > 0 {
                put(w, &q[..ql]);
                return Ok(());
            }
            let mut out = [0u8; 512];
            if tl > 0
                && let Some(ol) = self.resolved_path(&t[..tl], &mut out)
            {
                put(w, &out[..ol]);
                return Ok(());
            }
            return self.canon(index, w);
        }
        let mut h = [0u8; NAME];
        let hl = self.head(index, &mut h)?;
        if &h[..hl] == b"instance" {
            let at = self.child(index, 1)?;
            let mut t = [0u8; NAME];
            let tl = self.word(at, &mut t)?;
            let mut gq = [0u8; NAME];
            let is_user_generic = self.generic_struct(&t[..tl], &mut gq)? > 0;
            if !is_user_generic {
                let mapped: &[u8] = std_wrapper_type(&t[..tl]);
                if !mapped.is_empty() {
                    let arg = self.next(at)?;
                    put(w, b"(");
                    put(w, mapped);
                    if arg != NO_NODE {
                        put(w, b" ");
                        self.canon_type(arg, w)?;
                    }
                    put(w, b")");
                    return Ok(());
                }
            }
        }
        if &h[..hl] == b"instance" && self.struct_instance(index, w)? {
            return Ok(());
        }
        if &h[..hl] == b"instance" {
            let at = self.child(index, 1)?;
            let mut t = [0u8; NAME];
            let tl = self.word(at, &mut t)?;
            let mut q = [0u8; NAME];
            let ql = self.generic_struct(&t[..tl], &mut q)?;
            if ql > 0 && q[..ql] != t[..tl] {
                put(w, b"(instance ");
                put(w, &q[..ql]);
                let mut a = self.next(at)?;
                while a != NO_NODE {
                    put(w, b" ");
                    self.canon_type(a, w)?;
                    a = self.next(a)?;
                }
                put(w, b")");
                return Ok(());
            }
        }
        let keep_keywords = &h[..hl] == b"lease"
            || &h[..hl] == b"cap"
            || &h[..hl] == b"slice"
            || &h[..hl] == b"slice-mut"
            || &h[..hl] == b"str"
            || &h[..hl] == b"dyn"
            || &h[..hl] == b"impl-trait"
            || &h[..hl] == b"assoc-type"
            || &h[..hl] == b"const-param"
            || &h[..hl] == b"closure"
            || &h[..hl] == b"future"
            || &h[..hl] == b"generator"
            || &h[..hl] == b"fn"
            || &h[..hl] == b"own"
            || &h[..hl] == b"pinned"
            || &h[..hl] == b"shared"
            || &h[..hl] == b"weak"
            || &h[..hl] == b"cell"
            || &h[..hl] == b"uninit";
        if !keep_keywords && n.bracket == Bracket::Round && n.first != NO_NODE {
            let mut pairs = 0;
            let mut key = self.node(n.first)?.next;
            let mut all = key != NO_NODE;
            while key != NO_NODE && all {
                let value = self.node(key)?.next;
                all = value != NO_NODE
                    && self.node(value)?.kind == Kind::Symbol
                    && (self.is(key, b":region")? || self.is(key, b":from")?);
                if all {
                    pairs += 1;
                    key = self.node(value)?.next;
                }
            }
            if all && pairs > 0 {
                put(w, b"(");
                self.canon_type(n.first, w)?;
                let mut at = self.node(n.first)?.next;
                while at != NO_NODE {
                    let mut k = [0u8; NAME];
                    let kl = self.word(at, &mut k)?;
                    put(w, b" ");
                    put(w, &k[..kl]);
                    at = self.node(at)?.next;
                }
                put(w, b")");
                return Ok(());
            }
        }
        let mut args = 0;
        let mut keywords = 0;
        let mut at = n.first;
        if at != NO_NODE {
            at = self.node(at)?.next;
        }
        while at != NO_NODE {
            args += 1;
            let mut t = [0u8; NAME];
            let k = self.word(at, &mut t)?;
            if k > 1 && t[0] == b':' {
                keywords += 1;
            }
            at = self.node(at)?.next;
        }
        if !keep_keywords && args > 0 && args == keywords && n.bracket == Bracket::Round {
            return self.canon_type(n.first, w);
        }
        put(w, &[n.bracket.open()]);
        let mut at = n.first;
        let mut first = true;
        while at != NO_NODE {
            if !first {
                put(w, b" ");
            }
            if first && &h[..hl] == b"Result" {
                put(w, b"result");
            } else if &h[..hl] == b"array"
                && at == n.last
                && at != n.first
                && (self.node(at)?.kind == Kind::Symbol || self.node(at)?.kind == Kind::List)
            {
                if let Some(num) = self.eval_const_int(at, 0)? {
                    put_decimal(w, num);
                } else {
                    let start = w.len();
                    self.canon_type(at, w)?;
                    let seg = &w.as_slice()[start..];
                    if self.dry == 0
                        && self.gathering == 0
                        && seg.len() > 2
                        && seg.len() <= NAME
                        && seg[0].is_ascii_lowercase()
                        && seg.contains(&b'.')
                        && self.own_prefix(seg) == 0
                    {
                        let mut full = [0u8; NAME];
                        let fl = seg.len();
                        full[..fl].copy_from_slice(seg);
                        self.import_qualified(&full[..fl])?;
                    }
                }
            } else {
                self.canon_type(at, w)?;
            }
            first = false;
            at = self.node(at)?.next;
        }
        put(w, &[n.bracket.close()]);
        Ok(())
    }

    fn constant(&mut self, at: u32) -> Result<Option<Ty>, Problem> {
        let mut t = [0u8; NAME];
        let mut l = self.word(at, &mut t)?;
        if l == 0 || l + 2 > NAME {
            return Ok(None);
        }
        if !self.in_contract && !t[..l].contains(&b'.') && self.marked(b"d/", &t[..l])? {
            let mut key = [0u8; NAME];
            key[..2].copy_from_slice(b"v/");
            key[2..2 + l].copy_from_slice(&t[..l]);
            let e = self.scope.item(&mut self.system, &key[..2 + l])?;
            return Ok(if e.item == Item::Value && e.extra == 0 && e.ty != UNKNOWN {
                Some(e.ty)
            } else {
                None
            });
        }
        let mut full = [0u8; 512];
        if let Some(fl) = self.resolved_path(&t[..l], &mut full)
            && fl + 2 <= NAME
        {
            t[..fl].copy_from_slice(&full[..fl]);
            l = fl;
        } else {
            let mut q = [0u8; NAME];
            let ql = self.through_module(&t[..l], &mut q)?;
            if ql > 0 && ql + 2 <= NAME {
                t[..ql].copy_from_slice(&q[..ql]);
                l = ql;
            } else if !self.in_contract && l + 2 <= NAME {
                let mut lk = [0u8; NAME];
                lk[..2].copy_from_slice(b"L/");
                lk[2..2 + l].copy_from_slice(&t[..l]);
                let le = self.scope.item(&mut self.system, &lk[..2 + l])?;
                if le.item == Item::Value && le.ty != UNKNOWN {
                    let m = self.text(le.ty);
                    let ml = m.length;
                    let mut orig = [0u8; NAME];
                    orig[..l].copy_from_slice(&t[..l]);
                    lk[..2].copy_from_slice(b"A/");
                    let ae = self.scope.item(&mut self.system, &lk[..2 + l])?;
                    let ol = if ae.item == Item::Value && ae.ty != UNKNOWN {
                        let a = self.text(ae.ty);
                        orig[..a.length].copy_from_slice(a.get());
                        a.length
                    } else {
                        l
                    };
                    if ml + 1 + ol + 2 <= NAME {
                        t[..ml].copy_from_slice(m.get());
                        t[ml] = b'.';
                        t[ml + 1..ml + 1 + ol].copy_from_slice(&orig[..ol]);
                        l = ml + 1 + ol;
                    }
                }
            }
        }
        if t[..l].contains(&b'.') {
            let mut key = [0u8; NAME];
            key[..2].copy_from_slice(b"v/");
            key[2..2 + l].copy_from_slice(&t[..l]);
            let e = self.scope.item(&mut self.system, &key[..2 + l])?;
            if e.item == Item::Value && e.ty != UNKNOWN {
                return Ok(Some(e.ty));
            }
            let mut target = [0u8; NAME];
            let tl = self.follow_reexport(&t[..l], &mut target)?;
            if tl > 0 && tl + 2 <= NAME {
                key[..2].copy_from_slice(b"v/");
                key[2..2 + tl].copy_from_slice(&target[..tl]);
                let re = self.scope.item(&mut self.system, &key[..2 + tl])?;
                if re.item == Item::Value && re.ty != UNKNOWN {
                    return Ok(Some(re.ty));
                }
            }
            return Ok(None);
        }
        if self.in_contract {
            if self.origin != UNKNOWN {
                let o = self.text(self.origin);
                let ol = o.length;
                if 2 + ol + 1 + l <= NAME {
                    let mut ok = [0u8; NAME];
                    ok[..2].copy_from_slice(b"v/");
                    ok[2..2 + ol].copy_from_slice(o.get());
                    ok[2 + ol] = b'.';
                    ok[3 + ol..3 + ol + l].copy_from_slice(&t[..l]);
                    let oe = self.scope.item(&mut self.system, &ok[..3 + ol + l])?;
                    if oe.item == Item::Value {
                        return Ok(if oe.ty != UNKNOWN { Some(oe.ty) } else { None });
                    }
                }
            }
            if !self.refixing {
                let ck = self.contract_key(b"v/", &t[..l]);
                let ce = self.scope.item(&mut self.system, &ck.0[..ck.1])?;
                return Ok(if ce.item == Item::Value && ce.ty != UNKNOWN {
                    Some(ce.ty)
                } else {
                    None
                });
            }
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"v/");
        key[2..2 + l].copy_from_slice(&t[..l]);
        let e = self.scope.item(&mut self.system, &key[..2 + l])?;
        if self.marked(b"d/", &t[..l])? && e.extra != 0 {
            return Ok(None);
        }
        Ok(if e.item == Item::Value && e.ty != UNKNOWN {
            Some(e.ty)
        } else {
            None
        })
    }

    pub(crate) fn eval_const_int(
        &mut self,
        index: u32,
        depth: u32,
    ) -> Result<Option<u64>, Problem> {
        if index == NO_NODE || depth > 32 {
            return Ok(None);
        }
        let n = self.node(index)?;
        match n.kind {
            Kind::Integer => {
                let mut t = [0u8; NAME];
                let l = self.word(index, &mut t)?;
                if l == 0 || t[0] == b'-' {
                    return Ok(None);
                }
                let mut v = 0u64;
                if l > 2 && t[0] == b'0' && (t[1] == b'x' || t[1] == b'X') {
                    let mut i = 2;
                    while i < l {
                        let d = match t[i] {
                            b'0'..=b'9' => (t[i] - b'0') as u64,
                            b'a'..=b'f' => (t[i] - b'a' + 10) as u64,
                            b'A'..=b'F' => (t[i] - b'A' + 10) as u64,
                            b'_' => {
                                i += 1;
                                continue;
                            }
                            _ => break,
                        };
                        v = match v.checked_mul(16) {
                            Some(x) => match x.checked_add(d) {
                                Some(y) => y,
                                None => return Ok(None),
                            },
                            None => return Ok(None),
                        };
                        i += 1;
                    }
                    return Ok(Some(v));
                }
                let mut i = 0;
                let mut any = false;
                while i < l {
                    if t[i].is_ascii_digit() {
                        any = true;
                        v = match v.checked_mul(10) {
                            Some(x) => match x.checked_add((t[i] - b'0') as u64) {
                                Some(y) => y,
                                None => return Ok(None),
                            },
                            None => return Ok(None),
                        };
                    } else if t[i] != b'_' {
                        break;
                    }
                    i += 1;
                }
                Ok(if any { Some(v) } else { None })
            }
            Kind::Symbol => {
                let ty = match self.constant(index)? {
                    Some(ty) => ty,
                    None => return Ok(None),
                };
                let x = self.text(ty);
                let b = x.get();
                if b.is_empty() {
                    return Ok(None);
                }
                let mut v = 0u64;
                let mut i = 0;
                while i < b.len() {
                    if !b[i].is_ascii_digit() {
                        return Ok(None);
                    }
                    v = match v.checked_mul(10) {
                        Some(x) => match x.checked_add((b[i] - b'0') as u64) {
                            Some(y) => y,
                            None => return Ok(None),
                        },
                        None => return Ok(None),
                    };
                    i += 1;
                }
                Ok(Some(v))
            }
            Kind::List => {
                let mut h = [0u8; NAME];
                let hl = self.head(index, &mut h)?;
                let head = &h[..hl];
                if head == b"the" || head == b"cast" {
                    let inner = self.child(index, 2)?;
                    return self.eval_const_int(inner, depth + 1);
                }
                let a_node = self.child(index, 1)?;
                let b_node = if a_node == NO_NODE {
                    NO_NODE
                } else {
                    self.next(a_node)?
                };
                if a_node == NO_NODE || b_node == NO_NODE {
                    return Ok(None);
                }
                let a = match self.eval_const_int(a_node, depth + 1)? {
                    Some(v) => v,
                    None => return Ok(None),
                };
                let b = match self.eval_const_int(b_node, depth + 1)? {
                    Some(v) => v,
                    None => return Ok(None),
                };
                let res = if head.starts_with(b"add.") || head == b"add" {
                    a.checked_add(b)
                } else if head.starts_with(b"sub.") || head == b"sub" {
                    a.checked_sub(b)
                } else if head.starts_with(b"mul.") || head == b"mul" {
                    a.checked_mul(b)
                } else if head.starts_with(b"div") {
                    match b {
                        0 => None,
                        _ => Some(a / b),
                    }
                } else if head.starts_with(b"rem") {
                    match b {
                        0 => None,
                        _ => Some(a % b),
                    }
                } else if head.starts_with(b"shl.") || head == b"shl" {
                    if b >= 64 { None } else { Some(a << b) }
                } else if head.starts_with(b"shr.") || head == b"shr" {
                    if b >= 64 { None } else { Some(a >> b) }
                } else if head == b"or" {
                    Some(a | b)
                } else if head == b"and" {
                    Some(a & b)
                } else if head == b"xor" {
                    Some(a ^ b)
                } else {
                    None
                };
                Ok(res)
            }
            _ => Ok(None),
        }
    }

    pub fn head_of(&mut self, t: Ty) -> Text {
        let mut x = Text::new();
        let mut h = [0u8; 64];
        let mut n = self.tys.head(&mut self.system, t, &mut h);
        if &h[..n] == b"slice-mut" {
            n = 5;
        }
        x.bytes[..n].copy_from_slice(&h[..n]);
        x.length = n;
        x
    }

    pub fn is_integer(&mut self, t: Ty) -> bool {
        if t == self.integer {
            return true;
        }
        self.tys.integer(&mut self.system, t).0
    }

    pub fn resolve(&mut self, mut t: Ty) -> Result<Ty, Problem> {
        let mut i = 0;
        while i < 16 && t != UNKNOWN {
            let x = self.text(t);
            if let Some(nl) = regioned_record(x.get()) {
                let mut name = [0u8; NAME];
                name[..nl].copy_from_slice(&x.get()[1..1 + nl]);
                t = self.tys.intern(&mut self.system, &name[..nl])?;
                i += 1;
                continue;
            }
            if x.length == 0 || x.bytes[0] == b'(' {
                return Ok(t);
            }
            let unqualified = self.unqualified(x.get())?;
            if unqualified != UNKNOWN {
                t = unqualified;
                i += 1;
                continue;
            }
            let e = self.scope.item(&mut self.system, x.get())?;
            if e.item != Item::Alias {
                if e.item == Item::None && x.length + 3 <= NAME {
                    let mut rk = [0u8; NAME];
                    rk[..3].copy_from_slice(b"rx/");
                    rk[3..3 + x.length].copy_from_slice(x.get());
                    let re = self.scope.item(&mut self.system, &rk[..3 + x.length])?;
                    if re.item == Item::Value && re.ty != UNKNOWN && re.ty != t {
                        t = re.ty;
                        i += 1;
                        continue;
                    }
                }
                return Ok(t);
            }
            t = e.ty;
            i += 1;
        }
        Ok(t)
    }

    pub fn type_of_type(&mut self, index: u32) -> Result<Ty, Problem> {
        if index == NO_NODE {
            return Ok(UNKNOWN);
        }
        let mut text = [0u8; TYPE];
        let mut w = TextBuf::new(&mut text);
        self.canon_type(index, &mut w)?;
        let l = w.len();
        self.tys.intern(&mut self.system, &text[..l])
    }

    pub(super) fn unqualified(&mut self, name: &[u8]) -> Result<Ty, Problem> {
        let own = self.own_prefix(name);
        if own > 0 {
            return self.tys.intern(&mut self.system, &name[own..]);
        }
        let mut dot = name.len();
        while dot > 0 && name[dot - 1] != b'.' {
            dot -= 1;
        }
        if dot < 2 || dot >= name.len() || name.len() + 2 > NAME {
            return Ok(UNKNOWN);
        }
        let t = &name[dot..];
        if self.marked(b"d/", t)? {
            return Ok(UNKNOWN);
        }
        let mut l = [0u8; NAME];
        l[..2].copy_from_slice(b"l/");
        l[2..2 + t.len()].copy_from_slice(t);
        let own = self.scope.item(&mut self.system, &l[..2 + t.len()])?;
        if own.item == Item::Value && own.ty != UNKNOWN {
            let from = self.text(own.ty);
            let m = &name[..dot - 1];
            let same_crate = from.get().starts_with(b"crate.")
                && match first_dot(m) {
                    Some(d) => m[d..] == from.get()[5..],
                    None => false,
                };
            if from.get() == m || same_crate {
                return self.tys.intern(&mut self.system, t);
            }
            return Ok(UNKNOWN);
        }
        let w = self.scope.item(&mut self.system, t)?;
        let typeish = w.item == Item::Record
            || w.item == Item::Variant
            || w.item == Item::Enum
            || w.item == Item::Alias;
        if !typeish {
            return Ok(UNKNOWN);
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"o/");
        key[2..2 + t.len()].copy_from_slice(t);
        let e = self.scope.item(&mut self.system, &key[..2 + t.len()])?;
        if e.item != Item::Value || e.ty == UNKNOWN || self.text(e.ty).get() != &name[..dot - 1] {
            return Ok(UNKNOWN);
        }
        self.tys.intern(&mut self.system, t)
    }
}

pub fn regioned_record(text: &[u8]) -> Option<usize> {
    if text.len() < 4 || text[0] != b'(' || text[text.len() - 1] != b')' {
        return None;
    }
    let inner = &text[1..text.len() - 1];
    if inner.contains(&b'(') || inner.contains(&b')') {
        return None;
    }
    let mut words = [(0usize, 0usize); 33];
    let mut count = 0;
    let mut i = 0;
    while i < inner.len() {
        while i < inner.len() && inner[i] == b' ' {
            i += 1;
        }
        let start = i;
        while i < inner.len() && inner[i] != b' ' {
            i += 1;
        }
        if i > start {
            if count == words.len() {
                return None;
            }
            words[count] = (start, i);
            count += 1;
        }
    }
    if count < 3 || count % 2 == 0 {
        return None;
    }
    let mut k = 1;
    while k < count {
        let key = &inner[words[k].0..words[k].1];
        if key != b":region" && key != b":from" {
            return None;
        }
        k += 2;
    }
    let (s0, e0) = words[0];
    if s0 != 0 || e0 >= NAME || inner[0] == b':' {
        return None;
    }
    Some(e0)
}

fn std_wrapper_type(path: &[u8]) -> &'static [u8] {
    let mut start = 0;
    let mut i = 0;
    while i < path.len() {
        if path[i] == b'.' {
            start = i + 1;
        }
        i += 1;
    }
    let prefix = &path[..start];
    if !prefix.is_empty()
        && !prefix.starts_with(b"core.")
        && !prefix.starts_with(b"alloc.")
        && !prefix.starts_with(b"std.")
        && prefix != b"pin."
        && prefix != b"boxed."
        && prefix != b"rc."
        && prefix != b"sync."
        && prefix != b"cell."
        && prefix != b"mem."
    {
        return b"";
    }
    match &path[start..] {
        b"Pin" => b"pinned",
        b"Box" => b"own",
        b"Rc" | b"Arc" => b"shared",
        b"Weak" => b"weak",
        b"Cell" | b"UnsafeCell" | b"RefCell" => b"cell",
        b"MaybeUninit" => b"uninit",
        _ => b"",
    }
}
