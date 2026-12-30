// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::contract::{
    Contract, PARAMS, RETURNS_FIELD, RETURNS_OWNED, RETURNS_PARAM, RETURNS_STATIC, Size,
};
use crate::error::Error;
use crate::finding::{Finding, add_entry, add_form, replace, wrap};
use crate::function::Function;
use crate::length::{Length, NONE};
use crate::module::Module;
use crate::place::{Insert, NOWHERE};
use crate::reason::{Reason, Wrong};
use crate::safety::Safety;
use crate::site::{Kind, Site};
use crate::source::{child, end, get, head, integer, is_map, is_vector, next, span, symbol};
use crate::state::{ABSENT, FREED, LIVE, MAYBE, State};
use crate::text::{Name, ShortName, Text};
use crate::types::Shape;
use crate::value::{FROM_ASM, FROM_CALL, FROM_CAST, FROM_FIELD, FROM_GLOBAL, Provenance, Value};
use crate::verdict::Verdict;

const ARGS: usize = 16;

impl Function {
    #[allow(clippy::too_many_arguments)]
    pub fn allocate(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        state: &mut State,
        node: u32,
        kind: Kind,
        length: Length,
        element: &ShortName,
        element_size: u64,
        size: Option<Span>,
        size_bytes: bool,
    ) -> Result<Value, Error> {
        let n = get(system, nodes, node)?;
        let mut site = Site::new(kind, Name::new(), span(system, nodes, node)?);
        site.size = size;
        site.size_bytes = size_bytes;
        let mut v = Value::none();
        v.pointer = true;
        if let Some(s) = self.site_at(n.id, site) {
            let mut held = false;
            let mut w = 0;
            while w < self.var_count {
                if state.aliases.mask[w] & (1 << s) != 0 {
                    held = true;
                }
                w += 1;
            }
            state.site[s] = if held && (state.site[s] == FREED || state.site[s] == MAYBE) {
                MAYBE
            } else {
                LIVE
            };
            if state.site[s] == ABSENT {
                state.site[s] = LIVE;
            }
            state.exposure.reason[s] = 0;
            state.exposure.called &= !(1 << s);
            state.exposure.moved &= !(1 << s);
            v.mask = 1 << s;
            v.must = 1 << s;
            v.fresh = 1 << s;
            if size.is_some() {
                v.from = s as u8;
            }
        }
        v.length = length;
        v.behind = Length::constant(0);
        v.element = *element;
        v.element_size = element_size;
        Ok(v)
    }

    #[allow(clippy::too_many_arguments)]
    fn apply(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        c: &Contract,
        args: &[Value; ARGS],
        count: usize,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < count {
            let a = args[i];
            if a.null && i < PARAMS {
                let reads = c.reads[i];
                let writes = c.writes[i];
                if reads.present
                    && let Some(n) = substitute(&reads, args, count)
                {
                    self.need(system, nodes, module, state, &a, n, node, false)?;
                }
                if writes.present
                    && let Some(n) = substitute(&writes, args, count)
                {
                    self.need(system, nodes, module, state, &a, n, node, true)?;
                }
                if c.zero_terminated & (1 << i) != 0 && !reads.present && !writes.present {
                    self.zero_terminated(system, nodes, state, &a, &c.name, node)?;
                }
                i += 1;
                continue;
            }
            if !(a.reaches() || a.origin != 0) {
                i += 1;
                continue;
            }
            self.use_value(system, nodes, module, state, &a, node)?;
            if i < PARAMS {
                let reads = c.reads[i];
                let writes = c.writes[i];
                if reads.present || writes.present {
                    self.mark_access(&a, reads.present, writes.present);
                }
                if c.zero_terminated & (1 << i) != 0 && !reads.present && !writes.present {
                    self.mark_access(&a, true, false);
                    self.zero_terminated(system, nodes, state, &a, &c.name, node)?;
                }
                if reads.present
                    && let Some(n) = substitute(&reads, args, count)
                {
                    let n = if reads.bytes {
                        crate::bounds::bytes_to_elements(n, a.element_size)
                    } else {
                        n
                    };
                    self.need(system, nodes, module, state, &a, n, node, false)?;
                }
                if writes.present
                    && let Some(n) = substitute(&writes, args, count)
                {
                    let n = if writes.bytes {
                        crate::bounds::bytes_to_elements(n, a.element_size)
                    } else {
                        n
                    };
                    self.need(system, nodes, module, state, &a, n, node, true)?;
                }
                if c.frees & (1 << i) != 0 {
                    self.free_value(system, nodes, module, state, &a, node)?;
                }
                if c.retains & (1 << i) != 0 {
                    let mut prov = Provenance::none();
                    prov.kind = FROM_CALL;
                    prov.a = c.name.short_or_empty();
                    prov.param = i as u8;
                    self.expose(state, &a, Reason::EscapingAlias, true, &prov);
                }
            } else {
                let mut prov = Provenance::none();
                prov.kind = FROM_CALL;
                prov.a = c.name.short_or_empty();
                prov.param = i as u8;
                self.expose(state, &a, Reason::UnknownFunction, false, &prov);
            }
            i += 1;
        }
        Ok(())
    }

    fn asm_fix(&mut self, f: &mut Finding, insert: &Insert, entry: &[u8]) {
        let mut act = Text::new();
        act.put(b"{");
        act.put(entry);
        act.put(b"}");
        f.fix(
            action(b":add-contract", b"asm", act.get()).get(),
            add_entry(insert, entry),
        );
    }

    pub fn assembly(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
    ) -> Result<Value, Error> {
        state.zt = [false; crate::aliases::VARS];
        let mut at = child(system, nodes, node, 1)?;
        let head_node = child(system, nodes, node, 0)?;
        let mut map = NO_NODE;
        if is_map(system, nodes, at)? {
            map = at;
            at = next(system, nodes, at)?;
        }
        let insert = Insert::at(system, nodes, map, head_node)?;
        if !is_vector(system, nodes, at)? {
            return Ok(Value::none());
        }
        let mut c = Contract::new(match Name::from(b"asm") {
            Some(n) => n,
            None => Name::new(),
        });
        let mut args = [Value::none(); ARGS];
        let mut arg_nodes = [NO_NODE; ARGS];
        let mut count = 0;
        self.operands(
            system,
            nodes,
            module,
            state,
            at,
            &mut c,
            &mut args,
            &mut arg_nodes,
            &mut count,
        )?;
        if map != NO_NODE {
            c.keys_from(system, nodes, map)?;
        }
        if c.has_contract {
            self.apply(system, nodes, module, state, node, &c, &args, count)?;
            return Ok(Value::none());
        }
        let mut i = 0;
        while i < count {
            let a = args[i];
            self.use_value(system, nodes, module, state, &a, node)?;
            let mut prov = Provenance::none();
            prov.kind = FROM_ASM;
            prov.insert = insert;
            prov.span = span(system, nodes, node)?;
            if self.quiet == 0 && !state.dead {
                let at = span(system, nodes, arg_nodes[i])?;
                let subject = self.subject(&a);
                let mut k = 0;
                while k < 2 {
                    let safety = if k == 0 {
                        Safety::Temporal
                    } else {
                        Safety::Spatial
                    };
                    let mut f = Finding::unproven(safety, Reason::Assembly, at, subject);
                    let mut d = Text::new();
                    d.put(b"`");
                    d.put(subject.get());
                    d.put(b"` is an operand of inline assembly");
                    f.detail(d.get());
                    self.asm_fix(&mut f, &insert, b":retains :none");
                    self.report(f)?;
                    k += 1;
                }
            }
            self.expose(state, &a, Reason::Assembly, false, &prov);
            i += 1;
        }
        self.forget_memory(state);
        Ok(Value::none())
    }

    pub fn call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        name: &Name,
    ) -> Result<Value, Error> {
        let mut args = [Value::none(); ARGS];
        let mut arg_nodes = [NO_NODE; ARGS];
        let mut count = 0;
        let mut at = child(system, nodes, node, 1)?;
        let builtin = builtin(name.get());
        if builtin == b"cap-alloc" {
            let t = at;
            let ty = module.types.describe(system, nodes, t)?;
            let n = next(system, nodes, t)?;
            let mut length = Length::constant(1);
            let mut size = None;
            if n != NO_NODE {
                let v = self.expr(system, nodes, module, state, n)?;
                length = v.linear;
                size = literal(system, nodes, n)?;
            }
            let mut text = Text::new();
            crate::source::canonical(system, nodes, t, &mut text)?;
            let element = match ShortName::from(text.get()) {
                Some(e) if ty.shape != Shape::Record => e,
                _ => ty.element,
            };
            return self.allocate(
                system,
                nodes,
                state,
                node,
                Kind::Heap,
                length,
                &element,
                ty.size,
                size,
                false,
            );
        }
        let pushed_temps = self.push_call_temps();
        while at != NO_NODE {
            let v = match self.expr(system, nodes, module, state, at) {
                Ok(v) => v,
                Err(e) => {
                    self.pop_call_temps(state, pushed_temps);
                    return Err(e);
                }
            };
            if count < ARGS {
                args[count] = v;
                arg_nodes[count] = at;
                count += 1;
            }
            at = match next(system, nodes, at) {
                Ok(n) => n,
                Err(e) => {
                    self.pop_call_temps(state, pushed_temps);
                    return Err(e);
                }
            };
        }
        state.zt = [false; crate::aliases::VARS];
        state.zt_src = [NONE; crate::aliases::VARS];
        state.zt_nz = 0;
        if state.dead {
            self.pop_call_temps(state, pushed_temps);
            return Ok(Value::none());
        }
        let result = match builtin {
            b"malloc"
            | b"_Znwj"
            | b"_Znwm"
            | b"_Znaj"
            | b"_Znam"
            | b"operator-new"
            | b"operator-new-array"
                if count >= 1 =>
            {
                let (length, element, element_size, size, bytes) =
                    self.size_of(system, nodes, module, arg_nodes[0], &args[0])?;
                self.allocate(
                    system,
                    nodes,
                    state,
                    node,
                    Kind::Heap,
                    length,
                    &element,
                    element_size,
                    size,
                    bytes,
                )?
            }
            b"fopen" | b"popen" | b"fdopen" | b"tmpfile" => self.allocate(
                system,
                nodes,
                state,
                node,
                Kind::Heap,
                Length::constant(1),
                &ShortName::new(),
                0,
                None,
                false,
            )?,
            b"fclose"
            | b"pclose"
            | b"_ZdlPv"
            | b"_ZdaPv"
            | b"_ZdlPvj"
            | b"_ZdlPvm"
            | b"_ZdaPvj"
            | b"_ZdaPvm"
            | b"operator-delete"
            | b"operator-delete-array"
                if count >= 1 =>
            {
                self.free_value(system, nodes, module, state, &args[0], node)?;
                Value::none()
            }
            b"calloc" if count >= 2 => {
                let mut length = args[0].linear;
                let mut element = match ShortName::from(b"u8") {
                    Some(n) => n,
                    None => ShortName::new(),
                };
                let mut element_size = 1;
                let mut bytes = true;
                if let Some(h) = head(system, nodes, arg_nodes[1])?
                    && h.is(b"sizeof")
                {
                    let t = child(system, nodes, arg_nodes[1], 1)?;
                    let ty = module.types.describe(system, nodes, t)?;
                    let mut text = Text::new();
                    crate::source::canonical(system, nodes, t, &mut text)?;
                    if let Some(e) = ShortName::from(text.get()) {
                        element = if ty.shape == Shape::Record {
                            ty.element
                        } else {
                            e
                        };
                    }
                    element_size = ty.size;
                    bytes = false;
                } else if args[0].linear.is_constant() && args[1].linear.is_constant() {
                    length = Length::constant(
                        args[0]
                            .linear
                            .constant
                            .saturating_mul(args[1].linear.constant),
                    );
                } else {
                    length = Length::unknown(Reason::MissingBound);
                }
                let size = if bytes {
                    None
                } else {
                    literal(system, nodes, arg_nodes[0])?
                };
                self.allocate(
                    system,
                    nodes,
                    state,
                    node,
                    Kind::Heap,
                    length,
                    &element,
                    element_size,
                    size,
                    false,
                )?
            }
            b"realloc" if count >= 2 => {
                self.free_value(system, nodes, module, state, &args[0], node)?;
                let (length, element, element_size, size, bytes) =
                    self.size_of(system, nodes, module, arg_nodes[1], &args[1])?;
                self.allocate(
                    system,
                    nodes,
                    state,
                    node,
                    Kind::Heap,
                    length,
                    &element,
                    element_size,
                    size,
                    bytes,
                )?
            }
            b"free" | b"cap-free" if count >= 1 => {
                self.free_value(system, nodes, module, state, &args[0], node)?;
                Value::none()
            }
            b"copy-bytes" | b"copy-caps" if count >= 2 => {
                self.use_value(system, nodes, module, state, &args[0], node)?;
                self.use_value(system, nodes, module, state, &args[1], node)?;
                let n = if count >= 3 {
                    crate::bounds::bytes_to_elements(args[2].linear, args[0].element_size)
                } else {
                    Length::constant(1)
                };
                self.need(system, nodes, module, state, &args[0], n, node, true)?;
                let m = if count >= 3 {
                    crate::bounds::bytes_to_elements(args[2].linear, args[1].element_size)
                } else {
                    Length::constant(1)
                };
                self.need(system, nodes, module, state, &args[1], m, node, false)?;
                Value::none()
            }
            _ => self.contracted(
                system, nodes, module, state, node, name, &args, &arg_nodes, count,
            )?,
        };
        self.pop_call_temps(state, pushed_temps);
        state.exposure.call();
        self.forget_memory(state);
        if self.try_count > 0 {
            let top = self.try_count - 1;
            self.tries[top].join_from(state);
        }
        Ok(result)
    }

    fn capability_alive(
        &mut self,
        system: &mut System,
        module: &mut Module,
        v: &Value,
        at: Span,
    ) -> Result<bool, Error> {
        if Reason::from_code(v.origin) != Some(Reason::HandBuiltContainer)
            || !v.pointer
            || v.provenance.kind != FROM_FIELD
            || !module.capability_checked(
                system,
                &v.provenance.a.name(),
                &v.provenance.b.name(),
                Safety::Temporal,
            )?
        {
            return Ok(false);
        }
        let member = crate::bounds::checked_member(&v.provenance);
        if self.is_checked(Safety::Temporal, &member) {
            return Ok(true);
        }
        let mut f = Finding::unproven(Safety::Temporal, Reason::HandBuiltContainer, at, member);
        let mut d = Text::new();
        d.put(b"`");
        d.put(member.get());
        d.put(b"` is not `{:owned true}`, and nothing checks what it points to here");
        f.detail(d.get());
        let prov = v.provenance;
        self.member_fix(system, module, &mut f, &prov, b":owned true")?;
        self.note_checked(f);
        Ok(true)
    }

    pub fn cast(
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
        if ty.is_pointer() {
            if v.pointer || v.mask != 0 {
                let mut out = v;
                out.pointer = true;
                let from_bytes = out.element_size == 1
                    || crate::function::is_void(&out.element)
                    || out.byte_scaled;
                if from_bytes
                    && ty.element_size > 1
                    && out.extent == NONE
                    && out.length.known
                    && out.length.base != NONE
                    && out.length.minus == NONE
                    && let Some(d) = self.key_dim(out.length.base, true)
                {
                    out.extent = d as u8;
                    out.extent_offset = Length::constant(out.length.constant);
                    out.extent_epoch = self.epoch;
                }
                self.rescale(&mut out, &ty);
                return Ok(out);
            }
            if v.linear.is_constant() && v.linear.constant == 0 {
                return Ok(self.typed(&v, &ty));
            }
            let mut out = Value::none();
            out.pointer = true;
            out.origin = Reason::IntegerCast.code();
            out.length = Length::unknown(Reason::IntegerCast);
            out.element = ty.element;
            out.element_size = ty.element_size;
            out.provenance = v.provenance;
            if out.provenance.kind != FROM_CAST {
                out.provenance = Provenance::none();
                out.provenance.kind = crate::value::FROM_NOTHING;
            }
            return Ok(out);
        }
        if v.pointer {
            if ty.shape == Shape::Uintcap {
                let mut out = v;
                out.pointer = false;
                return Ok(out);
            }
            if ty.is_integer() {
                let mut prov = Provenance::none();
                prov.kind = FROM_CAST;
                prov.span = span(system, nodes, t)?;
                self.expose(state, &v, Reason::IntegerCast, false, &prov);
                let mut out = Value::none();
                out.provenance = prov;
                return Ok(out);
            }
        }
        let mut out = v;
        out.pointer = false;
        out.mask = if ty.shape == Shape::Uintcap {
            v.mask
        } else {
            0
        };
        out.must = if ty.shape == Shape::Uintcap {
            v.must
        } else {
            0
        };
        Ok(out)
    }

    fn check(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        v: &Value,
        node: u32,
        freeing: bool,
    ) -> Result<(), Error> {
        if state.dead || self.quiet > 0 {
            return Ok(());
        }
        let at = span(system, nodes, node)?;
        if v.mask == 0 {
            if !freeing && self.capability_alive(system, module, v, at)? {
                return Ok(());
            }
            if let Some(r) = Reason::from_code(v.origin)
                && (v.pointer || freeing)
            {
                let subject = self.subject(v);
                let mut f = Finding::unproven(Safety::Temporal, r, at, subject);
                let mut d = Text::new();
                d.put(b"`");
                d.put(subject.get());
                match r {
                    Reason::UnknownAllocator => {
                        d.put(b"` comes from a function that does not say who owns it")
                    }
                    Reason::IntegerCast => d.put(b"` is made from an integer"),
                    Reason::HandBuiltContainer => {
                        d.put(b"` is loaded from memory inference does not follow")
                    }
                    _ => d.put(b"` cannot be followed"),
                }
                f.detail(d.get());
                self.origin_fix(system, nodes, module, &mut f, r, &v.provenance, node)?;
                self.report(f)?;
            }
            return Ok(());
        }
        let mut all_freed = true;
        let mut s = 0;
        while s < self.site_count {
            if v.mask & (1 << s) != 0 && state.site[s] != FREED {
                all_freed = false;
            }
            s += 1;
        }
        s = 0;
        while s < self.site_count {
            if v.mask & (1 << s) == 0 {
                s += 1;
                continue;
            }
            let site = self.sites[s];
            let st = state.site[s];
            if st == FREED && all_freed {
                let wrong = if freeing {
                    Wrong::FreedTwice
                } else {
                    Wrong::UsedAfterFree
                };
                let mut f = Finding::violation(Safety::Temporal, wrong, at, site.name);
                let mut d = Text::new();
                d.put(b"`");
                d.put(site.name.get());
                d.put(if freeing {
                    b"` is freed twice"
                } else {
                    b"` is used after it is freed"
                });
                f.detail(d.get());
                self.remove_free(&mut f, &site);
                self.report(f)?;
            } else if st == MAYBE && v.mask == 1 << s && v.must == 1 << s {
                let wrong = if freeing {
                    Wrong::FreedTwice
                } else {
                    Wrong::UsedAfterFree
                };
                let mut f = Finding::violation(Safety::Temporal, wrong, at, site.name);
                let mut d = Text::new();
                d.put(b"`");
                d.put(site.name.get());
                d.put(if freeing {
                    b"` is freed again on paths where it was already freed"
                } else {
                    b"` is used on paths where it was already freed"
                });
                f.detail(d.get());
                self.remove_free(&mut f, &site);
                self.report(f)?;
            } else if st == FREED || st == MAYBE {
                let mut f =
                    Finding::unproven(Safety::Temporal, Reason::EscapingAlias, at, site.name);
                let mut d = Text::new();
                d.put(b"`");
                d.put(site.name.get());
                d.put(b"` may have been freed on some paths");
                f.detail(d.get());
                self.remove_free(&mut f, &site);
                self.report(f)?;
            } else if let Some(r) = state.exposure.has(s) {
                let moved = state.exposure.moved & (1 << s) != 0;
                let called = state.exposure.called & (1 << s) != 0;
                let always = r == Reason::IntegerCast || r == Reason::Assembly;
                if freeing || always || called && !moved {
                    let mut f = Finding::unproven(Safety::Temporal, r, at, site.name);
                    let mut d = Text::new();
                    d.put(b"`");
                    d.put(site.name.get());
                    match r {
                        Reason::UnknownFunction => {
                            d.put(b"` may be kept or freed by `");
                            d.put(site.exposed.a.get());
                            d.put(b"`, which has no contract");
                        }
                        Reason::IntegerCast => d.put(b"` was cast to an integer"),
                        Reason::HandBuiltContainer => {
                            d.put(b"` is stored in memory inference does not follow")
                        }
                        Reason::EscapingAlias => d.put(b"` has an alias that outlives this use"),
                        Reason::Assembly => d.put(b"` is an operand of inline assembly"),
                        _ => d.put(b"` cannot be followed"),
                    }
                    if freeing && r != Reason::IntegerCast && r != Reason::Assembly {
                        d.put(b", and is freed here");
                    }
                    f.detail(d.get());
                    self.exposure_fix(system, nodes, module, &mut f, r, &site, freeing, node)?;
                    self.report(f)?;
                }
            }
            s += 1;
        }
        Ok(())
    }

    pub fn contract_fix(
        &mut self,
        system: &mut System,
        _nodes: &mut Nodes,
        module: &mut Module,
        f: &mut Finding,
        callee: &Name,
        entry: &[u8],
    ) -> Result<(), Error> {
        let mut act = Text::new();
        act.put(b"{");
        act.put(entry);
        act.put(b"}");
        let found = module.contracts.find(system, callee)?;
        match found {
            Some((_, c)) if c.map.kind != NOWHERE => {
                f.fix(
                    action(b":add-contract", callee.get(), act.get()).get(),
                    add_entry(&c.map, entry),
                );
            }
            _ => {
                let mut form = Text::new();
                form.put(b"(extern ");
                form.put(callee.get());
                form.put(b" {:abi :c, ");
                form.put(entry);
                form.put(b"} ");
                match found {
                    Some((_, c)) if c.shape_length > 0 => form.put(&c.shape[..c.shape_length]),
                    _ => form.put(b"[] unit"),
                }
                form.put(b")\n");
                let mut at = self.start.start;
                at.column = 1;
                at.offset -= (self.start.start.column - 1) as u64;
                f.fix(
                    action(b":add-contract", callee.get(), act.get()).get(),
                    add_form(at, form.get()),
                );
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn contracted(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        name: &Name,
        args: &[Value; ARGS],
        arg_nodes: &[u32; ARGS],
        count: usize,
    ) -> Result<Value, Error> {
        let found = module.contracts.find(system, name)?;
        let contract = match found {
            Some((_, c)) if c.has_contract => Some(c),
            _ => None,
        };
        let mut result = Value::none();
        result.provenance.kind = FROM_CALL;
        result.provenance.a = name.short_or_empty();
        match contract {
            Some(c) => {
                self.apply(system, nodes, module, state, node, &c, args, count)?;
                result.pointer = c.result_pointer;
                match c.returns {
                    RETURNS_OWNED | RETURNS_STATIC => {
                        let length = substitute(&c.result_size, args, count);
                        let kind = if c.returns == RETURNS_OWNED {
                            Kind::Heap
                        } else {
                            Kind::Static
                        };
                        let mut length = match length {
                            Some(l) => l,
                            None => Length::unknown(Reason::UnknownAllocator),
                        };
                        let mut bytes = c.result_size.present && c.result_size.bytes;
                        let mut one = None;
                        if bytes && (c.result_size.param as usize) < count {
                            one = self.one_of(
                                system,
                                nodes,
                                module,
                                arg_nodes[c.result_size.param as usize],
                            )?;
                        }
                        if one.is_some() {
                            length = Length::constant(1);
                            bytes = false;
                        }
                        let mut v = self.allocate(
                            system,
                            nodes,
                            state,
                            node,
                            kind,
                            length,
                            &ShortName::new(),
                            if bytes { 1 } else { 0 },
                            None,
                            false,
                        )?;
                        if bytes {
                            if let Some(n) = ShortName::from(b"u8") {
                                v.element = n;
                            }
                        } else if let Some((element, size)) = one {
                            v.element = element;
                            v.element_size = size;
                        } else {
                            v.element = ShortName::new();
                            v.element_size = 0;
                        }
                        v.provenance = result.provenance;
                        result = v;
                    }
                    RETURNS_PARAM if (c.returns_param as usize) < count => {
                        let a = args[c.returns_param as usize];
                        result.pointer = true;
                        result.mask = a.mask;
                        result.must = a.must;
                        result.origin = a.origin;
                        result.length = if c.result_one {
                            Length::constant(1)
                        } else {
                            Length::unknown(Reason::MissingBound)
                        };
                        if c.result_one {
                            result.behind = Length::constant(0);
                        }
                    }
                    RETURNS_FIELD => {
                        let why = Reason::HandBuiltContainer;
                        result.pointer = true;
                        result.origin = why.code();
                        result.provenance.kind = FROM_FIELD;
                        result.provenance.a = c.returns_owner.short_or_empty();
                        result.provenance.b = c.returns_field.short_or_empty();
                        if c.result_one {
                            result.length = Length::constant(1);
                            result.behind = Length::constant(0);
                        } else {
                            result.length = Length::unknown(why);
                        }
                    }
                    _ => {
                        if c.result_pointer {
                            result.origin = Reason::UnknownAllocator.code();
                            result.length = Length::unknown(Reason::UnknownAllocator);
                        }
                    }
                }
            }
            None => {
                if found.is_none() {
                    self.undeclared(system, nodes, module, node, name, arg_nodes, count)?;
                }
                let mut i = 0;
                while i < count {
                    let a = args[i];
                    if a.reaches() || a.origin != 0 {
                        self.use_value(system, nodes, module, state, &a, node)?;
                        let mut prov = Provenance::none();
                        prov.kind = FROM_CALL;
                        prov.a = name.short_or_empty();
                        prov.param = i as u8;
                        self.expose(state, &a, Reason::UnknownFunction, false, &prov);
                        if self.quiet == 0 && !state.dead {
                            let at = span(system, nodes, arg_nodes[i])?;
                            let mut f = Finding::unproven(
                                Safety::Spatial,
                                Reason::UnknownFunction,
                                at,
                                *name,
                            );
                            let mut d = Text::new();
                            d.put(b"how much of `");
                            d.put(self.subject(&a).get());
                            d.put(b"` `");
                            d.put(name.get());
                            d.put(b"` reads or writes is not known");
                            f.detail(d.get());
                            self.contract_fix(
                                system,
                                nodes,
                                module,
                                &mut f,
                                name,
                                b":retains :none",
                            )?;
                            self.report(f)?;
                        }
                    }
                    i += 1;
                }
                result.origin = Reason::UnknownAllocator.code();
                result.length = Length::unknown(Reason::UnknownAllocator);
            }
        }
        if let Some((_, c)) = found
            && c.noreturn
        {
            state.dead = true;
        }
        Ok(result)
    }

    pub fn expose(
        &mut self,
        state: &mut State,
        v: &Value,
        reason: Reason,
        moved: bool,
        prov: &Provenance,
    ) {
        let mut s = 0;
        while s < self.site_count {
            if v.mask & (1 << s) != 0 {
                if state.exposure.reason[s] == 0
                    && self.sites[s].exposed.kind == crate::value::FROM_NOTHING
                {
                    self.sites[s].exposed = *prov;
                }
                state.exposure.add(s, reason);
                if moved {
                    state.exposure.moved |= 1 << s;
                }
            }
            s += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn exposure_fix(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        f: &mut Finding,
        r: Reason,
        site: &Site,
        freeing: bool,
        node: u32,
    ) -> Result<(), Error> {
        let prov = site.exposed;
        match r {
            Reason::UnknownFunction if prov.kind == FROM_CALL => {
                if freeing {
                    return self.contract_fix(
                        system,
                        nodes,
                        module,
                        f,
                        &prov.a.name(),
                        b":retains :none",
                    );
                }
                let mut entry = Text::new();
                entry.put(b":retains [");
                if let Some((_, c)) = module.contracts.find(system, &prov.a.name())?
                    && (prov.param as usize) < c.count
                {
                    entry.put(c.params[prov.param as usize].get());
                } else {
                    entry.put(b"p");
                }
                entry.put(b"]");
                self.contract_fix(system, nodes, module, f, &prov.a.name(), entry.get())
            }
            Reason::IntegerCast if prov.kind == FROM_CAST => {
                f.fix(
                    action(b":use-uintcap", site.name.get(), b"").get(),
                    replace(prov.span, b"uintcap"),
                );
                Ok(())
            }
            Reason::Assembly if prov.kind == FROM_ASM => {
                self.asm_fix(f, &prov.insert, b":retains :none");
                Ok(())
            }
            Reason::HandBuiltContainer | Reason::EscapingAlias if freeing => {
                self.remove_free(f, site);
                Ok(())
            }
            Reason::HandBuiltContainer | Reason::EscapingAlias
                if (prov.kind == FROM_FIELD || prov.kind == FROM_GLOBAL)
                    && self.member_fix(system, module, f, &prov, b":owned true")? =>
            {
                Ok(())
            }
            _ => self.unsafe_fix(system, nodes, f, node),
        }
    }

    pub fn free_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        v: &Value,
        node: u32,
    ) -> Result<(), Error> {
        self.check(system, nodes, module, state, v, node, true)?;
        let where_ = span(system, nodes, node)?;
        let mut count = 0;
        let mut s = 0;
        while s < self.site_count {
            if v.mask & (1 << s) != 0 {
                count += 1;
            }
            s += 1;
        }
        s = 0;
        while s < self.site_count {
            if v.mask & (1 << s) != 0 {
                state.site[s] = if count == 1 { FREED } else { MAYBE };
                if self.quiet == 0 || self.sites[s].last_free.is_none() {
                    self.sites[s].last_free = Some(where_);
                }
                if self.sites[s].kind == Kind::Stack && self.quiet == 0 {
                    let mut f = Finding::violation(
                        Safety::Temporal,
                        Wrong::FreedLocal,
                        where_,
                        self.sites[s].name,
                    );
                    let mut d = Text::new();
                    d.put(b"`");
                    d.put(self.sites[s].name.get());
                    d.put(b"` is a local, not an allocation");
                    f.detail(d.get());
                    let fix = replace(where_, b"unit");
                    f.fix(
                        action(b":remove-free", self.sites[s].name.get(), b"").get(),
                        fix,
                    );
                    self.report(f)?;
                }
            }
            s += 1;
        }
        Ok(())
    }

    pub fn give_back(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        v: &Value,
        node: u32,
    ) -> Result<(), Error> {
        if node != NO_NODE {
            self.use_value(system, nodes, module, state, v, node)?;
        }
        let mut s = 0;
        while s < self.site_count {
            if v.mask & (1 << s) != 0
                && self.sites[s].kind == Kind::Stack
                && self.quiet == 0
                && node != NO_NODE
            {
                let at = span(system, nodes, node)?;
                let mut f = Finding::unproven(
                    Safety::Temporal,
                    Reason::EscapingAlias,
                    at,
                    self.sites[s].name,
                );
                let mut d = Text::new();
                d.put(b"the address of local `");
                d.put(self.sites[s].name.get());
                d.put(b"` is returned");
                f.detail(d.get());
                self.unsafe_fix(system, nodes, &mut f, node)?;
                self.report(f)?;
            }
            s += 1;
        }
        let member = v.mask == 0
            && v.provenance.kind == FROM_FIELD
            && Reason::from_code(v.origin) == Some(Reason::HandBuiltContainer);
        if self.returns_any {
            self.returns_member = self.returns_member
                && member
                && v.provenance.a == self.returned.provenance.a
                && v.provenance.b == self.returned.provenance.b;
            self.returned = self.returned.join(v);
        } else {
            self.returned = *v;
            self.returns_any = true;
            self.returns_member = member;
        }
        Ok(())
    }

    fn length_size(&self, l: &Length) -> Size {
        let mut size = Size::none();
        if l.is_constant() {
            size.present = true;
            size.constant = l.constant;
        } else if l.known && l.minus == NONE && l.constant == 0 && l.base != NONE {
            let k = self.keys[l.base as usize];
            let mut v = 0;
            while v < self.var_count {
                if k.vars == 1u128 << v && self.vars[v].param != NONE && k.text == self.vars[v].name
                {
                    size.present = true;
                    size.param = self.vars[v].param;
                }
                v += 1;
            }
        }
        size
    }

    pub fn mark_access(&mut self, v: &Value, read: bool, write: bool) {
        let mut s = 0;
        while s < self.site_count {
            if v.mask & (1 << s) != 0 {
                if read {
                    self.sites[s].read = true;
                }
                if write {
                    self.sites[s].written = true;
                }
            }
            s += 1;
        }
    }

    pub fn member_fix(
        &mut self,
        system: &mut System,
        module: &mut Module,
        f: &mut Finding,
        prov: &Provenance,
        entry: &[u8],
    ) -> Result<bool, Error> {
        let (owner, name) = if prov.kind == FROM_FIELD {
            (prov.a.name(), prov.b.name())
        } else {
            (Name::new(), prov.a.name())
        };
        let mut what = Text::new();
        if !owner.is_empty() {
            what.put(owner.get());
            what.put(b".");
        }
        what.put(name.get());
        let mut act = Text::new();
        act.put(b"{");
        act.put(entry);
        act.put(b"}");
        match module.member(system, &owner, &name)? {
            Some(m) if m.insert.kind != NOWHERE => {
                f.fix(
                    action(b":add-attribute", what.get(), act.get()).get(),
                    add_entry(&m.insert, entry),
                );
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn one_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        arg: u32,
    ) -> Result<Option<(ShortName, u64)>, Error> {
        let mut at = arg;
        while let Some(h) = head(system, nodes, at)?
            && (h.is(b"the") || h.is(b"cast"))
        {
            at = child(system, nodes, at, 2)?;
        }
        match head(system, nodes, at)? {
            Some(h) if h.is(b"sizeof") => {}
            _ => return Ok(None),
        }
        let t = child(system, nodes, at, 1)?;
        let ty = module.types.describe(system, nodes, t)?;
        if ty.shape == Shape::Record {
            return Ok(Some((ty.element, ty.size)));
        }
        let mut text = Text::new();
        crate::source::canonical(system, nodes, t, &mut text)?;
        Ok(match ShortName::from(text.get()) {
            Some(n) if !text.full => Some((n, ty.size)),
            _ => None,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn operands(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        node: u32,
        c: &mut Contract,
        args: &mut [Value; ARGS],
        arg_nodes: &mut [u32; ARGS],
        count: &mut usize,
    ) -> Result<(), Error> {
        let n = get(system, nodes, node)?;
        if let Some(s) = symbol(system, nodes, node)? {
            if let Some(v) = self.find_var(&s) {
                let value = self.expr(system, nodes, module, state, node)?;
                if (value.reaches() || value.origin != 0) && *count < ARGS && *count < PARAMS {
                    c.params[*count] = self.vars[v].name;
                    c.pointers |= 1 << *count;
                    c.count = *count + 1;
                    args[*count] = value;
                    arg_nodes[*count] = node;
                    *count += 1;
                }
            }
            return Ok(());
        }
        let mut at = n.first;
        while at != NO_NODE {
            self.operands(system, nodes, module, state, at, c, args, arg_nodes, count)?;
            at = next(system, nodes, at)?;
        }
        Ok(())
    }

    fn origin_fix(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        f: &mut Finding,
        r: Reason,
        prov: &Provenance,
        node: u32,
    ) -> Result<(), Error> {
        match (r, prov.kind) {
            (Reason::UnknownAllocator, FROM_CALL) => {
                self.contract_fix(system, nodes, module, f, &prov.a.name(), b":returns :owned")
            }
            (Reason::IntegerCast, FROM_CAST) => {
                f.fix(
                    action(b":use-uintcap", f.subject.get(), b"").get(),
                    replace(prov.span, b"uintcap"),
                );
                Ok(())
            }
            (Reason::HandBuiltContainer, FROM_FIELD)
            | (Reason::HandBuiltContainer, FROM_GLOBAL) => {
                if self.member_fix(system, module, f, prov, b":owned true")? {
                    return Ok(());
                }
                self.unsafe_fix(system, nodes, f, node)
            }
            _ => self.unsafe_fix(system, nodes, f, node),
        }
    }

    fn param_size(&self, p: usize) -> Size {
        let mut v = 0;
        while v < self.var_count {
            if self.vars[v].param as usize == p && self.vars[v].counted {
                let mut size = Size::none();
                size.present = true;
                if self.vars[v].counted_param != NONE {
                    size.param = self.vars[v].counted_param;
                } else {
                    size.constant = self.vars[v].counted_constant;
                }
                return size;
            }
            v += 1;
        }
        let mut size = Size::none();
        size.present = true;
        size.constant = 1;
        size
    }

    fn remove_free(&self, f: &mut Finding, site: &Site) {
        match site.last_free {
            Some(at) => f.fix(
                action(b":remove-free", site.name.get(), b"").get(),
                replace(at, b"unit"),
            ),
            None => {
                f.fix(
                    action(b":remove-free", site.name.get(), b"").get(),
                    replace(site.span, b"unit"),
                );
            }
        }
    }

    pub fn signature(&self, c: &mut Contract) {
        c.clear_keys();
        if self.finding_count > 0 || self.saw_unsafe {
            return;
        }
        c.has_contract = true;
        c.retains_said = true;
        let exit = self.exit;
        let mut s = 0;
        while s < self.site_count {
            let site = self.sites[s];
            if site.kind == Kind::Param && (site.param as usize) < PARAMS {
                let p = site.param as usize;
                if !exit.dead && exit.site[s] == FREED {
                    c.frees |= 1 << p;
                }
                if !exit.dead && exit.exposure.moved & (1 << s) != 0 {
                    c.retains |= 1 << p;
                }
                if site.read || site.written {
                    let size = self.param_size(p);
                    if site.read {
                        c.reads[p] = size;
                    }
                    if site.written {
                        c.writes[p] = size;
                        if self.fills & (1 << p) != 0 {
                            c.fills |= 1 << p;
                        }
                    }
                }
            }
            s += 1;
        }
        c.verdict = Verdict::Proven;
        let mut b = 0;
        while b < self.checked_count {
            let v = Verdict::checked(self.checks.of(self.checked[b].safety));
            c.verdict = c.verdict.worst(v);
            b += 1;
        }
        if self.returns_any && self.returns_member && c.result_pointer {
            c.returns = RETURNS_FIELD;
            c.returns_owner = self.returned.provenance.a.name();
            c.returns_field = self.returned.provenance.b.name();
        }
        if self.returns_any && self.returned.mask != 0 {
            let mut heap = true;
            let mut param = NONE;
            s = 0;
            while s < self.site_count {
                if self.returned.mask & (1 << s) != 0 {
                    match self.sites[s].kind {
                        Kind::Heap => {}
                        Kind::Param => {
                            heap = false;
                            param = self.sites[s].param;
                        }
                        Kind::Borrowed if c.result_one => {
                            heap = false;
                            param = self.sites[s].param;
                        }
                        _ => heap = false,
                    }
                }
                s += 1;
            }
            if heap {
                c.returns = RETURNS_OWNED;
                c.result_size = self.length_size(&self.returned.length);
            } else if param != NONE && self.returned.mask.count_ones() == 1 {
                c.returns = RETURNS_PARAM;
                c.returns_param = param;
            }
        }
    }

    fn size_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        arg: u32,
        v: &Value,
    ) -> Result<(Length, ShortName, u64, Option<Span>, bool), Error> {
        let byte = match ShortName::from(b"u8") {
            Some(n) => n,
            None => ShortName::new(),
        };
        if let Some(h) = head(system, nodes, arg)?
            && h.get().starts_with(b"mul.")
        {
            let a = child(system, nodes, arg, 1)?;
            let b = child(system, nodes, arg, 2)?;
            let (count, size) = match head(system, nodes, b)? {
                Some(hb) if hb.is(b"sizeof") => (a, b),
                _ => match head(system, nodes, a)? {
                    Some(ha) if ha.is(b"sizeof") => (b, a),
                    _ => (NO_NODE, NO_NODE),
                },
            };
            if size != NO_NODE {
                let t = child(system, nodes, size, 1)?;
                let ty = module.types.describe(system, nodes, t)?;
                let mut text = Text::new();
                crate::source::canonical(system, nodes, t, &mut text)?;
                let element = if ty.shape == Shape::Record {
                    ty.element
                } else {
                    match ShortName::from(text.get()) {
                        Some(n) => n,
                        None => ShortName::new(),
                    }
                };
                let c = self.linear(system, nodes, module, count)?;
                return Ok((c, element, ty.size, literal(system, nodes, count)?, false));
            }
        }
        if let Some((element, size)) = self.one_of(system, nodes, module, arg)? {
            return Ok((Length::constant(1), element, size, None, false));
        }
        Ok((v.linear, byte, 1, literal(system, nodes, arg)?, true))
    }

    pub fn statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
    ) -> Result<u32, Error> {
        let mut at = node;
        loop {
            let n = get(system, nodes, at)?;
            if n.parent == NO_NODE || n.parent == 0 {
                return Ok(at);
            }
            let parent = n.parent;
            let ordinal = ordinal(system, nodes, parent, at)?;
            if let Some(h) = head(system, nodes, parent)? {
                let w = h.get();
                let first = if cap_common::text::words::one_of(
                    w,
                    &[b"begin", b"loop", b"tagbody", b"default", b"unsafe"],
                ) {
                    1
                } else if cap_common::text::words::one_of(w, &[b"let", b"while", b"if", b"case"]) {
                    2
                } else {
                    u32::MAX
                };
                if ordinal >= first && !is_map(system, nodes, at)? {
                    return Ok(at);
                }
            }
            at = parent;
        }
    }

    pub fn subject(&self, v: &Value) -> Name {
        if v.var != NONE {
            return self.vars[v.var as usize].name;
        }
        if v.mask != 0 {
            return self.mask_name(v.mask);
        }
        if !v.provenance.a.is_empty() {
            return v.provenance.a.name();
        }
        match Name::from(b"pointer") {
            Some(n) => n,
            None => Name::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn undeclared(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        node: u32,
        name: &Name,
        arg_nodes: &[u32; ARGS],
        count: usize,
    ) -> Result<(), Error> {
        let mut shape = Text::new();
        shape.put(b"[");
        let mut i = 0;
        while i < count {
            let a = arg_nodes[i];
            let mut written = Name::new();
            let mut param = Name::new();
            if let Some(s) = symbol(system, nodes, a)?
                && let Some(v) = self.find_var(&s)
            {
                written = self.vars[v].type_text;
                param = s;
            } else if let Some(h) = head(system, nodes, a)?
                && h.is(b"the")
            {
                let t = child(system, nodes, a, 1)?;
                written = crate::function::type_text(system, nodes, t)?;
            }
            if written.is_empty() {
                return Ok(());
            }
            if i > 0 {
                shape.put(b", ");
            }
            if param.is_empty() {
                shape.put(b"a");
                shape.number(i as i64);
            } else {
                shape.put(param.get());
            }
            shape.put(b" ");
            shape.put(written.get());
            i += 1;
        }
        shape.put(b"] ");
        let parent = get(system, nodes, node)?.parent;
        let mut result = Name::new();
        if parent != NO_NODE
            && let Some(h) = head(system, nodes, parent)?
            && h.is(b"the")
        {
            let t = child(system, nodes, parent, 1)?;
            result = crate::function::type_text(system, nodes, t)?;
            if result.is_empty() {
                return Ok(());
            }
        }
        shape.put(if result.is_empty() {
            b"unit"
        } else {
            result.get()
        });
        if shape.full || shape.length > crate::contract::SHAPE {
            return Ok(());
        }
        let mut c = Contract::new(*name);
        c.shape[..shape.length].copy_from_slice(shape.get());
        c.shape_length = shape.length;
        module.contracts.add(system, &c)?;
        Ok(())
    }

    pub fn unsafe_fix(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        f: &mut Finding,
        node: u32,
    ) -> Result<(), Error> {
        let statement = self.statement(system, nodes, node)?;
        let s = span(system, nodes, statement)?;
        let e = end(system, nodes, statement)?;
        let mut before = Text::new();
        before.put(b"(unsafe {:safety \"");
        if let Some(r) = f.reason {
            before.put(r.name());
        }
        before.put(b": say why this is correct\"} ");
        f.fix(
            action(b":mark-unsafe", f.subject.get(), b"").get(),
            wrap(s, e, before.get(), b")"),
        );
        Ok(())
    }

    pub fn use_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        module: &mut Module,
        state: &mut State,
        v: &Value,
        node: u32,
    ) -> Result<(), Error> {
        self.check(system, nodes, module, state, v, node, false)
    }
}

pub fn action(name: &[u8], subject: &[u8], extra: &[u8]) -> Text {
    let mut t = Text::new();
    t.put(b"[");
    t.put(name);
    t.put(b" ");
    t.string(subject);
    if !extra.is_empty() {
        t.put(b" ");
        t.put(extra);
    }
    t.put(b"]");
    t
}

fn builtin(name: &[u8]) -> &[u8] {
    let bare = if name.starts_with(b"c/") {
        &name[2..]
    } else if name.starts_with(b"cxx/") {
        &name[4..]
    } else {
        name
    };
    if cap_common::text::words::one_of(
        bare,
        &[
            b"malloc",
            b"calloc",
            b"realloc",
            b"free",
            b"fopen",
            b"fclose",
            b"popen",
            b"pclose",
            b"fdopen",
            b"tmpfile",
            b"_Znwj",
            b"_Znwm",
            b"_Znaj",
            b"_Znam",
            b"_ZdlPv",
            b"_ZdaPv",
            b"_ZdlPvj",
            b"_ZdlPvm",
            b"_ZdaPvj",
            b"_ZdaPvm",
            b"operator-new",
            b"operator-new-array",
            b"operator-delete",
            b"operator-delete-array",
        ],
    ) {
        return bare;
    }
    if cap_common::text::words::one_of(
        name,
        &[b"cap-alloc", b"cap-free", b"copy-bytes", b"copy-caps"],
    ) {
        return name;
    }
    b""
}

fn literal(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<Option<Span>, Error> {
    if node == NO_NODE {
        return Ok(None);
    }
    let n = get(system, nodes, node)?;
    if n.kind == cap_common::lisp::kind::Kind::Integer && n.length > 0 {
        return Ok(Some(Span::new(0, n.start, n.length)));
    }
    if let Some(h) = head(system, nodes, node)?
        && h.is(b"the")
    {
        let e = child(system, nodes, node, 2)?;
        if integer(system, nodes, e)?.is_some() {
            return literal(system, nodes, e);
        }
    }
    Ok(None)
}

fn ordinal(system: &mut System, nodes: &mut Nodes, parent: u32, at: u32) -> Result<u32, Error> {
    let mut c = get(system, nodes, parent)?.first;
    let mut i = 0;
    while c != NO_NODE {
        if c == at {
            return Ok(i);
        }
        c = get(system, nodes, c)?.next;
        i += 1;
    }
    Ok(u32::MAX)
}

fn substitute(size: &Size, args: &[Value; ARGS], count: usize) -> Option<Length> {
    if !size.present {
        return None;
    }
    if size.param == NONE {
        return Some(Length::constant(size.constant));
    }
    let p = size.param as usize;
    if p < count && args[p].linear.known {
        return Some(args[p].linear);
    }
    Some(Length::unknown(Reason::MissingBound))
}
