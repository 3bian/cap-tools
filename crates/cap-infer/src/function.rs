// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod breakable;
pub mod key;
pub mod variable;

use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;
use cap_common::text::words::one_of;

use crate::aliases::VARS;
use crate::bounds::array_text;
use crate::error::Error;
use crate::exposure::SITES;
use crate::finding::Finding;
pub use crate::function::breakable::Breakable;
pub use crate::function::key::Key;
pub use crate::function::variable::Variable;
use crate::length::Length;
use crate::length::NONE;
use crate::module::Module;
use crate::place::Insert;
use crate::reason::Reason;
use crate::related::Dim;
use crate::relations::DIMS;
use crate::relations::Relations;
use crate::safety::Safety;
use crate::site::Site;
use crate::source::binding_name;
use crate::source::canonical;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::head_length;
use crate::source::integer;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;
use crate::source::short_head;
use crate::source::span;
use crate::source::symbol;
use crate::state::State;
use crate::text::Name;
use crate::text::ShortName;
use crate::text::Text;
use crate::types::Shape;
use crate::types::TypeInfo;
use crate::value::FROM_GLOBAL;
use crate::value::FROM_PARAM;
use crate::value::Provenance;
use crate::value::Value;
use crate::verdict::Verdict;

pub const BREAKABLES: usize = 8;
pub const CHECKED: usize = 16;
pub const FINDINGS: usize = 48;
pub const KEYS: usize = 64;
pub const NESTING: u32 = 128;
pub const ROUNDS: u32 = 64;
pub const TAGS: usize = 64;
pub const TRIES: usize = 8;
pub const WIDEN: u32 = 1;

pub struct Function {
    pub name: Name,
    pub pointer_bytes: u64,
    pub address_bytes: u64,
    pub lenient_step: bool,
    pub start: Span,
    pub vars: [Variable; VARS],
    pub var_count: usize,
    pub depth: u32,
    pub sites: [Site; SITES],
    pub site_nodes: [u64; SITES],
    pub site_count: usize,
    pub keys: [Key; KEYS],
    pub key_count: usize,
    pub findings: [Finding; FINDINGS],
    pub finding_count: usize,
    pub checked: [Finding; CHECKED],
    pub checked_count: usize,
    pub checks: crate::safety::Checks,
    pub temporal: Verdict,
    pub spatial: Verdict,
    pub raii: Verdict,
    pub quiet: u32,
    pub saw_unsafe: bool,
    nesting: u32,
    pub breakables: [Breakable; BREAKABLES],
    pub breakable_count: usize,
    pub tags: [Name; TAGS],
    pub tag_states: [State; TAGS],
    pub tag_count: usize,
    pub tag_overflow: State,
    pub tries: [State; TRIES],
    pub try_count: usize,
    pub slice_len_key: [u8; VARS],
    pub exit: State,
    pub fills: u8,
    pub initializes: u8,
    pub unread: u8,
    pub returned: Value,
    pub returns_any: bool,
    pub returns_member: bool,
    pub changed: [Name; VARS],
    pub changed_count: usize,
    pub growing: [Name; VARS],
    pub growing_count: usize,
    pub dims: [Dim; DIMS],
    pub dim_count: usize,
    pub addressed: [Name; VARS],
    pub addressed_count: usize,
    pub addressed_full: bool,
    pub stored: [Name; VARS],
    pub stored_count: usize,
    pub keep_dim: u8,
    pub epoch: u32,
    pub storing: u32,
    pub call_depth: usize,
    pub deferred_locals: [u64; 16],
}

impl Function {
    fn add_var(&mut self, state: &mut State, name: Name, ty: TypeInfo) -> Option<usize> {
        if self.var_count == VARS {
            if let Some(outer) = self.find_var(&name) {
                self.forget_var(state, outer);
                self.rel_forget_var(state, outer);
            }
            return None;
        }
        let v = self.var_count;
        self.var_count += 1;
        self.vars[v] = Variable::new(name, ty, self.depth);
        self.vars[v].nonneg = ty.shape == Shape::Integer && !ty.signed;
        self.forget_var(state, v);
        self.rel_forget_var(state, v);
        state.aliases.add(v, 0, 0, 0);
        state.length[v] = Length::unknown(Reason::MissingBound);
        state.behind[v] = Length::unknown(Reason::MissingBound);
        state.from[v] = NONE;
        if v < VARS {
            state.zt[v] = false;
            state.byte_scaled[v] = false;
            state.zt_src[v] = NONE;
            state.zt_off[v] = Length::unknown(Reason::MissingBound);
            self.slice_len_key[v] = NONE;
            state.zt_nz &= !(1u128 << v);
        }
        Some(v)
    }

    fn address_taken(&mut self, x: Name) {
        let mut i = 0;
        while i < self.addressed_count {
            if self.addressed[i] == x {
                return;
            }
            i += 1;
        }
        if self.addressed_count == VARS {
            self.addressed_full = true;
            return;
        }
        self.addressed[self.addressed_count] = x;
        self.addressed_count += 1;
    }

    pub fn arguments(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let mut at = node;
        while at != NO_NODE {
            let v = self.expr(system, nodes, module, state, at)?;
            if v.reaches() && v.mask != 0 {
                self.expose(
                    state,
                    &v,
                    Reason::HandBuiltContainer,
                    false,
                    &Provenance::none(),
                );
            }
            at = next(system, nodes, at)?;
        }
        Ok(Value::none())
    }

    fn arguments_one(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE {
            return Ok(());
        }
        let v = self.expr(system, nodes, module, state, node)?;
        if v.mask != 0 {
            self.expose(
                state,
                &v,
                Reason::HandBuiltContainer,
                false,
                &Provenance::none(),
            );
        }
        Ok(())
    }

    fn assign(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let place = child(system, nodes, node, 1)?;
        let e = next(system, nodes, place)?;
        let v = self.expr(system, nodes, module, state, e)?;
        if state.dead {
            return Ok(Value::none());
        }
        if let Some(name) = symbol(system, nodes, place)? {
            if let Some(x) = self.find_var(&name) {
                let rhs = self.rel_rhs(system, nodes, state, e)?;
                let plan = self.rel_plan(x, &rhs);
                self.keep_dim = if plan.how == 1 { plan.dim } else { NONE };
                self.forget_var(state, x);
                self.keep_dim = NONE;
                self.bind(state, x, &v);
                self.rel_apply(state, &plan);
                return Ok(Value::none());
            }
            if let Some(g) = module.member(system, &Name::new(), &name)? {
                if v.reaches() {
                    let mut prov = Provenance::none();
                    prov.kind = FROM_GLOBAL;
                    prov.a = name.short_or_empty();
                    self.expose(state, &v, Reason::EscapingAlias, g.owned, &prov);
                }
                self.forget_memory(state);
                return Ok(Value::none());
            }
            return Ok(Value::none());
        }
        let whole = match head(system, nodes, place)? {
            Some(h) => h.is(b"deref") || h.is(b"index"),
            None => false,
        };
        self.storing = if whole { place } else { NO_NODE };
        let field = self.place_access(system, nodes, module, state, place, true)?;
        self.storing = NO_NODE;
        if v.reaches() {
            let owned = match field {
                Some(m) => m.owned,
                None => false,
            };
            let mut prov = Provenance::none();
            if let Some(m) = field {
                prov.kind = crate::value::FROM_FIELD;
                prov.a = m.owner.short_or_empty();
                prov.b = m.name.short_or_empty();
            } else {
                prov.kind = crate::value::FROM_ELEMENT;
                prov.span = span(system, nodes, node)?;
            }
            self.expose(state, &v, Reason::HandBuiltContainer, owned, &prov);
        }
        self.forget_memory(state);
        Ok(Value::none())
    }

    pub fn bind(&mut self, state: &mut State, x: usize, v: &Value) {
        let ty = self.vars[x].ty;
        let original = *v;
        let mut v = *v;
        if ty.is_pointer() {
            self.rescale(&mut v, &ty);
            self.rel_bind(state, x, &v, &original);
        }
        state
            .aliases
            .add(x, v.mask, v.must, if v.reaches() { v.origin } else { 0 });
        state.length[x] = if ty.one {
            Length::constant(1)
        } else if ty.is_pointer() || ty.shape == Shape::Uintcap {
            v.length
        } else {
            Length::unknown(Reason::MissingBound)
        };
        state.behind[x] = if ty.one {
            Length::constant(0)
        } else if ty.is_pointer() || ty.shape == Shape::Uintcap {
            v.behind
        } else {
            Length::unknown(Reason::MissingBound)
        };
        state.from[x] = if ty.is_pointer() { v.from } else { NONE };
        if x < VARS {
            state.zt_src[x] = v.zt_src;
            state.zt_off[x] = v.zt_off;
            state.zt_nz &= !(1u128 << x);
        }
        if v.provenance.kind != crate::value::FROM_NOTHING && self.vars[x].param == NONE {
            self.vars[x].provenance = v.provenance;
        }
        let mut s = 0;
        while s < self.site_count {
            if v.fresh & (1 << s) != 0 {
                if self.sites[s].name.is_empty() {
                    self.sites[s].name = self.vars[x].name;
                }
                let mut others = false;
                let mut w = 0;
                while w < self.var_count {
                    if w != x && state.aliases.mask[w] & (1 << s) != 0 {
                        others = true;
                    }
                    w += 1;
                }
                if !others {
                    state.site[s] = crate::state::LIVE;
                }
            }
            s += 1;
        }
    }

    fn binding(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let bindings = child(system, nodes, node, 1)?;
        let body = next(system, nodes, bindings)?;
        let count = self.var_count;
        self.depth += 1;
        if is_vector(system, nodes, bindings)? {
            let mut b = get(system, nodes, bindings)?.first;
            while b != NO_NODE {
                let e = next(system, nodes, b)?;
                let mut declared: Option<TypeInfo> = None;
                let mut written = Name::new();
                if let Some(h) = head(system, nodes, e)?
                    && h.is(b"the")
                {
                    let t = child(system, nodes, e, 1)?;
                    declared = Some(module.types.describe(system, nodes, t)?);
                    written = type_text(system, nodes, t)?;
                }
                let v = self.expr(system, nodes, module, state, e)?;
                let rhs = self.rel_rhs(system, nodes, state, e)?;
                let (name_at, mutable) = binding_name(system, nodes, b)?;
                if let Some(name) = symbol(system, nodes, name_at)? {
                    let ty = match declared {
                        Some(t) => t,
                        None => self.type_of(&v),
                    };
                    if let Some(x) = self.add_var(state, name, ty) {
                        self.vars[x].type_text = written;
                        if mutable && ty.is_integer() && !self.vars[x].nonneg {
                            let start = v.linear.is_constant() && v.linear.constant >= 0
                                || v.linear.known
                                    && v.linear.minus == NONE
                                    && v.linear.constant >= 0
                                    && self.nonneg(state, v.linear.base);
                            self.vars[x].nonneg = start && self.is_counter(&name);
                        } else if !mutable
                            && ty.is_integer()
                            && v.linear.known
                            && v.linear.minus == NONE
                            && v.linear.constant >= 0
                            && self.nonneg(state, v.linear.base)
                        {
                            self.vars[x].nonneg = true;
                        }
                        let plan = self.rel_plan(x, &rhs);
                        self.bind(state, x, &v);
                        self.rel_apply(state, &plan);
                    } else if v.reaches() && v.mask != 0 {
                        self.expose(
                            state,
                            &v,
                            Reason::HandBuiltContainer,
                            false,
                            &Provenance::none(),
                        );
                    }
                }
                if e == NO_NODE {
                    break;
                }
                b = next(system, nodes, e)?;
            }
        }
        let v = self.sequence(system, nodes, module, state, body)?;
        self.end_locals(state, count);
        self.pop_vars(state, count);
        self.depth -= 1;
        Ok(v)
    }

    fn branch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let c = child(system, nodes, node, 1)?;
        let a = next(system, nodes, c)?;
        let b = next(system, nodes, a)?;
        self.expr(system, nodes, module, state, c)?;
        let mut yes = *state;
        self.assume(system, nodes, module, &mut yes, c, true)?;
        self.assume(system, nodes, module, state, c, false)?;
        let va = self.expr(system, nodes, module, &mut yes, a)?;
        let vb = self.expr(system, nodes, module, state, b)?;
        let no_dead = state.dead;
        yes.join_from(state);
        *state = yes;
        if yes.dead {
            return Ok(vb);
        }
        if no_dead {
            return Ok(va);
        }
        Ok(va.join(&vb))
    }

    #[inline(never)]
    fn call_head(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => {
                let first = get(system, nodes, node)?.first;
                let r = self.arguments(system, nodes, module, state, first)?;
                self.forget_memory(state);
                return Ok(r);
            }
        };
        self.call(system, nodes, module, state, node, &h)
    }

    #[inline(never)]
    fn effect_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        w: &[u8],
    ) -> Result<Value, Error> {
        let first = get(system, nodes, node)?.first;
        let a1 = next(system, nodes, first)?;
        match w {
            b"loc" | b"sizeof" | b"alignof" | b"offsetof" | b"label-address" => {
                if w == b"sizeof" {
                    let t = module.types.describe(system, nodes, a1)?;
                    if t.size > 0 {
                        return Ok(Value::integer(Length::constant(t.size as i64)));
                    }
                }
                Ok(Value::none())
            }
            b"break" | b"continue" => {
                self.expr(system, nodes, module, state, a1)?;
                self.leave(state, w == b"break")?;
                Ok(Value::none())
            }
            b"return" | b"co-return" => {
                let v = self.expr(system, nodes, module, state, a1)?;
                if v.reaches() {
                    self.give_back(system, nodes, module, state, &v, a1)?;
                }
                self.exit = self.exit.join(state);
                *state = State::dead();
                Ok(Value::none())
            }
            b"throw" | b"rethrow" | b"panic" => {
                self.arguments(system, nodes, module, state, a1)?;
                if self.try_count > 0 {
                    let top = self.try_count - 1;
                    self.tries[top].join_from(state);
                } else {
                    self.exit = self.exit.join(state);
                }
                *state = State::dead();
                Ok(Value::none())
            }
            b"catch-unwind" => {
                let entry = *state;
                let v = self.sequence(system, nodes, module, state, a1)?;
                state.join_from(&entry);
                Ok(v)
            }
            b"await" | b"co-await" | b"co-yield" | b"yield" => {
                let v = self.expr(system, nodes, module, state, a1)?;
                if v.reaches() || v.origin != 0 {
                    self.use_value(system, nodes, module, state, &v, node)?;
                }
                state.zt = [false; VARS];
                state.zt_src = [NONE; VARS];
                state.zt_nz = 0;
                state.exposure.call();
                self.forget_memory(state);
                Ok(Value::none())
            }
            b"async-block" | b"gen-block" => {
                let count = self.var_count;
                self.depth += 1;
                let v = self.sequence(system, nodes, module, state, a1)?;
                self.end_locals(state, count);
                self.pop_vars(state, count);
                self.depth -= 1;
                Ok(v)
            }
            b"drop" | b"drop-in-place" => {
                let v = self.expr(system, nodes, module, state, a1)?;
                if v.reaches() || v.origin != 0 {
                    self.free_value(system, nodes, module, state, &v, node)?;
                }
                Ok(Value::none())
            }
            b"defer" | b"scope-exit" => Ok(Value::none()),
            b"setjmp" => {
                self.expr(system, nodes, module, state, a1)?;
                Ok(Value::none())
            }
            b"longjmp" => {
                self.arguments(system, nodes, module, state, a1)?;
                *state = State::dead();
                Ok(Value::none())
            }
            b"unreachable" | b"trap" | b"go-indirect" => {
                self.expr(system, nodes, module, state, a1)?;
                *state = State::dead();
                Ok(Value::none())
            }
            b"go" => {
                self.go_to(system, nodes, state, a1)?;
                *state = State::dead();
                Ok(Value::none())
            }
            b"case" | b"case-range" | b"default" => {
                let mut at = a1;
                if w != b"default" {
                    at = next(system, nodes, at)?;
                    if w == b"case-range" {
                        at = next(system, nodes, at)?;
                    }
                }
                self.sequence(system, nodes, module, state, at)
            }
            b"unsafe" => {
                let mut body = a1;
                if is_map(system, nodes, body)? {
                    body = next(system, nodes, body)?;
                }
                self.saw_unsafe = true;
                self.quiet += 1;
                let r = self.sequence(system, nodes, module, state, body);
                self.quiet -= 1;
                r
            }
            b"forget" => {
                self.expr(system, nodes, module, state, a1)?;
                Ok(Value::none())
            }
            b"reset!"
            | b"reset-vals!"
            | b"swap!"
            | b"swap-vals!"
            | b"compare-and-set!"
            | b"compare-and-set-vals!"
            | b"vreset!"
            | b"vswap!" => {
                self.place_access(system, nodes, module, state, a1, true)?;
                let rest = next(system, nodes, a1)?;
                self.arguments(system, nodes, module, state, rest)?;
                self.forget_memory(state);
                Ok(Value::none())
            }
            _ => Ok(Value::none()),
        }
    }

    fn end_locals(&mut self, state: &mut State, count: usize) {
        let mut s = 0;
        while s < self.site_count {
            let var = self.sites[s].var;
            if self.sites[s].kind == crate::site::Kind::Stack
                && var != crate::site::NO_VAR
                && var >= count
                && var < self.var_count
            {
                if self.call_depth > 0
                    && s < 64
                    && self.sites[s].name.get().starts_with(b"__cap_ref")
                {
                    self.deferred_locals[self.call_depth - 1] |= 1u64 << s;
                } else {
                    state.site[s] = crate::state::FREED;
                }
            }
            s += 1;
        }
    }

    pub fn expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        if node == NO_NODE || state.dead {
            return Ok(Value::none());
        }
        if self.nesting == NESTING {
            return Err(Error::Limit(b"expressions are nested too deeply"));
        }
        self.nesting += 1;
        let r = self.walk(system, nodes, module, state, node);
        self.nesting -= 1;
        r
    }

    pub fn find_var(&self, name: &Name) -> Option<usize> {
        let mut i = self.var_count;
        while i > 0 {
            i -= 1;
            if self.vars[i].name == *name {
                return Some(i);
            }
        }
        None
    }

    fn forget_key(&mut self, state: &mut State, k: u8) {
        state.known.forget(k);
        self.rel_forget_key(state, k);
        let mut v = 0;
        while v < VARS {
            if state.length[v].mentions(k) {
                state.length[v] = Length::unknown(Reason::MissingBound);
                state.from[v] = NONE;
            }
            if state.behind[v].mentions(k) {
                state.behind[v] = Length::unknown(Reason::MissingBound);
            }
            v += 1;
        }
    }

    pub fn forget_memory(&mut self, state: &mut State) {
        let mut k = 0;
        while k < self.key_count {
            if self.keys[k].live && self.keys[k].memory {
                self.forget_key(state, k as u8);
            }
            k += 1;
        }
        let mut v = 0;
        while v < self.var_count {
            if self.vars[v].ty.is_pointer() && self.is_addressed(&self.vars[v].name) {
                state.length[v] = Length::unknown(Reason::MissingBound);
                state.behind[v] = Length::unknown(Reason::MissingBound);
                state.from[v] = NONE;
            }
            v += 1;
        }
        state.zt_src = [NONE; VARS];
        state.zt_nz = 0;
    }

    pub fn forget_var(&mut self, state: &mut State, v: usize) {
        let mut k = 0;
        while k < self.key_count {
            if self.keys[k].live && self.keys[k].vars & (1u128 << v) != 0 {
                self.forget_key(state, k as u8);
            }
            k += 1;
        }
        if v < VARS {
            state.zt_nz &= !(1u128 << v);
        }
        let mut x = 0;
        while x < VARS {
            if state.zt_src[x] as usize == v {
                state.zt_src[x] = NONE;
            }
            x += 1;
        }
    }

    fn go(&mut self, state: &State, tag: &Name) {
        let mut i = self.tag_count;
        while i > 0 {
            i -= 1;
            if self.tags[i] == *tag {
                self.tag_states[i] = self.tag_states[i].join(state);
                return;
            }
        }
        self.tag_overflow = self.tag_overflow.join(state);
    }

    #[inline(never)]
    fn go_to(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &mut State,
        a1: u32,
    ) -> Result<(), Error> {
        if let Some(tag) = symbol(system, nodes, a1)? {
            self.go(state, &tag);
        }
        Ok(())
    }

    fn if_some(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let binding = child(system, nodes, node, 1)?;
        let a = next(system, nodes, binding)?;
        let b = next(system, nodes, a)?;
        let name_node = child(system, nodes, binding, 0)?;
        let o = child(system, nodes, binding, 1)?;
        let v = self.expr(system, nodes, module, state, o)?;
        let mut yes = *state;
        let count = self.var_count;
        self.depth += 1;
        if let Some(name) = symbol(system, nodes, name_node)? {
            let ty = self.type_of(&v);
            if let Some(x) = self.add_var(&mut yes, name, ty) {
                self.bind(&mut yes, x, &v);
            } else if v.reaches() && v.mask != 0 {
                self.expose(
                    &mut yes,
                    &v,
                    Reason::HandBuiltContainer,
                    false,
                    &Provenance::none(),
                );
            }
        }
        let va = self.expr(system, nodes, module, &mut yes, a)?;
        self.pop_vars(&mut yes, count);
        self.depth -= 1;
        let vb = self.expr(system, nodes, module, state, b)?;
        yes.join_from(state);
        *state = yes;
        Ok(va.join(&vb))
    }

    pub fn intern(&mut self, text: Name, vars: u128, memory: bool, nonneg: bool) -> Option<u8> {
        let mut k = 0;
        while k < self.key_count {
            if self.keys[k].live && self.keys[k].text == text && self.keys[k].vars == vars {
                if nonneg {
                    self.keys[k].nonneg = true;
                }
                return Some(k as u8);
            }
            k += 1;
        }
        k = 0;
        while k < self.key_count && self.keys[k].live {
            k += 1;
        }
        if k == KEYS {
            return None;
        }
        if k == self.key_count {
            self.key_count += 1;
        }
        self.keys[k] = Key {
            text,
            vars,
            memory,
            nonneg,
            live: true,
            ghost: false,
        };
        Some(k as u8)
    }

    fn is_assigned(&self, name: &Name) -> bool {
        self.changed[..self.changed_count].contains(name)
            || self.growing[..self.growing_count].contains(name)
    }

    pub fn is_checked(&self, safety: Safety, member: &Name) -> bool {
        let mut i = 0;
        while i < self.checked_count {
            if self.checked[i].safety == safety && self.checked[i].subject == *member {
                return true;
            }
            i += 1;
        }
        false
    }

    pub fn is_counter(&self, name: &Name) -> bool {
        let mut i = 0;
        while i < self.changed_count {
            if self.changed[i] == *name {
                return false;
            }
            i += 1;
        }
        true
    }

    pub fn key_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        node: u32,
    ) -> Result<Option<u8>, Error> {
        let mut text = Text::new();
        canonical(system, nodes, node, &mut text)?;
        if text.full {
            return Ok(None);
        }
        let name = match Name::from(text.get()) {
            Some(n) => n,
            None => return Ok(None),
        };
        let mut vars = 0u128;
        let mut memory = false;
        self.reads(system, nodes, module, node, &mut vars, &mut memory)?;
        let mut nonneg = false;
        if let Some(s) = symbol(system, nodes, node)?
            && let Some(v) = self.find_var(&s)
        {
            nonneg = self.vars[v].nonneg;
        }
        Ok(self.intern(name, vars, memory, nonneg))
    }

    fn lambda(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        first: u32,
    ) -> Result<Value, Error> {
        let mut at = first;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let mut first_vec = NO_NODE;
        let mut second_vec = NO_NODE;
        if is_vector(system, nodes, at)? {
            first_vec = at;
            at = next(system, nodes, at)?;
            if is_vector(system, nodes, at)? {
                second_vec = at;
                at = next(system, nodes, at)?;
            }
        }
        let (captures, params) = if second_vec != NO_NODE {
            (first_vec, second_vec)
        } else {
            (NO_NODE, first_vec)
        };
        if captures != NO_NODE {
            let mut c = get(system, nodes, captures)?.first;
            while c != NO_NODE {
                let cv = self.expr(system, nodes, module, state, c)?;
                if cv.reaches() || cv.origin != 0 {
                    self.use_value(system, nodes, module, state, &cv, c)?;
                    if cv.mask != 0 {
                        self.expose(
                            state,
                            &cv,
                            Reason::EscapingAlias,
                            false,
                            &Provenance::none(),
                        );
                    }
                }
                c = next(system, nodes, c)?;
            }
        }
        let body = if at != NO_NODE && next(system, nodes, at)? != NO_NODE {
            next(system, nodes, at)?
        } else {
            at
        };
        let saved_vars = self.var_count;
        let mut body_state = *state;
        self.depth += 1;
        if params != NO_NODE {
            let mut p = get(system, nodes, params)?.first;
            while p != NO_NODE {
                let t = next(system, nodes, p)?;
                if let Some(pn) = symbol(system, nodes, p)? {
                    let ty = if t != NO_NODE {
                        module.types.describe(system, nodes, t)?
                    } else {
                        TypeInfo::other()
                    };
                    let _ = self.add_var(&mut body_state, pn, ty);
                }
                if t == NO_NODE {
                    break;
                }
                let mut after = next(system, nodes, t)?;
                if is_map(system, nodes, after)? {
                    after = next(system, nodes, after)?;
                }
                p = after;
            }
        }
        self.sequence(system, nodes, module, &mut body_state, body)?;
        self.end_locals(&mut body_state, saved_vars);
        self.pop_vars(&mut body_state, saved_vars);
        self.depth -= 1;
        if !body_state.dead {
            state.exposure = state.exposure.join(&body_state.exposure);
            self.forget_memory(state);
        }
        Ok(Value::none())
    }

    fn leased_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        a: u32,
    ) -> Result<Option<(u32, bool, ShortName)>, Error> {
        let h = match short_head(system, nodes, a)? {
            Some(h) => h,
            None => return Ok(None),
        };
        let x = child(system, nodes, a, 1)?;
        if h.get() == b"deref" {
            if let Some(n) = symbol(system, nodes, x)?
                && let Some(v) = self.find_var(&n)
            {
                return Ok(Some(match array_text(self.vars[v].ty.element.get()) {
                    Some((e, _)) => (x, true, e),
                    None => (x, false, self.vars[v].ty.element),
                }));
            }
            return Ok(None);
        }
        let inner = match self.leased_place(system, nodes, module, x)? {
            Some(i) => i,
            None => return Ok(None),
        };
        if h.get() == b"index" {
            if !inner.1 {
                return Ok(None);
            }
            return Ok(Some(match array_text(inner.2.get()) {
                Some((e, _)) => (inner.0, true, e),
                None => (inner.0, false, inner.2),
            }));
        }
        if h.get() != b"field" || inner.1 {
            return Ok(None);
        }
        let f_node = next(system, nodes, x)?;
        let f = match symbol(system, nodes, f_node)? {
            Some(f) => f,
            None => return Ok(None),
        };
        Ok(match module.member(system, &inner.2.name(), &f)? {
            Some(m) if m.ty.shape == Shape::Array => Some((inner.0, true, m.ty.element)),
            Some(m) if m.ty.shape == Shape::Record => Some((inner.0, false, m.ty.element)),
            Some(_) => Some((inner.0, false, ShortName::new())),
            None => None,
        })
    }

    #[inline(never)]
    fn leased_pointer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        a: u32,
    ) -> Result<Option<(u32, bool)>, Error> {
        if let Some(d) = short_head(system, nodes, a)?
            && d.get() == b"deref"
        {
            let p = child(system, nodes, a, 1)?;
            if symbol(system, nodes, p)?.is_some() {
                return Ok(Some((p, true)));
            }
            return Ok(None);
        }
        Ok(match self.leased_place(system, nodes, module, a)? {
            Some((p, _, _)) => Some((p, false)),
            None => None,
        })
    }

    fn leave(&mut self, state: &mut State, is_break: bool) -> Result<(), Error> {
        let mut i = self.breakable_count;
        while i > 0 {
            i -= 1;
            if is_break {
                self.breakables[i].breaks = self.breakables[i].breaks.join(state);
                break;
            }
            if self.breakables[i].is_loop {
                self.breakables[i].continues = self.breakables[i].continues.join(state);
                break;
            }
        }
        *state = State::dead();
        Ok(())
    }

    fn make(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let t = child(system, nodes, node, 1)?;
        let ty = module.types.describe(system, nodes, t)?;
        let mut at = next(system, nodes, t)?;
        while at != NO_NODE {
            if is_map(system, nodes, at)? {
                let mut k = get(system, nodes, at)?.first;
                while k != NO_NODE {
                    let v = next(system, nodes, k)?;
                    self.arguments_one(system, nodes, module, state, v)?;
                    if v == NO_NODE {
                        break;
                    }
                    k = next(system, nodes, v)?;
                }
            } else {
                self.arguments_one(system, nodes, module, state, at)?;
            }
            at = next(system, nodes, at)?;
        }
        let mut v = Value::none();
        if ty.shape == Shape::Record {
            v.record = ty.element;
        }
        Ok(v)
    }

    fn mark_zero_terminated(&mut self, state: &mut State, v: usize, n: &Name) {
        let mut ghost = Text::new();
        ghost.put(n.get());
        ghost.put(b"#zero-terminated");
        if let Some(g) = Name::from(ghost.get())
            && let Some(k) = self.intern(g, 0, false, true)
        {
            self.keys[k as usize].ghost = true;
            state.length[v] = Length::key(k);
            state.known.at_least(k, 1);
            state.known.sort();
            if let Some(d) = self.key_dim(k, true) {
                if let Some(l) = crate::relations::Lin::dim(d).add_constant(-1) {
                    state.rel.assume_ge(&l);
                }
                if self.is_assigned(n) {
                    self.rel_extent_start(state, v, &crate::relations::Lin::dim(d));
                }
            }
            state.zt[v] = true;
        }
    }

    pub fn mask_name(&self, mask: u32) -> Name {
        let mut s = 0;
        while s < self.site_count {
            if mask & (1 << s) != 0 && !self.sites[s].name.is_empty() {
                return self.sites[s].name;
            }
            s += 1;
        }
        match Name::from(b"pointer") {
            Some(n) => n,
            None => Name::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn masked(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        x: &Length,
        y: &Length,
    ) -> Result<Length, Error> {
        if x.is_constant() && y.is_constant() {
            return Ok(Length::constant(x.constant & y.constant));
        }
        let mask = if y.is_constant() { y } else { x };
        if !mask.is_constant() || mask.constant < 0 {
            return Ok(Length::unknown(Reason::MissingBound));
        }
        Ok(match self.key_of(system, nodes, module, node)? {
            Some(k) => {
                self.keys[k as usize].nonneg = true;
                state
                    .known
                    .below(k, Length::constant(mask.constant.saturating_add(1)));
                Length::key(k)
            }
            None => Length::unknown(Reason::MissingBound),
        })
    }

    fn member_pointer(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        a: u32,
    ) -> Result<Option<u32>, Error> {
        match short_head(system, nodes, a)? {
            Some(h) if h.get() == b"index" || h.get() == b"deref" => {}
            _ => return Ok(None),
        }
        let b = child(system, nodes, a, 1)?;
        match short_head(system, nodes, b)? {
            Some(h) if h.get() == b"field" => {}
            _ => return Ok(None),
        }
        Ok(match self.leased_place(system, nodes, module, b)? {
            Some(_) => Some(b),
            None => None,
        })
    }

    fn named_in(
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        key: &[u8],
        name: &Name,
    ) -> Result<bool, Error> {
        let list = crate::source::lookup(system, nodes, map, key)?;
        if list == NO_NODE || !is_vector(system, nodes, list)? {
            return Ok(false);
        }
        let mut p = get(system, nodes, list)?.first;
        while p != NO_NODE {
            if let Some(s) = symbol(system, nodes, p)?
                && s.get() == name.get()
            {
                return Ok(true);
            }
            p = next(system, nodes, p)?;
        }
        Ok(false)
    }

    pub fn new(pointer_bytes: u64) -> Function {
        Function {
            name: Name::new(),
            pointer_bytes,
            address_bytes: pointer_bytes,
            lenient_step: false,
            start: Span::new(0, cap_common::lisp::position::Position::new(), 0),
            vars: [Variable::new(Name::new(), TypeInfo::other(), 0); VARS],
            var_count: 0,
            depth: 0,
            sites: [Site::empty(); SITES],
            site_nodes: [0; SITES],
            site_count: 0,
            keys: [Key {
                text: Name::new(),
                vars: 0,
                memory: false,
                nonneg: false,
                live: false,
                ghost: false,
            }; KEYS],
            key_count: 0,
            findings: [Finding::violation(
                Safety::Temporal,
                crate::reason::Wrong::UsedAfterFree,
                Span::new(0, cap_common::lisp::position::Position::new(), 0),
                Name::new(),
            ); FINDINGS],
            finding_count: 0,
            checked: [Finding::violation(
                Safety::Spatial,
                crate::reason::Wrong::OutOfBounds,
                Span::new(0, cap_common::lisp::position::Position::new(), 0),
                Name::new(),
            ); CHECKED],
            checked_count: 0,
            checks: crate::safety::Checks::none(),
            temporal: Verdict::Proven,
            spatial: Verdict::Proven,
            raii: Verdict::Proven,
            quiet: 0,
            saw_unsafe: false,
            nesting: 0,
            breakables: [Breakable {
                breaks: State::dead(),
                continues: State::dead(),
                is_loop: false,
            }; BREAKABLES],
            breakable_count: 0,
            tags: [Name::new(); TAGS],
            tag_states: [State::dead(); TAGS],
            tag_count: 0,
            tag_overflow: State::dead(),
            tries: [State::dead(); TRIES],
            try_count: 0,
            slice_len_key: [NONE; VARS],
            exit: State::dead(),
            fills: 0,
            initializes: 0,
            unread: 0,
            returned: Value::none(),
            returns_any: false,
            returns_member: false,
            changed: [Name::new(); VARS],
            changed_count: 0,
            growing: [Name::new(); VARS],
            growing_count: 0,
            dims: [Dim::empty(); DIMS],
            dim_count: 0,
            addressed: [Name::new(); VARS],
            addressed_count: 0,
            addressed_full: false,
            stored: [Name::new(); VARS],
            stored_count: 0,
            keep_dim: NONE,
            epoch: 0,
            storing: NO_NODE,
            call_depth: 0,
            deferred_locals: [0; 16],
        }
    }

    pub fn nonneg(&self, state: &State, k: u8) -> bool {
        if k == NONE {
            return true;
        }
        self.keys[k as usize].nonneg
            || match state.known.least(k) {
                Some(c) => c >= 0,
                None => false,
            }
    }

    pub fn note_checked(&mut self, f: Finding) {
        if self.checked_count < CHECKED {
            self.checked[self.checked_count] = f;
            self.checked_count += 1;
        }
        let v = Verdict::checked(self.checks.of(f.safety));
        match f.safety {
            Safety::Temporal => self.temporal = self.temporal.worst(v),
            Safety::Spatial => self.spatial = self.spatial.worst(v),
            Safety::Raii => self.raii = self.raii.worst(v),
        }
    }

    fn operator(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        w: &[u8],
    ) -> Result<Value, Error> {
        let a1 = child(system, nodes, node, 1)?;
        let a2 = next(system, nodes, a1)?;
        let x = self.expr(system, nodes, module, state, a1)?;
        let mut y = Value::none();
        if a2 != NO_NODE {
            y = self.expr(system, nodes, module, state, a2)?;
            let mut rest = next(system, nodes, a2)?;
            while rest != NO_NODE {
                self.expr(system, nodes, module, state, rest)?;
                rest = next(system, nodes, rest)?;
            }
        }
        let linear = if w.starts_with(b"add.") {
            x.linear.add(y.linear)
        } else if w.starts_with(b"sub.") {
            x.linear.sub(y.linear)
        } else if w.starts_with(b"mul.") && x.linear.is_constant() && y.linear.is_constant() {
            match x.linear.constant.checked_mul(y.linear.constant) {
                Some(c) => Length::constant(c),
                None => Length::unknown(Reason::MissingBound),
            }
        } else if w == b"and" {
            self.masked(system, nodes, module, state, node, &x.linear, &y.linear)?
        } else {
            Length::unknown(Reason::MissingBound)
        };
        Ok(Value::integer(linear))
    }

    pub fn owner_param(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        a: u32,
    ) -> Result<Option<u8>, Error> {
        if let Some((p, _, _)) = self.leased_place(system, nodes, module, a)?
            && let Some(n) = symbol(system, nodes, p)?
            && let Some(v) = self.find_var(&n)
            && self.vars[v].param != NONE
        {
            return Ok(Some(self.vars[v].param));
        }
        Ok(None)
    }

    fn params(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        params: u32,
    ) -> Result<(), Error> {
        let mut p = get(system, nodes, params)?.first;
        let mut index = 0u8;
        let first = self.var_count;
        while p != NO_NODE {
            let t = next(system, nodes, p)?;
            if t == NO_NODE {
                break;
            }
            let mut after = next(system, nodes, t)?;
            let mut map = NO_NODE;
            if is_map(system, nodes, after)? {
                map = after;
                after = next(system, nodes, after)?;
            }
            if let Some(name) = symbol(system, nodes, p)? {
                let ty = module.types.describe(system, nodes, t)?;
                if let Some(v) = self.add_var(state, name, ty) {
                    self.vars[v].type_text = type_text(system, nodes, t)?;
                    self.vars[v].param = index;
                    self.vars[v].insert = Insert::at(system, nodes, map, t)?;
                    let mut prov = Provenance::none();
                    prov.kind = FROM_PARAM;
                    prov.a = name.short_or_empty();
                    prov.param = index;
                    self.vars[v].provenance = prov;
                    if ty.is_pointer() {
                        let mut site =
                            Site::new(crate::site::Kind::Param, name, span(system, nodes, p)?);
                        site.param = index;
                        if let Some(s) = self.site_at(get(system, nodes, p)?.id, site) {
                            state.site[s] = crate::state::LIVE;
                            state.aliases.add(v, 1 << s, 1 << s, 0);
                        }
                        state.length[v] = if ty.one {
                            Length::constant(1)
                        } else if ty.is_slice {
                            let mut lt = Text::new();
                            lt.put(b"(len ");
                            lt.put(name.get());
                            lt.put(b")");
                            if let Some(ln) = Name::from(lt.get())
                                && let Some(k) = self.intern(ln, 1u128 << v, false, true)
                            {
                                self.slice_len_key[v] = k;
                                Length::key(k)
                            } else {
                                Length::unknown(Reason::MissingBound)
                            }
                        } else {
                            Length::unknown(Reason::MissingBound)
                        };
                        state.behind[v] = if ty.one || ty.is_slice {
                            Length::constant(0)
                        } else {
                            Length::unknown(Reason::MissingBound)
                        };
                    }
                    if map != NO_NODE {
                        let mut c = crate::source::lookup(system, nodes, map, b":counted-by")?;
                        if c == NO_NODE {
                            c = crate::source::lookup(system, nodes, map, b":sized-by")?;
                        }
                        if c == NO_NODE {
                            c = crate::source::lookup(system, nodes, map, b":counted-by-or-null")?;
                        }
                        if c == NO_NODE {
                            c = crate::source::lookup(system, nodes, map, b":sized-by-or-null")?;
                        }
                        if c == NO_NODE {
                            c = crate::source::lookup(system, nodes, map, b":ended-by")?;
                        }
                        if let Some(k) = integer(system, nodes, c)? {
                            self.vars[v].counted = true;
                            self.vars[v].counted_constant = k;
                        } else if let Some(n) = symbol(system, nodes, c)? {
                            self.vars[v].counted = true;
                            self.vars[v].counted_name = n;
                        }
                        let zt = crate::source::lookup(system, nodes, map, b":zero-terminated")?;
                        if zt != NO_NODE && crate::module::is_true(system, nodes, zt)? {
                            self.vars[v].zero_terminated = true;
                        }
                    }
                }
            }
            index = index.saturating_add(1);
            p = after;
        }
        let mut v = first;
        while v < self.var_count {
            if self.vars[v].counted && self.vars[v].ty.is_pointer() {
                if !self.vars[v].counted_name.is_empty() {
                    let n = self.vars[v].counted_name;
                    if let Some(w) = self.find_var(&n)
                        && self.vars[w].ty.is_integer()
                    {
                        self.vars[v].counted_param = self.vars[w].param;
                        let nonneg = self.vars[w].nonneg;
                        if let Some(k) = self.intern(n, 1u128 << w, false, nonneg) {
                            state.length[v] = Length::key(k);
                        }
                    }
                } else {
                    state.length[v] = Length::constant(self.vars[v].counted_constant);
                }
            }
            v += 1;
        }
        Ok(())
    }

    fn pop_breakable(&mut self) -> Breakable {
        self.breakable_count -= 1;
        self.breakables[self.breakable_count]
    }

    pub fn pop_call_temps(&mut self, state: &mut State, pushed: bool) {
        if !pushed || self.call_depth == 0 {
            return;
        }
        self.call_depth -= 1;
        let mask = self.deferred_locals[self.call_depth];
        self.deferred_locals[self.call_depth] = 0;
        let mut s = 0;
        while s < self.site_count {
            if s < 64 && mask & (1u64 << s) != 0 {
                state.site[s] = crate::state::FREED;
            }
            s += 1;
        }
    }

    fn pop_vars(&mut self, state: &mut State, count: usize) {
        while self.var_count > count {
            self.var_count -= 1;
            let v = self.var_count;
            self.forget_var(state, v);
            self.rel_forget_var(state, v);
            let mut k = 0;
            while k < self.key_count {
                if self.keys[k].vars & (1u128 << v) != 0 {
                    self.keys[k].live = false;
                }
                k += 1;
            }
            state.aliases.add(v, 0, 0, 0);
        }
    }

    fn ptr_diff(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        a1: u32,
    ) -> Result<Value, Error> {
        let a2 = next(system, nodes, a1)?;
        let p = self.expr(system, nodes, module, state, a1)?;
        let q = self.expr(system, nodes, module, state, a2)?;
        if p.reaches() || p.origin != 0 {
            self.use_value(system, nodes, module, state, &p, a1)?;
        }
        if q.reaches() || q.origin != 0 {
            self.use_value(system, nodes, module, state, &q, a2)?;
        }
        Ok(Value::none())
    }

    fn ptr_offset(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let p_node = child(system, nodes, node, 1)?;
        let off_node = next(system, nodes, p_node)?;
        let base = self.expr(system, nodes, module, state, p_node)?;
        let off = self.expr(system, nodes, module, state, off_node)?;
        if base.reaches() || base.origin != 0 {
            self.use_value(system, nodes, module, state, &base, node)?;
        }
        self.index_check(system, nodes, module, state, &base, &off, node, true)?;
        let mut out = base;
        out.pointer = true;
        out.var = NONE;
        out.fresh = 0;
        out.from = NONE;
        out.length = if off.linear.known {
            base.length.sub(off.linear)
        } else {
            Length::unknown(Reason::MissingBound)
        };
        out.behind = base.behind.add(off.linear);
        if base.byte_scaled && base.element_size > 1 {
            if off.linear.is_constant() {
                let bs =
                    Length::constant(off.linear.constant.saturating_mul(base.element_size as i64));
                out.extent_offset = base.extent_offset.sub(bs);
            } else {
                out.extent = NONE;
                out.object = NONE;
            }
        } else {
            out.extent_offset = base.extent_offset.sub(off.linear);
        }
        if !off.linear.known || !out.extent_offset.known {
            out.extent = NONE;
            out.object = NONE;
        }
        Ok(out)
    }

    fn push_breakable(&mut self, is_loop: bool) -> Result<(), Error> {
        if self.breakable_count == BREAKABLES {
            return Err(Error::Limit(
                b"loops and switches nested deeper than inference keeps",
            ));
        }
        self.breakables[self.breakable_count] = Breakable {
            breaks: State::dead(),
            continues: State::dead(),
            is_loop,
        };
        self.breakable_count += 1;
        Ok(())
    }

    pub fn push_call_temps(&mut self) -> bool {
        if self.call_depth < self.deferred_locals.len() {
            self.deferred_locals[self.call_depth] = 0;
            self.call_depth += 1;
            true
        } else {
            false
        }
    }

    fn read_params(&self) -> u8 {
        let mut out = 0u8;
        let mut s = 0;
        while s < self.site_count {
            let site = self.sites[s];
            if site.kind == crate::site::Kind::Param
                && (site.param as usize) < crate::contract::PARAMS
                && site.read
            {
                out |= 1 << site.param;
            }
            s += 1;
        }
        out
    }

    fn reads(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        node: u32,
        vars: &mut u128,
        memory: &mut bool,
    ) -> Result<(), Error> {
        let n = get(system, nodes, node)?;
        if n.kind == Kind::Symbol {
            if let Some(s) = symbol(system, nodes, node)? {
                if let Some(v) = self.find_var(&s) {
                    *vars |= 1u128 << v;
                } else if module.member(system, &Name::new(), &s)?.is_some() {
                    *memory = true;
                }
            }
            return Ok(());
        }
        if n.kind != Kind::List {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, node)?
            && (h.is(b"deref") || h.is(b"index") || h.is(b"field"))
        {
            *memory = true;
        }
        let mut at = n.first;
        while at != NO_NODE {
            self.reads(system, nodes, module, at, vars, memory)?;
            at = get(system, nodes, at)?.next;
        }
        Ok(())
    }

    fn repeat(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        first: u32,
        condition: bool,
    ) -> Result<Value, Error> {
        let c = if condition { first } else { NO_NODE };
        let body = if condition {
            next(system, nodes, first)?
        } else {
            first
        };
        let mut head = *state;
        let mut rounds = 0;
        self.quiet += 1;
        loop {
            let (_, back, _) = self.round(system, nodes, module, &head, c, body)?;
            let mut next_head = head.join(&back);
            if rounds >= WIDEN && !head.dead && !next_head.dead {
                next_head.rel = head.rel.widen(&next_head.rel);
            }
            if rounds >= ROUNDS / 2 {
                next_head.rel = Relations::new();
            }
            if next_head == head {
                break;
            }
            head = next_head;
            rounds += 1;
            if rounds > ROUNDS {
                self.quiet -= 1;
                return Err(Error::Limit(b"a loop's state did not settle"));
            }
        }
        self.quiet -= 1;
        let (out, _, breaks) = self.round(system, nodes, module, &head, c, body)?;
        *state = out.join(&breaks);
        Ok(Value::none())
    }

    pub fn report(&mut self, f: Finding) -> Result<(), Error> {
        if self.quiet > 0 {
            return Ok(());
        }
        let mut i = 0;
        while i < self.finding_count {
            if self.findings[i].same(&f) {
                return Ok(());
            }
            i += 1;
        }
        if self.finding_count < FINDINGS {
            self.findings[self.finding_count] = f;
            self.finding_count += 1;
        }
        match f.safety {
            Safety::Temporal => self.temporal = self.temporal.worst(f.verdict),
            Safety::Spatial => self.spatial = self.spatial.worst(f.verdict),
            Safety::Raii => self.raii = self.raii.worst(f.verdict),
        }
        Ok(())
    }

    pub fn rescale(&self, v: &mut Value, ty: &TypeInfo) {
        if is_void(&v.element) && ty.element_size == 1 && !ty.element_pointer {
            v.element = ty.element;
            v.element_size = 1;
            v.element_pointer = false;
            return;
        }
        if v.element != ty.element {
            let from_bytes = v.element_size == 1 || is_void(&v.element) || v.byte_scaled;
            let word_cast = from_bytes && ty.element_size > 1;
            let back_to_bytes = v.byte_scaled && ty.element_size == 1;
            if word_cast {
                v.byte_scaled = true;
            } else if back_to_bytes {
                v.byte_scaled = false;
            } else {
                v.extent = NONE;
                v.object = NONE;
                v.byte_scaled = false;
            }
            v.zt = false;
        }
        let untyped = v.element.is_empty()
            && (v.element_size == 0 || v.length.is_constant() && v.length.constant == 0);
        if v.element == ty.element || untyped {
            v.element = ty.element;
            v.element_size = ty.element_size;
            v.element_pointer = ty.element_pointer;
            return;
        }
        let same = v.element_size != 0 && v.element_size == ty.element_size;
        if !same {
            if v.length.is_constant() && v.element_size != 0 && ty.element_size != 0 {
                let bytes = v.length.constant.saturating_mul(v.element_size as i64);
                v.length = Length::constant(bytes / ty.element_size as i64);
            } else if v.length.known {
                v.length = Length::unknown(Reason::MissingBound);
            }
            let bytes = v.behind.constant.saturating_mul(v.element_size as i64);
            v.behind = if v.behind.is_constant()
                && v.element_size != 0
                && ty.element_size != 0
                && bytes % ty.element_size as i64 == 0
            {
                Length::constant(bytes / ty.element_size as i64)
            } else {
                Length::unknown(Reason::MissingBound)
            };
            if v.from != NONE && !self.sites[v.from as usize].size_bytes {
                v.from = NONE;
            }
        }
        v.element = ty.element;
        v.element_size = ty.element_size;
        v.element_pointer = ty.element_pointer;
    }

    fn reset(&mut self) {
        self.nesting = 0;
        self.call_depth = 0;
        self.var_count = 0;
        self.depth = 0;
        self.site_count = 0;
        self.key_count = 0;
        self.finding_count = 0;
        self.checked_count = 0;
        self.temporal = Verdict::Proven;
        self.spatial = Verdict::Proven;
        self.raii = Verdict::Proven;
        self.quiet = 0;
        self.saw_unsafe = false;
        self.breakable_count = 0;
        self.tag_count = 0;
        self.try_count = 0;
        self.slice_len_key = [NONE; VARS];
        self.exit = State::dead();
        self.fills = 0;
        self.initializes = 0;
        self.unread = 0;
        self.returned = Value::none();
        self.returns_any = false;
        self.returns_member = false;
        self.changed_count = 0;
        self.growing_count = 0;
        self.dim_count = 0;
        self.addressed_count = 0;
        self.addressed_full = false;
        self.stored_count = 0;
        self.keep_dim = NONE;
        self.epoch = 0;
        self.storing = NO_NODE;
    }

    fn round(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        head: &State,
        c: u32,
        body: u32,
    ) -> Result<(State, State, State), Error> {
        let mut s = *head;
        let mut out = State::dead();
        if c != NO_NODE {
            self.expr(system, nodes, module, &mut s, c)?;
            out = s;
            self.assume(system, nodes, module, &mut out, c, false)?;
            self.assume(system, nodes, module, &mut s, c, true)?;
        }
        self.push_breakable(true)?;
        self.sequence(system, nodes, module, &mut s, body)?;
        let b = self.pop_breakable();
        let back = s.join(&b.continues);
        Ok((out, back, b.breaks))
    }

    pub fn run(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
    ) -> Result<(), Error> {
        self.reset();
        let name_node = child(system, nodes, 0, 1)?;
        self.name = match symbol(system, nodes, name_node)? {
            Some(n) => n,
            None => return Err(Error::Shape(b"a defn needs a name")),
        };
        self.start = span(system, nodes, 0)?;
        let mut at = next(system, nodes, name_node)?;
        let mut own = NO_NODE;
        if is_map(system, nodes, at)? {
            own = at;
            at = next(system, nodes, at)?;
        }
        if !is_vector(system, nodes, at)? {
            return Err(Error::Shape(b"a defn's parameters are a vector"));
        }
        let params = at;
        let result = next(system, nodes, params)?;
        let body = next(system, nodes, result)?;
        let result_type = module.types.describe(system, nodes, result)?;
        self.scan(system, nodes, body)?;
        let mut state = State::new();
        self.params(system, nodes, module, &mut state, params)?;
        self.zero_terminated_params(system, nodes, &mut state, own)?;
        self.rel_params(&mut state);
        (self.fills, self.initializes) = self.find_fills(system, nodes, module, body)?;
        self.unread = self.find_unread(system, nodes, module, body)?;
        let v = self.sequence(system, nodes, module, &mut state, body)?;
        if !state.dead {
            if result_type.is_pointer() || v.reaches() {
                self.give_back(system, nodes, module, &mut state, &v, body)?;
            }
            self.exit = self.exit.join(&state);
        }
        self.fills |= self.rel_fills() & !self.read_params();
        Ok(())
    }

    fn scan(&mut self, system: &mut System, nodes: &mut Nodes, node: u32) -> Result<(), Error> {
        let mut at = node;
        while at != NO_NODE {
            let n = get(system, nodes, at)?;
            if n.kind == Kind::List {
                self.scan_list(system, nodes, at)?;
                self.scan(system, nodes, n.first)?;
            }
            at = n.next;
        }
        Ok(())
    }

    #[inline(never)]
    fn scan_list(&mut self, system: &mut System, nodes: &mut Nodes, at: u32) -> Result<(), Error> {
        let first = child(system, nodes, at, 1)?;
        if let Some(h) = head(system, nodes, at)?
            && (h.is(b"addr-of") || h.is(b"borrow") || h.is(b"borrow-mut"))
            && let Some(x) = symbol(system, nodes, first)?
        {
            self.address_taken(x);
        }
        if let Some(h) = head(system, nodes, at)?
            && h.is(b"set!")
        {
            let target = child(system, nodes, at, 1)?;
            let value = child(system, nodes, at, 2)?;
            let stored = child(system, nodes, target, 1)?;
            if let Some(th) = head(system, nodes, target)?
                && (th.is(b"deref") || th.is(b"index"))
                && let Some(p) = symbol(system, nodes, stored)?
                && self.stored_count < VARS
            {
                self.stored[self.stored_count] = p;
                self.stored_count += 1;
            }
            if let Some(t) = symbol(system, nodes, target)? {
                let mut grows = false;
                if let Some(vh) = head(system, nodes, value)?
                    && vh.get().starts_with(b"add.")
                {
                    let a = child(system, nodes, value, 1)?;
                    let b = child(system, nodes, value, 2)?;
                    let sa = symbol(system, nodes, a)?;
                    let ib = integer(system, nodes, b)?;
                    grows = sa == Some(t) && matches_nonneg(ib);
                }
                let list = if grows {
                    (&mut self.growing, &mut self.growing_count)
                } else {
                    (&mut self.changed, &mut self.changed_count)
                };
                if *list.1 < VARS {
                    list.0[*list.1] = t;
                    *list.1 += 1;
                }
            }
        }
        Ok(())
    }

    pub fn sequence(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let mut v = Value::none();
        let mut at = node;
        while at != NO_NODE {
            v = self.expr(system, nodes, module, state, at)?;
            at = next(system, nodes, at)?;
        }
        Ok(v)
    }

    fn short_circuit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        a1: u32,
        is_and: bool,
    ) -> Result<Value, Error> {
        let a2 = next(system, nodes, a1)?;
        self.expr(system, nodes, module, state, a1)?;
        if a2 == NO_NODE || state.dead {
            return Ok(Value::none());
        }
        let mut second = *state;
        self.assume(system, nodes, module, &mut second, a1, is_and)?;
        self.assume(system, nodes, module, state, a1, !is_and)?;
        self.expr(system, nodes, module, &mut second, a2)?;
        state.join_from(&second);
        Ok(Value::none())
    }

    pub fn site_at(&mut self, id: u64, site: Site) -> Option<usize> {
        let mut s = 0;
        while s < self.site_count {
            if self.site_nodes[s] == id {
                return Some(s);
            }
            s += 1;
        }
        if self.site_count == SITES {
            return None;
        }
        let s = self.site_count;
        self.site_count += 1;
        self.sites[s] = site;
        self.site_nodes[s] = id;
        Some(s)
    }

    fn slice_from_raw(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let p_node = child(system, nodes, node, 1)?;
        let n_node = next(system, nodes, p_node)?;
        let p = self.expr(system, nodes, module, state, p_node)?;
        let n = self.expr(system, nodes, module, state, n_node)?;
        if p.reaches() || p.origin != 0 {
            self.use_value(system, nodes, module, state, &p, node)?;
        }
        self.need(system, nodes, module, state, &p, n.linear, node, false)?;
        let mut out = p;
        out.pointer = true;
        out.length = n.linear;
        out.behind = Length::constant(0);
        Ok(out)
    }

    fn slice_len_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        a1: u32,
    ) -> Result<Value, Error> {
        let v = self.expr(system, nodes, module, state, a1)?;
        if v.length.known {
            return Ok(Value::integer(v.length));
        }
        if let Some(k) = self.key_of(system, nodes, module, a1)? {
            return Ok(Value::integer(Length::key(k)));
        }
        Ok(Value::none())
    }

    fn switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        first: u32,
    ) -> Result<Value, Error> {
        self.expr(system, nodes, module, state, first)?;
        let entry = *state;
        let mut clauses = next(system, nodes, first)?;
        if let Some(h) = head(system, nodes, clauses)?
            && h.is(b"begin")
            && next(system, nodes, clauses)? == NO_NODE
        {
            clauses = child(system, nodes, clauses, 1)?;
        }
        let remainder = self.rel_remainder(system, nodes, &entry, first)?;
        let mut covered = 0u64;
        if remainder.is_some() {
            let mut at = clauses;
            while at != NO_NODE {
                let label = child(system, nodes, at, 1)?;
                if let Some(h) = head(system, nodes, at)?
                    && h.is(b"case")
                    && let Some(r) = integer(system, nodes, label)?
                    && r >= 0
                    && r < 64
                {
                    covered |= 1u64 << r;
                }
                at = next(system, nodes, at)?;
            }
        }
        self.push_breakable(false)?;
        let mut out = entry;
        let mut previous = State::dead();
        let mut default = false;
        let mut at = clauses;
        while at != NO_NODE {
            let mut from = entry;
            if let Some(h) = head(system, nodes, at)?
                && h.is(b"default")
            {
                default = true;
                if let Some((_, k)) = remainder
                    && covered == u64::MAX >> (64 - k)
                {
                    from = State::dead();
                }
            }
            if let Some((a, k)) = remainder
                && let Some(h) = head(system, nodes, at)?
                && h.is(b"case")
            {
                let label = child(system, nodes, at, 1)?;
                if let Some(r) = integer(system, nodes, label)? {
                    self.rel_case(&mut from, &a, k, r);
                }
            }
            let mut s = from.join(&previous);
            self.expr(system, nodes, module, &mut s, at)?;
            previous = s;
            at = next(system, nodes, at)?;
        }
        let b = self.pop_breakable();
        if default {
            out = State::dead();
        }
        *state = out.join(&previous).join(&b.breaks);
        Ok(Value::none())
    }

    fn tag_walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        s: &mut State,
        first: u32,
        base: usize,
    ) -> Result<(), Error> {
        let mut at = first;
        while at != NO_NODE {
            if let Some(t) = symbol(system, nodes, at)? {
                let mut matched = false;
                let mut i = base;
                while i < self.tag_count {
                    if self.tags[i] == t {
                        *s = s.join(&self.tag_states[i]);
                        matched = true;
                    }
                    i += 1;
                }
                if !matched {
                    *s = s.join(&self.tag_overflow);
                }
            } else {
                self.expr(system, nodes, module, s, at)?;
            }
            at = next(system, nodes, at)?;
        }
        Ok(())
    }

    fn tagbody(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        first: u32,
    ) -> Result<Value, Error> {
        let base = self.tag_count;
        let prev_overflow = self.tag_overflow;
        self.tag_overflow = State::dead();
        let mut at = first;
        while at != NO_NODE {
            if let Some(t) = symbol(system, nodes, at)?
                && self.tag_count < TAGS
            {
                self.tags[self.tag_count] = t;
                self.tag_states[self.tag_count] = State::dead();
                self.tag_count += 1;
            }
            at = next(system, nodes, at)?;
        }
        let entry = *state;
        let mut rounds = 0;
        self.quiet += 1;
        loop {
            let before = self.tag_states;
            let before_ov = self.tag_overflow;
            let mut s = entry;
            self.tag_walk(system, nodes, module, &mut s, first, base)?;
            if rounds >= WIDEN {
                let mut t = base;
                while t < self.tag_count {
                    if rounds >= ROUNDS / 2 {
                        self.tag_states[t].rel = Relations::new();
                    } else if !before[t].dead && !self.tag_states[t].dead {
                        self.tag_states[t].rel = before[t].rel.widen(&self.tag_states[t].rel);
                    }
                    t += 1;
                }
                if rounds >= ROUNDS / 2 {
                    self.tag_overflow.rel = Relations::new();
                } else if !before_ov.dead && !self.tag_overflow.dead {
                    self.tag_overflow.rel = before_ov.rel.widen(&self.tag_overflow.rel);
                }
            }
            if before == self.tag_states && before_ov == self.tag_overflow {
                break;
            }
            rounds += 1;
            if rounds > ROUNDS {
                self.quiet -= 1;
                self.tag_count = base;
                self.tag_overflow = prev_overflow;
                return Err(Error::Limit(b"a tagbody's state did not settle"));
            }
        }
        self.quiet -= 1;
        let mut s = entry;
        self.tag_walk(system, nodes, module, &mut s, first, base)?;
        self.tag_count = base;
        self.tag_overflow = prev_overflow;
        *state = s;
        Ok(Value::none())
    }

    fn the(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let t = child(system, nodes, node, 1)?;
        let e = child(system, nodes, node, 2)?;
        let ty = module.types.describe(system, nodes, t)?;
        let v = self.expr(system, nodes, module, state, e)?;
        Ok(self.typed(&v, &ty))
    }

    fn try_catch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        first: u32,
    ) -> Result<Value, Error> {
        let entry = *state;
        let pushed = self.try_count < TRIES;
        if pushed {
            self.tries[self.try_count] = State::dead();
            self.try_count += 1;
        }
        let mut normal = entry;
        let mut cur = first;
        let mut catch_nodes = [NO_NODE; 8];
        let mut catch_count = 0usize;
        let mut finally_node = NO_NODE;
        let mut val = Value::none();
        while cur != NO_NODE {
            if let Some(ch) = head(system, nodes, cur)?
                && (ch.is(b"catch") || ch.is(b"catch-all"))
            {
                if catch_count < 8 {
                    catch_nodes[catch_count] = cur;
                    catch_count += 1;
                }
            } else if let Some(fh) = head(system, nodes, cur)?
                && fh.is(b"finally")
            {
                finally_node = cur;
            } else {
                val = self.expr(system, nodes, module, &mut normal, cur)?;
            }
            cur = next(system, nodes, cur)?;
        }
        let thrown = if pushed {
            self.try_count -= 1;
            self.tries[self.try_count]
        } else {
            entry
        };
        let mut out = normal;
        let mut c = 0;
        while c < catch_count {
            let mut cs = thrown.join(&entry);
            let mut cb = child(system, nodes, catch_nodes[c], 1)?;
            let saved_vars = self.var_count;
            self.depth += 1;
            if is_vector(system, nodes, cb)? {
                let mut bp = get(system, nodes, cb)?.first;
                if bp != NO_NODE {
                    let bt = next(system, nodes, bp)?;
                    if let Some(bn) = symbol(system, nodes, bp)? {
                        let ty = if bt != NO_NODE {
                            module.types.describe(system, nodes, bt)?
                        } else {
                            TypeInfo::other()
                        };
                        if let Some(vid) = self.add_var(&mut cs, bn, ty)
                            && ty.one
                        {
                            cs.length[vid] = Length::constant(1);
                            cs.behind[vid] = Length::constant(0);
                        }
                    }
                    bp = next(system, nodes, bt)?;
                    let _ = bp;
                }
                cb = next(system, nodes, cb)?;
            }
            let cv = self.sequence(system, nodes, module, &mut cs, cb)?;
            self.end_locals(&mut cs, saved_vars);
            self.pop_vars(&mut cs, saved_vars);
            self.depth -= 1;
            out.join_from(&cs);
            val = val.join(&cv);
            c += 1;
        }
        if finally_node != NO_NODE {
            let fb = child(system, nodes, finally_node, 1)?;
            self.sequence(system, nodes, module, &mut out, fb)?;
        }
        *state = out;
        Ok(val)
    }

    fn type_of(&self, v: &Value) -> TypeInfo {
        let mut t = TypeInfo::other();
        if v.pointer {
            t.shape = Shape::Pointer;
            t.size = self.pointer_bytes;
            t.element = v.element;
            t.element_size = v.element_size;
            t.element_pointer = v.element_pointer;
        } else if !v.record.is_empty() {
            t.shape = Shape::Record;
            t.element = v.record;
        } else {
            t.shape = Shape::Integer;
            t.signed = true;
            t.size = self.pointer_bytes;
        }
        t
    }

    pub fn typed(&self, v: &Value, ty: &TypeInfo) -> Value {
        let mut out = *v;
        if ty.is_pointer() {
            if v.null
                || !v.reaches() && v.origin == 0 && v.linear.is_constant() && v.linear.constant == 0
            {
                out = Value::null();
            }
            out.pointer = true;
            self.rescale(&mut out, ty);
        } else if ty.shape == Shape::Record {
            out.record = ty.element;
        }
        out
    }

    fn variable(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let name = match symbol(system, nodes, node)? {
            Some(n) => n,
            None => return Ok(Value::none()),
        };
        if name.get() == b"nil" {
            return Ok(Value::null());
        }
        if let Some(v) = self.find_var(&name) {
            let var = self.vars[v];
            let mut value = Value::none();
            let (mask, must, origin) = state.aliases.get(v);
            value.mask = mask;
            value.must = must;
            value.origin = origin;
            value.var = v as u8;
            value.provenance = var.provenance;
            if var.ty.is_pointer() || var.ty.shape == Shape::Array {
                value.pointer = true;
                value.length = state.length[v];
                value.behind = state.behind[v];
                value.from = state.from[v];
                value.element = var.ty.element;
                value.element_size = var.ty.element_size;
                value.element_pointer = var.ty.element_pointer;
                if var.ty.shape == Shape::Array {
                    value.length = Length::constant(var.ty.length as i64);
                    value.behind = Length::constant(0);
                } else {
                    self.rel_read(state, v, &mut value);
                }
            } else if var.ty.shape == Shape::Uintcap && mask != 0 {
                value.length = state.length[v];
                value.behind = state.behind[v];
                value.element = var.ty.element;
            }
            if var.ty.is_integer() || var.ty.shape == Shape::Other {
                let nonneg = var.nonneg;
                if let Some(k) = self.intern(name, 1u128 << v, false, nonneg) {
                    value.linear = Length::key(k);
                }
            }
            if var.ty.shape == Shape::Record {
                value.record = var.ty.element;
            }
            return Ok(value);
        }
        if let Some(g) = module.member(system, &Name::new(), &name)? {
            let mut value = Value::none();
            value.provenance.kind = FROM_GLOBAL;
            value.provenance.a = name.short_or_empty();
            if g.ty.is_pointer() {
                value = self.loaded(system, nodes, module, state, node, &g, &name)?;
            } else if g.ty.is_integer() {
                let nonneg = !g.ty.signed;
                if let Some(k) = self.intern(name, 0, true, nonneg) {
                    value.linear = Length::key(k);
                }
            } else if g.ty.shape == Shape::Array {
                value.pointer = true;
                value.length = if g.is_extern && g.ty.length == 0 {
                    Length::unknown(Reason::MissingBound)
                } else {
                    Length::constant(g.ty.length as i64)
                };
                value.behind = Length::constant(0);
                value.zt = g.zero_ended;
                value.element = g.ty.element;
                value.element_size = g.ty.element_size;
                value.element_pointer = g.ty.element_pointer;
            } else if g.ty.shape == Shape::Record {
                value.record = g.ty.element;
            }
            return Ok(value);
        }
        Ok(Value::none())
    }

    pub fn vars_slice_len(&self, v: usize) -> Length {
        if v < VARS && self.slice_len_key[v] != NONE {
            return Length::key(self.slice_len_key[v]);
        }
        if v < self.var_count && self.vars[v].ty.shape == Shape::Array {
            return Length::constant(self.vars[v].ty.length as i64);
        }
        Length::unknown(Reason::MissingBound)
    }

    fn vla_alloc(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        is_alloca: bool,
    ) -> Result<Value, Error> {
        if is_alloca {
            let n_node = child(system, nodes, node, 1)?;
            let nv = self.expr(system, nodes, module, state, n_node)?;
            let byte = match ShortName::from(b"u8") {
                Some(b) => b,
                None => ShortName::new(),
            };
            return self.allocate(
                system,
                nodes,
                state,
                node,
                crate::site::Kind::Stack,
                nv.linear,
                &byte,
                1,
                None,
                true,
            );
        }
        let t_node = child(system, nodes, node, 1)?;
        let n_node = next(system, nodes, t_node)?;
        let ty = module.types.describe(system, nodes, t_node)?;
        let nv = self.expr(system, nodes, module, state, n_node)?;
        let mut text = Text::new();
        canonical(system, nodes, t_node, &mut text)?;
        let element = match ShortName::from(text.get()) {
            Some(e) if ty.shape != Shape::Record => e,
            _ => ty.element,
        };
        self.allocate(
            system,
            nodes,
            state,
            node,
            crate::site::Kind::Stack,
            nv.linear,
            &element,
            ty.size,
            None,
            false,
        )
    }

    fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        let n = get(system, nodes, node)?;
        match n.kind {
            Kind::Integer => {
                return match integer(system, nodes, node)? {
                    Some(k) => Ok(Value::integer(Length::constant(k))),
                    None => Ok(Value::none()),
                };
            }
            Kind::Symbol => return self.variable(system, nodes, module, state, node),
            Kind::List => {}
            _ => return Ok(Value::none()),
        }
        if n.bracket != cap_common::lisp::node::Bracket::Round {
            return self.arguments(system, nodes, module, state, n.first);
        }
        let h = match short_head(system, nodes, node)? {
            Some(h) => h,
            None if head_length(system, nodes, node)? > 0 => {
                return self.call_head(system, nodes, module, state, node);
            }
            None => {
                let r = self.arguments(system, nodes, module, state, n.first)?;
                self.forget_memory(state);
                return Ok(r);
            }
        };
        let first = n.first;
        let a1 = next(system, nodes, first)?;
        let w = h.get();
        match w {
            b"the" => self.the(system, nodes, module, state, node),
            b"meta" => {
                let f = next(system, nodes, a1)?;
                self.expr(system, nodes, module, state, f)
            }
            b"cast" | b"cast.ptr" | b"cast.const" | b"cast.static" | b"cast.reinterpret" => {
                self.cast(system, nodes, module, state, node)
            }
            b"begin" => self.sequence(system, nodes, module, state, a1),
            b"let" => self.binding(system, nodes, module, state, node),
            b"set!" => self.assign(system, nodes, module, state, node),
            b"if" => self.branch(system, nodes, module, state, node),
            b"if-some" => self.if_some(system, nodes, module, state, node),
            b"and-then" => self.short_circuit(system, nodes, module, state, a1, true),
            b"or-else" => self.short_circuit(system, nodes, module, state, a1, false),
            b"while" => self.repeat(system, nodes, module, state, a1, true),
            b"loop" => self.repeat(system, nodes, module, state, a1, false),
            b"tagbody" => self.tagbody(system, nodes, module, state, a1),
            b"switch" => self.switch(system, nodes, module, state, a1),
            b"try" => self.try_catch(system, nodes, module, state, a1),
            b"lambda" => self.lambda(system, nodes, module, state, a1),
            b"len" => self.slice_len_expr(system, nodes, module, state, a1),
            b"slice-from-raw" => self.slice_from_raw(system, nodes, module, state, node),
            b"ptr-offset" => self.ptr_offset(system, nodes, module, state, node),
            b"ptr-diff" => self.ptr_diff(system, nodes, module, state, a1),
            b"vla-alloc" | b"alloca" => {
                self.vla_alloc(system, nodes, module, state, node, w == b"alloca")
            }
            b"fallthrough" => Ok(Value::none()),
            b"asm" | b"asm-block" => self.assembly(system, nodes, module, state, node),
            b"index" | b"deref" | b"field" => self.load(system, nodes, module, state, node),
            b"addr-of" => self.address(system, nodes, module, state, node),
            b"borrow" | b"borrow-mut" | b"move" | b"copy" => {
                let lease = w == b"borrow" || w == b"borrow-mut";
                let value = self.expr(system, nodes, module, state, a1)?;
                if lease && let Some((p, whole)) = self.leased_pointer(system, nodes, module, a1)? {
                    let mut v = self.expr(system, nodes, module, state, p)?;
                    if !whole {
                        v.zt = false;
                        v.length = Length::constant(1);
                        v.behind = Length::constant(0);
                        v.var = NONE;
                        v.from = NONE;
                        v.extent = NONE;
                        v.object = NONE;
                        v.element = value.record;
                        v.element_size = 0;
                        v.element_pointer = false;
                    }
                    return Ok(v);
                }
                if lease && let Some(b) = self.member_pointer(system, nodes, module, a1)? {
                    self.quiet += 1;
                    let read = self.expr(system, nodes, module, state, b);
                    self.quiet -= 1;
                    let mut v = read?;
                    if v.pointer {
                        v.zt = false;
                        v.length = Length::constant(1);
                        v.behind = Length::constant(0);
                        v.from = NONE;
                        v.extent = NONE;
                        v.object = NONE;
                        return Ok(v);
                    }
                }
                if lease
                    && let Some(name) = symbol(system, nodes, a1)?
                    && self.find_var(&name).is_some()
                {
                    return self.address(system, nodes, module, state, node);
                }
                Ok(value)
            }
            b"make" => self.make(system, nodes, module, state, node),
            b"uninit" => Ok(Value::none()),
            b"cap-address" => {
                let v = self.expr(system, nodes, module, state, a1)?;
                let mut out = Value::none();
                out.pointer = false;
                let _ = v;
                Ok(out)
            }
            b"cap-alloc" | b"cap-free" | b"copy-bytes" | b"copy-caps" => {
                self.call_head(system, nodes, module, state, node)
            }
            b"loc"
            | b"sizeof"
            | b"alignof"
            | b"offsetof"
            | b"label-address"
            | b"break"
            | b"continue"
            | b"return"
            | b"co-return"
            | b"throw"
            | b"rethrow"
            | b"panic"
            | b"catch-unwind"
            | b"await"
            | b"co-await"
            | b"co-yield"
            | b"yield"
            | b"async-block"
            | b"gen-block"
            | b"drop"
            | b"drop-in-place"
            | b"defer"
            | b"scope-exit"
            | b"setjmp"
            | b"longjmp"
            | b"unreachable"
            | b"trap"
            | b"go-indirect"
            | b"go"
            | b"case"
            | b"case-range"
            | b"default"
            | b"unsafe"
            | b"forget"
            | b"reset!"
            | b"reset-vals!"
            | b"swap!"
            | b"swap-vals!"
            | b"compare-and-set!"
            | b"compare-and-set-vals!"
            | b"vreset!"
            | b"vswap!" => self.effect_form(system, nodes, module, state, node, w),
            _ => {
                if is_operator(w) {
                    return self.operator(system, nodes, module, state, node, w);
                }
                self.call_head(system, nodes, module, state, node)
            }
        }
    }

    fn zero_terminated_params(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &mut State,
        map: u32,
    ) -> Result<(), Error> {
        let mut v = 0;
        while v < self.var_count {
            if self.vars[v].zero_terminated
                && self.vars[v].param != NONE
                && self.vars[v].ty.is_pointer()
                && !self.vars[v].ty.one
                && !self.vars[v].counted
                && v < crate::aliases::VARS
            {
                let n = self.vars[v].name;
                self.mark_zero_terminated(state, v, &n);
            }
            v += 1;
        }
        if map == NO_NODE {
            return Ok(());
        }
        let list = crate::source::lookup(system, nodes, map, b":zero-terminated")?;
        if list == NO_NODE || !is_vector(system, nodes, list)? {
            return Ok(());
        }
        let mut p = get(system, nodes, list)?.first;
        while p != NO_NODE {
            if let Some(n) = symbol(system, nodes, p)?
                && let Some(v) = self.find_var(&n)
                && self.vars[v].param != NONE
                && self.vars[v].ty.is_pointer()
                && !self.vars[v].ty.one
                && !self.vars[v].counted
                && !state.zt[v]
                && v < crate::aliases::VARS
                && !Self::named_in(system, nodes, map, b":reads", &n)?
                && !Self::named_in(system, nodes, map, b":writes", &n)?
            {
                self.mark_zero_terminated(state, v, &n);
            }
            p = next(system, nodes, p)?;
        }
        Ok(())
    }
}

fn is_operator(w: &[u8]) -> bool {
    w.starts_with(b"add.")
        || w.starts_with(b"sub.")
        || w.starts_with(b"mul.")
        || w.starts_with(b"div")
        || w.starts_with(b"rem")
        || w.starts_with(b"shl.")
        || w.starts_with(b"shr.")
        || w.starts_with(b"sar.")
        || one_of(
            w,
            &[
                b"and",
                b"or",
                b"xor",
                b"not",
                b"eq",
                b"ne",
                b"lt",
                b"le",
                b"gt",
                b"ge",
                b"neg",
                b"some?",
                b"feature-present?",
            ],
        )
}

pub fn is_void(e: &crate::text::ShortName) -> bool {
    e.get() == b"void"
}

fn matches_nonneg(v: Option<i64>) -> bool {
    match v {
        Some(k) => k >= 0,
        None => false,
    }
}

pub fn type_text(system: &mut System, nodes: &mut Nodes, t: u32) -> Result<Name, Error> {
    let mut text = Text::new();
    canonical(system, nodes, t, &mut text)?;
    if text.full {
        return Ok(Name::new());
    }
    Ok(match Name::from(text.get()) {
        Some(n) => n,
        None => Name::new(),
    })
}
