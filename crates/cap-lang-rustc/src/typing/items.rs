// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::text::text_buf::TextBuf;

use crate::lifetimes;
use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, count, element, put, put_decimal};

use super::{NAME, Typing, last_dot, library_signature, line_of};

impl Typing {
    fn all_fields_public(&mut self, vector: u32) -> Result<bool, Problem> {
        let mut at = self.node(vector)?.first;
        while at != NO_NODE {
            let t = self.next(at)?;
            let after = self.next(t)?;
            if !self.is_map(after)? {
                at = after;
                continue;
            }
            if self.flag_true(after, b":private")? || self.has_entry(after, b":rust/pub")? {
                return Ok(false);
            }
            at = self.next(after)?;
        }
        Ok(true)
    }

    pub fn case_fields(&mut self, cases: Ty, case: &[u8]) -> Result<Ty, Problem> {
        self.field_type(cases, case)
    }

    pub(super) fn constructed(
        &mut self,
        fname: &[u8],
        first: u32,
        params: Ty,
        result: Ty,
    ) -> Result<Option<Ty>, Problem> {
        if !self.in_constant || fname.len() + 2 > NAME {
            return Ok(None);
        }
        let mut k = [0u8; NAME];
        k[..2].copy_from_slice(b"K/");
        k[2..2 + fname.len()].copy_from_slice(fname);
        let e = self.scope.item(&mut self.system, &k[..2 + fname.len()])?;
        if e.item != Item::Value || e.ty == UNKNOWN {
            return Ok(None);
        }
        let shape = self.text(e.ty);
        let px = self.text(params);
        let written = self.text(result);
        let mut q = [0u8; TYPE];
        let ql = self.qualified(written.get(), &mut q)?;
        self.write(b"(make ")?;
        self.write(&q[..ql])?;
        self.write(b" {")?;
        let mut i = 0;
        let mut first_field = true;
        while let Some((a, b)) = element(shape.get(), i) {
            let (c, d) = match element(shape.get(), i + 1) {
                Some(x) => x,
                None => break,
            };
            let mut position = 0usize;
            let mut j = c;
            while j < d {
                position = position * 10 + (shape.get()[j] - b'0') as usize;
                j += 1;
            }
            if !first_field {
                self.write(b", ")?;
            }
            first_field = false;
            self.write(&shape.get()[a..b])?;
            self.write(b" ")?;
            let want = match element(px.get(), 2 * position + 1) {
                Some((x, y)) => {
                    let mut part = [0u8; TYPE];
                    part[..y - x].copy_from_slice(&px.get()[x..y]);
                    self.tys.intern(&mut self.system, &part[..y - x])?
                }
                None => UNKNOWN,
            };
            let mut arg = first;
            let mut n = 0;
            while n < position && arg != NO_NODE {
                arg = self.next(arg)?;
                n += 1;
            }
            if arg == NO_NODE {
                self.write(b"unit")?;
            } else {
                self.expression(arg, want)?;
            }
            i += 2;
        }
        self.write(b"})")?;
        Ok(Some(result))
    }

    fn constructor(&mut self, name: &[u8], params: u32, result: u32) -> Result<(), Problem> {
        let body = self.next(result)?;
        let mut make = NO_NODE;
        let mut at = body;
        while at != NO_NODE {
            let mut h = [0u8; NAME];
            let hl = self.head(at, &mut h)?;
            if &h[..hl] != b"loc" {
                if make != NO_NODE {
                    return Ok(());
                }
                make = at;
            }
            at = self.next(at)?;
        }
        if make == NO_NODE {
            return Ok(());
        }
        let mut h = [0u8; NAME];
        let hl = self.head(make, &mut h)?;
        if &h[..hl] != b"make" || self.node(result)?.kind != Kind::Symbol {
            return Ok(());
        }
        let t = self.child(make, 1)?;
        let map = self.next(t)?;
        if t == NO_NODE || self.node(t)?.kind != Kind::Symbol || !self.is_map(map)? {
            return Ok(());
        }
        let mut tn = [0u8; NAME];
        let tl = self.word(t, &mut tn)?;
        let mut rn = [0u8; NAME];
        let rl = self.word(result, &mut rn)?;
        if tn[..tl] != rn[..rl] || self.next(map)? != NO_NODE {
            return Ok(());
        }
        if !self.own {
            let key = self.contract_key(b"P/", &tn[..tl]);
            if self.scope.item(&mut self.system, &key.0[..key.1])?.item != Item::None {
                return Ok(());
            }
        }
        let mut text = [0u8; TYPE];
        let mut w = TextBuf::new(&mut text);
        put(&mut w, b"[");
        let mut key = self.node(map)?.first;
        let mut first = true;
        while key != NO_NODE {
            let value = self.next(key)?;
            if value == NO_NODE || self.node(value)?.kind != Kind::Symbol {
                return Ok(());
            }
            let mut v = [0u8; NAME];
            let vl = self.word(value, &mut v)?;
            let mut p = self.node(params)?.first;
            let mut k = 0u64;
            let mut found = false;
            while p != NO_NODE {
                let mut pn = [0u8; NAME];
                let pl = self.word(p, &mut pn)?;
                if pn[..pl] == v[..vl] {
                    found = true;
                    break;
                }
                p = self.next(p)?;
                p = self.next(p)?;
                k += 1;
            }
            if !found {
                return Ok(());
            }
            let mut f = [0u8; NAME];
            let fl = self.word(key, &mut f)?;
            if !first {
                put(&mut w, b" ");
            }
            first = false;
            put(&mut w, &f[..fl]);
            put(&mut w, b" ");
            put_decimal(&mut w, k);
            key = self.next(value)?;
        }
        put(&mut w, b"]");
        let l = w.len();
        let shape = self.tys.intern(&mut self.system, &text[..l])?;
        let mut k = [0u8; NAME + 2];
        k[..2].copy_from_slice(b"K/");
        k[2..2 + name.len()].copy_from_slice(name);
        self.scope.define(
            &mut self.system,
            &k[..2 + name.len()],
            Item::Value,
            shape,
            0,
        )
    }

    fn contract_import(&mut self, path: u32) -> Result<(), Problem> {
        let mut p = [0u8; NAME];
        let pl = self.word(path, &mut p)?;
        let list = self.next(path)?;
        if pl == 0 || list == NO_NODE || self.node(list)?.kind != Kind::List {
            return Ok(());
        }
        if p[..pl].starts_with(b"crate")
            || p[..pl].starts_with(b"self")
            || p[..pl].starts_with(b"super")
        {
            return Ok(());
        }
        let module = self.tys.intern(&mut self.system, &p[..pl])?;
        let mut item = self.node(list)?.first;
        while item != NO_NODE {
            let mut t = [0u8; NAME];
            let l = self.word(item, &mut t)?;
            let next = self.next(item)?;
            let mut a = [0u8; NAME];
            let al = self.word(next, &mut a)?;
            if &a[..al] == b":as" {
                let alias = self.next(next)?;
                let mut y = [0u8; NAME];
                let yl = self.word(alias, &mut y)?;
                if self.origin != UNKNOWN && l > 0 && yl > 0 && pl + 1 + l <= NAME {
                    let o = self.text(self.origin);
                    let ol = o.length;
                    if 3 + ol + 1 + yl <= NAME {
                        let mut target = [0u8; NAME];
                        target[..pl].copy_from_slice(&p[..pl]);
                        target[pl] = b'.';
                        target[pl + 1..pl + 1 + l].copy_from_slice(&t[..l]);
                        let full_ty = self.tys.intern(&mut self.system, &target[..pl + 1 + l])?;
                        let mut rk = [0u8; NAME];
                        rk[..3].copy_from_slice(b"rx/");
                        rk[3..3 + ol].copy_from_slice(o.get());
                        rk[3 + ol] = b'.';
                        rk[4 + ol..4 + ol + yl].copy_from_slice(&y[..yl]);
                        self.scope.define(
                            &mut self.system,
                            &rk[..4 + ol + yl],
                            Item::Value,
                            full_ty,
                            0,
                        )?;
                    }
                }
                if l > 0
                    && yl > 0
                    && yl + 3 <= NAME
                    && t[0].is_ascii_uppercase()
                    && y[0].is_ascii_uppercase()
                    && pl + 1 + l <= NAME
                {
                    let mut target = [0u8; NAME];
                    target[..pl].copy_from_slice(&p[..pl]);
                    target[pl] = b'.';
                    target[pl + 1..pl + 1 + l].copy_from_slice(&t[..l]);
                    let full_ty = self.tys.intern(&mut self.system, &target[..pl + 1 + l])?;
                    let mut ck = [0u8; NAME];
                    ck[..3].copy_from_slice(b"ca/");
                    ck[3..3 + yl].copy_from_slice(&y[..yl]);
                    let ci = self.contract_index;
                    self.scope
                        .define(&mut self.system, &ck[..3 + yl], Item::Value, full_ty, ci)?;
                    let mut key = [0u8; NAME];
                    key[..3].copy_from_slice(b"oa/");
                    key[3..3 + yl].copy_from_slice(&y[..yl]);
                    let e = self.scope.item(&mut self.system, &key[..3 + yl])?;
                    if e.item != Item::Value {
                        self.scope.define(
                            &mut self.system,
                            &key[..3 + yl],
                            Item::Value,
                            full_ty,
                            1,
                        )?;
                    } else if e.ty != full_ty {
                        self.scope.define(
                            &mut self.system,
                            &key[..3 + yl],
                            Item::Value,
                            UNKNOWN,
                            1,
                        )?;
                    }
                }
                item = self.next(alias)?;
                continue;
            }
            if self.origin != UNKNOWN && l > 0 && pl + 1 + l <= NAME {
                let o = self.text(self.origin);
                let ol = o.length;
                if 3 + ol + 1 + l <= NAME {
                    let mut target = [0u8; NAME];
                    target[..pl].copy_from_slice(&p[..pl]);
                    target[pl] = b'.';
                    target[pl + 1..pl + 1 + l].copy_from_slice(&t[..l]);
                    let full_ty = self.tys.intern(&mut self.system, &target[..pl + 1 + l])?;
                    let mut rk = [0u8; NAME];
                    rk[..3].copy_from_slice(b"rx/");
                    rk[3..3 + ol].copy_from_slice(o.get());
                    rk[3 + ol] = b'.';
                    rk[4 + ol..4 + ol + l].copy_from_slice(&t[..l]);
                    self.scope.define(
                        &mut self.system,
                        &rk[..4 + ol + l],
                        Item::Value,
                        full_ty,
                        0,
                    )?;
                }
            }
            if l > 0 && l + 2 <= NAME && t[0].is_ascii_uppercase() {
                let mut c = [0u8; NAME];
                c[..2].copy_from_slice(b"c/");
                c[2..2 + l].copy_from_slice(&t[..l]);
                let index = self.contract_index;
                self.scope
                    .define(&mut self.system, &c[..2 + l], Item::Value, module, index)?;
                let mut key = [0u8; NAME];
                key[..2].copy_from_slice(b"o/");
                key[2..2 + l].copy_from_slice(&t[..l]);
                let e = self.scope.item(&mut self.system, &key[..2 + l])?;
                if e.item != Item::Value {
                    self.scope
                        .define(&mut self.system, &key[..2 + l], Item::Value, module, 1)?;
                } else if e.extra == 1 && e.ty != module {
                    self.scope
                        .define(&mut self.system, &key[..2 + l], Item::Value, UNKNOWN, 1)?;
                }
            }
            item = next;
        }
        Ok(())
    }

    pub(super) fn contract_key(&self, prefix: &[u8], name: &[u8]) -> ([u8; NAME + 16], usize) {
        let mut key = [0u8; NAME + 16];
        let mut w = TextBuf::new(&mut key);
        put(&mut w, prefix);
        put(&mut w, name);
        put(&mut w, b"@");
        put_decimal(&mut w, self.contract_index as u64);
        let l = w.len();
        (key, l)
    }

    pub(super) fn declare_pending(&mut self, mark: u64) -> Result<(), Problem> {
        let mut text = [0u8; 2048];
        let mut i = 0;
        while i < self.pending_length {
            let mut j = i;
            while self.pending[j] != b'\n' {
                j += 1;
            }
            let mut name = [0u8; NAME + 16];
            let nl = j - i;
            name[..nl].copy_from_slice(&self.pending[i..j]);
            i = j + 1;
            if let Some((p, r)) = library_signature(&name[..nl]) {
                let mut w = TextBuf::new(&mut text);
                put(&mut w, b"(declare rust/");
                put(&mut w, &name[..nl]);
                put(&mut w, b" ");
                put(&mut w, p);
                put(&mut w, b" ");
                put(&mut w, r);
                put(&mut w, b")\n");
                let l = w.len();
                self.out.insert(mark, &text[..l])?;
                if self.declared_length + nl + 1 > self.declared.len() {
                    return Err(Problem::Full);
                }
                self.declared[self.declared_length..self.declared_length + nl]
                    .copy_from_slice(&name[..nl]);
                self.declared_length += nl;
                self.declared[self.declared_length] = b'\n';
                self.declared_length += 1;
            }
        }
        self.pending_length = 0;
        if self.qualifying_length > 0 {
            let mut text = [0u8; 65536];
            let l = self.qualifying_length;
            text[..l].copy_from_slice(&self.qualifying[..l]);
            self.out.insert(mark, &text[..l])?;
            self.qualifying_length = 0;
        }
        Ok(())
    }

    fn define_both(&mut self, name: &[u8], item: Item, ty: Ty, extra: u32) -> Result<(), Problem> {
        if !self.own && !self.refixing && self.origin != UNKNOWN {
            let o = self.text(self.origin);
            let ol = o.length;
            let nl = name.len();
            if ol + 1 + nl <= NAME {
                let mut full = [0u8; NAME];
                full[..ol].copy_from_slice(o.get());
                full[ol] = b'.';
                full[ol + 1..ol + 1 + nl].copy_from_slice(name);
                self.scope
                    .define(&mut self.system, &full[..ol + 1 + nl], item, ty, extra)?;
            }
        }
        self.scope.define(&mut self.system, name, item, ty, extra)
    }

    pub(super) fn entry_value(&mut self, map: u32, key: &[u8]) -> Result<u32, Problem> {
        let mut at = self.node(map)?.first;
        while at != NO_NODE {
            let value = self.next(at)?;
            if value == NO_NODE {
                return Ok(NO_NODE);
            }
            let mut k = [0u8; NAME];
            let kl = self.word(at, &mut k)?;
            if &k[..kl] == key {
                return Ok(value);
            }
            at = self.next(value)?;
        }
        Ok(NO_NODE)
    }

    pub fn field_type(&mut self, fields: Ty, field: &[u8]) -> Result<Ty, Problem> {
        let x = self.text(fields);
        let n = count(x.get());
        let mut k = 0;
        while k + 1 < n {
            if let Some((a, b)) = element(x.get(), k)
                && &x.get()[a..b] == field
                && let Some((c, d)) = element(x.get(), k + 1)
            {
                let mut part = [0u8; TYPE];
                part[..d - c].copy_from_slice(&x.get()[c..d]);
                return self.tys.intern(&mut self.system, &part[..d - c]);
            }
            k += 2;
        }
        Ok(UNKNOWN)
    }

    pub(super) fn fields(
        &mut self,
        vector: u32,
        cases: bool,
        record: &[u8],
    ) -> Result<(Ty, bool), Problem> {
        let mut text = [0u8; TYPE];
        let mut w = TextBuf::new(&mut text);
        let tuple = self.write_fields(vector, cases, record, &mut w)?;
        let l = w.len();
        Ok((self.tys.intern(&mut self.system, &text[..l])?, tuple))
    }

    pub(super) fn flag_true(&mut self, map: u32, key: &[u8]) -> Result<bool, Problem> {
        let value = self.entry_value(map, key)?;
        if value == NO_NODE {
            return Ok(false);
        }
        let mut v = [0u8; NAME];
        let vl = self.word(value, &mut v)?;
        let n = self.node(value)?;
        Ok(&v[..vl] == b"true" || (n.kind == Kind::Boolean && n.value != 0))
    }

    pub(super) fn gather(&mut self, form: u32) -> Result<(), Problem> {
        let mut h = [0u8; NAME];
        let hl = self.head(form, &mut h)?;
        let name_node = self.child(form, 1)?;
        let mut name = [0u8; NAME];
        let nl = self.word(name_node, &mut name)?;
        if &h[..hl] == b"ns" {
            if self.own && self.unit == UNKNOWN {
                self.unit = self.tys.intern(&mut self.system, &name[..nl])?;
            }
            if !self.own {
                let map = self.next(name_node)?;
                if self.in_contract
                    || !(map != NO_NODE
                        && self.is_map(map)?
                        && self.flag_true(map, b":contracts")?)
                {
                    self.origin = self.tys.intern(&mut self.system, &name[..nl])?;
                    self.mark_name(b"m/", &name[..nl])?;
                }
            }
            return Ok(());
        }
        if self.scanning {
            if !self.own && &h[..hl] == b"import" {
                return self.contract_import(name_node);
            }
            return self.scan_type(&h[..hl], &name[..nl]);
        }
        if !self.own && &h[..hl] == b"import" {
            return self.contract_import(name_node);
        }
        let mut nl = nl;
        let mut renamed = false;
        if self.refixing {
            if &h[..hl] == b"defconst" && self.origin != UNKNOWN && nl + 2 <= NAME {
                let after = self.next(name_node)?;
                let value = if after == NO_NODE {
                    NO_NODE
                } else {
                    self.next(after)?
                };
                if value != NO_NODE
                    && let Some(num) = self.eval_const_int(value, 0)?
                {
                    let mut digits = [0u8; 32];
                    let mut dw = TextBuf::new(&mut digits);
                    put_decimal(&mut dw, num);
                    let dl = dw.len();
                    let v = self.tys.intern(&mut self.system, &digits[..dl])?;
                    let o = self.text(self.origin);
                    let ol = o.length;
                    if 2 + ol + 1 + nl <= NAME {
                        let mut ok = [0u8; NAME];
                        ok[..2].copy_from_slice(b"v/");
                        ok[2..2 + ol].copy_from_slice(o.get());
                        ok[2 + ol] = b'.';
                        ok[3 + ol..3 + ol + nl].copy_from_slice(&name[..nl]);
                        self.scope.define(
                            &mut self.system,
                            &ok[..3 + ol + nl],
                            Item::Value,
                            v,
                            0,
                        )?;
                    }
                }
            }
            let mut r = [0u8; NAME];
            let rl = self.refix_name(&name[..nl], &mut r)?;
            if rl == 0 {
                return Ok(());
            }
            renamed = r[..rl] != name[..nl];
            name = r;
            nl = rl;
        }
        if self.own && &h[..hl] == b"import" {
            self.top_import(form, name_node)?;
        }
        if self.own && &h[..hl] == b"import" && name[..nl].starts_with(b"self.") {
            let list = self.next(name_node)?;
            if list != NO_NODE
                && self.node(list)?.kind == Kind::List
                && self.node(list)?.first == NO_NODE
            {
                self.has_child_files = true;
                let child = &name[5..nl];
                let ml = self.module_length;
                if ml > 0
                    && !child.is_empty()
                    && !child.contains(&b'.')
                    && ml + 1 + child.len() <= 512
                {
                    let mut full = [0u8; 512];
                    full[..ml].copy_from_slice(&self.module[..ml]);
                    full[ml] = b'.';
                    full[ml + 1..ml + 1 + child.len()].copy_from_slice(child);
                    let m = self
                        .tys
                        .intern(&mut self.system, &full[..ml + 1 + child.len()])?;
                    let mut key = [0u8; NAME];
                    key[..2].copy_from_slice(b"u/");
                    key[2..2 + child.len()].copy_from_slice(child);
                    self.scope.define(
                        &mut self.system,
                        &key[..2 + child.len()],
                        Item::Value,
                        m,
                        0,
                    )?;
                }
            }
        }
        let is_def = &h[..hl] != b"import"
            && &h[..hl] != b"loc"
            && &h[..hl] != b"ns"
            && &h[..hl] != b"impl"
            && &h[..hl] != b"asm-text";
        let mut resolved_impl = false;
        if is_def
            && (name[..nl].starts_with(b"super.")
                || name[..nl].starts_with(b"crate.")
                || name[..nl].starts_with(b"self."))
        {
            let mut full = [0u8; 512];
            let fl = if self.own {
                self.resolved_path(&name[..nl], &mut full)
            } else if !self.refixing && self.origin != UNKNOWN {
                let o = self.text(self.origin);
                Self::resolved_in_module(o.get(), &name[..nl], &mut full)
            } else {
                None
            };
            if let Some(fl) = fl
                && fl <= NAME
            {
                name[..fl].copy_from_slice(&full[..fl]);
                nl = fl;
                resolved_impl = true;
            }
        }
        if self.own && is_def && !resolved_impl && nl > 0 && nl + 2 <= NAME {
            let mut start = 0;
            let mut d = 0;
            while d < nl {
                if name[d] == b'.' {
                    if d > start && name[start].is_ascii_lowercase() {
                        let mut seg = [0u8; NAME];
                        seg[..d - start].copy_from_slice(&name[start..d]);
                        self.mark_name(b"n/", &seg[..d - start])?;
                    }
                    start = d + 1;
                }
                d += 1;
            }
        }
        if self.own && is_def && nl > 0 && nl + 2 <= NAME {
            self.mark_name(b"d/", &name[..nl])?;
        }
        if self.own {
            self.mark_prefixes(form, 0)?;
        }
        if self.origin != UNKNOWN && !renamed && nl > 0 && nl + 2 <= NAME {
            let mut key = [0u8; NAME];
            key[..2].copy_from_slice(b"o/");
            key[2..2 + nl].copy_from_slice(&name[..nl]);
            let origin = self.origin;
            self.scope
                .define(&mut self.system, &key[..2 + nl], Item::Value, origin, 0)?;
        }
        self.gathering += 1;
        let r = self.gather_item(form, &h[..hl], name_node, &name[..nl]);
        self.gathering -= 1;
        r
    }

    fn gather_item(
        &mut self,
        form: u32,
        word: &[u8],
        name_node: u32,
        name_text: &[u8],
    ) -> Result<(), Problem> {
        let _ = form;
        let mut name = [0u8; NAME];
        let nl = name_text.len();
        name[..nl].copy_from_slice(name_text);
        let after = self.next(name_node)?;
        let attrs = self.is_map(after)?;
        let rest = if attrs { self.next(after)? } else { after };
        match word {
            b"declare" | b"defn" | b"extern" => {
                let params = rest;
                let result = self.next(params)?;
                if self.own && word == b"declare" && attrs && self.flag_true(after, b":const")? {
                    self.set_mark(b"F/", &name[..nl])?;
                }
                if word == b"defn" && attrs && self.flag_true(after, b":const")? {
                    self.constructor(&name[..nl], params, result)?;
                }
                if attrs
                    && self.flag_true(after, b":rust/drop")?
                    && let Some(dot) = last_dot(&name[..nl])
                    && &name[dot + 1..nl] == b"drop"
                {
                    self.mark_name(b"D/", &name[..dot])?;
                }
                let (pt, mut rt) = self.signature(params, result)?;
                if attrs && self.flag_true(after, b":async")? {
                    rt = self.tys.wrap(&mut self.system, b"future", rt, b"")?;
                } else if attrs && self.flag_true(after, b":gen")? {
                    let rx = self.text(rt);
                    let mut gt = [0u8; TYPE];
                    let mut gw = TextBuf::new(&mut gt);
                    put(&mut gw, b"(generator _ ");
                    put(&mut gw, if rx.length == 0 { b"unit" } else { rx.get() });
                    put(&mut gw, b")");
                    let gl = gw.len();
                    rt = self.tys.intern(&mut self.system, &gt[..gl])?;
                }
                self.define_both(&name[..nl], Item::Function, pt, rt)
            }
            b"record" | b"union" => {
                if self.own {
                    self.set_mark(b"C/", &name[..nl])?;
                    self.note_local_type(&name[..nl]);
                }
                if !self.own && !self.all_fields_public(rest)? {
                    let key = self.contract_key(b"P/", &name[..nl]);
                    self.scope.define(
                        &mut self.system,
                        &key.0[..key.1],
                        Item::Value,
                        UNKNOWN,
                        0,
                    )?;
                }
                let (t, tuple) = self.fields(rest, false, &name[..nl])?;
                self.define_both(&name[..nl], Item::Record, t, if tuple { 1 } else { 0 })
            }
            b"trait" => self.mark_name(b"T/", &name[..nl]),
            b"variant" => {
                if self.own {
                    self.set_mark(b"C/", &name[..nl])?;
                    self.note_local_type(&name[..nl]);
                }
                let (t, _) = self.fields(rest, true, b"")?;
                self.define_both(&name[..nl], Item::Variant, t, 0)
            }
            b"enum" => {
                if self.own {
                    self.set_mark(b"C/", &name[..nl])?;
                    self.note_local_type(&name[..nl]);
                }
                let t = self.type_of_type(rest)?;
                self.define_both(&name[..nl], Item::Enum, t, 0)
            }
            b"deftype" => {
                if self.own {
                    self.set_mark(b"C/", &name[..nl])?;
                    self.note_local_type(&name[..nl]);
                }
                let t = self.type_of_type(after)?;
                self.define_both(&name[..nl], Item::Alias, t, 0)
            }
            b"defconst" => {
                let t = self.type_of_type(after)?;
                if self.own {
                    self.set_mark(b"C/", &name[..nl])?;
                }
                let value = self.next(after)?;
                if value != NO_NODE && nl + 2 <= NAME {
                    if let Some(num) = self.eval_const_int(value, 0)? {
                        let mut digits = [0u8; 32];
                        let mut dw = TextBuf::new(&mut digits);
                        put_decimal(&mut dw, num);
                        let dl = dw.len();
                        let v = self.tys.intern(&mut self.system, &digits[..dl])?;
                        if self.in_contract && !self.refixing {
                            let ck = self.contract_key(b"v/", &name[..nl]);
                            self.scope.define(
                                &mut self.system,
                                &ck.0[..ck.1],
                                Item::Value,
                                v,
                                0,
                            )?;
                            if self.origin != UNKNOWN {
                                let o = self.text(self.origin);
                                let ol = o.length;
                                if 2 + ol + 1 + nl <= NAME {
                                    let mut ok = [0u8; NAME];
                                    ok[..2].copy_from_slice(b"v/");
                                    ok[2..2 + ol].copy_from_slice(o.get());
                                    ok[2 + ol] = b'.';
                                    ok[3 + ol..3 + ol + nl].copy_from_slice(&name[..nl]);
                                    self.scope.define(
                                        &mut self.system,
                                        &ok[..3 + ol + nl],
                                        Item::Value,
                                        v,
                                        0,
                                    )?;
                                }
                            }
                        }
                        let mut key = [0u8; NAME];
                        key[..2].copy_from_slice(b"v/");
                        key[2..2 + nl].copy_from_slice(&name[..nl]);
                        if self.own || self.refixing {
                            let prev = self.scope.item(&mut self.system, &key[..2 + nl])?;
                            if prev.item != Item::Value || prev.ty == UNKNOWN {
                                self.const_resolved = true;
                            }
                            self.scope.define(
                                &mut self.system,
                                &key[..2 + nl],
                                Item::Value,
                                v,
                                0,
                            )?;
                        } else {
                            let prev = self.scope.item(&mut self.system, &key[..2 + nl])?;
                            if prev.item != Item::Value {
                                self.scope.define(
                                    &mut self.system,
                                    &key[..2 + nl],
                                    Item::Value,
                                    v,
                                    1,
                                )?;
                            } else if prev.extra == 1 && prev.ty != v {
                                self.scope.define(
                                    &mut self.system,
                                    &key[..2 + nl],
                                    Item::Value,
                                    UNKNOWN,
                                    1,
                                )?;
                            }
                        }
                    } else if self.own {
                        self.const_unresolved = true;
                        let mut key = [0u8; NAME];
                        key[..2].copy_from_slice(b"v/");
                        key[2..2 + nl].copy_from_slice(&name[..nl]);
                        self.scope.define(
                            &mut self.system,
                            &key[..2 + nl],
                            Item::Value,
                            UNKNOWN,
                            0,
                        )?;
                    } else if self.in_contract && !self.refixing && self.origin != UNKNOWN {
                        let o = self.text(self.origin);
                        let ol = o.length;
                        if 2 + ol + 1 + nl <= NAME {
                            let mut ok = [0u8; NAME];
                            ok[..2].copy_from_slice(b"v/");
                            ok[2..2 + ol].copy_from_slice(o.get());
                            ok[2 + ol] = b'.';
                            ok[3 + ol..3 + ol + nl].copy_from_slice(&name[..nl]);
                            self.scope.define(
                                &mut self.system,
                                &ok[..3 + ol + nl],
                                Item::Value,
                                UNKNOWN,
                                0,
                            )?;
                        }
                    }
                }
                self.define_both(&name[..nl], Item::Value, t, 0)
            }
            b"defglobal" => {
                let value = self.next(rest)?;
                if let Some(n) = self.included(value)? {
                    let t = self.byte_array(n, true)?;
                    return self.define_both(&name[..nl], Item::Value, t, 1);
                }
                let t = self.type_of_type(rest)?;
                self.define_both(&name[..nl], Item::Value, t, 0)
            }
            b"template" => self.gather_template(&name[..nl], after),
            _ => Ok(()),
        }
    }

    pub(super) fn has_entry(&mut self, map: u32, key: &[u8]) -> Result<bool, Problem> {
        Ok(self.entry_value(map, key)? != NO_NODE)
    }

    pub fn is_map(&mut self, index: u32) -> Result<bool, Problem> {
        if index == NO_NODE {
            return Ok(false);
        }
        let n = self.node(index)?;
        Ok(n.kind == Kind::List && n.bracket == Bracket::Curly)
    }

    pub(super) fn is_slice_type(&mut self, t: Ty) -> Result<bool, Problem> {
        if t == UNKNOWN {
            return Ok(false);
        }
        let r = self.resolve(t)?;
        Ok(self.tys.is(&mut self.system, r, b"slice"))
    }

    pub(crate) fn library_use(&mut self, name: &[u8]) -> Result<(), Problem> {
        if self.dry > 0 || !name.starts_with(b"rust/") {
            return Ok(());
        }
        let n = &name[5..];
        if line_of(&self.declared[..self.declared_length], n)
            || line_of(&self.pending[..self.pending_length], n)
        {
            return Ok(());
        }
        if self.pending_length + n.len() + 1 > self.pending.len() {
            return Err(Problem::Full);
        }
        self.pending[self.pending_length..self.pending_length + n.len()].copy_from_slice(n);
        self.pending_length += n.len();
        self.pending[self.pending_length] = b'\n';
        self.pending_length += 1;
        Ok(())
    }

    fn note_local_type(&mut self, name: &[u8]) {
        if name.is_empty()
            || name.contains(&b'.')
            || line_of(&self.local_types[..self.local_types_length], name)
            || self.local_types_length + name.len() + 1 > self.local_types.len()
        {
            return;
        }
        let at = self.local_types_length;
        self.local_types[at..at + name.len()].copy_from_slice(name);
        self.local_types[at + name.len()] = b'\n';
        self.local_types_length = at + name.len() + 1;
    }

    pub fn record_field_type(
        &mut self,
        record: &[u8],
        fields: Ty,
        field: &[u8],
    ) -> Result<Ty, Problem> {
        if !record.is_empty() && !field.is_empty() && 2 + record.len() + 1 + field.len() <= NAME {
            let mut fk = [0u8; NAME];
            fk[..2].copy_from_slice(b"f/");
            fk[2..2 + record.len()].copy_from_slice(record);
            fk[2 + record.len()] = b'.';
            fk[3 + record.len()..3 + record.len() + field.len()].copy_from_slice(field);
            let e = self
                .scope
                .item(&mut self.system, &fk[..3 + record.len() + field.len()])?;
            if e.item == Item::Value && e.ty != UNKNOWN {
                return Ok(e.ty);
            }
        }
        self.field_type(fields, field)
    }

    fn record_region(&mut self, params: &[u8], rt: Ty) -> Result<Ty, Problem> {
        let r = self.text(rt);
        let t = r.get();
        let key = b":region ";
        let mut i = 0;
        while i + key.len() <= t.len() && &t[i..i + key.len()] != key {
            i += 1;
        }
        if i + key.len() > t.len() || !params.starts_with(b"[self (lease ") {
            return Ok(rt);
        }
        let start = i + key.len();
        let mut end = start;
        while end < t.len() && t[end] != b')' && t[end] != b' ' {
            end += 1;
        }
        let name = &t[start..end];
        if name == b"static" || has_region(params, name) {
            return Ok(rt);
        }
        let mut out = [0u8; TYPE];
        let mut w = TextBuf::new(&mut out);
        put(&mut w, &t[..i]);
        put(&mut w, b":from self");
        put(&mut w, &t[end..]);
        let l = w.len();
        self.tys.intern(&mut self.system, &out[..l])
    }

    fn scan_type(&mut self, word: &[u8], name: &[u8]) -> Result<(), Problem> {
        let is_type =
            word == b"record" || word == b"variant" || word == b"enum" || word == b"deftype";
        if !is_type || name.is_empty() || name.len() + 2 > NAME || name.contains(&b'.') {
            return Ok(());
        }
        let mut key = [0u8; NAME];
        key[..2].copy_from_slice(b"k/");
        key[2..2 + name.len()].copy_from_slice(name);
        let index = self.contract_index;
        self.scope.define(
            &mut self.system,
            &key[..2 + name.len()],
            Item::Value,
            UNKNOWN,
            index,
        )
    }

    pub(super) fn signature(&mut self, params: u32, result: u32) -> Result<(Ty, Ty), Problem> {
        let mut text = [0u8; TYPE];
        let mut w = TextBuf::new(&mut text);
        put(&mut w, b"[");
        let mut at = self.node(params)?.first;
        let mut first = true;
        while at != NO_NODE {
            if !first {
                put(&mut w, b" ");
            }
            first = false;
            let mut name = [0u8; NAME];
            let nl = self.word(at, &mut name)?;
            put(&mut w, &name[..nl]);
            put(&mut w, b" ");
            let t = self.next(at)?;
            let ty = self.type_of_type(t)?;
            let x = self.text(ty);
            put(&mut w, x.get());
            at = self.next(t)?;
        }
        put(&mut w, b"]");
        let pl = w.len();
        let pt = self.tys.intern(&mut self.system, &text[..pl])?;
        let rt = self.type_of_type(result)?;
        let from = lifetimes::elide(&text[..pl]);
        let rt = {
            let from_slice: &[u8] = match from {
                Some((a, b)) => &text[a..b],
                None => b"",
            };
            let r = self.text(rt);
            if !from_slice.is_empty()
                || cap_common::text::words::find(r.get(), b":region _").is_some()
            {
                let mut out = [0u8; TYPE];
                let mut w = TextBuf::new(&mut out);
                let multi = lifetimes::lease_count(&text[..pl]) >= 2;
                lifetimes::region(r.get(), from_slice, multi, &mut w);
                let l = w.len();
                self.tys.intern(&mut self.system, &out[..l])?
            } else {
                rt
            }
        };
        let rt = self.record_region(&text[..pl], rt)?;
        let rt = self.unconstrained_regions(&text[..pl], rt)?;
        let rt = self.slice_result(rt)?;
        Ok((pt, rt))
    }

    fn slice_result(&mut self, rt: Ty) -> Result<Ty, Problem> {
        let r = self.resolve(rt)?;
        if !self.tys.is(&mut self.system, r, b"lease") {
            return Ok(rt);
        }
        let inner = self.tys.element(&mut self.system, r, 2)?;
        let i = self.resolve(inner)?;
        if self.tys.is(&mut self.system, i, b"slice") {
            return Ok(i);
        }
        Ok(rt)
    }

    fn unconstrained_regions(&mut self, params: &[u8], rt: Ty) -> Result<Ty, Problem> {
        if rt == UNKNOWN {
            return Ok(rt);
        }
        let r = self.text(rt);
        let b = r.get();
        if cap_common::text::words::find(b, b":region ").is_none() {
            return Ok(rt);
        }
        let mut out = [0u8; TYPE];
        let mut w = TextBuf::new(&mut out);
        let mut changed = false;
        let mut i = 0;
        while i < b.len() {
            if i + 8 <= b.len() && &b[i..i + 8] == b":region " {
                put(&mut w, b":region ");
                i += 8;
                let start = i;
                while i < b.len() && b[i] != b' ' && b[i] != b')' && b[i] != b']' {
                    i += 1;
                }
                let rname = &b[start..i];
                if !rname.is_empty() && rname != b"static" && rname != b"_" && rname.len() + 8 <= 64
                {
                    let mut pat = [0u8; 64];
                    pat[..8].copy_from_slice(b":region ");
                    pat[8..8 + rname.len()].copy_from_slice(rname);
                    if cap_common::text::words::find(params, &pat[..8 + rname.len()]).is_none() {
                        put(&mut w, b"static");
                        changed = true;
                        continue;
                    }
                }
                put(&mut w, rname);
            } else {
                put(&mut w, &b[i..i + 1]);
                i += 1;
            }
        }
        if !changed {
            return Ok(rt);
        }
        let l = w.len();
        self.tys.intern(&mut self.system, &out[..l])
    }

    fn write_fields(
        &mut self,
        vector: u32,
        cases: bool,
        record: &[u8],
        w: &mut TextBuf,
    ) -> Result<bool, Problem> {
        let mut tuple = false;
        put(w, b"[");
        let mut at = self.node(vector)?.first;
        let mut first = true;
        while at != NO_NODE {
            if !first {
                put(w, b" ");
            }
            first = false;
            let mut name = [0u8; NAME];
            let nl = self.word(at, &mut name)?;
            if nl > 0 && name[0].is_ascii_digit() {
                tuple = true;
            }
            put(w, &name[..nl]);
            put(w, b" ");
            let t = self.next(at)?;
            if cases {
                self.write_fields(t, false, b"", w)?;
            } else {
                let ty = self.type_of_type(t)?;
                if !record.is_empty() && nl > 0 && 2 + record.len() + 1 + nl <= NAME {
                    let mut fk = [0u8; NAME];
                    fk[..2].copy_from_slice(b"f/");
                    fk[2..2 + record.len()].copy_from_slice(record);
                    fk[2 + record.len()] = b'.';
                    fk[3 + record.len()..3 + record.len() + nl].copy_from_slice(&name[..nl]);
                    self.scope.define(
                        &mut self.system,
                        &fk[..3 + record.len() + nl],
                        Item::Value,
                        ty,
                        0,
                    )?;
                    if !self.own && !self.refixing && self.origin != UNKNOWN {
                        let o = self.text(self.origin);
                        let ol = o.length;
                        if 2 + ol + 1 + record.len() + 1 + nl <= NAME {
                            let mut fko = [0u8; NAME];
                            fko[..2].copy_from_slice(b"f/");
                            fko[2..2 + ol].copy_from_slice(o.get());
                            fko[2 + ol] = b'.';
                            fko[3 + ol..3 + ol + record.len()].copy_from_slice(record);
                            fko[3 + ol + record.len()] = b'.';
                            fko[4 + ol + record.len()..4 + ol + record.len() + nl]
                                .copy_from_slice(&name[..nl]);
                            self.scope.define(
                                &mut self.system,
                                &fko[..4 + ol + record.len() + nl],
                                Item::Value,
                                ty,
                                0,
                            )?;
                        }
                    }
                }
                let x = self.text(ty);
                put(w, x.get());
            }
            at = self.next(t)?;
            if self.is_map(at)? {
                at = self.next(at)?;
            }
        }
        put(w, b"]");
        Ok(tuple)
    }
}

fn has_region(text: &[u8], name: &[u8]) -> bool {
    let key = b":region ";
    let mut i = 0;
    while i + key.len() + name.len() <= text.len() {
        let at = i + key.len();
        if &text[i..at] == key
            && &text[at..at + name.len()] == name
            && (at + name.len() == text.len()
                || text[at + name.len()] == b')'
                || text[at + name.len()] == b' ')
        {
            return true;
        }
        i += 1;
    }
    false
}
