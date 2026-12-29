// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::node::NO_NODE;
use cap_common::text::text_buf::TextBuf;

use crate::bindings::Bindings;
use crate::instance::{ instance_name, is_instance, member_name, substitute, unify};
use crate::problem::Problem;
use crate::scope::item::Item;
use crate::tys::{TYPE, Ty, UNKNOWN, closer, datum_end, element, opener, space, put};

use super::{NAME, Typing, nodes_error};

pub const BODIES: usize = 16384;
pub const QUEUE: usize = 4096;
const ROUNDS: u32 = 64;

impl Typing {
    fn bound_type(&mut self, text: &[u8], b: &Bindings) -> Result<Ty, Problem> {
        let mut bound = [0u8; TYPE];
        let mut w = TextBuf::new(&mut bound);
        substitute(text, b, &mut w);
        let l = w.len();
        let mut concrete = [0u8; TYPE];
        let mut cw = TextBuf::new(&mut concrete);
        self.concrete_instances(&bound[..l], &mut cw)?;
        let cl = cw.len();
        self.tys.intern(&mut self.system, &concrete[..cl])
    }

    pub(super) fn concrete_instances(
        &mut self,
        text: &[u8],
        w: &mut TextBuf,
    ) -> Result<(), Problem> {
        let head = b"(instance ";
        let mut i = 0;
        while i < text.len() {
            if !text[i..].starts_with(head) {
                put(w, &text[i..i + 1]);
                i += 1;
                continue;
            }
            let end = datum_end(text, i);
            let list = &text[i..end];
            let mut inner = [0u8; TYPE];
            let mut iw = TextBuf::new(&mut inner);
            put(&mut iw, b"(instance");
            let mut k = 1;
            while let Some((x, y)) = element(list, k) {
                put(&mut iw, b" ");
                self.concrete_instances(&list[x..y], &mut iw)?;
                k += 1;
            }
            put(&mut iw, b")");
            let il = iw.len();
            let parts = &inner[..il];
            let mut name = [0u8; NAME];
            let mut nl = 0;
            if let Some((x, y)) = element(parts, 1)
                && y - x <= NAME
            {
                name[..y - x].copy_from_slice(&parts[x..y]);
                nl = y - x;
            }
            let key = self.key(b"gn/", &name[..nl]);
            let gn = self.scope.item(&mut self.system, &key.0[..key.1])?;
            let names = self.text(gn.ty);
            let mut b = Bindings::of(names.get());
            let mut ok = nl > 0 && gn.item == Item::Value;
            let mut k = 2;
            let mut p = 0;
            while ok && let Some((x, y)) = element(parts, k) {
                if parts[x] == b':' {
                    k += 2;
                    continue;
                }
                ok = p < b.count && self.known_type(&parts[x..y])? && b.bind(p, &parts[x..y]);
                p += 1;
                k += 1;
            }
            let mut made = false;
            if ok && b.unbound().is_none() {
                made = self.struct_instance_of(&name[..nl], &b, w)?;
            }
            if !made {
                put(w, parts);
            }
            i = end;
        }
        Ok(())
    }

    fn deduce(
        &mut self,
        pattern: &[u8],
        after: usize,
        first: u32,
        map: bool,
        b: &mut Bindings,
    ) -> Result<(), Problem> {
        let mut pass = 0;
        while pass < 2 {
            let mut at = first;
            let mut k = after;
            while at != NO_NODE && b.unbound().is_some() {
                let (slot, value) = if map {
                    let mut key = [0u8; NAME];
                    let kl = self.word(at, &mut key)?;
                    let value = self.next(at)?;
                    (field_slot(pattern, &key[..kl]), value)
                } else {
                    (element(pattern, 2 * k + 1), at)
                };
                if value == NO_NODE {
                    break;
                }
                if let Some((x, y)) = slot {
                    let pat = &pattern[x..y];
                    let hint = if pat.starts_with(b"(array ")
                        && let Some((ex, ey)) = element(pat, 1)
                        && b.find(&pat[ex..ey]).is_none()
                    {
                        self.tys.intern(&mut self.system, pat)?
                    } else {
                        UNKNOWN
                    };
                    self.dry += 1;
                    let mark = self.out.mark();
                    let t = self.expression(value, hint);
                    self.out.truncate(mark);
                    self.dry -= 1;
                    let t = t?;
                    let literal = t == self.integer;
                    if t != UNKNOWN && (pass == 1) == literal {
                        let t = if literal { self.tys.i32_ } else { t };
                        self.deduce_one(pat, t, b, false)?;
                    }
                }
                at = self.next(value)?;
                k += 1;
            }
            pass += 1;
        }
        Ok(())
    }

    fn deduce_one(
        &mut self,
        pattern: &[u8],
        actual: Ty,
        b: &mut Bindings,
        receiver: bool,
    ) -> Result<(), Problem> {
        let at = self.text(actual);
        let mut expanded = [0u8; TYPE];
        let mut w = TextBuf::new(&mut expanded);
        self.expand_instances(at.get(), &mut w)?;
        let el = w.len();
        let actual = &expanded[..el];
        let mut trial = *b;
        if unify(pattern, actual, &mut trial) {
            *b = trial;
            return Ok(());
        }
        if !receiver {
            return Ok(());
        }
        if let Some(inner) = lease_inner(pattern) {
            let mut trial = *b;
            if unify(inner, actual, &mut trial) {
                *b = trial;
                return Ok(());
            }
        }
        if let Some(inner) = lease_inner(actual) {
            let mut trial = *b;
            if unify(pattern, inner, &mut trial) {
                *b = trial;
            }
        }
        Ok(())
    }

    fn expand_instances(&mut self, text: &[u8], w: &mut TextBuf) -> Result<(), Problem> {
        let mut i = 0;
        while i < text.len() {
            let c = text[i];
            if space(c) || opener(c) || closer(c) {
                put(w, &text[i..i + 1]);
                i += 1;
                continue;
            }
            let end = datum_end(text, i);
            let end = if end > i { end } else { i + 1 };
            let word = &text[i..end];
            let mut done = false;
            if is_instance(word) {
                let key = self.key(b"gi/", word);
                let gi = self.scope.item(&mut self.system, &key.0[..key.1])?;
                if gi.item == Item::Value && gi.extra != UNKNOWN {
                    let made = self.text(gi.extra);
                    self.expand_instances(made.get(), w)?;
                    done = true;
                }
            }
            if !done {
                put(w, word);
            }
            i = end;
        }
        Ok(())
    }

    pub(super) fn gather_template(&mut self, name: &[u8], map: u32) -> Result<(), Problem> {
        if !self.own || map == NO_NODE || !self.is_map(map)? {
            return Ok(());
        }
        let kind = self.entry_value(map, b":kind")?;
        let mut k = [0u8; NAME];
        let kl = self.word(kind, &mut k)?;
        let class = &k[..kl] == b":class";
        let member = &k[..kl] == b":member";
        if !class && !member && &k[..kl] != b":function" {
            return Ok(());
        }
        let params = self.next(map)?;
        let body = self.next(params)?;
        if body == NO_NODE {
            return Ok(());
        }
        let bname = self.child(body, 1)?;
        let after = self.next(bname)?;
        let fparams = if self.is_map(after)? {
            self.next(after)?
        } else {
            after
        };
        self.enter_module_of(name)?;
        let (pt, rt) = if class {
            let (t, tuple) = self.fields(fparams, false, b"")?;
            (t, if tuple { 1 } else { 0 })
        } else {
            let result = self.next(fparams)?;
            self.signature(fparams, result)?
        };
        self.here_length = 0;
        let mut names = [0u8; TYPE];
        let mut w = TextBuf::new(&mut names);
        let mut own_type = [0u8; TYPE];
        let mut sw = TextBuf::new(&mut own_type);
        let mut impl_count = 0;
        if member {
            let of = self.entry_value(map, b":of")?;
            let mut o = [0u8; NAME];
            let ol = self.word(of, &mut o)?;
            put(&mut sw, b"(instance ");
            put(&mut sw, &o[..ol]);
        }
        let mut at = self.node(params)?.first;
        while at != NO_NODE {
            let n = self.child(at, 1)?;
            let mut t = [0u8; NAME];
            let l = self.word(n, &mut t)?;
            if !w.is_empty() {
                put(&mut w, b" ");
            }
            put(&mut w, &t[..l]);
            let mut pm = self.next(n)?;
            if pm != NO_NODE && !self.is_map(pm)? {
                pm = self.next(pm)?;
            }
            if member
                && pm != NO_NODE
                && self.is_map(pm)?
                && self.entry_value(pm, b":rust/impl")? != NO_NODE
            {
                put(&mut sw, b" ");
                put(&mut sw, &t[..l]);
                impl_count += 1;
            }
            at = self.next(at)?;
        }
        put(&mut sw, b")");
        let sl = sw.len();
        let nl = w.len();
        let names_ty = self.tys.intern(&mut self.system, &names[..nl])?;
        if member {
            let st = self.tys.intern(&mut self.system, &own_type[..sl])?;
            let key = self.key(b"gm/", name);
            self.scope.define(
                &mut self.system,
                &key.0[..key.1],
                Item::Value,
                st,
                impl_count,
            )?;
        }
        let mark = self.out.mark();
        self.copy(body)?;
        let start = self.bodies_length;
        let length = {
            let text = self.out.since(mark);
            if start + text.len() > BODIES {
                0
            } else {
                self.bodies[start..start + text.len()].copy_from_slice(text);
                text.len()
            }
        };
        self.out.truncate(mark);
        if length == 0 {
            return Ok(());
        }
        self.bodies_length += length;
        let key = self.key(if class { b"gc/" } else { b"g/" }, name);
        self.scope
            .define(&mut self.system, &key.0[..key.1], Item::Value, pt, rt)?;
        let key = self.key(b"gn/", name);
        self.scope
            .define(&mut self.system, &key.0[..key.1], Item::Value, names_ty, 0)?;
        let key = self.key(b"gb/", name);
        self.scope.define(
            &mut self.system,
            &key.0[..key.1],
            Item::Value,
            start as Ty,
            length as u32,
        )
    }

    pub(super) fn generic_call(
        &mut self,
        name: &[u8],
        first: u32,
        explicit: u32,
    ) -> Result<Option<Ty>, Problem> {
        self.instance_call(name, first, explicit, None)
    }

    pub(super) fn generic_struct(
        &mut self,
        name: &[u8],
        out: &mut [u8; NAME],
    ) -> Result<usize, Problem> {
        let mut k = 0;
        while k < 2 {
            let mut w = TextBuf::new(out);
            if k == 1 {
                let hl = self.here_length;
                if hl == 0 {
                    break;
                }
                let mut here = [0u8; NAME];
                here[..hl].copy_from_slice(&self.here[..hl]);
                put(&mut w, &here[..hl]);
                put(&mut w, b".");
            }
            put(&mut w, name);
            let l = w.len();
            if !name.is_empty() && l < NAME {
                let mut n = [0u8; NAME];
                n[..l].copy_from_slice(&out[..l]);
                let key = self.key(b"gc/", &n[..l]);
                if self.scope.item(&mut self.system, &key.0[..key.1])?.item == Item::Value {
                    return Ok(l);
                }
            }
            k += 1;
        }
        let mut own = [0u8; NAME];
        let ol = self.own_path(name, &mut own)?;
        if ol > 0 && ol != name.len() {
            return self.generic_struct(&own[..ol], out);
        }
        Ok(0)
    }

    fn instance_call(
        &mut self,
        name: &[u8],
        first: u32,
        explicit: u32,
        receiver: Option<(u64, Ty)>,
    ) -> Result<Option<Ty>, Problem> {
        let key = self.key(b"g/", name);
        let g = self.scope.item(&mut self.system, &key.0[..key.1])?;
        if g.item != Item::Value {
            return Ok(None);
        }
        let key = self.key(b"gn/", name);
        let gn = self.scope.item(&mut self.system, &key.0[..key.1])?;
        let names = self.text(gn.ty);
        let mut b = Bindings::of(names.get());
        if explicit != NO_NODE {
            let template = self.child(explicit, 1)?;
            let mut at = self.next(template)?;
            let mut k = 0;
            while at != NO_NODE && k < b.count {
                let t = self.type_of_type(at)?;
                let x = self.text(t);
                b.bind(k, x.get());
                at = self.next(at)?;
                k += 1;
            }
        }
        let pattern = self.text(g.ty);
        let mut after = 0;
        if let Some((_, rt)) = receiver {
            if let Some((x, y)) = element(pattern.get(), 1) {
                self.deduce_one(&pattern.get()[x..y], rt, &mut b, true)?;
            }
            after = 1;
        }
        self.deduce(pattern.get(), after, first, false, &mut b)?;
        if let Some(k) = b.unbound() {
            let mut p = [0u8; 64];
            let pl = b.name(k).len();
            p[..pl].copy_from_slice(b.name(k));
            self.outside(&[
                b"a call of generic `",
                name,
                b"` whose type parameter `",
                &p[..pl],
                b"` is not deduced (write it with `::<T>`)",
            ]);
            return Ok(None);
        }
        let mut mangled = [0u8; NAME];
        let mut w = TextBuf::new(&mut mangled);
        let module = self.text(self.unit);
        let key = self.key(b"gm/", name);
        let gm = self.scope.item(&mut self.system, &key.0[..key.1])?;
        let named = if gm.item == Item::Value {
            let own = self.text(gm.ty);
            let mut text = [0u8; TYPE];
            let mut sw = TextBuf::new(&mut text);
            substitute(own.get(), &b, &mut sw);
            let l = sw.len();
            let mut concrete = [0u8; TYPE];
            let mut cw = TextBuf::new(&mut concrete);
            self.concrete_instances(&text[..l], &mut cw)?;
            let cl = cw.len();
            member_name(
                module.get(),
                name,
                &concrete[..cl],
                &b,
                gm.extra as usize,
                &mut w,
            )
        } else {
            instance_name(true, module.get(), name, &b, &mut w)
        };
        if !named || w.len() >= NAME {
            self.outside(&[
                b"an instance of `",
                name,
                b"` over a type argument with no v0 name here (a pointer, an array or another module's type)",
            ]);
            return Ok(None);
        }
        let ml = w.len();
        let pt = self.bound_type(pattern.get(), &b)?;
        let result = self.text(g.extra);
        let rt = self.bound_type(result.get(), &b)?;
        if self.dry == 0
            && self.scope.item(&mut self.system, &mangled[..ml])?.item != Item::Function
        {
            self.scope
                .define(&mut self.system, &mangled[..ml], Item::Function, pt, rt)?;
            self.queue_instance(&mangled[..ml], name, &b)?;
        }
        if let Some((mark, have)) = receiver {
            let params = self.text(pt);
            let self_type = match element(params.get(), 1) {
                Some((x, y)) => self.tys.intern(&mut self.system, &params.get()[x..y])?,
                None => UNKNOWN,
            };
            self.adjust(mark, have, self_type)?;
            let mut head = [0u8; NAME + 2];
            head[0] = b'(';
            head[1..1 + ml].copy_from_slice(&mangled[..ml]);
            head[1 + ml] = b' ';
            self.out.insert(mark, &head[..2 + ml])?;
            let rest = self.after_self(pt)?;
            self.arguments(first, rest, true)?;
            self.write(b")")?;
            return Ok(Some(rt));
        }
        if explicit != NO_NODE {
            self.write(b"^{:rust/turbofish true} ")?;
        }
        self.write(b"(")?;
        self.write(&mangled[..ml])?;
        self.arguments(first, pt, true)?;
        self.write(b")")?;
        Ok(Some(rt))
    }

    fn known_type(&mut self, t: &[u8]) -> Result<bool, Problem> {
        if t.is_empty() || t[0] == b'(' || !t[0].is_ascii_uppercase() {
            return Ok(true);
        }
        let e = self.scope.item(&mut self.system, t)?;
        Ok(e.item == Item::Record
            || e.item == Item::Enum
            || e.item == Item::Variant
            || e.item == Item::Alias)
    }

    pub(super) fn member_call(
        &mut self,
        name: &[u8],
        mark: u64,
        receiver: Ty,
        first: u32,
    ) -> Result<Option<Ty>, Problem> {
        self.instance_call(name, first, NO_NODE, Some((mark, receiver)))
    }

    fn queue_instance(&mut self, mangled: &[u8], name: &[u8], b: &Bindings) -> Result<(), Problem> {
        let mut line = [0u8; QUEUE];
        let mut w = TextBuf::new(&mut line);
        put(&mut w, mangled);
        put(&mut w, b"\t");
        put(&mut w, name);
        let mut k = 0;
        while k < b.count {
            put(&mut w, b"\t");
            put(&mut w, b.value(k));
            k += 1;
        }
        put(&mut w, b"\n");
        let l = w.len();
        if self.queue_length + l > QUEUE {
            return Err(Problem::Full);
        }
        self.queue[self.queue_length..self.queue_length + l].copy_from_slice(&line[..l]);
        self.queue_length += l;
        Ok(())
    }

    pub(super) fn struct_instance(&mut self, index: u32, w: &mut TextBuf) -> Result<bool, Problem> {
        let name_at = self.child(index, 1)?;
        let mut written = [0u8; NAME];
        let wl = self.word(name_at, &mut written)?;
        let mut name = [0u8; NAME];
        let nl = self.generic_struct(&written[..wl], &mut name)?;
        if nl == 0 {
            return Ok(false);
        }
        let key = self.key(b"gn/", &name[..nl]);
        let gn = self.scope.item(&mut self.system, &key.0[..key.1])?;
        let names = self.text(gn.ty);
        let mut b = Bindings::of(names.get());
        let mut at = self.next(name_at)?;
        let mut k = 0;
        while at != NO_NODE {
            let t = self.type_of_type(at)?;
            let tt = self.text(t);
            if t == UNKNOWN || !self.known_type(tt.get())? || k >= b.count || !b.bind(k, tt.get()) {
                return Ok(false);
            }
            k += 1;
            at = self.next(at)?;
        }
        if b.unbound().is_some() {
            return Ok(false);
        }
        self.struct_instance_of(&name[..nl], &b, w)
    }

    fn struct_instance_of(
        &mut self,
        name: &[u8],
        b: &Bindings,
        w: &mut TextBuf,
    ) -> Result<bool, Problem> {
        let key = self.key(b"gc/", name);
        let gc = self.scope.item(&mut self.system, &key.0[..key.1])?;
        if gc.item != Item::Value {
            return Ok(false);
        }
        let mut mangled = [0u8; NAME];
        let mut mw = TextBuf::new(&mut mangled);
        let module = self.text(self.unit);
        if !instance_name(false, module.get(), name, b, &mut mw) || mw.len() >= NAME {
            return Ok(false);
        }
        let ml = mw.len();
        let e = self.scope.item(&mut self.system, &mangled[..ml])?;
        let key = self.key(b"gw/", &mangled[..ml]);
        if self.gathering == 0
            && self.scope.item(&mut self.system, &key.0[..key.1])?.item != Item::Value
        {
            self.scope
                .define(&mut self.system, &key.0[..key.1], Item::Value, UNKNOWN, 0)?;
            self.queue_instance(&mangled[..ml], name, b)?;
        }
        if e.item != Item::Record {
            let fields = self.text(gc.ty);
            let mut text = [0u8; TYPE];
            let mut fw = TextBuf::new(&mut text);
            substitute(fields.get(), b, &mut fw);
            let l = fw.len();
            let ft = self.tys.intern(&mut self.system, &text[..l])?;
            self.scope
                .define(&mut self.system, &mangled[..ml], Item::Record, ft, gc.extra)?;
            let mut made = [0u8; TYPE];
            let mut iw = TextBuf::new(&mut made);
            put(&mut iw, b"(instance ");
            put(&mut iw, name);
            let mut k = 0;
            while k < b.count {
                put(&mut iw, b" ");
                put(&mut iw, b.value(k));
                k += 1;
            }
            put(&mut iw, b")");
            let il = iw.len();
            let it = self.tys.intern(&mut self.system, &made[..il])?;
            let key = self.key(b"gi/", &mangled[..ml]);
            let tn = self.tys.intern(&mut self.system, name)?;
            self.scope
                .define(&mut self.system, &key.0[..key.1], Item::Value, tn, it)?;
        }
        put(w, &mangled[..ml]);
        Ok(true)
    }

    pub(super) fn template_literal(
        &mut self,
        name: &[u8],
        ty: Ty,
        want: Ty,
        map: u32,
    ) -> Result<Ty, Problem> {
        let key = self.key(b"gc/", name);
        let gc = self.scope.item(&mut self.system, &key.0[..key.1])?;
        if gc.item != Item::Value {
            return Ok(ty);
        }
        if want != UNKNOWN {
            let wt = self.text(want);
            let key = self.key(b"gi/", wt.get());
            let gi = self.scope.item(&mut self.system, &key.0[..key.1])?;
            if gi.item == Item::Value && self.text(gi.ty).get() == name {
                return Ok(want);
            }
        }
        let key = self.key(b"gn/", name);
        let gn = self.scope.item(&mut self.system, &key.0[..key.1])?;
        let names = self.text(gn.ty);
        let mut b = Bindings::of(names.get());
        let fields = self.text(gc.ty);
        let first = if map == NO_NODE {
            NO_NODE
        } else {
            self.node(map)?.first
        };
        self.deduce(fields.get(), 0, first, true, &mut b)?;
        let mut mangled = [0u8; NAME];
        let mut w = TextBuf::new(&mut mangled);
        if b.unbound().is_none() && self.struct_instance_of(name, &b, &mut w)? {
            let ml = w.len();
            return self.tys.intern(&mut self.system, &mangled[..ml]);
        }
        self.outside(&[
            b"a literal of generic struct `",
            name,
            b"` whose type its fields do not deduce (write it: `let p: Pair<u32> = Pair { .. }`)",
        ]);
        Ok(ty)
    }

    pub(super) fn write_instances(&mut self, mark: u64) -> Result<(), Problem> {
        let mut rounds = 0;
        let mut at = mark;
        while self.queue_length > 0 {
            if rounds == ROUNDS {
                self.outside(&[b"more than 64 instances made from one form"]);
                self.queue_length = 0;
                return Ok(());
            }
            rounds += 1;
            let mut line = [0u8; QUEUE];
            let mut end = 0;
            while end < self.queue_length && self.queue[end] != b'\n' {
                end += 1;
            }
            line[..end].copy_from_slice(&self.queue[..end]);
            self.queue.copy_within(end + 1..self.queue_length, 0);
            self.queue_length -= end + 1;
            let mut fields = [(0usize, 0usize); 2 + crate::bindings::PARAMETERS];
            let mut count = 0;
            let mut a = 0;
            let mut i = 0;
            while i <= end && count < fields.len() {
                if i == end || line[i] == b'\t' {
                    fields[count] = (a, i);
                    count += 1;
                    a = i + 1;
                }
                i += 1;
            }
            if count < 2 {
                continue;
            }
            let mangled = &line[fields[0].0..fields[0].1];
            let name = &line[fields[1].0..fields[1].1];
            let key = self.key(b"gn/", name);
            let gn = self.scope.item(&mut self.system, &key.0[..key.1])?;
            let names = self.text(gn.ty);
            let mut b = Bindings::of(names.get());
            let mut k = 0;
            while k + 2 < count && k < b.count {
                b.bind(k, &line[fields[k + 2].0..fields[k + 2].1]);
                k += 1;
            }
            let key = self.key(b"gb/", name);
            let gb = self.scope.item(&mut self.system, &key.0[..key.1])?;
            let (start, length) = (gb.ty as usize, gb.extra as usize);
            let key = self.key(b"gc/", name);
            let class = self.scope.item(&mut self.system, &key.0[..key.1])?.item == Item::Value;
            let mut body = [0u8; BODIES];
            let mut w = TextBuf::new(&mut body);
            let text = &self.bodies[start..start + length];
            let mut n = 0;
            while n < text.len() && text[n] != b' ' {
                n += 1;
            }
            let mut after = n + 1;
            while after < text.len() && text[after] != b' ' && text[after] != b'\n' {
                after += 1;
            }
            put(&mut w, &text[..n + 1]);
            put(&mut w, mangled);
            let mut rest = &text[after..];
            if class {
                put(&mut w, b" {:rust/instance (instance ");
                put(&mut w, name);
                let mut k = 0;
                while k < b.count {
                    put(&mut w, b" ");
                    put(&mut w, b.value(k));
                    k += 1;
                }
                put(&mut w, b")");
                if rest.starts_with(b" {") {
                    put(&mut w, b", ");
                    rest = &rest[2..];
                } else {
                    put(&mut w, b"}");
                }
            }
            substitute(rest, &b, &mut w);
            let bl = w.len();
            if bl >= BODIES {
                self.outside(&[b"an instance's body longer than 16384 bytes"]);
                continue;
            }
            if class {
                self.out.insert(at, &body[..bl])?;
                self.out.insert(at + bl as u64, b"\n")?;
                at += bl as u64 + 1;
                continue;
            }
            let e = self.scope.item(&mut self.system, mangled)?;
            let pt = self.text(e.ty);
            let rt = self.text(e.extra);
            let mut declaration = [0u8; 3 * TYPE];
            let mut w = TextBuf::new(&mut declaration);
            put(&mut w, b"(declare ");
            put(&mut w, mangled);
            put(&mut w, b" ");
            put(&mut w, pt.get());
            put(&mut w, b" ");
            put(&mut w, rt.get());
            put(&mut w, b")\n");
            let dl = w.len();
            self.out.insert(at, &declaration[..dl])?;
            at += dl as u64;
            let directory_length = self.directory_length;
            let directory = self.directory;
            let mut reader = match Builtin::open(
                &mut self.system,
                &directory[..directory_length],
                &body[..bl],
            ) {
                Ok(r) => r,
                Err(e) => return Err(nodes_error(e)),
            };
            let read = reader.run(&mut self.system, &mut self.nodes);
            self.instance_of = self.tys.intern(&mut self.system, name)?;
            let written = match read {
                Ok(true) => self.form(0),
                Ok(false) => Ok(()),
                Err(e) => Err(nodes_error(e)),
            };
            self.instance_of = UNKNOWN;
            reader.input.finish();
            self.system.close(reader.input.source());
            written?;
            self.write(b"\n")?;
        }
        Ok(())
    }
}

fn field_slot(fields: &[u8], key: &[u8]) -> Option<(usize, usize)> {
    if key.len() < 2 {
        return None;
    }
    let mut k = 0;
    while let Some((a, b)) = element(fields, k) {
        if fields[a..b] == key[1..] {
            return element(fields, k + 1);
        }
        k += 2;
    }
    None
}

fn lease_inner(text: &[u8]) -> Option<&[u8]> {
    let (a, b) = element(text, 0)?;
    if &text[a..b] != b"lease" {
        return None;
    }
    let (x, y) = element(text, 2)?;
    Some(&text[x..y])
}
