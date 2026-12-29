// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_infer::text::{Name, Text};

use crate::typing::fault::Fault;
use crate::typing::source::{child, first, is_head, is_map, is_vector, lookup, next, symbol};
use crate::typing::types::{Kind, Type, Types};

use super::Typing;
use super::emit::cap_name;
use super::state::Local;

pub const COUNTED_ONE_BIT: u8 = 0x40;
pub const INITIALIZES_BIT: u8 = 0x80;
pub const OWN: u8 = 1;
pub const POINTER: u8 = 0;
pub const READ: u8 = 2;
pub const WRITE: u8 = 3;
const CONVERSION: u8 = 1;
const ELLIPSIS: u8 = 0;
const EXACT: u8 = 4;
const PROMOTION: u8 = 2;
const QUALIFICATION: u8 = 3;
const RANKED: usize = 16;

impl Types {
    pub fn owner(&mut self, to: u32, owner: u8) -> Result<u32, Fault> {
        if owner == READ || owner == WRITE {
            let te = self.get(self.plain(to));
            if te.kind == Kind::Pointer && (te.owner == READ || te.owner == WRITE) {
                return Ok(to);
            }
        }
        let p = self.pointer(to)?;
        if owner == POINTER {
            return Ok(p);
        }
        let mut t: Type = self.get(p);
        t.owner = owner;
        self.intern(&t)
    }

    pub(crate) fn spell_owner(&self, e: &Type, out: &mut Text) {
        out.put(match e.owner {
            OWN => b"(own ",
            READ => b"(lease read ",
            _ => b"(lease write ",
        });
        self.spell(e.inner, out);
        out.put(b")");
    }
}

impl Typing {
    pub fn cpp_cast_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ty: u32,
        x: u32,
        t: u32,
    ) -> Result<bool, Fault> {
        if !self.cpp {
            return Ok(false);
        }
        let levels = self.cpp_const_levels(system, nodes, ty)? & !1;
        if levels == 0 {
            if self.types.get(t).kind == Kind::Pointer && is_head(system, nodes, x, b"addr-of")? {
                let target = child(system, nodes, x, 1)?;
                if self.cpp_is_const(system, nodes, target)? {
                    self.w(system, b"(cast ")?;
                    self.spell(system, t)?;
                    self.w(system, b" ")?;
                    self.value(system, nodes, x, t)?;
                    self.w(system, b")")?;
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let mut meta = Text::new();
        put_const_levels(&mut meta, b"^{:cpp/const", levels);
        meta.put(b"} ");
        self.w(system, meta.get())?;
        let from = self.type_of(system, nodes, x)?;
        let from = self.decay(from)?;
        if !self.unconverted(from, t) && self.constant_value(system, nodes, x)? != Some(0) {
            self.value(system, nodes, x, t)?;
            return Ok(true);
        }
        self.w(system, b"(cast ")?;
        self.spell(system, t)?;
        self.w(system, b" ")?;
        self.value(system, nodes, x, t)?;
        self.w(system, b")")?;
        Ok(true)
    }

    pub fn cpp_const_levels(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<u32, Fault> {
        if !self.cpp {
            return Ok(0);
        }
        self.type_const_levels(system, nodes, t)
    }

    pub fn cpp_consts_of(&self, name: &Name, slot: usize) -> u32 {
        let b = cpp_const_bucket(name);
        let mut idx = self.cpp_const_heads[b];
        while idx != u16::MAX {
            if self.cpp_consts[idx as usize].0 == *name
                && slot < self.cpp_consts[idx as usize].1.len()
            {
                return (self.cpp_consts[idx as usize].1[slot]
                    & !(INITIALIZES_BIT | COUNTED_ONE_BIT)) as u32;
            }
            idx = self.cpp_const_next[idx as usize];
        }
        0
    }

    pub fn cpp_emit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
        a: u32,
        t: u32,
    ) -> Result<(), Fault> {
        if !self.cpp {
            return Err(self.construct(w));
        }
        let mut a = a;
        if w == b"borrow" || w == b"borrow-mut" {
            while is_head(system, nodes, a, b"comma")? || is_head(system, nodes, a, b"begin")? {
                let mut last = NO_NODE;
                let mut all_pure = true;
                let mut c = child(system, nodes, a, 1)?;
                while c != NO_NODE {
                    let nx = next(system, nodes, c)?;
                    if nx == NO_NODE {
                        last = c;
                    } else if !self.pure(system, nodes, c)? {
                        all_pure = false;
                        break;
                    }
                    c = nx;
                }
                if all_pure && last != NO_NODE {
                    a = last;
                } else {
                    break;
                }
            }
        }
        if w == b"borrow" || w == b"borrow-mut" {
            let at = self.type_of(system, nodes, a)?;
            let ae = self.types.get(at);
            if ae.kind == Kind::Pointer && (ae.owner == READ || ae.owner == WRITE) {
                let want_owner = if w == b"borrow" { READ } else { WRITE };
                if ae.owner == want_owner {
                    return self.emit(system, nodes, a);
                }
                self.w(system, b"(")?;
                self.w(system, w)?;
                self.w(system, b" (deref ")?;
                self.emit(system, nodes, a)?;
                return self.w(system, b"))");
            }
        }
        if (w == b"borrow" || w == b"borrow-mut") && is_head(system, nodes, a, b"if")? {
            let cond = child(system, nodes, a, 1)?;
            let then = next(system, nodes, cond)?;
            let els = next(system, nodes, then)?;
            if els != NO_NODE
                && self.cpp_is_place(system, nodes, then)?
                && self.cpp_is_place(system, nodes, els)?
            {
                let bw = if w == b"borrow-mut"
                    && (self.cpp_is_const(system, nodes, then)?
                        || self.cpp_is_const(system, nodes, els)?)
                {
                    b"borrow"
                } else {
                    w
                };
                self.w(system, b"(if ")?;
                self.condition(system, nodes, cond)?;
                self.w(system, b" (")?;
                self.w(system, bw)?;
                self.w(system, b" ")?;
                self.place(system, nodes, then)?;
                self.w(system, b") (")?;
                self.w(system, bw)?;
                self.w(system, b" ")?;
                self.place(system, nodes, els)?;
                return self.w(system, b"))");
            }
        }
        match w {
            b"move" if !self.cpp_is_place(system, nodes, a)? => self.emit(system, nodes, a),
            b"borrow" if !self.cpp_is_place(system, nodes, a)? => {
                self.w(system, b"(borrow ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b")")
            }
            b"move" | b"borrow" | b"borrow-mut" => {
                if (w == b"borrow" || w == b"borrow-mut") && is_head(system, nodes, a, b"set!")? {
                    let lhs = child(system, nodes, a, 1)?;
                    let bw = if w == b"borrow-mut" && self.cpp_is_const(system, nodes, lhs)? {
                        b"borrow"
                    } else {
                        w
                    };
                    self.w(system, b"(begin ")?;
                    self.emit(system, nodes, a)?;
                    self.w(system, b" (")?;
                    self.w(system, bw)?;
                    self.w(system, b" ")?;
                    self.place(system, nodes, lhs)?;
                    return self.w(system, b"))");
                }
                let w = if w == b"borrow-mut" && self.cpp_is_const(system, nodes, a)? {
                    b"borrow"
                } else {
                    w
                };
                self.w(system, b"(")?;
                self.w(system, w)?;
                self.w(system, b" ")?;
                self.place(system, nodes, a)?;
                self.w(system, b")")
            }
            b"zero-init" => {
                let x = self.ctype(system, nodes, a)?;
                self.zero(system, x)
            }
            b"forward" => {
                let n = next(system, nodes, a)?;
                self.emit(system, nodes, if n != NO_NODE { n } else { a })
            }
            b"borrow-rref" => {
                self.w(system, b"(borrow-mut ")?;
                self.place(system, nodes, a)?;
                self.w(system, b")")
            }
            b"noexcept-expr" => self.w(system, b"true"),
            b"throw" => {
                self.w(system, b"(throw ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b")")
            }
            b"rethrow" => self.w(system, b"(rethrow)"),
            b"cast.dynamic" => {
                let expr = next(system, nodes, a)?;
                self.w(system, b"(cast.dynamic ")?;
                self.spell(system, t)?;
                self.w(system, b" ")?;
                self.emit(system, nodes, expr)?;
                self.w(system, b")")
            }
            b"typeid" => {
                self.w(system, b"(typeid ")?;
                if self.cpp_is_type_operand(system, nodes, a)? {
                    let ty = self.ctype(system, nodes, a)?;
                    self.spell(system, ty)?;
                } else {
                    self.emit(system, nodes, a)?;
                }
                self.w(system, b")")
            }
            b"co-await" | b"coro-suspend" => {
                self.w(system, b"(co-await ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b")")
            }
            b"co-yield" => {
                self.w(system, b"(co-yield ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b")")
            }
            b"co-return" => {
                self.w(system, b"(co-return")?;
                if a != NO_NODE {
                    self.w(system, b" ")?;
                    self.emit(system, nodes, a)?;
                }
                self.w(system, b")")
            }
            b"coro-resume" | b"coro-destroy" | b"coro-done?" | b"coro-promise" => {
                self.w(system, b"(")?;
                self.w(system, w)?;
                self.w(system, b" ")?;
                self.emit(system, nodes, a)?;
                self.w(system, b")")
            }
            b"cap-alloc" => {
                let x = self.ctype(system, nodes, a)?;
                self.w(system, b"(cap-alloc ")?;
                self.spell(system, x)?;
                self.w(system, b")")
            }
            b"make" => self.make(system, nodes, a, t),
            _ => Err(self.construct(w)),
        }
    }

    pub fn cpp_fn_consts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
        result: bool,
        out: &mut Text,
    ) -> Result<(), Fault> {
        let at = if self.cpp {
            fn_reached(system, nodes, t)?
        } else {
            NO_NODE
        };
        if at == NO_NODE {
            return Ok(());
        }
        let mut entries = Text::new();
        let mut any = false;
        let params = child(system, nodes, at, 1)?;
        let mut c = first(system, nodes, params)?;
        while c != NO_NODE {
            let t = if symbol(system, nodes, c)?.is_some() {
                next(system, nodes, c)?
            } else {
                c
            };
            if t == NO_NODE {
                break;
            }
            let mask = self.cpp_const_levels(system, nodes, t)?;
            any |= mask != 0;
            put_const_levels(&mut entries, b"", mask);
            c = next(system, nodes, t)?;
        }
        if any {
            out.put(b", :cpp/fn-const [");
            out.put(&entries.get()[1..]);
            out.put(b"]");
        }
        let result_type = next(system, nodes, params)?;
        let mask = self.cpp_const_levels(system, nodes, result_type)?;
        if result && mask != 0 {
            out.put(b", ");
            put_const_levels(out, b":cpp/result-const", mask);
        }
        Ok(())
    }

    pub fn cpp_fn_result(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<u32, Fault> {
        let at = fn_reached(system, nodes, t)?;
        if at == NO_NODE {
            return Ok(NO_NODE);
        }
        let params = child(system, nodes, at, 1)?;
        next(system, nodes, params)
    }

    pub fn cpp_is_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if is_head(system, nodes, index, b"meta")? {
            let inner = child(system, nodes, index, 2)?;
            return self.cpp_is_place(system, nodes, inner);
        }
        if symbol(system, nodes, index)?.is_some() {
            return Ok(true);
        }
        Ok(is_head(system, nodes, index, b"deref")?
            || is_head(system, nodes, index, b"field")?
            || is_head(system, nodes, index, b"index")?)
    }

    pub fn cpp_kept_attributes(&self, name: &Name, slot: usize) -> &'static [u8] {
        let b = cpp_const_bucket(name);
        let mut idx = self.cpp_const_heads[b];
        while idx != u16::MAX {
            if self.cpp_consts[idx as usize].0 == *name
                && slot < self.cpp_consts[idx as usize].1.len()
            {
                let m = self.cpp_consts[idx as usize].1[slot];
                return match (m & INITIALIZES_BIT != 0, m & COUNTED_ONE_BIT != 0) {
                    (true, true) => b" {:initializes true, :counted-by 1}",
                    (true, false) => b" {:initializes true}",
                    (false, true) => b" {:counted-by 1}",
                    (false, false) => b"",
                };
            }
            idx = self.cpp_const_next[idx as usize];
        }
        b""
    }

    pub fn cpp_note_consts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        params: u32,
        result: u32,
    ) -> Result<(), Fault> {
        if !self.cpp {
            return Ok(());
        }
        let mut masks = [0u8; super::state::CONST_SLOTS];
        masks[0] = self.cpp_const_levels(system, nodes, result)? as u8;
        let mut any = masks[0] != 0;
        let mut c = first(system, nodes, params)?;
        let mut i = 1;
        while c != NO_NODE && i < masks.len() {
            let t = if symbol(system, nodes, c)?.is_some() {
                next(system, nodes, c)?
            } else {
                c
            };
            masks[i] = self.cpp_const_levels(system, nodes, t)? as u8;
            c = next(system, nodes, t)?;
            if is_map(system, nodes, c)? {
                if lookup(system, nodes, c, b":initializes")? != NO_NODE {
                    masks[i] |= INITIALIZES_BIT;
                }
                let n = lookup(system, nodes, c, b":counted-by")?;
                if n != NO_NODE && crate::typing::source::literal(system, nodes, n)? == Some(1) {
                    masks[i] |= COUNTED_ONE_BIT;
                }
                c = next(system, nodes, c)?;
            }
            any |= masks[i] != 0;
            i += 1;
        }
        if !any {
            return Ok(());
        }
        let b = cpp_const_bucket(name);
        let mut idx = self.cpp_const_heads[b];
        while idx != u16::MAX {
            if self.cpp_consts[idx as usize].0 == *name {
                self.cpp_consts[idx as usize].1 = masks;
                return Ok(());
            }
            idx = self.cpp_const_next[idx as usize];
        }
        if self.cpp_const_count == self.cpp_consts.len() {
            return Err(Fault::new(
                b"R010",
                b"more than 8192 prototypes with `const` pointees",
            ));
        }
        let pos = self.cpp_const_count;
        self.cpp_consts[pos] = (*name, masks);
        self.cpp_const_next[pos] = self.cpp_const_heads[b];
        self.cpp_const_heads[b] = pos as u16;
        self.cpp_const_count += 1;
        Ok(())
    }

    pub fn cpp_owned(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Fault> {
        if !self.cpp {
            return Ok(false);
        }
        let p = child(system, nodes, index, 1)?;
        let t = self.type_of(system, nodes, p)?;
        Ok(self.types.get(t).owner != POINTER)
    }

    pub fn cpp_parameter_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
        opened: bool,
    ) -> Result<bool, Fault> {
        if !self.cpp {
            return Ok(false);
        }
        let ty = self.ctype(system, nodes, t)?;
        let owner = self.types.get(ty).owner;
        let lease = owner == READ || owner == WRITE || owner == OWN;
        let map = next(system, nodes, t)?;
        let mapped = map != NO_NODE && is_map(system, nodes, map)?;
        let mut initializes = false;
        let mut one = false;
        let mut auto = false;
        let mut forward = false;
        if mapped {
            initializes = lookup(system, nodes, map, b":initializes")? != NO_NODE;
            one = !lease && lookup(system, nodes, map, b":counted-by")? != NO_NODE;
            let v = lookup(system, nodes, map, b":cpp/auto")?;
            auto = v != NO_NODE;
            forward = match symbol(system, nodes, v)? {
                Some(s) => s.is(b":forward"),
                None => false,
            };
        }
        let mask = if initializes || self.cpp_is_this(system, nodes, t)? {
            0
        } else {
            self.cpp_const_levels(system, nodes, t)?
        };
        let mut levels = Text::new();
        put_const_levels(&mut levels, b":cpp/const", mask);
        let mut callback = Text::new();
        self.cpp_fn_consts(system, nodes, t, true, &mut callback)?;
        let keys: [(bool, &[u8]); 6] = [
            (initializes, b":initializes true"),
            (one, b":counted-by 1"),
            (auto && !forward, b":cpp/auto true"),
            (forward, b":cpp/auto :forward"),
            (mask != 0, levels.get()),
            (
                callback.length > 2,
                if callback.length > 2 {
                    &callback.get()[2..]
                } else {
                    b""
                },
            ),
        ];
        let mut written = opened;
        let mut k = 0;
        while k < keys.len() {
            if keys[k].0 {
                self.w(system, if written { b", " } else { b" {" })?;
                self.w(system, keys[k].1)?;
                written = true;
            }
            k += 1;
        }
        let default = if mapped {
            lookup(system, nodes, map, b":cpp/default")?
        } else {
            NO_NODE
        };
        if default != NO_NODE {
            self.w(system, if written { b", " } else { b" {" })?;
            self.w(system, b":cpp/default ")?;
            self.raw(system, nodes, default)?;
            written = true;
        }
        if written {
            self.w(system, b"}")?;
        }
        Ok(written)
    }

    pub fn cpp_record_attribute(&self, key: &Name) -> bool {
        self.cpp
            && (key.is(b":base")
                || key.is(b":bases")
                || key.is(b":virtual-bases")
                || key.is(b":destructor")
                || key.is(b":friends")
                || key.is(b":cpp/lambda")
                || key.is(b":type_visibility")
                || key.is(b":__type_visibility__")
                || key.is(b":visibility")
                || key.is(b":__visibility__")
                || key.is(b":trivial_abi")
                || key.is(b":__trivial_abi__")
                || key.is(b":preferred_name")
                || key.is(b":__preferred_name__"))
    }

    pub fn cpp_record_attributes(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<(), Fault> {
        let map = child(system, nodes, at, 2)?;
        if !self.cpp || map == NO_NODE || !is_map(system, nodes, map)? {
            return Ok(());
        }
        let mut k = first(system, nodes, map)?;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            if let Some(key) = symbol(system, nodes, k)?
                && self.cpp_record_attribute(&key)
            {
                let n = crate::typing::source::get(system, nodes, v)?;
                if n.kind != cap_common::lisp::kind::Kind::Symbol
                    && n.kind != cap_common::lisp::kind::Kind::Boolean
                    && n.kind != cap_common::lisp::kind::Kind::List
                    && n.kind != cap_common::lisp::kind::Kind::Text
                {
                    return Err(self.uncovered(&[b"a record attribute that is not a name"]));
                }
                self.w(system, b", ")?;
                self.w(system, key.get())?;
                self.w(system, b" ")?;
                self.raw(system, nodes, v)?;
            }
            k = next(system, nodes, v)?;
        }
        Ok(())
    }

    pub fn cpp_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        h: &Name,
        inner: u32,
    ) -> Result<Option<u32>, Fault> {
        if !self.cpp {
            return Ok(None);
        }
        if h.is(b"own") {
            let t = self.ctype(system, nodes, inner)?;
            return Ok(Some(self.types.owner(t, OWN)?));
        }
        if h.is(b"lease") {
            let mode = match symbol(system, nodes, inner)? {
                Some(m) if m.is(b"read") => READ,
                Some(m) if m.is(b"write") => WRITE,
                _ => return Err(self.uncovered(&[b"a lease that is not `read` or `write`"])),
            };
            let n = next(system, nodes, inner)?;
            let t = self.ctype(system, nodes, n)?;
            if self.types.get(t).kind == crate::typing::types::Kind::Function {
                return Ok(Some(self.types.pointer(t)?));
            }
            return Ok(Some(self.types.owner(t, mode)?));
        }
        if h.is(b"rref") {
            let mode = if is_head(system, nodes, inner, b"const")? {
                READ
            } else {
                WRITE
            };
            let t = self.ctype(system, nodes, inner)?;
            if self.types.get(t).kind == crate::typing::types::Kind::Function {
                return Ok(Some(self.types.pointer(t)?));
            }
            return Ok(Some(self.types.owner(t, mode)?));
        }
        if h.is(b"member-ptr") {
            let fnode = next(system, nodes, inner)?;
            if fnode != NO_NODE {
                let fty = self.ctype(system, nodes, fnode)?;
                return Ok(Some(self.types.member_ptr(fty)?));
            }
            return Ok(Some(self.types.long(true)));
        }
        if h.is(b"member-fn-ptr") || h.is(b"coro-handle") {
            return Ok(Some(self.types.pointer(crate::typing::types::VOID)?));
        }
        Ok(None)
    }

    pub fn cpp_type_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        w: &[u8],
        a: u32,
    ) -> Result<u32, Fault> {
        if !self.cpp {
            return Err(self.construct(w));
        }
        if w == b"borrow" || w == b"borrow-mut" {
            let at = self.type_of(system, nodes, a)?;
            let ae = self.types.get(at);
            if ae.kind == Kind::Pointer && (ae.owner == READ || ae.owner == WRITE) {
                let want_owner = if w == b"borrow" { READ } else { WRITE };
                return self.types.owner(ae.inner, want_owner);
            }
        }
        if (w == b"borrow" || w == b"borrow-mut") && is_head(system, nodes, a, b"if")? {
            let cond = child(system, nodes, a, 1)?;
            let then = next(system, nodes, cond)?;
            let els = next(system, nodes, then)?;
            if els != NO_NODE
                && self.cpp_is_place(system, nodes, then)?
                && self.cpp_is_place(system, nodes, els)?
            {
                let tt = self.type_of(system, nodes, then)?;
                let et = self.type_of(system, nodes, els)?;
                if self.types.unqualified(tt)? == self.types.unqualified(et)? {
                    let read = w == b"borrow"
                        || self.cpp_is_const(system, nodes, then)?
                        || self.cpp_is_const(system, nodes, els)?;
                    return self.types.owner(tt, if read { READ } else { WRITE });
                }
            }
        }
        match w {
            b"move" => self.type_of(system, nodes, a),
            b"borrow" | b"borrow-mut" => {
                let x = self.type_of(system, nodes, a)?;
                let read = w == b"borrow" || self.cpp_is_const(system, nodes, a)?;
                self.types.owner(x, if read { READ } else { WRITE })
            }
            b"cap-alloc" => {
                let x = self.ctype(system, nodes, a)?;
                self.types.owner(x, OWN)
            }
            b"make" | b"zero-init" => self.ctype(system, nodes, a),
            b"forward" => {
                let n = next(system, nodes, a)?;
                self.type_of(system, nodes, if n != NO_NODE { n } else { a })
            }
            b"borrow-rref" => {
                let x = self.type_of(system, nodes, a)?;
                self.types.owner(x, WRITE)
            }
            b"noexcept-expr" => Ok(crate::typing::types::BOOL),
            b"throw" | b"rethrow" => Ok(crate::typing::types::VOID),
            b"cast.dynamic" => self.ctype(system, nodes, a),
            b"typeid" => self.types.pointer(crate::typing::types::VOID),
            b"co-await" | b"coro-suspend" | b"co-yield" | b"co-return" | b"coro-resume"
            | b"coro-destroy" => {
                if a != NO_NODE {
                    let _ = self.type_of(system, nodes, a)?;
                }
                Ok(crate::typing::types::VOID)
            }
            b"coro-done?" => {
                let _ = self.type_of(system, nodes, a)?;
                Ok(crate::typing::types::BOOL)
            }
            b"coro-promise" | b"coro-create" => self.types.pointer(crate::typing::types::VOID),
            _ => Err(self.construct(w)),
        }
    }

    pub fn cpp_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        to: u32,
    ) -> Result<bool, Fault> {
        let t = self.types.get(to);
        if !self.cpp || t.kind != Kind::Pointer {
            return Ok(false);
        }
        let is_read = t.owner == READ && is_head(system, nodes, index, b"borrow")?;
        let is_write = t.owner == WRITE && is_head(system, nodes, index, b"borrow-mut")?;
        if !is_read && !is_write {
            return Ok(false);
        }
        let mut a = child(system, nodes, index, 1)?;
        while is_head(system, nodes, a, b"comma")? || is_head(system, nodes, a, b"begin")? {
            let mut last = NO_NODE;
            let mut all_pure = true;
            let mut c = child(system, nodes, a, 1)?;
            while c != NO_NODE {
                let nx = next(system, nodes, c)?;
                if nx == NO_NODE {
                    last = c;
                } else if !self.pure(system, nodes, c)? {
                    all_pure = false;
                    break;
                }
                c = nx;
            }
            if all_pure && last != NO_NODE {
                a = last;
            } else {
                break;
            }
        }
        if self.cpp_is_place(system, nodes, a)? || is_head(system, nodes, a, b"set!")? {
            if is_read {
                let at = self.type_of(system, nodes, a)?;
                let ae = self.types.get(at);
                let ie = self.types.get(t.inner);
                let a_scalar =
                    ae.kind == Kind::Int || ae.kind == Kind::Float || ae.kind == Kind::Bool;
                let i_scalar =
                    ie.kind == Kind::Int || ie.kind == Kind::Float || ie.kind == Kind::Bool;
                if a_scalar
                    && i_scalar
                    && (ae.kind != ie.kind
                        || ae.size != ie.size
                        || ae.signed != ie.signed
                        || ae.intcap != ie.intcap)
                {
                    self.w(system, b"(borrow ")?;
                    self.value(system, nodes, a, t.inner)?;
                    self.w(system, b")")?;
                    return Ok(true);
                }
            }
            return Ok(false);
        }
        let at = self.type_of(system, nodes, a)?;
        let ae = self.types.get(at);
        if ae.kind == Kind::Pointer && (ae.owner == READ || ae.owner == WRITE) {
            return Ok(false);
        }
        if ae.kind == Kind::Pointer
            && ae.owner == POINTER
            && self.types.plain(ae.inner) == self.types.plain(t.inner)
        {
            let bw: &[u8] = if is_write { b"borrow-mut" } else { b"borrow" };
            if is_head(system, nodes, a, b"begin")? {
                let mut last = NO_NODE;
                let mut c = child(system, nodes, a, 1)?;
                while c != NO_NODE {
                    last = c;
                    c = next(system, nodes, c)?;
                }
                if last != NO_NODE && is_head(system, nodes, last, b"addr-of")? {
                    let target = child(system, nodes, last, 1)?;
                    if target != NO_NODE && self.cpp_is_place(system, nodes, target)? {
                        self.w(system, b"(begin")?;
                        let mut c = child(system, nodes, a, 1)?;
                        while c != NO_NODE && c != last {
                            self.w(system, b" ")?;
                            self.emit(system, nodes, c)?;
                            c = next(system, nodes, c)?;
                        }
                        self.w(system, b" (")?;
                        self.w(system, bw)?;
                        self.w(system, b" ")?;
                        self.place(system, nodes, target)?;
                        self.w(system, b"))")?;
                        return Ok(true);
                    }
                }
            }
            self.w(system, b"(")?;
            self.w(system, bw)?;
            self.w(system, b" (deref ")?;
            self.emit(system, nodes, a)?;
            self.w(system, b"))")?;
            return Ok(true);
        }
        if is_head(system, nodes, a, b"if")? {
            let cond = child(system, nodes, a, 1)?;
            let then = next(system, nodes, cond)?;
            let els = next(system, nodes, then)?;
            if els != NO_NODE
                && self.cpp_is_place(system, nodes, then)?
                && self.cpp_is_place(system, nodes, els)?
            {
                let bw: &[u8] = if is_write { b"borrow-mut" } else { b"borrow" };
                self.w(system, b"(if ")?;
                self.condition(system, nodes, cond)?;
                self.w(system, b" (")?;
                self.w(system, bw)?;
                self.w(system, b" ")?;
                self.place(system, nodes, then)?;
                self.w(system, b") (")?;
                self.w(system, bw)?;
                self.w(system, b" ")?;
                self.place(system, nodes, els)?;
                self.w(system, b"))")?;
                return Ok(true);
            }
        }
        if is_write {
            let inner_ty = self.types.unqualified(t.inner)?;
            let need_the = self.types.get(inner_ty).kind == Kind::Pointer;
            self.w(system, b"(let [^:mut __cap_ref ")?;
            if need_the {
                self.w(system, b"(the ")?;
                self.spell(system, inner_ty)?;
                self.w(system, b" ")?;
            }
            self.value(system, nodes, a, t.inner)?;
            if need_the {
                self.w(system, b")")?;
            }
            self.w(system, b"] (borrow-mut __cap_ref))")?;
        } else {
            self.w(system, b"(borrow ")?;
            self.value(system, nodes, a, t.inner)?;
            self.w(system, b")")?;
        }
        Ok(true)
    }

    pub fn type_const_levels(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<u32, Fault> {
        let mut mask = 0u32;
        let mut level = 0u32;
        let mut at = t;
        while at != NO_NODE && level < 32 {
            let h = match crate::typing::source::head(system, nodes, at)? {
                Some(h) => h,
                None => {
                    if let Some(s) = crate::typing::source::symbol(system, nodes, at)?
                        && let Some(e) = self.decls.find(system, &s)?
                        && e.meaning == crate::typing::declarations::Meaning::Typedef
                    {
                        mask |= (e.value as u32) << level;
                    }
                    break;
                }
            };
            match h.get() {
                b"const" => mask |= 1 << level,
                b"ptr" => level += 1,
                b"array" | b"volatile" | b"restrict" | b"sealed-cap" | b"atomic" => {}
                b"lease" if level == 0 => {
                    at = child(system, nodes, at, 2)?;
                    continue;
                }
                _ => break,
            }
            at = child(system, nodes, at, 1)?;
        }
        Ok(mask)
    }

    fn cpp_base_path(
        &mut self,
        system: &mut System,
        from: u32,
        target: u32,
        path: &mut [Name; 8],
        len: &mut usize,
    ) -> Result<bool, Fault> {
        let cur = self.types.plain(from);
        let want = self.types.plain(target);
        if cur == want {
            return Ok(true);
        }
        if *len >= 8 || self.types.get(cur).kind != Kind::Record {
            return Ok(false);
        }
        let mut fi = 0u32;
        while let Some(fld) = self.decls.nth_field(system, cur, fi)? {
            let b = fld.name.get();
            if b == b"__base"
                || (b.len() > 7 && &b[..7] == b"__base_")
                || (b.len() > 8 && &b[..8] == b"__vbase_")
            {
                let slot = *len;
                path[slot] = fld.name;
                *len = slot + 1;
                if self.types.plain(fld.ty) == want
                    || self.cpp_base_path(system, fld.ty, want, path, len)?
                {
                    return Ok(true);
                }
                *len = slot;
            }
            fi += 1;
        }
        Ok(false)
    }

    pub(crate) fn cpp_close(
        &mut self,
        system: &mut System,
        from: u32,
        f: &Type,
        t: &Type,
        to: u32,
    ) -> Result<bool, Fault> {
        let mut bpath = [Name::new(); 8];
        let mut blen = 0usize;
        if self.cpp
            && f.kind != Kind::Pointer
            && t.kind == Kind::Pointer
            && (t.owner == READ || t.owner == WRITE)
            && self.cpp_base_path(system, from, t.inner, &mut bpath, &mut blen)?
        {
            let mut i = 0;
            while i < blen {
                self.w(system, b" ")?;
                self.w(system, bpath[i].get())?;
                self.w(system, b")")?;
                i += 1;
            }
            self.w(system, b")")?;
            return Ok(true);
        }
        if self.cpp
            && f.kind == Kind::Pointer
            && (f.owner == READ || f.owner == WRITE)
            && t.kind != Kind::Pointer
            && self.types.plain(f.inner) == self.types.plain(to)
        {
            self.w(system, b")")?;
            return Ok(true);
        }
        if f.kind != Kind::Pointer || t.kind != Kind::Pointer || f.owner == t.owner {
            return Ok(false);
        }
        if t.owner != POINTER {
            if self.types.plain(f.inner) == self.types.plain(t.inner) {
                self.w(system, b"))")?;
                return Ok(true);
            }
            blen = 0;
            if self.cpp_base_path(system, f.inner, t.inner, &mut bpath, &mut blen)? {
                self.w(system, b")")?;
                let mut i = 0;
                while i < blen {
                    self.w(system, b" ")?;
                    self.w(system, bpath[i].get())?;
                    self.w(system, b")")?;
                    i += 1;
                }
                self.w(system, b")")?;
                return Ok(true);
            }
            self.w(system, b")))")?;
            return Ok(true);
        }
        self.w(system, if f.inner != t.inner { b")))" } else { b"))" })?;
        Ok(true)
    }

    fn cpp_is_this(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        t: u32,
    ) -> Result<bool, Fault> {
        let parent = crate::typing::source::get(system, nodes, t)?.parent;
        let mut c = first(system, nodes, parent)?;
        while c != NO_NODE {
            let n = next(system, nodes, c)?;
            if n == t {
                return Ok(symbol(system, nodes, c)? == Name::from(b"this"));
            }
            c = n;
        }
        Ok(false)
    }

    fn cpp_is_type_operand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<bool, Fault> {
        if let Some(s) = symbol(system, nodes, a)? {
            if self.local(&s).is_some() {
                return Ok(false);
            }
            if let Some(e) = self.decls.find(system, &s)? {
                return Ok(e.meaning == crate::typing::declarations::Meaning::Typedef);
            }
            return Ok(self.ctype(system, nodes, a).is_ok());
        }
        if let Some(h) = crate::typing::source::head(system, nodes, a)? {
            let w = h.get();
            return Ok(match w {
                b"ptr" | b"const" | b"volatile" | b"restrict" | b"array" | b"fn" | b"lease"
                | b"own" | b"ref" | b"rref" | b"struct" | b"union" | b"enum" => true,
                _ => false,
            });
        }
        Ok(false)
    }

    pub(crate) fn cpp_open(
        &mut self,
        system: &mut System,
        from: u32,
        f: &Type,
        t: &Type,
        to: u32,
    ) -> Result<bool, Fault> {
        let mut bpath = [Name::new(); 8];
        let mut blen = 0usize;
        if self.cpp
            && f.kind != Kind::Pointer
            && t.kind == Kind::Pointer
            && (t.owner == READ || t.owner == WRITE)
            && self.cpp_base_path(system, from, t.inner, &mut bpath, &mut blen)?
        {
            self.w(
                system,
                if t.owner == READ {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                },
            )?;
            let mut i = 0;
            while i < blen {
                self.w(system, b"(field ")?;
                i += 1;
            }
            return Ok(true);
        }
        if self.cpp
            && f.kind == Kind::Pointer
            && (f.owner == READ || f.owner == WRITE)
            && t.kind != Kind::Pointer
            && self.types.plain(f.inner) == self.types.plain(to)
        {
            self.w(system, b"(deref ")?;
            return Ok(true);
        }
        if f.kind != Kind::Pointer || t.kind != Kind::Pointer || f.owner == t.owner {
            return Ok(false);
        }
        if t.owner != POINTER {
            if !self.cpp || (t.owner != READ && t.owner != WRITE) {
                return Err(self.uncovered(&[b"a pointer used as an owner or a lease"]));
            }
            self.w(
                system,
                if t.owner == READ {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                },
            )?;
            if self.types.plain(f.inner) == self.types.plain(t.inner) {
                self.w(system, b"(deref ")?;
                return Ok(true);
            }
            blen = 0;
            if self.cpp_base_path(system, f.inner, t.inner, &mut bpath, &mut blen)? {
                let mut i = 0;
                while i < blen {
                    self.w(system, b"(field ")?;
                    i += 1;
                }
                self.w(system, b"(deref ")?;
                return Ok(true);
            }
            self.w(system, b"(deref (cast (ptr ")?;
            self.spell(system, t.inner)?;
            self.w(system, b") ")?;
            return Ok(true);
        }
        if f.inner != t.inner {
            self.w(system, b"(cast ")?;
            self.spell(system, to)?;
            self.w(system, b" ")?;
        }
        self.w(system, b"(addr-of (deref ")?;
        Ok(true)
    }

    fn make(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
        t: u32,
    ) -> Result<(), Fault> {
        let map = next(system, nodes, a)?;
        if !is_map(system, nodes, map)? {
            self.w(system, b"(make ")?;
            self.spell(system, t)?;
            self.w(system, b" {")?;
            let mut arg = map;
            let mut fi = 0u32;
            while arg != NO_NODE {
                let fld = match self.decls.nth_field(system, t, fi)? {
                    Some(f) => f,
                    None => return Err(self.uncovered(&[b"a `make` with too many values"])),
                };
                if fi > 0 {
                    self.w(system, b", ")?;
                }
                self.w(system, b":")?;
                self.w(system, fld.name.get())?;
                self.w(system, b" ")?;
                let fld_t = self.types.get(fld.ty);
                let arg_t = self.type_of(system, nodes, arg)?;
                if fld_t.kind == Kind::Array && self.types.get(arg_t).kind != Kind::Array {
                    self.w(system, b"(make ")?;
                    self.spell(system, fld.ty)?;
                    let mut ai: u64 = 0;
                    while ai < fld_t.length && arg != NO_NODE {
                        self.w(system, b" ")?;
                        self.value(system, nodes, arg, fld_t.inner)?;
                        arg = next(system, nodes, arg)?;
                        ai += 1;
                    }
                    while ai < fld_t.length {
                        self.w(system, b" ")?;
                        self.zero(system, fld_t.inner)?;
                        ai += 1;
                    }
                    self.w(system, b")")?;
                    fi += 1;
                    continue;
                }
                self.value(system, nodes, arg, fld.ty)?;
                fi += 1;
                arg = next(system, nodes, arg)?;
            }
            return self.w(system, b"})");
        }
        self.w(system, b"(make ")?;
        self.spell(system, t)?;
        self.w(system, b" {")?;
        let mut k = first(system, nodes, map)?;
        let mut count = 0;
        while k != NO_NODE {
            let v = next(system, nodes, k)?;
            let key = match symbol(system, nodes, k)? {
                Some(s) if s.get().len() > 1 => s,
                _ => return Err(self.uncovered(&[b"a `make` field that is not a keyword"])),
            };
            let name = match Name::from(&key.get()[1..]) {
                Some(n) => n,
                None => return Err(self.uncovered(&[b"a `make` field"])),
            };
            let field = match self.decls.field(system, t, &name)? {
                Some(f) => f,
                None => {
                    return Err(self.uncovered(&[
                        b"field `",
                        name.get(),
                        b"` of a type without it",
                    ]));
                }
            };
            if count > 0 {
                self.w(system, b", ")?;
            }
            self.w(system, key.get())?;
            self.w(system, b" ")?;
            self.value(system, nodes, v, field.ty)?;
            count += 1;
            k = next(system, nodes, v)?;
        }
        self.w(system, b"})")
    }
}

impl Typing {
    pub fn overload(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
    ) -> Result<Name, Fault> {
        let args = next(system, nodes, f)?;
        let mut best = Name::new();
        let mut best_ranks = [ELLIPSIS; RANKED];
        let mut found = false;
        let mut ambiguous = false;
        let mut c = child(system, nodes, f, 2)?;
        while c != NO_NODE {
            if let Some(name) = symbol(system, nodes, c)?
                && let Some(e) = self.decls.find(system, &name)?
                && e.meaning == crate::typing::declarations::Meaning::Function
            {
                let mut ranks = [ELLIPSIS; RANKED];
                if self.viable(system, nodes, &name, e.ty, args, &mut ranks)? {
                    if !found {
                        best = name;
                        best_ranks = ranks;
                        found = true;
                    } else if better(&ranks, &best_ranks) {
                        best = name;
                        best_ranks = ranks;
                        ambiguous = false;
                    } else if name == best {
                    } else if !better(&best_ranks, &ranks) {
                        let best_dn = best.get().ends_with(b"Dn");
                        let name_dn = name.get().ends_with(b"Dn");
                        if best_dn && !name_dn {
                            best = name;
                            best_ranks = ranks;
                            ambiguous = false;
                        } else if !best_dn && name_dn {
                        } else {
                            ambiguous = true;
                        }
                    }
                }
            }
            c = next(system, nodes, c)?;
        }
        if !found {
            let first_cand = child(system, nodes, f, 2)?;
            if let Some(cn) = symbol(system, nodes, first_cand)? {
                self.set_message(&[
                    b"no overload of the C++ function fits the call's arguments (",
                    cn.get(),
                    b")",
                ]);
                return Err(Fault::new(b"X006", b""));
            }
            return Err(Fault::new(
                b"X006",
                b"no overload of the C++ function fits the call's arguments",
            ));
        }
        if ambiguous {
            if let Some(n) = self.const_twin(system, nodes, f, args, &best)? {
                return Ok(n);
            }
            return Err(Fault::new(
                b"X006",
                b"an ambiguous call of an overloaded C++ function",
            ));
        }
        Ok(best)
    }

    fn canonical_int(&self, t: u32) -> u32 {
        let p = self.types.plain(t);
        if p == crate::typing::types::USIZE {
            return if self.types.get(p).size == 8 {
                crate::typing::types::U64
            } else {
                crate::typing::types::U32
            };
        }
        if p == crate::typing::types::ISIZE {
            return if self.types.get(p).size == 8 {
                crate::typing::types::I64
            } else {
                crate::typing::types::I32
            };
        }
        p
    }

    fn const_twin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: u32,
        args: u32,
        best: &Name,
    ) -> Result<Option<Name>, Fault> {
        let w = best.get();
        let (is_volatile_pair, k, p) = if w.starts_with(b"cxx/_ZNVK") {
            let mut t = Text::new();
            t.put(b"cxx/_ZNK");
            t.put(&w[9..]);
            match Name::from(t.get()) {
                Some(p) => (true, *best, p),
                None => return Ok(None),
            }
        } else if w.starts_with(b"cxx/_ZNV") {
            let mut t = Text::new();
            t.put(b"cxx/_ZN");
            t.put(&w[8..]);
            match Name::from(t.get()) {
                Some(p) => (true, *best, p),
                None => return Ok(None),
            }
        } else if w.starts_with(b"cxx/_ZNK") {
            let mut tv = Text::new();
            tv.put(b"cxx/_ZNVK");
            tv.put(&w[8..]);
            let v_cand = Name::from(tv.get());
            let mut has_v = false;
            if let Some(vn) = v_cand {
                let mut c = child(system, nodes, f, 2)?;
                while c != NO_NODE {
                    if let Some(name) = symbol(system, nodes, c)?
                        && name == vn
                    {
                        has_v = true;
                        break;
                    }
                    c = next(system, nodes, c)?;
                }
            }
            if has_v && let Some(vn) = v_cand {
                (true, vn, *best)
            } else {
                let mut t = Text::new();
                t.put(b"cxx/_ZN");
                t.put(&w[8..]);
                match Name::from(t.get()) {
                    Some(p) => (false, *best, p),
                    None => return Ok(None),
                }
            }
        } else if w.starts_with(b"cxx/_ZN") {
            let mut tv = Text::new();
            tv.put(b"cxx/_ZNV");
            tv.put(&w[7..]);
            let v_cand = Name::from(tv.get());
            let mut has_v = false;
            if let Some(vn) = v_cand {
                let mut c = child(system, nodes, f, 2)?;
                while c != NO_NODE {
                    if let Some(name) = symbol(system, nodes, c)?
                        && name == vn
                    {
                        has_v = true;
                        break;
                    }
                    c = next(system, nodes, c)?;
                }
            }
            if has_v && let Some(vn) = v_cand {
                (true, vn, *best)
            } else {
                let mut t = Text::new();
                t.put(b"cxx/_ZNK");
                t.put(&w[7..]);
                match Name::from(t.get()) {
                    Some(k) => (false, k, *best),
                    None => return Ok(None),
                }
            }
        } else {
            return Ok(None);
        };
        let mut seen_k = false;
        let mut seen_p = false;
        let mut c = child(system, nodes, f, 2)?;
        while c != NO_NODE {
            if let Some(name) = symbol(system, nodes, c)? {
                if name == k {
                    seen_k = true;
                }
                if name == p {
                    seen_p = true;
                }
            }
            c = next(system, nodes, c)?;
        }
        if !(seen_k && seen_p) {
            return Ok(None);
        }
        if is_volatile_pair {
            return Ok(Some(p));
        }
        Ok(Some(if self.cpp_points_const(system, nodes, args)? {
            k
        } else {
            p
        }))
    }

    fn cpp_field_levels(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        x: u32,
    ) -> Result<u32, Fault> {
        if self.cpp_field_const_count == 0 || !is_head(system, nodes, x, b"field")? {
            return Ok(0);
        }
        let base = child(system, nodes, x, 1)?;
        let after = next(system, nodes, base)?;
        let f = match symbol(system, nodes, after)? {
            Some(f) => f,
            None => return Ok(0),
        };
        let mut t = self.type_of(system, nodes, base)?;
        if self.types.get(t).kind == Kind::Pointer {
            t = self.types.get(t).inner;
        }
        let mut i = 0;
        while i < self.cpp_field_const_count {
            let (r, n, m) = self.cpp_field_consts[i];
            if r == t && n == f {
                return Ok(m as u32);
            }
            i += 1;
        }
        Ok(0)
    }

    pub(crate) fn cpp_is_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        x: u32,
    ) -> Result<bool, Fault> {
        if let Some(s) = symbol(system, nodes, x)? {
            return Ok(match self.cpp_named_consts(system, &s)? {
                Some((ty, consts)) => consts & 1 != 0 && !self.is_reference(ty),
                None => false,
            });
        }
        if is_head(system, nodes, x, b"deref")? {
            let p = child(system, nodes, x, 1)?;
            return self.cpp_points_const(system, nodes, p);
        }
        if self.cpp_field_levels(system, nodes, x)? & 1 != 0 {
            return Ok(true);
        }
        if is_head(system, nodes, x, b"field")? || is_head(system, nodes, x, b"index")? {
            let base = child(system, nodes, x, 1)?;
            let t = self.type_of(system, nodes, base)?;
            if self.types.get(t).kind == Kind::Pointer {
                return self.cpp_points_const(system, nodes, base);
            }
            return self.cpp_is_const(system, nodes, base);
        }
        Ok(false)
    }

    fn cpp_named_consts(
        &mut self,
        system: &mut System,
        s: &Name,
    ) -> Result<Option<(u32, u32)>, Fault> {
        if let Some(l) = self.local(s) {
            return Ok(Some((l.ty, l.consts as u32)));
        }
        Ok(match self.decls.find(system, s)? {
            Some(e) if e.meaning == crate::typing::declarations::Meaning::Global => {
                Some((e.ty, (e.value >> 8) as u32))
            }
            Some(e) if e.meaning == crate::typing::declarations::Meaning::ConstGlobal => {
                Some((e.ty, 1))
            }
            _ => None,
        })
    }

    pub(crate) fn cpp_note_field_consts(
        &mut self,
        record: u32,
        name: &Name,
        mask: u32,
    ) -> Result<(), Fault> {
        if self.cpp_field_const_count == self.cpp_field_consts.len() {
            return Err(Fault::new(
                b"R010",
                b"more than 256 C++ fields with `const` levels",
            ));
        }
        self.cpp_field_consts[self.cpp_field_const_count] = (record, *name, mask as u8);
        self.cpp_field_const_count += 1;
        Ok(())
    }

    fn cpp_points_const(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        x: u32,
    ) -> Result<bool, Fault> {
        if is_head(system, nodes, x, b"addr-of")? {
            let inner = child(system, nodes, x, 1)?;
            return self.cpp_is_const(system, nodes, inner);
        }
        if let Some(s) = symbol(system, nodes, x)?
            && let Some((ty, consts)) = self.cpp_named_consts(system, &s)?
        {
            let level = if self.is_reference(ty) { 1 } else { 2 };
            if consts & level != 0 {
                return Ok(true);
            }
        }
        if self.cpp_field_levels(system, nodes, x)? & 2 != 0 {
            return Ok(true);
        }
        let mut x = x;
        if is_head(system, nodes, x, b"meta")? {
            let map = child(system, nodes, x, 1)?;
            x = next(system, nodes, map)?;
        }
        if is_head(system, nodes, x, b"call")? {
            let mut f = child(system, nodes, x, 1)?;
            if is_head(system, nodes, f, b"overload")? {
                f = child(system, nodes, f, 2)?;
            }
            if let Some(f) = symbol(system, nodes, f)?
                && self.cpp_consts_of(&f, 0) & 2 != 0
            {
                return Ok(true);
            }
        }
        let t = self.type_of(system, nodes, x)?;
        Ok(self.types.get(t).owner == crate::typing::cpp::READ)
    }

    pub(crate) fn cpp_try_typed(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        a: u32,
    ) -> Result<(), Fault> {
        self.w(system, b"(try ")?;
        self.substatement(system, nodes, a)?;
        let mut c = next(system, nodes, a)?;
        while c != NO_NODE {
            if is_head(system, nodes, c, b"catch")? {
                let spec = child(system, nodes, c, 1)?;
                let handler = next(system, nodes, spec)?;
                let saved = self.local_count;
                self.w(system, b" (catch [")?;
                if is_vector(system, nodes, spec)? {
                    let e_node = first(system, nodes, spec)?;
                    let t_node = next(system, nodes, e_node)?;
                    let ty = self.ctype(system, nodes, t_node)?;
                    let consts = self.cpp_const_levels(system, nodes, t_node)? as u8;
                    if let Some(es) = symbol(system, nodes, e_node)?
                        && !es.is(b"_")
                    {
                        let cn = cap_name(&es);
                        self.w(system, cn.get())?;
                        if let (Some(ns), Some(cs)) = (es.short(), cn.short()) {
                            let mut loc = Local::new();
                            loc.name = ns;
                            loc.cap = cs;
                            loc.ty = ty;
                            loc.consts = consts;
                            self.bind(loc)?;
                        }
                    } else {
                        self.w(system, b"_")?;
                    }
                    self.w(system, b" ")?;
                    self.spell(system, ty)?;
                } else {
                    self.w(system, b"_ unit")?;
                }
                self.w(system, b"] ")?;
                let r = self.substatement(system, nodes, handler);
                self.local_count = saved;
                r?;
                self.w(system, b")")?;
            } else if is_head(system, nodes, c, b"catch-all")? {
                let handler = child(system, nodes, c, 1)?;
                self.w(system, b" (catch-all ")?;
                self.substatement(system, nodes, handler)?;
                self.w(system, b")")?;
            } else {
                self.w(system, b" ")?;
                self.substatement(system, nodes, c)?;
            }
            c = next(system, nodes, c)?;
        }
        self.w(system, b")")
    }

    pub(crate) fn rank(&self, from: u32, to: u32) -> Option<u8> {
        let same_plain = self.canonical_int(from) == self.canonical_int(to)
            && self.types.is_enumeration(from) == self.types.is_enumeration(to);
        if from == to || same_plain {
            return Some(EXACT);
        }
        let f = self.types.get(from);
        let t = self.types.get(to);
        if f.kind == Kind::Pointer && t.kind == Kind::Pointer {
            let same_inner = f.inner == t.inner
                || (self.canonical_int(f.inner) == self.canonical_int(t.inner)
                    && self.types.is_enumeration(f.inner) == self.types.is_enumeration(t.inner));
            if same_inner {
                return Some(EXACT);
            }
            return Some(CONVERSION);
        }
        let from_arithmetic = self.types.is_arithmetic(from) || f.kind == Kind::Bool;
        let to_arithmetic = self.types.is_arithmetic(to) || t.kind == Kind::Bool;
        if from_arithmetic && to_arithmetic {
            let pto = self.types.plain(to);
            if (self.types.is_integer(from) || f.kind == Kind::Bool)
                && !self.types.is_enumeration(to)
                && self.promote(from) == pto
            {
                return Some(PROMOTION);
            }
            if self.types.plain(from) == crate::typing::types::F32
                && pto == crate::typing::types::F64
            {
                return Some(PROMOTION);
            }
            return Some(CONVERSION);
        }
        if f.kind == Kind::Pointer && t.kind == Kind::Bool {
            return Some(CONVERSION);
        }
        None
    }

    fn viable(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        name: &Name,
        ft: u32,
        arg: u32,
        ranks: &mut [u8; RANKED],
    ) -> Result<bool, Fault> {
        let e = self.types.get(ft);
        let mut a = arg;
        let mut i = 0u32;
        while a != NO_NODE {
            let rank = if i < e.count {
                let t = self.type_of(system, nodes, a)?;
                let t = self.decay(t)?;
                let p = self.types.param(ft, i);
                match self.rank(t, p) {
                    Some(mut r) => {
                        if r == EXACT
                            && self.types.get(t).kind == Kind::Pointer
                            && self.types.get(p).kind == Kind::Pointer
                            && !self.cpp_points_const(system, nodes, a)?
                            && self.cpp_consts_of(name, i as usize + 1) & 2 != 0
                        {
                            r = QUALIFICATION;
                        }
                        r
                    }
                    None => {
                        let pe = self.types.get(p);
                        if pe.kind == Kind::Pointer
                            && pe.owner != 0
                            && self.types.unqualified(t)? == self.types.unqualified(pe.inner)?
                        {
                            CONVERSION
                        } else {
                            let mut union_ok = false;
                            if pe.kind == Kind::Union {
                                let mut fi = 0u32;
                                while let Some(fld) = self.decls.nth_field(system, p, fi)? {
                                    if self.rank(t, fld.ty).is_some() {
                                        union_ok = true;
                                        break;
                                    }
                                    fi += 1;
                                }
                            } else if self.types.get(t).kind == Kind::Record
                                && let Some(fld) = self.decls.nth_field(system, t, 0)?
                                && self.decls.nth_field(system, t, 1)?.is_none()
                                && self.rank(fld.ty, p).is_some()
                            {
                                union_ok = true;
                            } else if pe.kind == Kind::Record
                                && let Some(fld) = self.decls.nth_field(system, p, 0)?
                                && self.decls.nth_field(system, p, 1)?.is_none()
                                && self.rank(t, fld.ty).is_some()
                            {
                                union_ok = true;
                            }
                            if union_ok {
                                CONVERSION
                            } else {
                                return Ok(false);
                            }
                        }
                    }
                }
            } else if e.variadic {
                ELLIPSIS
            } else {
                return Ok(false);
            };
            if (i as usize) < RANKED {
                ranks[i as usize] = rank;
            }
            i += 1;
            a = next(system, nodes, a)?;
        }
        Ok(i >= e.count)
    }
}

pub fn is_cpp(system: &mut System, nodes: &mut Nodes) -> Result<bool, Fault> {
    let map = child(system, nodes, 0, 2)?;
    if map == NO_NODE || !is_map(system, nodes, map)? {
        return Ok(false);
    }
    let v = lookup(system, nodes, map, b":language")?;
    match symbol(system, nodes, v)? {
        Some(s) => Ok(s.is(b":c++")),
        None => Ok(false),
    }
}

pub fn is_cpp_marker(h: &Name) -> bool {
    is_marker(h.get())
}

pub fn is_marker(w: &[u8]) -> bool {
    w == b"namespace"
        || w == b"template"
        || w == b"rtti-info"
        || w == b"concept"
        || w == b"vtable"
        || w == b"module"
        || w == b"import"
        || w == b"reexport"
        || is_using(w)
}

pub fn is_using(w: &[u8]) -> bool {
    w == b"using" || w == b"using-namespace" || w == b"namespace-alias" || w == b"using-enum"
}

pub fn put_const_levels(out: &mut Text, key: &[u8], mask: u32) {
    out.put(key);
    out.put(b" [");
    let mut level = 0;
    let mut written = false;
    while level < 32 {
        if mask & (1 << level) != 0 {
            if written {
                out.put(b" ");
            }
            out.number(level as i64);
            written = true;
        }
        level += 1;
    }
    out.put(b"]");
}

fn better(a: &[u8; RANKED], b: &[u8; RANKED]) -> bool {
    let mut some = false;
    let mut i = 0;
    while i < RANKED {
        if a[i] < b[i] {
            return false;
        }
        if a[i] > b[i] {
            some = true;
        }
        i += 1;
    }
    some
}

fn cpp_const_bucket(name: &Name) -> usize {
    let bytes = name.get();
    let mut h: u32 = 2166136261;
    let mut i = 0;
    while i < bytes.len() {
        h ^= bytes[i] as u32;
        h = h.wrapping_mul(16777619);
        i += 1;
    }
    (h as usize) & 4095
}

fn fn_reached(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<u32, Fault> {
    let mut at = t;
    while is_head(system, nodes, at, b"ptr")? || is_head(system, nodes, at, b"const")? {
        at = child(system, nodes, at, 1)?;
    }
    if is_head(system, nodes, at, b"fn")? {
        Ok(at)
    } else {
        Ok(NO_NODE)
    }
}
