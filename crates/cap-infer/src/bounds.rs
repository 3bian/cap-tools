// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::error::Error;
use crate::finding::{Finding, replace, wrap};
use crate::function::Function;
use crate::length::{Length, NONE};
use crate::module::{Member, Module};
use crate::ownership::action;
use crate::reason::{Reason, Wrong};
use crate::safety::Safety;
use crate::site::{Kind, Site};
use crate::source::{canonical, child, end, get, head, integer, next, span, symbol};
use crate::state::{LIVE, State};
use crate::text::{Name, ShortName, Text};
use crate::types::Shape;
use crate::value::{
    FROM_CALL, FROM_CAST, FROM_ELEMENT, FROM_FIELD, FROM_GLOBAL, FROM_PARAM, Provenance, Value,
};

const PROVEN: u8 = 0;
const UNKNOWN: u8 = 2;
const VIOLATION: u8 = 1;

impl Function {
    pub fn address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let x = child(system, nodes, node, 1)?;
        if let Some(name) = symbol(system, nodes, x)?
            && let Some(v) = self.find_var(&name)
        {
            let ty = self.vars[v].ty;
            let mut site = Site::new(Kind::Stack, name, span(system, nodes, x)?);
            site.size = None;
            site.var = v;
            let mut out = Value::none();
            out.pointer = true;
            if let Some(s) = self.site_at(get(system, nodes, node)?.id, site) {
                state.site[s] = LIVE;
                out.mask = 1 << s;
                out.must = 1 << s;
            }
            out.behind = Length::constant(0);
            if ty.shape == Shape::Array {
                out.length = Length::constant(ty.length as i64);
                out.element = ty.element;
                out.element_size = ty.element_size;
                out.element_pointer = ty.element_pointer;
            } else {
                out.length = Length::constant(1);
                let mut text = Text::new();
                canonical(system, nodes, x, &mut text)?;
                out.element = if ty.shape == Shape::Record {
                    ty.element
                } else {
                    ShortName::new()
                };
                out.element_size = ty.size;
            }
            return Ok(out);
        }
        match head(system, nodes, x)? {
            Some(h) if h.is(b"index") => {
                let b = child(system, nodes, x, 1)?;
                let i = child(system, nodes, x, 2)?;
                let base = self.expr(system, nodes, module, state, b)?;
                let index = self.expr(system, nodes, module, state, i)?;
                if base.reaches() || base.origin != 0 {
                    self.use_value(system, nodes, module, state, &base, x)?;
                }
                self.index_check(system, nodes, module, state, &base, &index, x, true)?;
                let mut out = base;
                out.pointer = true;
                out.var = NONE;
                out.fresh = 0;
                out.from = NONE;
                out.length = if index.linear.known {
                    base.length.sub(index.linear)
                } else {
                    Length::unknown(Reason::MissingBound)
                };
                out.behind = base.behind.add(index.linear);
                if base.byte_scaled && base.element_size > 1 {
                    if index.linear.is_constant() {
                        let byte_step = Length::constant(
                            index
                                .linear
                                .constant
                                .saturating_mul(base.element_size as i64),
                        );
                        out.extent_offset = base.extent_offset.sub(byte_step);
                    } else {
                        out.extent = NONE;
                        out.object = NONE;
                    }
                } else {
                    out.extent_offset = base.extent_offset.sub(index.linear);
                }
                if !index.linear.known || !out.extent_offset.known {
                    out.extent = NONE;
                    out.object = NONE;
                }
                Ok(out)
            }
            Some(h) if h.is(b"deref") => {
                let p = child(system, nodes, x, 1)?;
                self.expr(system, nodes, module, state, p)
            }
            _ => {
                let (base, field, field_size, field_elem, is_fam) = match head(system, nodes, x)? {
                    Some(h) if h.is(b"field") => {
                        let (b, mem) = self.reach(system, nodes, module, state, x, false)?;
                        let (fsize, felem, fam) = match mem {
                            Some(m) => (
                                m.ty.size,
                                m.ty.element,
                                m.ty.shape == Shape::Array && m.ty.length == 0,
                            ),
                            None => (0, ShortName::new(), false),
                        };
                        (b, true, fsize, felem, fam)
                    }
                    _ => (
                        self.expr(system, nodes, module, state, x)?,
                        false,
                        0,
                        ShortName::new(),
                        false,
                    ),
                };
                let mut out = Value::none();
                out.pointer = true;
                out.mask = base.mask;
                out.must = base.must;
                out.origin = base.origin;
                out.element = field_elem;
                out.element_size = field_size;
                out.length = if field && !is_fam {
                    Length::constant(1)
                } else {
                    Length::unknown(Reason::MissingBound)
                };
                out.behind = if field && !is_fam {
                    Length::constant(0)
                } else {
                    Length::unknown(Reason::MissingBound)
                };
                Ok(out)
            }
        }
    }

    pub fn assume(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        c: u32,
        truth: bool,
    ) -> Result<(), Error> {
        if state.dead || c == NO_NODE {
            return Ok(());
        }
        if let Some(b) = boolean(system, nodes, c)? {
            if b != truth {
                *state = State::dead();
            }
            return Ok(());
        }
        let h = match head(system, nodes, c)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let a1 = child(system, nodes, c, 1)?;
        let a2 = next(system, nodes, a1)?;
        let w = h.get();
        if w == b"not" {
            return self.assume(system, nodes, module, state, a1, !truth);
        }
        if (w == b"and-then" || w == b"and") && truth {
            if !may_change(system, nodes, a2)? {
                self.assume(system, nodes, module, state, a1, true)?;
            }
            return self.assume(system, nodes, module, state, a2, true);
        }
        if (w == b"or-else" || w == b"or") && !truth {
            if !may_change(system, nodes, a2)? {
                self.assume(system, nodes, module, state, a1, false)?;
            }
            return self.assume(system, nodes, module, state, a2, false);
        }
        if w == b"if" && truth {
            let a3 = next(system, nodes, a2)?;
            if let Some(false) = boolean(system, nodes, a3)? {
                if !may_change(system, nodes, a2)? {
                    self.assume(system, nodes, module, state, a1, true)?;
                }
                return self.assume(system, nodes, module, state, a2, true);
            }
            return Ok(());
        }
        if (w == b"eq" || w == b"ne")
            && let Some(inner) = self.flag(system, nodes, module, a1, a2)?
        {
            return self.assume(system, nodes, module, state, inner, truth == (w == b"ne"));
        }
        self.rel_assume(system, nodes, state, w, truth, a1, a2)?;
        if state.dead {
            return Ok(());
        }
        if (w == b"eq" && truth) || (w == b"ne" && !truth) {
            self.zt_eq_nonzero(system, nodes, module, state, a1, a2)?;
            if state.dead {
                return Ok(());
            }
        }
        if (w == b"ne" && truth) || (w == b"eq" && !truth) {
            if self.null_contradiction(system, nodes, state, a1, a2)?
                || self.null_contradiction(system, nodes, state, a2, a1)?
            {
                *state = State::dead();
                return Ok(());
            }
            self.not_terminator(system, nodes, module, state, a1, a2)?;
            self.not_terminator(system, nodes, module, state, a2, a1)?;
            if state.dead {
                return Ok(());
            }
            let x = self.linear(system, nodes, module, a1)?;
            let y = self.linear(system, nodes, module, a2)?;
            if y.is_constant_of(0)
                && x.known
                && x.base != NONE
                && x.minus == NONE
                && x.constant == 0
                && self.nonneg(state, x.base)
            {
                self.less(state, Length::constant(0), x);
                if let Some(d) = self.key_dim(x.base, true)
                    && let Some(l) = crate::relations::Lin::dim(d).add_constant(-1)
                    && !state.rel.assume_ge(&l)
                {
                    *state = State::dead();
                }
                return Ok(());
            }
        }
        let x = self.linear(system, nodes, module, a1)?;
        let y = self.linear(system, nodes, module, a2)?;
        let (left, right) = match (w, truth) {
            (b"lt", true) | (b"ge", false) => (x, y),
            (b"le", true) | (b"gt", false) => (x, y.plus(1)),
            (b"gt", true) | (b"le", false) => (y, x),
            (b"ge", true) | (b"lt", false) => (y, x.plus(1)),
            (b"eq", true) => {
                self.less(state, x, y.plus(1));
                self.less(state, y, x.plus(1));
                return Ok(());
            }
            _ => return Ok(()),
        };
        self.less(state, left, right);
        Ok(())
    }

    fn assume_zt_nonzero(&mut self, state: &mut State, v: usize, index: Length) {
        let var = self.vars[v];
        let mut base = Value::none();
        base.pointer = true;
        base.length = state.length[v];
        base.behind = state.behind[v];
        base.element = var.ty.element;
        base.element_size = var.ty.element_size;
        self.rel_read(state, v, &mut base);
        let inside = self.rel_inside(state, &base, &index, false)
            || self.prove(state, &index, &base.length, &base.behind) == PROVEN;
        if !inside {
            return;
        }
        if index.is_constant_of(0) && v < crate::aliases::VARS {
            state.zt_nz |= 1u128 << v;
        }
        if let Some(len) = self.extent_of(&base, true)
            && let Some(at) = self.lin_of(&index, true)
            && let Some(room) = len.minus(&at)
            && let Some(room) = room.add_constant(-2)
            && !state.rel.assume_ge(&room)
        {
            *state = State::dead();
            return;
        }
        if base.length.known {
            self.less(state, index.plus(1), base.length);
        }
    }

    fn bound_name(&self, state: &State, index: &Length) -> Option<Name> {
        if !index.known || index.base == NONE || index.minus != NONE {
            return None;
        }
        let mut i = 0;
        while i < state.known.upper_count {
            let b = state.known.upper[i];
            if state.known.upper_key[i] == index.base && b.base != NONE && b.minus == NONE {
                let text = self.keys[b.base as usize].text;
                let t = text.get();
                if t.starts_with(b"(field ") && t.ends_with(b")") {
                    let mut s = t.len() - 1;
                    while s > 0 && t[s - 1] != b' ' {
                        s -= 1;
                    }
                    return Name::from(&t[s..t.len() - 1]);
                }
                if !t.starts_with(b"(") {
                    return Some(text);
                }
            }
            i += 1;
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn capability_bounded(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &State,
        base: &Value,
        index: &Length,
        node: u32,
    ) -> Result<bool, Error> {
        if base.length.why() != Reason::HandBuiltContainer
            || base.provenance.kind != FROM_FIELD
            || !module.capability_checked(
                system,
                &base.provenance.a.name(),
                &base.provenance.b.name(),
                Safety::Spatial,
            )?
        {
            return Ok(false);
        }
        let member = checked_member(&base.provenance);
        if self.is_checked(Safety::Spatial, &member) {
            return Ok(true);
        }
        let at = span(system, nodes, node)?;
        let mut f = Finding::unproven(Safety::Spatial, Reason::HandBuiltContainer, at, member);
        let mut d = Text::new();
        d.put(b"`");
        d.put(member.get());
        d.put(b"` has no `:counted-by`, and nothing checks it here");
        f.detail(d.get());
        let bound = self.bound_name(state, index);
        let prov = base.provenance;
        self.container_fix(system, nodes, module, &mut f, &prov, bound, index, node)?;
        self.note_checked(f);
        Ok(true)
    }

    #[allow(clippy::too_many_arguments)]
    fn check_fix(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &State,
        f: &mut Finding,
        index: &Length,
        len: &Length,
        node: u32,
        step: bool,
    ) -> Result<(), Error> {
        if !index.known {
            return self.unsafe_fix(system, nodes, f, node);
        }
        let lower = !(index.is_constant() && index.constant >= 0)
            && !(index.minus == NONE
                && index.base != NONE
                && self.nonneg(state, index.base)
                && index.constant >= 0);
        self.guard(system, nodes, f, index, len, node, step, lower)
    }

    #[allow(clippy::too_many_arguments)]
    fn container_fix(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        f: &mut Finding,
        prov: &Provenance,
        bound: Option<Name>,
        index: &Length,
        node: u32,
    ) -> Result<(), Error> {
        let mut entry = Text::new();
        entry.put(b":counted-by ");
        let field = match bound {
            Some(n) => Some(n),
            None => {
                if prov.kind == FROM_FIELD {
                    module.integer_field(system, &prov.a.name())?
                } else {
                    None
                }
            }
        };
        match field {
            Some(n) => entry.put(n.get()),
            None => entry.number(constant_or_one(index)),
        }
        if !self.member_fix(system, module, f, prov, entry.get())? {
            self.unsafe_fix(system, nodes, f, node)?;
        }
        Ok(())
    }

    fn element_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        base: &Value,
        node: u32,
    ) -> Result<Value, Error> {
        let mut v = Value::none();
        if base.element_pointer {
            v.pointer = true;
            v.origin = Reason::HandBuiltContainer.code();
            v.length = Length::unknown(Reason::HandBuiltContainer);
            v.provenance.kind = FROM_ELEMENT;
            v.provenance.span = span(system, nodes, node)?;
        } else if let Some((element, length)) = array_text(base.element.get()) {
            v.pointer = true;
            v.length = Length::constant(length);
            v.behind = Length::constant(0);
            v.element = element;
        } else {
            v.record = base.element;
        }
        Ok(v)
    }

    #[allow(clippy::too_many_arguments)]
    fn enlarge_or_check(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &State,
        f: &mut Finding,
        base: &Value,
        index: &Length,
        len: &Length,
        needed: i64,
        node: u32,
        call: bool,
    ) -> Result<(), Error> {
        if base.from != NONE {
            let site = self.sites[base.from as usize];
            if let Some(size) = site.size {
                let n = if site.size_bytes {
                    needed.saturating_mul(if base.element_size == 0 {
                        1
                    } else {
                        base.element_size as i64
                    })
                } else {
                    needed
                };
                let mut t = Text::new();
                t.number(n);
                let mut extra = Text::new();
                extra.number(n);
                f.fix(
                    action(b":enlarge", f.subject.get(), extra.get()).get(),
                    replace(size, t.get()),
                );
                return Ok(());
            }
        }
        let _ = state;
        if call {
            let count = index.plus(1);
            return self.guard(system, nodes, f, &count, len, node, true, false);
        }
        self.guard(system, nodes, f, index, len, node, false, false)
    }

    fn field_key(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        base: u32,
        owner: &Name,
        f: &Name,
    ) -> Result<Option<u8>, Error> {
        let mut text = Text::new();
        text.put(b"(field ");
        canonical(system, nodes, base, &mut text)?;
        text.put(b" ");
        text.put(f.get());
        text.put(b")");
        if text.full {
            return Ok(None);
        }
        let name = match Name::from(text.get()) {
            Some(n) => n,
            None => return Ok(None),
        };
        let mut vars = 0u128;
        let mut base_key_vars = 0u128;
        if let Some(k) = self.key_of(system, nodes, module, base)? {
            base_key_vars = self.keys[k as usize].vars;
        }
        vars |= base_key_vars;
        let nonneg = match module.member(system, owner, f)? {
            Some(m) => m.ty.is_integer() && !m.ty.signed,
            None => false,
        };
        Ok(self.intern(name, vars, true, nonneg))
    }

    fn first_integer_param(&self) -> Option<Name> {
        let mut v = 0;
        while v < self.var_count {
            if self.vars[v].param != NONE && self.vars[v].ty.is_integer() {
                return Some(self.vars[v].name);
            }
            v += 1;
        }
        None
    }

    fn flag(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        x: u32,
        y: u32,
    ) -> Result<Option<u32>, Error> {
        if y == NO_NODE || !self.linear(system, nodes, module, y)?.is_constant_of(0) {
            return Ok(None);
        }
        match head(system, nodes, x)? {
            Some(h) if h.is(b"if") => {}
            _ => return Ok(None),
        }
        let c = child(system, nodes, x, 1)?;
        let one = next(system, nodes, c)?;
        let zero = next(system, nodes, one)?;
        if one == NO_NODE
            || zero == NO_NODE
            || !self.linear(system, nodes, module, one)?.is_constant_of(1)
            || !self.linear(system, nodes, module, zero)?.is_constant_of(0)
        {
            return Ok(None);
        }
        Ok(Some(c))
    }

    fn ghostly(&self, l: &Length) -> bool {
        l.known && (self.is_ghost(l.base) || self.is_ghost(l.minus))
    }

    #[allow(clippy::too_many_arguments)]
    fn guard(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: &mut Finding,
        index: &Length,
        len: &Length,
        node: u32,
        call_or_step: bool,
        lower: bool,
    ) -> Result<(), Error> {
        if self.ghostly(index) || self.ghostly(len) {
            return self.unsafe_fix(system, nodes, f, node);
        }
        let target = if call_or_step && head(system, nodes, node)?.is_none() {
            node
        } else {
            self.place_root(system, nodes, node)?
        };
        let target = if call_or_step {
            self.statement(system, nodes, target)?
        } else {
            target
        };
        let mut i = Text::new();
        self.render(index, &mut i);
        let mut l = Text::new();
        self.render(len, &mut l);
        if i.full || l.full {
            return self.unsafe_fix(system, nodes, f, node);
        }
        let mut before = Text::new();
        before.put(b"(begin ");
        if lower {
            before.put(b"(if (lt ");
            before.put(i.get());
            before.put(b" 0) (trap)) ");
        }
        before.put(if call_or_step {
            b"(if (gt "
        } else {
            b"(if (ge "
        });
        before.put(i.get());
        before.put(b" ");
        before.put(l.get());
        before.put(b") (trap)) ");
        let s = span(system, nodes, target)?;
        let e = end(system, nodes, target)?;
        let mut extra = Text::new();
        extra.string(i.get());
        extra.put(b" ");
        extra.string(l.get());
        f.fix(
            action(b":add-check", f.subject.get(), extra.get()).get(),
            wrap(s, e, before.get(), b")"),
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn index_check(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        base: &Value,
        index: &Value,
        node: u32,
        step: bool,
    ) -> Result<(), Error> {
        if state.dead || self.quiet > 0 {
            return Ok(());
        }
        let len = base.length;
        let subject = self.subject(base);
        let at = span(system, nodes, node)?;
        if !len.known {
            if self.rel_inside(state, base, &index.linear, step)
                || self.capability_bounded(
                    system,
                    nodes,
                    module,
                    state,
                    base,
                    &index.linear,
                    node,
                )?
            {
                return Ok(());
            }
            return self.unknown_length(system, nodes, module, state, base, &index.linear, node);
        }
        let bound = if step { len.plus(1) } else { len };
        let mut proof = self.prove(state, &index.linear, &bound, &base.behind);
        if proof == UNKNOWN && self.rel_inside(state, base, &index.linear, step) {
            proof = PROVEN;
        }
        match proof {
            PROVEN => Ok(()),
            VIOLATION => {
                let zero_pun = len.is_constant()
                    && len.constant == 0
                    && index.linear.is_constant()
                    && index.linear.constant == 0;
                let downgrade = (step || zero_pun) && self.lenient_step;
                let mut f = if downgrade {
                    Finding::unproven(Safety::Spatial, Reason::MissingBound, at, subject)
                } else {
                    Finding::violation(Safety::Spatial, Wrong::OutOfBounds, at, subject)
                };
                let mut d = Text::new();
                d.put(b"index ");
                d.number(index.linear.constant);
                d.put(b" of `");
                d.put(subject.get());
                let from_start = base.behind.add(index.linear);
                if from_start.is_constant() && from_start.constant < 0 {
                    d.put(b"` is ");
                    let n = from_start.constant.saturating_neg();
                    d.number(n);
                    let unit: &[u8] = if n == 1 { b" element" } else { b" elements" };
                    d.put(unit);
                    d.put(b" before the start of its object");
                } else {
                    d.put(b"` is outside its ");
                    if len.is_constant() {
                        d.number(len.constant);
                        d.put(b" ");
                    }
                    d.put(b"elements");
                }
                f.detail(d.get());
                if downgrade {
                    self.unsafe_fix(system, nodes, &mut f, node)?;
                    return self.report(f);
                }
                let needed = if step {
                    index.linear.constant
                } else {
                    index.linear.constant.saturating_add(1)
                };
                self.enlarge_or_check(
                    system,
                    nodes,
                    state,
                    &mut f,
                    base,
                    &index.linear,
                    &len,
                    needed,
                    node,
                    false,
                )?;
                self.report(f)
            }
            _ => {
                let mut f = Finding::unproven(Safety::Spatial, Reason::MissingBound, at, subject);
                let mut d = Text::new();
                d.put(b"an index of `");
                d.put(subject.get());
                d.put(b"` is not shown to be inside it");
                f.detail(d.get());
                self.check_fix(
                    system,
                    nodes,
                    state,
                    &mut f,
                    &index.linear,
                    &len,
                    node,
                    step,
                )?;
                self.report(f)
            }
        }
    }

    fn is_ghost(&self, k: u8) -> bool {
        k != NONE && (k as usize) < self.key_count && self.keys[k as usize].ghost
    }

    fn is_integer_param(&self, n: &Name) -> bool {
        match self.find_var(n) {
            Some(v) => self.vars[v].param != NONE && self.vars[v].ty.is_integer(),
            None => false,
        }
    }

    fn less(&mut self, state: &mut State, left: Length, right: Length) {
        if !left.known || !right.known {
            return;
        }
        if left.is_constant() && right.is_constant() {
            if left.constant >= right.constant {
                *state = State::dead();
            }
            return;
        }
        if left.base != NONE
            && left.minus == NONE
            && let Some(neg) = left.constant.checked_neg()
        {
            state.known.below(left.base, right.plus(neg));
        }
        if left.is_constant()
            && right.base != NONE
            && right.minus == NONE
            && let Some(diff) = left.constant.checked_sub(right.constant)
            && let Some(least) = diff.checked_add(1)
        {
            state.known.at_least(right.base, least);
        }
        state.known.sort();
    }

    pub fn linear(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        node: u32,
    ) -> Result<Length, Error> {
        if node == NO_NODE {
            return Ok(Length::unknown(Reason::MissingBound));
        }
        if let Some(k) = integer(system, nodes, node)? {
            return Ok(Length::constant(k));
        }
        if let Some(s) = symbol(system, nodes, node)? {
            if let Some(v) = self.find_var(&s) {
                let ty = self.vars[v].ty;
                if ty.is_pointer() || ty.shape == Shape::Array || ty.shape == Shape::Record {
                    return Ok(Length::unknown(Reason::MissingBound));
                }
                let nonneg = self.vars[v].nonneg;
                return Ok(match self.intern(s, 1u128 << v, false, nonneg) {
                    Some(k) => Length::key(k),
                    None => Length::unknown(Reason::MissingBound),
                });
            }
            if let Some(g) = module.member(system, &Name::new(), &s)?
                && g.ty.is_integer()
            {
                return Ok(match self.intern(s, 0, true, !g.ty.signed) {
                    Some(k) => Length::key(k),
                    None => Length::unknown(Reason::MissingBound),
                });
            }
            return Ok(Length::unknown(Reason::MissingBound));
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(Length::unknown(Reason::MissingBound)),
        };
        let a = child(system, nodes, node, 1)?;
        let b = child(system, nodes, node, 2)?;
        let w = h.get();
        if w == b"the" || w == b"cast" || w == b"meta" {
            return self.linear(system, nodes, module, b);
        }
        if w == b"sizeof" {
            let t = module.types.describe(system, nodes, a)?;
            if t.size > 0 {
                return Ok(Length::constant(t.size as i64));
            }
            return Ok(Length::unknown(Reason::MissingBound));
        }
        if w.starts_with(b"add.") || w.starts_with(b"sub.") || w.starts_with(b"mul.") {
            let x = self.linear(system, nodes, module, a)?;
            let y = self.linear(system, nodes, module, b)?;
            if w.starts_with(b"add.") {
                return Ok(x.add(y));
            }
            if w.starts_with(b"sub.") {
                return Ok(x.sub(y));
            }
            if x.is_constant() && y.is_constant() {
                return Ok(match x.constant.checked_mul(y.constant) {
                    Some(c) => Length::constant(c),
                    None => Length::unknown(Reason::MissingBound),
                });
            }
            return Ok(Length::unknown(Reason::MissingBound));
        }
        if w == b"len" {
            if let Some(s) = symbol(system, nodes, a)?
                && let Some(v) = self.find_var(&s)
            {
                return Ok(self.vars_slice_len(v));
            }
            return Ok(Length::unknown(Reason::MissingBound));
        }
        if w == b"field" || w == b"deref" || w == b"index" {
            return Ok(match self.key_of(system, nodes, module, node)? {
                Some(k) => Length::key(k),
                None => Length::unknown(Reason::MissingBound),
            });
        }
        Ok(Length::unknown(Reason::MissingBound))
    }

    pub fn load(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let (base, field) = self.reach(system, nodes, module, state, node, false)?;
        match field {
            Some(m) => self.member_value(system, nodes, module, state, node, &m),
            None => {
                let mut v = self.element_value(system, nodes, &base, node)?;
                if base.zt && base.var != NONE {
                    v.zt_src = base.var;
                    let is_idx = match head(system, nodes, node)? {
                        Some(h) => h.is(b"index"),
                        None => false,
                    };
                    v.zt_off = if is_idx {
                        let i = child(system, nodes, node, 2)?;
                        self.linear(system, nodes, module, i)?
                    } else {
                        Length::constant(0)
                    };
                }
                Ok(v)
            }
        }
    }

    pub fn loaded(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        g: &Member,
        _name: &Name,
    ) -> Result<Value, Error> {
        self.loaded_from(system, nodes, module, state, node, NO_NODE, g)
    }

    #[allow(clippy::too_many_arguments)]
    fn loaded_from(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        base: u32,
        m: &Member,
    ) -> Result<Value, Error> {
        let mut v = Value::none();
        v.pointer = true;
        v.element = m.ty.element;
        v.element_size = m.ty.element_size;
        v.element_pointer = m.ty.element_pointer;
        let mut prov = Provenance::none();
        prov.kind = if m.owner.is_empty() {
            FROM_GLOBAL
        } else {
            FROM_FIELD
        };
        if m.owner.is_empty() {
            prov.a = m.name.short_or_empty();
        } else {
            prov.a = m.owner.short_or_empty();
            prov.b = m.name.short_or_empty();
        }
        v.provenance = prov;
        if m.owned {
            let key = self.key_of(system, nodes, module, node)?;
            let mut text = Text::new();
            canonical(system, nodes, node, &mut text)?;
            let name = match Name::from(text.get()) {
                Some(n) => n,
                None => m.name,
            };
            let mut site = Site::new(Kind::Borrowed, name, span(system, nodes, node)?);
            site.key = match key {
                Some(k) => k,
                None => NONE,
            };
            if base != NO_NODE
                && let Some(p) = self.owner_param(system, nodes, module, base)?
            {
                site.param = p;
            }
            let id = match key {
                Some(k) => (1u64 << 62) | k as u64,
                None => get(system, nodes, node)?.id,
            };
            if let Some(s) = self.site_at(id, site) {
                if state.site[s] == crate::state::ABSENT {
                    state.site[s] = LIVE;
                }
                v.mask = 1 << s;
                v.must = 1 << s;
            } else {
                v.origin = Reason::HandBuiltContainer.code();
            }
        } else {
            v.origin = Reason::HandBuiltContainer.code();
        }
        v.length = Length::unknown(Reason::HandBuiltContainer);
        if m.counted {
            if !m.counted_by.is_empty() {
                let key = if base == NO_NODE {
                    match module.member(system, &Name::new(), &m.counted_by)? {
                        Some(g) => self.intern(m.counted_by, 0, true, !g.ty.signed),
                        None => None,
                    }
                } else {
                    self.field_key(system, nodes, module, base, &m.owner, &m.counted_by)?
                };
                if let Some(k) = key {
                    v.length = Length::key(k);
                }
            } else {
                v.length = Length::constant(m.counted_constant);
            }
        }
        Ok(v)
    }

    fn member_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        m: &Member,
    ) -> Result<Value, Error> {
        if m.ty.is_pointer() {
            let base = child(system, nodes, node, 1)?;
            return self.loaded_from(system, nodes, module, state, node, base, m);
        }
        let mut v = Value::none();
        if m.ty.is_integer()
            && let Some(k) = self.key_of(system, nodes, module, node)?
        {
            if !m.ty.signed {
                self.keys[k as usize].nonneg = true;
            }
            v.linear = Length::key(k);
        }
        if m.ty.shape == Shape::Record {
            v.record = m.ty.element;
        }
        if m.ty.shape == Shape::Array {
            v.pointer = true;
            v.length = Length::constant(m.ty.length as i64);
            v.behind = Length::constant(0);
            v.element = m.ty.element;
            v.element_size = m.ty.element_size;
            v.element_pointer = m.ty.element_pointer;
        }
        Ok(v)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn need(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        v: &Value,
        count: Length,
        node: u32,
        write: bool,
    ) -> Result<(), Error> {
        let _ = write;
        if state.dead || self.quiet > 0 {
            return Ok(());
        }
        if count.is_constant() && count.constant <= 0 {
            return Ok(());
        }
        if !v.length.known {
            if count.known && self.rel_inside(state, v, &count.plus(-1), false) {
                return Ok(());
            }
            return self.unknown_length(system, nodes, module, state, v, &count.plus(-1), node);
        }
        let subject = self.subject(v);
        let at = span(system, nodes, node)?;
        let last = count.plus(-1);
        let mut proof = self.prove(state, &last, &v.length, &Length::constant(0));
        if proof == UNKNOWN && self.rel_inside(state, v, &last, false) {
            proof = PROVEN;
        }
        match proof {
            PROVEN => Ok(()),
            VIOLATION => {
                let downgrade =
                    self.lenient_step && v.length.is_constant() && v.length.constant == 1;
                let mut f = if downgrade {
                    Finding::unproven(Safety::Spatial, Reason::MissingBound, at, subject)
                } else {
                    Finding::violation(Safety::Spatial, Wrong::PastEnd, at, subject)
                };
                let mut d = Text::new();
                d.put(b"the call reaches past the end of `");
                d.put(subject.get());
                d.put(b"`");
                f.detail(d.get());
                if downgrade {
                    self.unsafe_fix(system, nodes, &mut f, node)?;
                    return self.report(f);
                }
                self.enlarge_or_check(
                    system,
                    nodes,
                    state,
                    &mut f,
                    v,
                    &last,
                    &v.length,
                    count.constant,
                    node,
                    true,
                )?;
                self.report(f)
            }
            _ => {
                let mut f = Finding::unproven(Safety::Spatial, Reason::MissingBound, at, subject);
                let mut d = Text::new();
                d.put(b"the call is not shown to stay inside `");
                d.put(subject.get());
                d.put(b"`");
                f.detail(d.get());
                if count.known {
                    self.guard(system, nodes, &mut f, &count, &v.length, node, true, false)?;
                } else {
                    self.unsafe_fix(system, nodes, &mut f, node)?;
                }
                self.report(f)
            }
        }
    }

    fn not_terminator(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        x: u32,
        zero: u32,
    ) -> Result<(), Error> {
        if zero == NO_NODE
            || x == NO_NODE
            || !self.linear(system, nodes, module, zero)?.is_constant_of(0)
        {
            return Ok(());
        }
        if let Some((v, index)) = self.zt_source(system, nodes, module, state, x)? {
            self.assume_zt_nonzero(state, v, index);
        }
        Ok(())
    }

    fn null_contradiction(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &State,
        a: u32,
        b: u32,
    ) -> Result<bool, Error> {
        let mut bn = b;
        let mut d = 0;
        while d < 8 && bn != NO_NODE {
            if let Some(h) = head(system, nodes, bn)?
                && (h.is(b"cast") || h.is(b"the"))
            {
                bn = child(system, nodes, bn, 2)?;
                d += 1;
                continue;
            }
            break;
        }
        let is_nil = if bn != NO_NODE
            && let Some(s) = symbol(system, nodes, bn)?
        {
            s.is(b"nil")
        } else {
            false
        };
        if !is_nil {
            return Ok(false);
        }
        let mut an = a;
        d = 0;
        while d < 8 && an != NO_NODE {
            if let Some(h) = head(system, nodes, an)?
                && (h.is(b"cast") || h.is(b"the"))
            {
                an = child(system, nodes, an, 2)?;
                d += 1;
                continue;
            }
            break;
        }
        if an != NO_NODE
            && let Some(s) = symbol(system, nodes, an)?
            && let Some(v) = self.find_var(&s)
            && self.vars[v].ty.is_pointer()
        {
            let (mask, _, origin) = state.aliases.get(v);
            if mask == 0
                && origin == 0
                && state.length[v].is_constant_of(0)
                && state.behind[v].is_constant_of(0)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub fn place_access(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        write: bool,
    ) -> Result<Option<Member>, Error> {
        match head(system, nodes, node)? {
            Some(h) if h.is(b"index") || h.is(b"deref") || h.is(b"field") => {
                let (_, field) = self.reach(system, nodes, module, state, node, write)?;
                Ok(field)
            }
            _ => {
                self.expr(system, nodes, module, state, node)?;
                Ok(None)
            }
        }
    }

    fn place_root(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
    ) -> Result<u32, Error> {
        let mut at = node;
        loop {
            let n = get(system, nodes, at)?;
            if n.parent == NO_NODE {
                return Ok(at);
            }
            let p = get(system, nodes, n.parent)?;
            let first_arg = next(system, nodes, p.first)? == at;
            match head(system, nodes, n.parent)? {
                Some(h)
                    if first_arg
                        && cap_common::text::words::one_of(
                            h.get(),
                            &[
                                b"field",
                                b"index",
                                b"deref",
                                b"addr-of",
                                b"borrow",
                                b"borrow-mut",
                            ],
                        ) =>
                {
                    at = n.parent;
                }
                Some(h) if first_arg && h.is(b"set!") => return Ok(n.parent),
                _ => return Ok(at),
            }
        }
    }

    fn prove(&self, state: &State, x: &Length, bound: &Length, behind: &Length) -> u8 {
        if !x.known || !bound.known {
            return UNKNOWN;
        }
        let from_start = if behind.known { x.add(*behind) } else { *x };
        let lower = if !from_start.known {
            false
        } else if from_start.is_constant() {
            if from_start.constant < 0 {
                if !behind.known {
                    return UNKNOWN;
                }
                return VIOLATION;
            }
            true
        } else if from_start.minus == NONE {
            let x = &from_start;
            self.nonneg(state, x.base) && x.constant >= 0
                || match state.known.least(x.base) {
                    Some(l) => l.saturating_add(x.constant) >= 0,
                    None => false,
                }
        } else {
            false
        };
        let upper = if x.is_constant() && bound.is_constant() {
            if x.constant >= bound.constant {
                return VIOLATION;
            }
            true
        } else if x.base == bound.base && x.minus == bound.minus && x.constant < bound.constant {
            true
        } else if x.is_constant() && bound.minus == NONE && bound.base != NONE {
            match state.known.least(bound.base) {
                Some(l) => l.saturating_add(bound.constant) > x.constant,
                None => false,
            }
        } else if x.is_constant() && bound.minus != NONE {
            let rest = Length::linear(bound.base, NONE, bound.constant);
            let mut ok = false;
            let mut i = 0;
            while i < state.known.upper_count {
                if state.known.upper_key[i] == bound.minus
                    && state.known.upper[i].plus(x.constant).at_most(&rest)
                {
                    ok = true;
                }
                i += 1;
            }
            ok
        } else if x.minus == NONE && x.base != NONE {
            let mut ok = false;
            let mut i = 0;
            while i < state.known.upper_count {
                if state.known.upper_key[i] == x.base
                    && state.known.upper[i].plus(x.constant).at_most(bound)
                {
                    ok = true;
                }
                i += 1;
            }
            ok
        } else {
            false
        };
        if lower && upper { PROVEN } else { UNKNOWN }
    }

    fn reach(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        write: bool,
    ) -> Result<(Value, Option<Member>), Error> {
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok((Value::none(), None)),
        };
        let a1 = child(system, nodes, node, 1)?;
        let a2 = next(system, nodes, a1)?;
        if h.is(b"field") {
            let x = match head(system, nodes, a1)? {
                Some(xh) if xh.is(b"deref") || xh.is(b"index") => {
                    let (b, _) = self.reach(system, nodes, module, state, a1, write)?;
                    let mut v = Value::none();
                    v.record = b.element;
                    v.mask = b.mask;
                    v.must = b.must;
                    v.origin = b.origin;
                    v
                }
                _ => self.expr(system, nodes, module, state, a1)?,
            };
            let f = match symbol(system, nodes, a2)? {
                Some(f) => f,
                None => return Ok((Value::none(), None)),
            };
            return Ok((x, module.member(system, &x.record.name(), &f)?));
        }
        let base = self.expr(system, nodes, module, state, a1)?;
        let index = if h.is(b"index") {
            self.expr(system, nodes, module, state, a2)?
        } else {
            Value::integer(Length::constant(0))
        };
        if base.reaches() || base.origin != 0 {
            self.use_value(system, nodes, module, state, &base, node)?;
        }
        self.index_check(system, nodes, module, state, &base, &index, node, false)?;
        if write && node == self.storing {
            self.rel_store(state, &base, &index.linear);
        }
        if write {
            self.zt_store(state, &base);
        }
        self.mark_access(&base, !write, write);
        Ok((base, None))
    }

    pub fn render(&self, l: &Length, out: &mut Text) {
        if !l.known {
            out.full = true;
            return;
        }
        let mut inner = Text::new();
        if l.base == NONE && l.minus == NONE {
            out.number(l.constant);
            return;
        }
        if l.base == NONE {
            inner.put(b"(sub.wrap 0 ");
            inner.put(self.keys[l.minus as usize].text.get());
            inner.put(b")");
        } else if l.minus != NONE {
            inner.put(b"(sub.wrap ");
            inner.put(self.keys[l.base as usize].text.get());
            inner.put(b" ");
            inner.put(self.keys[l.minus as usize].text.get());
            inner.put(b")");
        } else {
            inner.put(self.keys[l.base as usize].text.get());
        }
        if l.constant > 0 {
            out.put(b"(add.wrap ");
            out.put(inner.get());
            out.put(b" ");
            out.number(l.constant);
            out.put(b")");
        } else if l.constant < 0
            && let Some(neg) = l.constant.checked_neg()
        {
            out.put(b"(sub.wrap ");
            out.put(inner.get());
            out.put(b" ");
            out.number(neg);
            out.put(b")");
        } else {
            out.put(inner.get());
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn unknown_length(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        base: &Value,
        index: &Length,
        node: u32,
    ) -> Result<(), Error> {
        let reason = base.length.why();
        let subject = self.subject(base);
        let at = span(system, nodes, node)?;
        let mut f = Finding::unproven(Safety::Spatial, reason, at, subject);
        let mut d = Text::new();
        match reason {
            Reason::IntegerCast => {
                d.put(b"`");
                d.put(subject.get());
                d.put(b"` is made from an integer, so its length is not known");
            }
            Reason::UnknownAllocator => {
                d.put(b"the length of `");
                d.put(subject.get());
                d.put(b"` from `");
                d.put(base.provenance.a.get());
                d.put(b"` is not known");
            }
            Reason::HandBuiltContainer => {
                d.put(b"the length of `");
                d.put(subject.get());
                d.put(b"`, loaded from memory, is not known");
            }
            _ => {
                d.put(b"the length of `");
                d.put(subject.get());
                d.put(b"` is not known");
            }
        }
        f.detail(d.get());
        let prov = base.provenance;
        let bound = self.bound_name(state, index);
        match (reason, prov.kind) {
            (Reason::MissingBound, FROM_PARAM) => {
                let mut v = 0;
                let mut done = false;
                while v < self.var_count {
                    if !prov.a.is_empty()
                        && self.vars[v].name.get() == prov.a.get()
                        && self.vars[v].param != NONE
                        && self.vars[v].insert.kind != crate::place::NOWHERE
                    {
                        let mut entry = Text::new();
                        entry.put(b":counted-by ");
                        match bound {
                            Some(n) if self.is_integer_param(&n) => entry.put(n.get()),
                            _ => match self.first_integer_param() {
                                Some(n) => entry.put(n.get()),
                                None => entry.number(constant_or_one(index)),
                            },
                        }
                        let mut act = Text::new();
                        act.put(b"{");
                        act.put(entry.get());
                        act.put(b"}");
                        let insert = self.vars[v].insert;
                        f.fix(
                            action(b":add-attribute", prov.a.get(), act.get()).get(),
                            crate::finding::add_entry(&insert, entry.get()),
                        );
                        done = true;
                        break;
                    }
                    v += 1;
                }
                if !done {
                    self.unsafe_fix(system, nodes, &mut f, node)?;
                }
            }
            (Reason::UnknownAllocator, FROM_CALL) => {
                let mut entry = Text::new();
                entry.put(b":result-size (count ");
                let mut named = false;
                if let Some((_, c)) = module.contracts.find(system, &prov.a.name())? {
                    let mut i = 0;
                    while i < c.count {
                        if c.pointers & (1 << i) == 0 {
                            entry.put(c.params[i].get());
                            named = true;
                            break;
                        }
                        i += 1;
                    }
                }
                if !named {
                    entry.number(constant_or_one(index));
                }
                entry.put(b")");
                self.contract_fix(system, nodes, module, &mut f, &prov.a.name(), entry.get())?;
            }
            (Reason::HandBuiltContainer, FROM_FIELD)
            | (Reason::HandBuiltContainer, FROM_GLOBAL) => {
                self.container_fix(system, nodes, module, &mut f, &prov, bound, index, node)?
            }
            (Reason::IntegerCast, FROM_CAST) => {
                f.fix(
                    action(b":use-uintcap", subject.get(), b"").get(),
                    replace(prov.span, b"uintcap"),
                );
            }
            _ => self.unsafe_fix(system, nodes, &mut f, node)?,
        }
        self.report(f)
    }

    pub fn zero_terminated(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &mut State,
        v: &Value,
        callee: &Name,
        node: u32,
    ) -> Result<(), Error> {
        if state.dead || self.quiet > 0 {
            return Ok(());
        }
        if v.zt
            && (self.prove(state, &Length::constant(0), &v.length, &Length::constant(0)) == PROVEN
                || self.rel_inside(state, v, &Length::constant(0), false))
        {
            return Ok(());
        }
        let subject = self.subject(v);
        let at = span(system, nodes, node)?;
        let mut f = Finding::unproven(Safety::Spatial, Reason::MissingBound, at, subject);
        let mut d = Text::new();
        d.put(b"`");
        d.put(callee.get());
        d.put(b"` reads `");
        d.put(subject.get());
        d.put(b"` up to a zero byte, which is not shown to be inside it");
        f.detail(d.get());
        self.unsafe_fix(system, nodes, &mut f, node)?;
        self.report(f)
    }

    fn zt_eq_nonzero(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        a1: u32,
        a2: u32,
    ) -> Result<(), Error> {
        let s1 = self.zt_source(system, nodes, module, state, a1)?;
        let s2 = self.zt_source(system, nodes, module, state, a2)?;
        if let (Some((v1, i1)), Some((v2, i2))) = (s1, s2) {
            let nz1 = i1.is_constant_of(0)
                && v1 < crate::aliases::VARS
                && state.zt_nz & (1u128 << v1) != 0;
            let nz2 = i2.is_constant_of(0)
                && v2 < crate::aliases::VARS
                && state.zt_nz & (1u128 << v2) != 0;
            if nz1 && !nz2 {
                self.assume_zt_nonzero(state, v2, i2);
            } else if nz2 && !nz1 {
                self.assume_zt_nonzero(state, v1, i1);
            }
        }
        Ok(())
    }

    fn zt_source(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &State,
        x: u32,
    ) -> Result<Option<(usize, Length)>, Error> {
        let mut e = x;
        loop {
            match head(system, nodes, e)? {
                Some(h) if h.is(b"cast") || h.is(b"the") => {
                    let t = child(system, nodes, e, 1)?;
                    e = next(system, nodes, t)?;
                }
                _ => break,
            }
        }
        if let Some(s) = symbol(system, nodes, e)?
            && let Some(cv) = self.find_var(&s)
            && cv < crate::aliases::VARS
            && state.zt_src[cv] != NONE
        {
            let pv = state.zt_src[cv] as usize;
            if pv < self.var_count && pv < crate::aliases::VARS && state.zt[pv] {
                return Ok(Some((pv, state.zt_off[cv])));
            }
        }
        let (p, i) = match head(system, nodes, e)? {
            Some(h) if h.is(b"deref") => (child(system, nodes, e, 1)?, NO_NODE),
            Some(h) if h.is(b"index") => {
                let b = child(system, nodes, e, 1)?;
                (b, next(system, nodes, b)?)
            }
            _ => return Ok(None),
        };
        let name = match symbol(system, nodes, p)? {
            Some(n) => n,
            None => return Ok(None),
        };
        let v = match self.find_var(&name) {
            Some(v) => v,
            None => return Ok(None),
        };
        if !self.vars[v].ty.is_pointer() || v >= crate::aliases::VARS || !state.zt[v] {
            return Ok(None);
        }
        let index = if i == NO_NODE {
            Length::constant(0)
        } else {
            self.linear(system, nodes, module, i)?
        };
        if !index.known {
            return Ok(None);
        }
        Ok(Some((v, index)))
    }

    pub fn zt_store(&self, state: &mut State, base: &Value) {
        let mut x = 0;
        while x < crate::aliases::VARS {
            if state.zt[x] {
                let (mask, _, _) = state.aliases.get(x);
                if base.mask == 0 || mask == 0 || mask & base.mask != 0 {
                    state.zt[x] = false;
                    state.zt_nz &= !(1u128 << x);
                }
            }
            if state.zt_src[x] != NONE {
                let src = state.zt_src[x] as usize;
                if src < crate::aliases::VARS && !state.zt[src] {
                    state.zt_src[x] = NONE;
                }
            }
            x += 1;
        }
    }
}

pub fn array_text(text: &[u8]) -> Option<(ShortName, i64)> {
    let head = b"(array ";
    if text.len() <= head.len() + 1 || &text[..head.len()] != head || text[text.len() - 1] != b')' {
        return None;
    }
    let inner = &text[head.len()..text.len() - 1];
    let mut space = inner.len();
    while space > 0 && inner[space - 1] != b' ' {
        space -= 1;
    }
    if space < 2 || space == inner.len() {
        return None;
    }
    let mut n: i64 = 0;
    let mut i = space;
    while i < inner.len() {
        if !inner[i].is_ascii_digit() || n > i64::MAX / 10 - 10 {
            return None;
        }
        n = n * 10 + (inner[i] - b'0') as i64;
        i += 1;
    }
    Some((ShortName::from(&inner[..space - 1])?, n))
}

fn boolean(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<Option<bool>, Error> {
    if node == NO_NODE {
        return Ok(None);
    }
    let n = get(system, nodes, node)?;
    if n.kind == cap_common::lisp::kind::Kind::Boolean {
        return Ok(Some(n.value != 0));
    }
    match symbol(system, nodes, node)? {
        Some(s) if s.is(b"true") => Ok(Some(true)),
        Some(s) if s.is(b"false") => Ok(Some(false)),
        _ => Ok(None),
    }
}

pub fn bytes_to_elements(n: Length, size: u64) -> Length {
    if size == 1 || !n.known {
        return n;
    }
    if n.is_constant() && size > 1 {
        let s = size as i64;
        if s > 0
            && let Some(sum) = n.constant.checked_add(s - 1)
        {
            return Length::constant(sum / s);
        }
    }
    Length::unknown(Reason::MissingBound)
}

pub fn checked_member(prov: &Provenance) -> Name {
    let mut t = Text::new();
    t.put(prov.a.get());
    t.put(b".");
    t.put(prov.b.get());
    match Name::from(t.get()) {
        Some(n) => n,
        None => prov.b.name(),
    }
}

fn constant_or_one(index: &Length) -> i64 {
    if index.is_constant() && index.constant >= 0 {
        index.constant.saturating_add(1)
    } else {
        1
    }
}

fn may_change(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<bool, Error> {
    if node == NO_NODE {
        return Ok(false);
    }
    let n = get(system, nodes, node)?;
    if n.kind != cap_common::lisp::kind::Kind::List {
        return Ok(false);
    }
    if let Some(h) = head(system, nodes, node)? {
        let w = h.get();
        const PURE: [&[u8]; 20] = [
            b"deref",
            b"index",
            b"field",
            b"cast",
            b"the",
            b"addr-of",
            b"not",
            b"and",
            b"and-then",
            b"or",
            b"or-else",
            b"if",
            b"eq",
            b"ne",
            b"lt",
            b"le",
            b"gt",
            b"ge",
            b"begin",
            b"neg",
        ];
        const ARITH: [&[u8]; 10] = [
            b"add", b"sub", b"mul", b"div", b"rem", b"shl", b"shr", b"sar", b"bit-", b"xor",
        ];
        let mut arith = false;
        let mut ai = 0;
        while ai < ARITH.len() {
            let p = ARITH[ai];
            if w.starts_with(p) && (w.len() == p.len() || w[p.len()] == b'.' || p.ends_with(b"-")) {
                arith = true;
                break;
            }
            ai += 1;
        }
        if !PURE.contains(&w) && !arith {
            return Ok(true);
        }
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            if may_change(system, nodes, c)? {
                return Ok(true);
            }
            c = next(system, nodes, c)?;
        }
        return Ok(false);
    }
    Ok(true)
}
