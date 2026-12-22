// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::error::Error;
use crate::function::Function;
use crate::length::{FACTS, Length, NONE};
use crate::relations::{DIMS, Lin};
use crate::source::{child, head, integer, next, symbol};
use crate::state::State;
use crate::text::Name;
use crate::value::Value;

pub const KEY: u8 = 0;
pub const EXTENT: u8 = 1;
pub const ENTRY: u8 = 2;
pub const WRITTEN: u8 = 3;

const EXTRAS: usize = DIMS + 2 * FACTS;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Dim {
    pub kind: u8,
    pub key: u8,
    pub text: Name,
    pub vars: u64,
    pub var: u8,
    pub param: u8,
}

impl Dim {
    pub fn empty() -> Dim {
        Dim {
            kind: KEY,
            key: NONE,
            text: Name::new(),
            vars: 0,
            var: NONE,
            param: NONE,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Plan {
    pub dim: u8,
    pub how: u8,
    pub lin: Lin,
    pub divisor: i64,
}

impl Plan {
    fn none() -> Plan {
        Plan {
            dim: NONE,
            how: 0,
            lin: Lin::constant(0),
            divisor: 1,
        }
    }
}

fn is_name(system: &mut System, nodes: &mut Nodes, node: u32, w: &[u8]) -> Result<bool, Error> {
    Ok(match head(system, nodes, node)? {
        Some(h) => h.is(w),
        None => false,
    })
}

impl Function {
    fn find_dim(&self, kind: u8, key: u8, var: u8, param: u8) -> Option<usize> {
        let mut d = 0;
        while d < self.dim_count {
            let x = &self.dims[d];
            if x.kind == kind {
                let same = match kind {
                    KEY => {
                        let k = key as usize;
                        x.key == key
                            && k < self.key_count
                            && self.keys[k].live
                            && x.text == self.keys[k].text
                            && x.vars == self.keys[k].vars
                    }
                    EXTENT => x.var == var,
                    _ => x.param == param,
                };
                if same {
                    return Some(d);
                }
            }
            d += 1;
        }
        None
    }

    fn new_dim(&mut self, mut dim: Dim) -> Option<usize> {
        if self.dim_count == DIMS {
            return None;
        }
        if dim.kind == KEY {
            let k = dim.key as usize;
            dim.text = self.keys[k].text;
            dim.vars = self.keys[k].vars;
        }
        self.dims[self.dim_count] = dim;
        self.dim_count += 1;
        Some(self.dim_count - 1)
    }

    pub fn key_dim(&mut self, k: u8, take: bool) -> Option<usize> {
        if k == NONE || k as usize >= self.key_count {
            return None;
        }
        if let Some(d) = self.find_dim(KEY, k, NONE, NONE) {
            return Some(d);
        }
        let key = self.keys[k as usize];
        if !take || !key.live || key.memory || (key.vars == 0 && !key.ghost) {
            return None;
        }
        let mut v = 0;
        while v < self.var_count {
            if key.vars & (1u64 << v) != 0
                && (self.is_addressed(&self.vars[v].name) || !self.vars[v].ty.is_integer())
            {
                return None;
            }
            v += 1;
        }
        let mut dim = Dim::empty();
        dim.key = k;
        self.new_dim(dim)
    }

    pub(crate) fn is_addressed(&self, name: &Name) -> bool {
        if self.addressed_full {
            return true;
        }
        let mut i = 0;
        while i < self.addressed_count {
            if self.addressed[i] == *name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn is_stored(&self, name: &Name) -> bool {
        let mut i = 0;
        while i < self.stored_count {
            if self.stored[i] == *name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn lin_of(&mut self, l: &Length, take: bool) -> Option<Lin> {
        if !l.known {
            return None;
        }
        let mut out = Lin::constant(l.constant);
        if l.base != NONE {
            let d = self.key_dim(l.base, take)?;
            out = out.plus(&Lin::dim(d))?;
        }
        if l.minus != NONE {
            let d = self.key_dim(l.minus, take)?;
            out = out.minus(&Lin::dim(d))?;
        }
        Some(out)
    }

    pub fn rel_lin(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        take: bool,
        top: bool,
    ) -> Result<Option<Lin>, Error> {
        if node == NO_NODE {
            return Ok(None);
        }
        if let Some(k) = integer(system, nodes, node)? {
            return Ok(Some(Lin::constant(k)));
        }
        if let Some(s) = symbol(system, nodes, node)? {
            let v = match self.find_var(&s) {
                Some(v) => v,
                None => return Ok(None),
            };
            if !self.vars[v].ty.is_integer() {
                return Ok(None);
            }
            let nonneg = self.vars[v].nonneg;
            let k = match self.intern(s, 1u64 << v, false, nonneg) {
                Some(k) => k,
                None => return Ok(None),
            };
            return Ok(match self.key_dim(k, take) {
                Some(d) => Some(Lin::dim(d)),
                None => None,
            });
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(None),
        };
        let a = child(system, nodes, node, 1)?;
        if h.is(b"begin") && top {
            let mut last = a;
            while last != NO_NODE {
                let n = next(system, nodes, last)?;
                if n == NO_NODE {
                    break;
                }
                last = n;
            }
            return self.rel_lin(system, nodes, last, take, false);
        }
        let b = next(system, nodes, a)?;
        if h.is(b"the") {
            return self.rel_lin(system, nodes, b, take, false);
        }
        let add = h.is(b"add.trap");
        let sub = h.is(b"sub.trap");
        let mul = h.is(b"mul.trap");
        if !add && !sub && !mul {
            return Ok(None);
        }
        let x = match self.rel_lin(system, nodes, a, take, false)? {
            Some(x) => x,
            None => return Ok(None),
        };
        let y = match self.rel_lin(system, nodes, b, take, false)? {
            Some(y) => y,
            None => return Ok(None),
        };
        Ok(if add {
            x.plus(&y)
        } else if sub {
            x.minus(&y)
        } else if x.is_constant() {
            y.scale(x.c)
        } else if y.is_constant() {
            x.scale(y.c)
        } else {
            None
        })
    }

    fn extras(&mut self, state: &State, out: &mut [Lin; EXTRAS]) -> usize {
        let mut n = 0;
        let mut d = 0;
        while d < self.dim_count {
            let x = self.dims[d];
            if x.kind == KEY
                && n < EXTRAS
                && self.find_dim(KEY, x.key, NONE, NONE) == Some(d)
                && self.keys[x.key as usize].nonneg
            {
                out[n] = Lin::dim(d);
                n += 1;
            }
            d += 1;
        }
        let mut i = 0;
        while i < state.known.lower_count {
            let k = state.known.lower_key[i];
            if let Some(d) = self.key_dim(k, false)
                && let Some(l) = Lin::dim(d).add_constant(-state.known.lower[i])
                && n < EXTRAS
            {
                out[n] = l;
                n += 1;
            }
            i += 1;
        }
        i = 0;
        while i < state.known.upper_count {
            let k = state.known.upper_key[i];
            let bound = state.known.upper[i];
            if let Some(d) = self.key_dim(k, false)
                && let Some(b) = self.lin_of(&bound, false)
                && let Some(l) = b.minus(&Lin::dim(d))
                && let Some(l) = l.add_constant(-1)
                && n < EXTRAS
            {
                out[n] = l;
                n += 1;
            }
            i += 1;
        }
        n
    }

    pub fn rel_entails(&mut self, state: &State, l: &Lin) -> bool {
        let mut extra = [Lin::constant(0); EXTRAS];
        let n = self.extras(state, &mut extra);
        state.rel.entails_ge(l, &extra[..n])
    }

    fn rel_entails_eq(&mut self, state: &State, l: &Lin) -> bool {
        let mut extra = [Lin::constant(0); EXTRAS];
        let n = self.extras(state, &mut extra);
        state.rel.entails_eq(l, &extra[..n])
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rel_assume(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &mut State,
        w: &[u8],
        truth: bool,
        a1: u32,
        a2: u32,
    ) -> Result<(), Error> {
        let comparison = w == b"lt" || w == b"le" || w == b"gt" || w == b"ge" || w == b"eq";
        let comparison = comparison || w == b"ne";
        if state.dead || !comparison {
            return Ok(());
        }
        let right_begin = is_name(system, nodes, a2, b"begin")?;
        let x = match self.rel_lin(system, nodes, a1, true, !right_begin)? {
            Some(x) => x,
            None => return Ok(()),
        };
        let y = match self.rel_lin(system, nodes, a2, true, x.is_constant())? {
            Some(y) => y,
            None => return Ok(()),
        };
        let (ge, eq) = match (w, truth) {
            (b"lt", true) | (b"ge", false) => (less_one(y.minus(&x)), false),
            (b"le", true) | (b"gt", false) => (y.minus(&x), false),
            (b"gt", true) | (b"le", false) => (less_one(x.minus(&y)), false),
            (b"ge", true) | (b"lt", false) => (x.minus(&y), false),
            (b"eq", true) | (b"ne", false) => (x.minus(&y), true),
            _ => return Ok(()),
        };
        if let Some(l) = ge {
            let ok = if eq {
                state.rel.assume_eq(&l)
            } else {
                state.rel.assume_ge(&l)
            };
            if !ok {
                *state = State::dead();
            }
        }
        Ok(())
    }

    pub fn rel_remainder(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &State,
        scrutinee: u32,
    ) -> Result<Option<(Lin, i64)>, Error> {
        if state.dead || !is_name(system, nodes, scrutinee, b"rem.trap")? {
            return Ok(None);
        }
        let a = child(system, nodes, scrutinee, 1)?;
        let b = next(system, nodes, a)?;
        let k = match self.rel_lin(system, nodes, b, false, false)? {
            Some(k) if k.is_constant() && k.c > 0 && k.c <= 64 => k.c,
            _ => return Ok(None),
        };
        let x = match self.rel_lin(system, nodes, a, true, false)? {
            Some(x) => x,
            None => return Ok(None),
        };
        if !self.rel_entails(state, &x) {
            return Ok(None);
        }
        Ok(Some((x, k)))
    }

    pub fn rel_case(&mut self, state: &mut State, a: &Lin, k: i64, r: i64) {
        if state.dead {
            return;
        }
        if r < 0 || r >= k {
            *state = State::dead();
            return;
        }
        let mut extra = [Lin::constant(0); EXTRAS];
        let n = self.extras(state, &mut extra);
        let mut q = 0;
        while q <= self.dim_count {
            let f = if q == self.dim_count {
                Some(*a)
            } else {
                a.combine(1, &Lin::dim(q), -k)
            };
            if let Some(f) = f {
                let (low, high) = state.rel.bounds(&f, &extra[..n]);
                if let (Some(lo), Some(hi)) = (low, high)
                    && hi - lo < k
                {
                    let v = lo + (r - lo).rem_euclid(k);
                    let ok = v <= hi
                        && match f.add_constant(-v) {
                            Some(e) => state.rel.assume_eq(&e),
                            None => true,
                        };
                    if !ok {
                        *state = State::dead();
                        return;
                    }
                }
            }
            q += 1;
        }
    }

    pub fn rel_rhs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &State,
        e: u32,
    ) -> Result<Plan, Error> {
        let mut plan = Plan::none();
        if state.dead {
            return Ok(plan);
        }
        let mut e = e;
        while e != NO_NODE && is_name(system, nodes, e, b"the")? {
            e = child(system, nodes, e, 2)?;
        }
        let mut divisor = 1;
        let mut form = e;
        if is_name(system, nodes, e, b"div.trap")? {
            let a = child(system, nodes, e, 1)?;
            let b = next(system, nodes, a)?;
            match self.rel_lin(system, nodes, b, false, false)? {
                Some(d) if d.is_constant() && d.c > 0 => {
                    divisor = d.c;
                    form = a;
                }
                _ => return Ok(plan),
            }
        }
        let lin = match self.rel_lin(system, nodes, form, divisor > 1, divisor == 1)? {
            Some(l) => l,
            None => match self.rel_wrap(system, nodes, state, form)? {
                Some(l) => l,
                None => return Ok(plan),
            },
        };
        if divisor > 1 && !self.rel_entails(state, &lin) {
            return Ok(plan);
        }
        plan.how = if divisor > 1 { 2 } else { 1 };
        plan.lin = lin;
        plan.divisor = divisor;
        Ok(plan)
    }

    fn rel_wrap(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &State,
        form: u32,
    ) -> Result<Option<Lin>, Error> {
        let sub = is_name(system, nodes, form, b"sub.wrap")?;
        let add = is_name(system, nodes, form, b"add.wrap")?;
        if !sub && !add {
            return Ok(None);
        }
        let a = child(system, nodes, form, 1)?;
        let b = next(system, nodes, a)?;
        let c = match self.rel_lin(system, nodes, b, false, false)? {
            Some(c) if c.is_constant() && c.c >= 0 => c.c,
            _ => return Ok(None),
        };
        let x = match self.rel_lin(system, nodes, a, false, false)? {
            Some(x) => x,
            None => return Ok(None),
        };
        if sub {
            let r = match x.add_constant(-c) {
                Some(r) => r,
                None => return Ok(None),
            };
            return Ok(if self.rel_entails(state, &r) {
                Some(r)
            } else {
                None
            });
        }
        let wide = match symbol(system, nodes, a)? {
            Some(s) => match self.find_var(&s) {
                Some(v) => {
                    let t = self.vars[v].ty;
                    t.is_integer() && !t.signed && t.size >= self.address_bytes
                }
                None => false,
            },
            None => false,
        };
        let r = match x.add_constant(c) {
            Some(r) => r,
            None => return Ok(None),
        };
        if !wide {
            return Ok(None);
        }
        let mut d = 0;
        while d < self.dim_count {
            let k = self.dims[d];
            let length = k.kind == EXTENT
                || k.kind == ENTRY
                || (k.kind == KEY
                    && (k.key as usize) < self.key_count
                    && self.keys[k.key as usize].ghost);
            if length
                && let Some(gap) = Lin::dim(d).minus(&r)
                && self.rel_entails(state, &gap)
            {
                return Ok(Some(r));
            }
            d += 1;
        }
        Ok(None)
    }

    pub fn rel_plan(&mut self, x: usize, rhs: &Plan) -> Plan {
        let mut plan = *rhs;
        plan.dim = NONE;
        if !self.vars[x].ty.is_integer() || self.is_addressed(&self.vars[x].name) {
            return plan;
        }
        let name = self.vars[x].name;
        let nonneg = self.vars[x].nonneg;
        let k = match self.intern(name, 1u64 << x, false, nonneg) {
            Some(k) => k,
            None => return plan,
        };
        let take = plan.how != 0 && (!plan.lin.is_constant() || self.is_counter(&name));
        let d = match self.key_dim(k, take) {
            Some(d) => d,
            None => return plan,
        };
        plan.dim = d as u8;
        if plan.how == 2 && plan.lin.a[d] != 0 {
            plan.how = 0;
        }
        plan
    }

    pub fn rel_apply(&mut self, state: &mut State, plan: &Plan) {
        if plan.dim == NONE || state.dead {
            return;
        }
        let d = plan.dim as usize;
        match plan.how {
            1 => state.rel.assign(d, &plan.lin),
            2 => {
                state.rel.forget(d);
                let kx = Lin::dim(d).scale(plan.divisor);
                if let Some(kx) = kx {
                    if let Some(l) = plan.lin.minus(&kx) {
                        state.rel.add_ge(&l);
                    }
                    if let Some(l) = kx.minus(&plan.lin)
                        && let Some(l) = l.add_constant(plan.divisor - 1)
                    {
                        state.rel.add_ge(&l);
                    }
                }
            }
            _ => state.rel.forget(d),
        }
    }

    pub fn rel_forget_key(&mut self, state: &mut State, k: u8) {
        if let Some(d) = self.find_dim(KEY, k, NONE, NONE)
            && d as u8 != self.keep_dim
        {
            state.rel.forget(d);
        }
    }

    pub fn rel_forget_var(&mut self, state: &mut State, v: usize) {
        let mut d = 0;
        while d < self.dim_count {
            let x = self.dims[d];
            if x.kind == KEY && x.vars & (1u64 << v) != 0 || x.kind == EXTENT && x.var as usize == v
            {
                state.rel.forget(d);
            }
            d += 1;
        }
        state.object[v] = NONE;
    }

    pub fn extent_of(&mut self, v: &Value, take: bool) -> Option<Lin> {
        if v.extent != NONE && v.extent_epoch == self.epoch {
            let off = self.lin_of(&v.extent_offset, take)?;
            return Lin::dim(v.extent as usize).plus(&off);
        }
        self.lin_of(&v.length, take)
    }

    pub fn rel_read(&self, state: &State, x: usize, value: &mut Value) {
        if let Some(d) = self.find_dim(EXTENT, NONE, x as u8, NONE) {
            value.extent = d as u8;
            value.extent_offset = Length::constant(0);
            value.extent_epoch = self.epoch;
        }
        value.object = state.object[x];
        value.zt = state.zt[x];
        value.byte_scaled = state.byte_scaled[x];
    }

    pub fn rel_bind(&mut self, state: &mut State, x: usize, v: &Value, original: &Value) {
        let not_addr = !self.is_addressed(&self.vars[x].name);
        let bytes = crate::function::is_void(&original.element) && v.element_size == 1;
        let from_bytes = original.element_size == 1
            || crate::function::is_void(&original.element)
            || original.byte_scaled;
        let word_cast = from_bytes && v.element_size > 1 && not_addr;
        let back_to_bytes = original.byte_scaled && v.element_size == 1 && not_addr;
        let same =
            (v.element == original.element || bytes) && v.length == original.length && not_addr;
        let keep_extent = same || word_cast || back_to_bytes;
        let found = self.find_dim(EXTENT, NONE, x as u8, NONE);
        let lin_source = if word_cast || back_to_bytes {
            original
        } else {
            v
        };
        let d = match found {
            Some(d) => Some(d),
            None if keep_extent
                && (!self.is_counter(&self.vars[x].name) || word_cast || back_to_bytes) =>
            {
                let mut dim = Dim::empty();
                dim.kind = EXTENT;
                dim.var = x as u8;
                if self.extent_of(lin_source, true).is_some() {
                    self.new_dim(dim)
                } else {
                    None
                }
            }
            None => None,
        };
        let lin = if keep_extent {
            self.extent_of(lin_source, true)
        } else {
            None
        };
        state.zt[x] = same && v.zt && !self.vars[x].ty.one;
        state.byte_scaled[x] = if word_cast {
            lin.is_some()
        } else if back_to_bytes {
            false
        } else {
            same && v.byte_scaled
        };
        self.epoch = self.epoch.wrapping_add(1);
        state.object[x] = NONE;
        let d = match d {
            Some(d) => d,
            None => return,
        };
        match lin {
            Some(l) => {
                state.rel.assign(d, &l);
                state.object[x] = lin_source.object;
            }
            None => state.rel.forget(d),
        }
    }

    pub fn rel_extent_start(&mut self, state: &mut State, x: usize, l: &Lin) {
        if self.find_dim(EXTENT, NONE, x as u8, NONE).is_some()
            || self.is_addressed(&self.vars[x].name)
        {
            return;
        }
        let mut dim = Dim::empty();
        dim.kind = EXTENT;
        dim.var = x as u8;
        if let Some(d) = self.new_dim(dim) {
            state.rel.assign(d, l);
        }
    }

    pub fn rel_params(&mut self, state: &mut State) {
        let mut v = 0;
        while v < self.var_count {
            let var = self.vars[v];
            if var.param != NONE
                && var.param < 8
                && var.ty.is_pointer()
                && !var.ty.one
                && self.is_stored(&var.name)
                && !self.is_addressed(&var.name)
                && self.dim_count + 2 <= DIMS
                && let Some(l) = self.lin_of(&state.length[v], true)
            {
                let mut e = Dim::empty();
                e.kind = ENTRY;
                e.param = var.param;
                let mut w = e;
                w.kind = WRITTEN;
                if let (Some(de), Some(dw)) = (self.new_dim(e), self.new_dim(w))
                    && let Some(x) = Lin::dim(de).minus(&l)
                {
                    state.rel.add_eq(&x);
                    state.rel.add_eq(&Lin::dim(dw));
                    state.object[v] = var.param;
                }
            }
            v += 1;
        }
    }

    pub fn rel_inside(&mut self, state: &State, base: &Value, index: &Length, step: bool) -> bool {
        if state.dead {
            return false;
        }
        let len = match self.extent_of(base, false) {
            Some(l) => l,
            None => return false,
        };
        let i = match self.lin_of(index, false) {
            Some(i) => i,
            None => return false,
        };
        let lower = self.rel_entails(state, &i)
            || match self.lin_of(&base.behind, false) {
                Some(b) => match i.plus(&b) {
                    Some(f) => self.rel_entails(state, &f),
                    None => false,
                },
                None => false,
            };
        if !lower {
            return false;
        }
        let scale: i64 = if base.byte_scaled && base.element_size > 1 {
            base.element_size as i64
        } else {
            1
        };
        let scaled_i = if scale > 1 {
            match i.scale(scale) {
                Some(si) => si,
                None => return false,
            }
        } else {
            i
        };
        let room = match len.minus(&scaled_i) {
            Some(r) => r,
            None => return false,
        };
        let room = if step {
            Some(room)
        } else {
            room.add_constant(-scale)
        };
        match room {
            Some(r) => self.rel_entails(state, &r),
            None => false,
        }
    }

    pub fn rel_store(&mut self, state: &mut State, base: &Value, index: &Length) {
        if state.dead || base.object == NONE {
            return;
        }
        let (de, dw) = match (
            self.find_dim(ENTRY, NONE, NONE, base.object),
            self.find_dim(WRITTEN, NONE, NONE, base.object),
        ) {
            (Some(e), Some(w)) => (e, w),
            _ => return,
        };
        let len = match self.extent_of(base, false) {
            Some(l) => l,
            None => return,
        };
        let i = match self.lin_of(index, false) {
            Some(i) => i,
            None => return,
        };
        let scale: i64 = if base.byte_scaled && base.element_size > 1 {
            base.element_size as i64
        } else {
            1
        };
        let scaled_i = if scale > 1 {
            match i.scale(scale) {
                Some(si) => si,
                None => return,
            }
        } else {
            i
        };
        let at = Lin::dim(de).minus(&len);
        let at = match at {
            Some(a) => a.plus(&scaled_i),
            None => None,
        };
        let gap = match at {
            Some(a) => a.minus(&Lin::dim(dw)),
            None => None,
        };
        if let Some(g) = gap
            && self.rel_entails_eq(state, &g)
            && let Some(next) = Lin::dim(dw).add_constant(scale)
        {
            state.rel.assign(dw, &next);
        }
    }

    pub fn rel_fills(&mut self) -> u8 {
        let exit = self.exit;
        if exit.dead {
            return 0;
        }
        let mut out = 0u8;
        let mut d = 0;
        while d < self.dim_count {
            let x = self.dims[d];
            if x.kind == ENTRY
                && let Some(w) = self.find_dim(WRITTEN, NONE, NONE, x.param)
                && let Some(l) = Lin::dim(w).minus(&Lin::dim(d))
                && self.rel_entails(&exit, &l)
            {
                out |= 1 << x.param;
            }
            d += 1;
        }
        out
    }
}

fn less_one(l: Option<Lin>) -> Option<Lin> {
    match l {
        Some(l) => l.add_constant(-1),
        None => None,
    }
}
