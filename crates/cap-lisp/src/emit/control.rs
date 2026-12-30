// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::float::{Choice, Counts, Flat};
use crate::emit::realisation::Realisation;
use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{INTEGER as LITERAL, Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{BOOL, NEVER, UNIT, text};

use super::{
    CAP_BASE, INLINE_DEPTH, LOOPS, Lower, TAGS, Value, arg_text, linker, matches_imported, rd,
};

impl Lower {
    pub(super) fn call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let mut prov_buf = [0u8; NAME_BYTES];
        let mut prov_len = h.len();
        prov_buf[..prov_len].copy_from_slice(h);
        if let Some((impl_buf, impl_len)) = self.check.provider_for_name(system, h)? {
            prov_buf[..impl_len].copy_from_slice(&impl_buf[..impl_len]);
            prov_len = impl_len;
        }
        let h = &prov_buf[..prov_len];
        let saved_sret = self.sret_slot.take();
        let mut fn_slot = Key::new();
        let mut fn_value = match self.scope.find_value(h) {
            Some((t, _)) if self.info(system, t)?.shape == Shape::Fn => Some(t),
            _ => match self.scope.find(h, &mut fn_slot) {
                Some(t) if self.info(system, t)?.shape == Shape::Fn => Some(t),
                _ => None,
            },
        };
        if fn_value.is_none()
            && nodes.get(system, node.first)?.kind == Kind::Symbol
            && let Ok(Some(v)) = self.check.declarations.value(system, h)
            && !v.function
            && self.info(system, v.ty)?.shape == Shape::Fn
        {
            fn_value = Some(v.ty);
        }
        if fn_value.is_none() && nodes.get(system, node.first)?.kind == Kind::List {
            let t = self.type_of(system, nodes, node.first, UNKNOWN, report)?;
            if t != UNKNOWN && self.info(system, t)?.shape == Shape::Fn {
                fn_value = Some(t);
            } else if let Some(ft) = self.resolve_fn_expr(system, nodes, node.first, 0)? {
                fn_value = Some(ft);
            }
        }
        let valid_tag_slot = if fn_value.is_none()
            && self.check.realisation == Realisation::Cheriot
            && Self::is_pure_cap_is_valid(h)
        {
            let a0 = nodes.get(system, node.first)?.next;
            if a0 != NO_NODE && nodes.get(system, a0)?.next == NO_NODE {
                self.cap_is_valid_target_slot(system, nodes, a0)?
            } else {
                None
            }
        } else {
            None
        };
        if let Some(si) = valid_tag_slot
            && let Some(cached) = self.valid_tag_lookup(si)
        {
            return Ok(Value::Reg(cached));
        }
        let mut cold_cond_guard = false;
        if fn_value.is_none()
            && let Some((root, flags)) = self.inline_root(system, h)?
        {
            if flags == 64 {
                let mut cond_val = Value::Unit;
                let mut arg = nodes.get(system, node.first)?.next;
                let mut ai = 0usize;
                while arg != NO_NODE {
                    if ai == 1 {
                        cond_val = self.expression(system, nodes, out, arg, BOOL, report)?;
                    } else if !self.is_side_effect_free(system, nodes, arg, 0)? {
                        let v = self.expression(system, nodes, out, arg, UNKNOWN, report)?;
                        self.discard(system, nodes, out, arg, v, report)?;
                    }
                    arg = nodes.get(system, arg)?.next;
                    ai += 1;
                }
                if let Value::Reg(cond_reg) = cond_val {
                    let skip = self.label();
                    let mut ck = Key::new();
                    rd(cond_reg, &mut ck);
                    let mut lk = Key::new();
                    self.label_text(skip, &mut lk);
                    self.line(system, out, &[b"bne", ck.get(), b"zero", lk.get()])?;
                    self.line(system, out, &[b"li", b"t1", b"0"])?;
                    self.trap_jump(system, out, Trap::T09)?;
                    self.put_label(system, out, skip)?;
                }
                return Ok(Value::Unit);
            } else if flags == 32 {
                cold_cond_guard = true;
            } else if flags != 4 {
                if flags & 2 != 0 {
                    let mut arg = nodes.get(system, node.first)?.next;
                    while arg != NO_NODE {
                        if !self.is_side_effect_free(system, nodes, arg, 0)? {
                            let v = self.expression(system, nodes, out, arg, UNKNOWN, report)?;
                            self.discard(system, nodes, out, arg, v, report)?;
                        }
                        arg = nodes.get(system, arg)?.next;
                    }
                    return Ok(Value::Unit);
                }
                let explicit = flags & 1 != 0;
                let own = self.inline_depth == 0 && &self.name[..self.name_length] == h;
                let mut in_stack = false;
                if root != NO_NODE {
                    let sd = if (self.inline_depth as usize) < self.inline_stack.len() {
                        self.inline_depth as usize
                    } else {
                        self.inline_stack.len()
                    };
                    let mut si = 0usize;
                    while si < sd {
                        if self.inline_stack[si] == root {
                            in_stack = true;
                            break;
                        }
                        si += 1;
                    }
                }
                let max_depth = if explicit {
                    INLINE_DEPTH
                } else {
                    INLINE_DEPTH + 4
                };
                let why = if own {
                    3
                } else if root == NO_NODE {
                    1
                } else if in_stack || self.inline_depth >= max_depth {
                    2
                } else {
                    0
                };
                if why == 0
                    && (flags & 128 == 0 || (self.inline_depth > 0 && self.current_always_inline))
                    && (flags & 16 == 0
                        || if self.inline_depth > 0 {
                            self.pre_inline_callees_ready_in(system, nodes, root, 0)?
                        } else {
                            self.pre_inline_callees_ready(system, root)?
                        })
                {
                    if node.children == 1 {
                        let cval = if self.inline_depth > 0 {
                            self.inline_const_nullary_in(system, nodes, root, 0)?
                        } else {
                            self.inline_const_nullary(system, root)?
                        };
                        if let Some(val) = cval {
                            let r = self.li(system, out, val)?;
                            return Ok(Value::Reg(r));
                        }
                    }
                    self.sret_slot = saved_sret;
                    let res = self.inline_call(system, nodes, out, index, node, root, report)?;
                    if let Some(si) = valid_tag_slot
                        && let Value::Reg(r) = res
                    {
                        self.valid_tag_record(si, r);
                    }
                    return Ok(res);
                }
                if explicit {
                    if self.inline_depth == 0 {
                        return self.inline_error(system, nodes, report, index, why, h);
                    }
                    if self.inline_failed.0 == 0 {
                        let w = self.check.spell(system, h)?;
                        self.inline_failed = (why, w);
                    }
                    return Ok(Value::Unit);
                }
            }
        }
        let mut callee = Key::new();
        if fn_value.is_none() {
            self.note_out_of_line(system, h)?;
        }
        let value = if let Some(ft) = fn_value {
            let info = self.info(system, ft)?;
            match self.expression(system, nodes, out, node.first, ft, report)? {
                Value::Reg(r) => rd(r, &mut callee),
                _ => {
                    self.unsupported(system, nodes, report, index, b"this function value")?;
                    return Ok(Value::Unit);
                }
            }
            crate::analyze::declarations::Value {
                ty: info.element,
                params: info.fields,
                first: info.first,
                function: true,
                variadic: info.variadic,
                external: false,
            }
        } else {
            match self.check.declarations.value(system, h) {
                Ok(Some(v)) if v.function => v,
                Ok(_) => {
                    let imported = matches_imported(
                        self.check
                            .declarations
                            .find(system, h)
                            .map_err(Error::Window)?,
                    );
                    let what: &[u8] = if imported {
                        b"a call of an imported function whose module's interface was not given (--interface)"
                    } else {
                        b"a call of something that is not a declared function"
                    };
                    self.unsupported(system, nodes, report, index, what)?;
                    return Ok(Value::Unit);
                }
                Err(e) => return Err(Error::Window(e)),
            }
        };
        let mut name = [0u8; NAME_BYTES];
        name[..h.len()].copy_from_slice(h);
        let hn = h.len();
        let head = nodes.get(system, node.first)?;
        let result = value.ty;
        let mut result_passing = if result == UNIT || result == NEVER {
            b"none" as &[u8]
        } else {
            self.passing(system, result)?
        };
        let result_choice = if result == UNIT || result == NEVER {
            Choice::Normal
        } else {
            self.choose(system, result, &mut Counts::new())?
        };
        if let Choice::Flat(_) = result_choice {
            result_passing = b"flat";
        }
        if result_passing == b"caps" || result_passing == b"unsized" {
            self.refuse_memory(system, nodes, report, index, result)?;
            return Ok(Value::Unit);
        }
        let mut counts = Counts::new();
        let mut float_sizes = [0u64; 65];
        let mut flats: [Option<(Flat, [Value; 2])>; 65] = [None; 65];
        let mut values = [Value::Unit; 65];
        let mut aligns = [0u64; 65];
        let mut evens = [false; 65];
        let mut stack_va = [false; 65];
        let mut count = 0;
        let mut result_address = 0;
        let mut used_sret = false;
        if result_passing == b"ref" {
            if let Some((si, sty)) = saved_sret
                && sty == result
            {
                let mut sk = Key::new();
                self.scope.slot_name(si, &mut sk);
                result_address = self.slot_address(system, out, sk.get())?;
                used_sret = true;
            } else {
                let info = self.info(system, result)?;
                result_address = self.temporary_bounded(system, out, info.size, info.align)?;
            }
            values[0] = Value::Reg(result_address);
            count = 1;
            counts.ints = 1;
        }
        let mut cold_skip: Option<u32> = None;
        let mut cold_scope = false;
        let mut at = head.next;
        let mut i = 0u64;
        while at != NO_NODE && count < 65 {
            let want = if i >= value.params as u64 {
                UNKNOWN
            } else if fn_value.is_some() {
                self.check.types.part(system, value.first + i)?.ty
            } else {
                self.check.types.field(system, value.first + i)?.ty
            };
            let choice = if want == UNKNOWN {
                Choice::Normal
            } else {
                self.choose(system, want, &mut counts)?
            };
            let memory = want != UNKNOWN && self.class(system, want)? == b"memory";
            if memory && self.refuse_memory(system, nodes, report, at, want)? {
                return Ok(Value::Unit);
            }
            let errors = report.errors;
            let v = self.expression(system, nodes, out, at, want, report)?;
            if v == Value::Never {
                return Ok(Value::Never);
            }
            if v == Value::Unit && report.errors == errors {
                let unit = want != UNKNOWN && self.info(system, want)?.size == 0;
                if !unit {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        at,
                        b"an argument that lowers to no value",
                    )?;
                    return Ok(Value::Unit);
                }
            }
            match choice {
                Choice::Float => float_sizes[count] = self.info(system, want)?.size,
                Choice::Flat(flat) => {
                    if let Value::Addr(src) = v {
                        let fields = self.flat_values(system, out, &flat, src)?;
                        flats[count] = Some((flat, fields));
                    }
                    if self.check.realisation.hardware()
                        && self.check.types.purecap
                        && value.variadic
                        && i >= value.params as u64
                    {
                        stack_va[count] = true;
                    }
                    values[count] = v;
                    count += 1;
                    i += 1;
                    at = nodes.get(system, at)?.next;
                    continue;
                }
                Choice::Normal => {}
            }
            let v = if memory {
                let mut fresh_temp = false;
                let mut arg_inner = at;
                let an0 = nodes.get(system, arg_inner)?;
                if an0.kind == Kind::List && an0.children == 3 {
                    let ah0 = nodes.get(system, an0.first)?;
                    if nodes.is(system, &ah0, b"the")? {
                        arg_inner = an0.last;
                    }
                }
                let an = nodes.get(system, arg_inner)?;
                if an.kind == Kind::List && an.first != NO_NODE {
                    let ah = nodes.get(system, an.first)?;
                    let mut at_head = [0u8; NAME_BYTES];
                    let al = text(system, nodes, &ah, &mut at_head)?;
                    let h = &at_head[..al];
                    if h == b"make" || h == b"move" {
                        fresh_temp = true;
                    } else if let Some(dv) = self
                        .check
                        .declarations
                        .value(system, h)
                        .map_err(Error::Window)?
                        && dv.function
                    {
                        fresh_temp = true;
                    }
                }
                self.pass(system, out, v, want, fresh_temp)?
            } else if let Value::Addr(a) = v
                && want != UNKNOWN
                && self.info(system, want)?.shape == Shape::Lease
            {
                Value::Reg(a)
            } else {
                v
            };
            if let Value::Pair(..) = v {
                let t = if want == UNKNOWN {
                    self.type_of(system, nodes, at, UNKNOWN, report)?
                } else {
                    want
                };
                let align = if t == UNKNOWN {
                    0
                } else {
                    self.info(system, t)?.align
                };
                if align > self.xlen {
                    aligns[count] = align;
                    evens[count] = i >= value.params as u64;
                }
            }
            if self.check.realisation.hardware()
                && self.check.types.purecap
                && value.variadic
                && i >= value.params as u64
            {
                stack_va[count] = true;
            }
            values[count] = v;
            count += 1;
            if cold_cond_guard
                && result == UNIT
                && count == 2
                && cold_skip.is_none()
                && let Value::Reg(cond_reg) = values[1]
            {
                let mut rem = nodes.get(system, at)?.next;
                let mut all_pure = rem != NO_NODE;
                while rem != NO_NODE {
                    if !self.is_side_effect_free(system, nodes, rem, 0)? {
                        all_pure = false;
                        break;
                    }
                    rem = nodes.get(system, rem)?.next;
                }
                if all_pure {
                    let skip = self.label();
                    let mut ck = Key::new();
                    rd(cond_reg, &mut ck);
                    let mut lk = Key::new();
                    self.label_text(skip, &mut lk);
                    self.line(system, out, &[b"bne", ck.get(), b"zero", lk.get()])?;
                    self.line(system, out, &[b"scope-push"])?;
                    cold_skip = Some(skip);
                    cold_scope = true;
                }
            }
            i += 1;
            at = nodes.get(system, at)?.next;
        }
        let mut flat_dest = [Value::Unit; 2];
        if let Choice::Flat(flat) = result_choice {
            flat_dest = self.flat_registers(&flat);
        }
        let dest = if result == UNIT
            || result == NEVER
            || result_passing == b"ref"
            || result_passing == b"none"
            || result_passing == b"flat"
        {
            Value::Unit
        } else if result_passing == b"cap" {
            Value::Reg(self.cap_vreg())
        } else if result_passing == b"pair" {
            let l = self.vreg();
            let h = self.vreg();
            Value::Pair(l, h)
        } else {
            Value::Reg(self.vreg())
        };
        if cold_scope {
            values[1] = Value::Reg(self.li(system, out, 0)?);
        } else if cold_cond_guard
            && result == UNIT
            && count >= 2
            && let Value::Reg(cond_reg) = values[1]
        {
            let skip = self.label();
            let mut ck = Key::new();
            rd(cond_reg, &mut ck);
            let mut lk = Key::new();
            self.label_text(skip, &mut lk);
            self.line(system, out, &[b"bne", ck.get(), b"zero", lk.get()])?;
            cold_skip = Some(skip);
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"call")?;
        if fn_value.is_some() {
            self.emitter.atom(system, out, callee.get())?;
        } else {
            let mut real = [0u8; NAME_BYTES];
            let rl = self.link_name(system, &name[..hn], &mut real)?;
            self.emitter.atom(system, out, linker(&real[..rl]))?;
        }
        self.emitter.open_vector(system, out)?;
        let mut k = 0;
        while k < count {
            if let Some((flat, fields)) = flats[k] {
                let mut a = Key::new();
                Lower::flat_text(&flat, &fields, &mut a);
                self.emitter.wrap(system, out, a.get())?;
            } else if float_sizes[k] != 0 && values[k] != Value::Unit {
                let mut a = Key::new();
                Lower::float_text(values[k], float_sizes[k], &mut a);
                self.emitter.wrap(system, out, a.get())?;
            } else if values[k] != Value::Unit {
                let mut a = Key::new();
                arg_text(values[k], &mut a);
                if aligns[k] != 0 {
                    let n = a.get().len();
                    let mut t = Key::new();
                    t.put(&a.get()[..n - 1])
                        .put(b" ")
                        .number(aligns[k] as u128, false)
                        .put(if evens[k] { b" even" as &[u8] } else { b"" })
                        .put(if stack_va[k] { b" va)" as &[u8] } else { b")" });
                    a = t;
                } else if stack_va[k] {
                    let n = a.get().len();
                    let mut t = Key::new();
                    t.put(&a.get()[..n - 1]).put(b" va)");
                    a = t;
                }
                self.emitter.wrap(system, out, a.get())?;
            }
            k += 1;
        }
        self.emitter.close(system, out)?;
        let mut r = Key::new();
        match result_choice {
            Choice::Flat(flat) => Lower::flat_text(&flat, &flat_dest, &mut r),
            Choice::Float if dest != Value::Unit => {
                let size = self.info(system, result)?.size;
                Lower::float_text(dest, size, &mut r);
            }
            _ => {
                if dest == Value::Unit {
                    r.put(b"[]");
                } else {
                    arg_text(dest, &mut r);
                }
            }
        }
        self.emitter.wrap(system, out, r.get())?;
        if let Some(ft) = fn_value
            && self.info(system, ft)?.callback
        {
            self.emitter.atom(system, out, b":callback")?;
        }
        self.emitter.close(system, out)?;
        if let Some(skip) = cold_skip {
            if cold_scope {
                self.line(system, out, &[b"scope-pop"])?;
            }
            self.put_label(system, out, skip)?;
        }
        if result == NEVER {
            return Ok(Value::Never);
        }
        if result_passing == b"ref" {
            self.sret_used = used_sret;
            return Ok(Value::Addr(result_address));
        }
        if let Choice::Flat(flat) = result_choice {
            let info = self.info(system, result)?;
            if let Some((si, sty)) = saved_sret
                && sty == result
            {
                let mut sk = Key::new();
                self.scope.slot_name(si, &mut sk);
                let dst = self.slot_address_raw(system, out, sk.get())?;
                self.flat_store_into(system, out, &flat, &flat_dest, dst)?;
                self.sret_used = true;
                return Ok(Value::Addr(dst));
            }
            let t = self.flat_store(system, out, &flat, &flat_dest, info.size, info.align)?;
            return Ok(Value::Addr(t));
        }
        if result != UNIT && self.class(system, result)? == b"memory" {
            let info = self.info(system, result)?;
            let words = if info.size > self.xlen { 2 } else { 1 };
            let align = if info.align > self.xlen {
                info.align
            } else {
                self.xlen
            };
            let regs = match dest {
                Value::Reg(r) => [r, 0],
                Value::Pair(l, h) => [l, h],
                _ => return Ok(Value::Unit),
            };
            let (t, used_slot) = if let Some((si, sty)) = saved_sret
                && sty == result
                && info.size >= words * self.xlen
            {
                let mut sk = Key::new();
                self.scope.slot_name(si, &mut sk);
                (self.slot_address_raw(system, out, sk.get())?, true)
            } else {
                (self.temporary(system, out, words * self.xlen, align)?, false)
            };
            let mut w = 0;
            while w < words {
                let unit = self.xlen;
                self.raw_store(system, out, unit, regs[w as usize], t, w * self.xlen)?;
                w += 1;
            }
            if used_slot {
                self.sret_used = true;
            }
            return Ok(Value::Addr(t));
        }
        if let Some(si) = valid_tag_slot
            && let Value::Reg(r) = dest
        {
            self.valid_tag_record(si, r);
        }
        Ok(dest)
    }

    fn cap_is_valid_target_slot(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        arg: u32,
    ) -> Result<Option<u32>, Error> {
        let an = nodes.get(system, arg)?;
        if an.kind != Kind::List || an.first == NO_NODE {
            return Ok(None);
        }
        let ah = nodes.get(system, an.first)?;
        if !nodes.is(system, &ah, b"begin")? || ah.next == NO_NODE {
            return Ok(None);
        }
        let ctor = ah.next;
        let cn = nodes.get(system, ctor)?;
        if cn.kind != Kind::List || cn.first == NO_NODE || cn.next == NO_NODE {
            return Ok(None);
        }
        let ch = nodes.get(system, cn.first)?;
        let mut chb = [0u8; NAME_BYTES];
        let chl = text(system, nodes, &ch, &mut chb)?;
        let chs = &chb[..chl];
        if !Self::contains_slice(chs, b"10CapabilityI")
            || (!Self::contains_slice(chs, b"C1E") && !Self::contains_slice(chs, b"C2E"))
        {
            return Ok(None);
        }
        let this_arg = ch.next;
        if this_arg == NO_NODE {
            return Ok(None);
        }
        let mut val = nodes.get(system, this_arg)?.next;
        if val == NO_NODE || nodes.get(system, val)?.next != NO_NODE {
            return Ok(None);
        }
        let mut depth = 0u8;
        while val != NO_NODE && depth < 6 {
            depth += 1;
            let vn = nodes.get(system, val)?;
            if vn.kind == Kind::Symbol {
                let mut sb = [0u8; NAME_BYTES];
                let sl = text(system, nodes, &vn, &mut sb)?;
                if let Some((_, si)) = self.scope.find_slot(&sb[..sl])
                    && !self.valid_tag_is_escaped(si)
                {
                    return Ok(Some(si));
                }
                return Ok(None);
            }
            if vn.kind != Kind::List || vn.first == NO_NODE {
                return Ok(None);
            }
            let vh = nodes.get(system, vn.first)?;
            if (nodes.is(system, &vh, b"cast")? || nodes.is(system, &vh, b"the")?)
                && vh.next != NO_NODE
            {
                val = nodes.get(system, vh.next)?.next;
            } else if nodes.is(system, &vh, b"copy")? && vh.next != NO_NODE {
                val = vh.next;
            } else if nodes.is(system, &vh, b"unsafe")? && vh.next != NO_NODE {
                let after = nodes.get(system, vh.next)?.next;
                val = after;
            } else {
                return Ok(None);
            }
        }
        Ok(None)
    }

    fn const_bool_declare(&mut self, name: &[u8], val: i8) {
        if name.is_empty() || name.len() > 32 {
            return;
        }
        let mut i = 0;
        while i < self.const_bool_count {
            if self.const_bools[i].1 == name.len() && &self.const_bools[i].0[..name.len()] == name {
                self.const_bools[i].2 = -1;
                return;
            }
            i += 1;
        }
        if self.const_bool_count < self.const_bools.len() {
            let idx = self.const_bool_count;
            self.const_bools[idx].0[..name.len()].copy_from_slice(name);
            self.const_bools[idx].1 = name.len();
            self.const_bools[idx].2 = val;
            self.const_bool_count += 1;
        }
    }

    fn const_bool_lookup(&self, name: &[u8]) -> Option<i128> {
        if name.is_empty() || name.len() > 32 {
            return None;
        }
        let mut i = 0;
        while i < self.const_bool_count {
            if self.const_bools[i].1 == name.len() && &self.const_bools[i].0[..name.len()] == name {
                return match self.const_bools[i].2 {
                    0 => Some(0),
                    1 => Some(1),
                    _ => None,
                };
            }
            i += 1;
        }
        None
    }

    fn const_bool_update(&mut self, name: &[u8], val: i8) {
        if name.is_empty() || name.len() > 32 {
            return;
        }
        let mut i = 0;
        while i < self.const_bool_count {
            if self.const_bools[i].1 == name.len() && &self.const_bools[i].0[..name.len()] == name {
                if self.const_bools[i].2 == 2 && (val == 0 || val == 1) {
                    self.const_bools[i].2 = val;
                } else if self.const_bools[i].2 != val {
                    self.const_bools[i].2 = -1;
                }
                return;
            }
            i += 1;
        }
    }

    pub(super) fn constant_condition(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<bool>, Error> {
        match self.constant_int_inner(system, nodes, index, b"", 0, true, 0)? {
            Some(v) => Ok(Some(v != 0)),
            None => Ok(None),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn constant_int_inner(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        bound: &[u8],
        bound_val: i128,
        use_locals: bool,
        depth: u32,
    ) -> Result<Option<i128>, Error> {
        if index == NO_NODE || depth > 32 {
            return Ok(None);
        }
        let node = nodes.get(system, index)?;
        match node.kind {
            Kind::Boolean => return Ok(Some(if node.value != 0 { 1 } else { 0 })),
            Kind::Integer => return Ok(Some(node.value as i128)),
            Kind::Symbol => {
                let mut wb = [0u8; NAME_BYTES];
                let wl = text(system, nodes, &node, &mut wb)?;
                let w = &wb[..wl];
                if !bound.is_empty() && w == bound {
                    return Ok(Some(bound_val));
                }
                if use_locals {
                    return Ok(self.const_bool_lookup(w));
                }
                return Ok(None);
            }
            Kind::List if node.first != NO_NODE => {}
            _ => return Ok(None),
        }
        let head = nodes.get(system, node.first)?;
        if head.kind != Kind::Symbol {
            return Ok(None);
        }
        let mut hb = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut hb)?;
        let h = &hb[..hl];
        match h {
            b"the" | b"cast" => {
                let ty = head.next;
                let expr = if ty != NO_NODE {
                    nodes.get(system, ty)?.next
                } else {
                    NO_NODE
                };
                self.constant_int_inner(
                    system,
                    nodes,
                    expr,
                    bound,
                    bound_val,
                    use_locals,
                    depth + 1,
                )
            }
            b"begin" => {
                let expr = Lower::single_expr_skipping_loc(system, nodes, head.next)?;
                if expr == NO_NODE {
                    return Ok(None);
                }
                self.constant_int_inner(
                    system,
                    nodes,
                    expr,
                    bound,
                    bound_val,
                    use_locals,
                    depth + 1,
                )
            }
            b"unsafe" => {
                let attrs = head.next;
                let first = if attrs != NO_NODE {
                    nodes.get(system, attrs)?.next
                } else {
                    NO_NODE
                };
                let expr = Lower::single_expr_skipping_loc(system, nodes, first)?;
                if expr == NO_NODE {
                    return Ok(None);
                }
                self.constant_int_inner(
                    system,
                    nodes,
                    expr,
                    bound,
                    bound_val,
                    use_locals,
                    depth + 1,
                )
            }
            b"if" => {
                let cond = head.next;
                if let Some(cv) = self.constant_int_inner(
                    system,
                    nodes,
                    cond,
                    bound,
                    bound_val,
                    use_locals,
                    depth + 1,
                )? {
                    let then = nodes.get(system, cond)?.next;
                    let arm = if cv != 0 || then == NO_NODE {
                        then
                    } else {
                        nodes.get(system, then)?.next
                    };
                    return self.constant_int_inner(
                        system,
                        nodes,
                        arm,
                        bound,
                        bound_val,
                        use_locals,
                        depth + 1,
                    );
                }
                Ok(None)
            }
            b"ne" | b"eq" | b"gt" | b"lt" | b"ge" | b"le" => {
                let lhs = head.next;
                let rhs = if lhs != NO_NODE {
                    nodes.get(system, lhs)?.next
                } else {
                    NO_NODE
                };
                if let Some(lv) = self.constant_int_inner(
                    system,
                    nodes,
                    lhs,
                    bound,
                    bound_val,
                    use_locals,
                    depth + 1,
                )? && let Some(rv) = self.constant_int_inner(
                    system,
                    nodes,
                    rhs,
                    bound,
                    bound_val,
                    use_locals,
                    depth + 1,
                )? {
                    let res = match h {
                        b"ne" => lv != rv,
                        b"eq" => lv == rv,
                        b"gt" => lv > rv,
                        b"lt" => lv < rv,
                        b"ge" => lv >= rv,
                        _ => lv <= rv,
                    };
                    return Ok(Some(if res { 1 } else { 0 }));
                }
                Ok(None)
            }
            b"let" => {
                let bindings = head.next;
                if bindings == NO_NODE {
                    return Ok(None);
                }
                let bn = nodes.get(system, bindings)?;
                let var = bn.first;
                if var == NO_NODE {
                    return Ok(None);
                }
                let (name_at, _) = crate::shape::shape::binding_name(system, nodes, var)?;
                let vn = nodes.get(system, name_at)?;
                let init = nodes.get(system, var)?.next;
                if vn.kind != Kind::Symbol || init == NO_NODE {
                    return Ok(None);
                }
                if nodes.get(system, init)?.next != NO_NODE {
                    return Ok(None);
                }
                let body = Lower::single_expr_skipping_loc(system, nodes, bn.next)?;
                if body == NO_NODE {
                    return Ok(None);
                }
                let mut nb = [0u8; NAME_BYTES];
                let nl = text(system, nodes, &vn, &mut nb)?;
                if Lower::mentions_mutation(system, nodes, body, &nb[..nl], 0)? {
                    return Ok(None);
                }
                if let Some(iv) = self.constant_int_inner(
                    system,
                    nodes,
                    init,
                    bound,
                    bound_val,
                    use_locals,
                    depth + 1,
                )? {
                    return self.constant_int_inner(
                        system,
                        nodes,
                        body,
                        &nb[..nl],
                        iv,
                        use_locals,
                        depth + 1,
                    );
                }
                Ok(None)
            }
            _ => {
                if self.check.leases.lookup_const_fn(h) == 1 {
                    let mut pure_args = true;
                    let mut a = head.next;
                    while a != NO_NODE {
                        if !self.is_side_effect_free(system, nodes, a, 0)? {
                            pure_args = false;
                            break;
                        }
                        a = nodes.get(system, a)?.next;
                    }
                    if pure_args {
                        return Ok(Some(0));
                    }
                }
                Ok(None)
            }
        }
    }

    fn contains_slice(hay: &[u8], needle: &[u8]) -> bool {
        if needle.is_empty() || needle.len() > hay.len() {
            return false;
        }
        let last = hay.len() - needle.len();
        let mut i = 0usize;
        while i <= last {
            if &hay[i..i + needle.len()] == needle {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(super) fn copy_to(
        &mut self,
        system: &mut System,
        out: &mut Output,
        dest: Value,
        v: Value,
        ty: Ty,
    ) -> Result<(), Error> {
        if let (Value::Addr(d), Value::Addr(s)) = (dest, v) {
            let info = self.info(system, ty)?;
            return self.copy(system, out, d, s, info.size, info.align);
        }
        let (d, s, count) = match (dest, v) {
            (Value::Reg(d), Value::Reg(s)) => ([d, 0], [s, 0], 1),
            (Value::Pair(d, dh), Value::Pair(s, sh)) => ([d, dh], [s, sh], 2),
            _ => return Ok(()),
        };
        let mut i = 0;
        while i < count {
            let mut dk = Key::new();
            rd(d[i], &mut dk);
            let mut sk = Key::new();
            rd(s[i], &mut sk);
            if d[i] >= CAP_BASE && s[i] >= CAP_BASE {
                let op: &[u8] = if self.check.realisation == Realisation::Rvy {
                    b"ymv"
                } else {
                    b"cmove"
                };
                self.line(system, out, &[op, dk.get(), sk.get()])?;
            } else if d[i] >= CAP_BASE {
                let op: &[u8] = if self.check.realisation == Realisation::Rvy {
                    b"yaddrw"
                } else {
                    b"csetaddr"
                };
                self.line(system, out, &[op, dk.get(), b"zero", sk.get()])?;
            } else {
                self.line(system, out, &[b"addi", dk.get(), sk.get(), b"0"])?;
            }
            i += 1;
        }
        Ok(())
    }

    fn eval_const_nullary_in(
        &mut self,
        system: &mut System,
        store: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<Option<i128>, Error> {
        if index == NO_NODE || depth > 16 {
            return Ok(None);
        }
        let n = store.get(system, index)?;
        match n.kind {
            Kind::Boolean => return Ok(Some(if n.value != 0 { 1 } else { 0 })),
            Kind::Integer => {
                let v = if n.negative {
                    -(n.value as i128)
                } else {
                    n.value as i128
                };
                return Ok(Some(v));
            }
            Kind::List if n.first != NO_NODE && n.bracket == cap_common::lisp::node::Bracket::Round => {}
            _ => return Ok(None),
        }
        let hd = store.get(system, n.first)?;
        if hd.kind != Kind::Symbol {
            return Ok(None);
        }
        let mut hb = [0u8; NAME_BYTES];
        let hl = text(system, store, &hd, &mut hb)?;
        let h = &hb[..hl];
        match h {
            b"the" | b"cast" => {
                let e = if hd.next != NO_NODE {
                    store.get(system, hd.next)?.next
                } else {
                    NO_NODE
                };
                self.eval_const_nullary_in(system, store, e, depth + 1)
            }
            b"meta" | b"unsafe" => {
                let mut e = hd.next;
                if e != NO_NODE {
                    let en = store.get(system, e)?;
                    if en.kind == Kind::List
                        && en.bracket == cap_common::lisp::node::Bracket::Curly
                    {
                        e = en.next;
                    }
                }
                self.eval_const_nullary_in(system, store, e, depth + 1)
            }
            b"begin" | b"return" => {
                let mut last = NO_NODE;
                let mut c = hd.next;
                while c != NO_NODE {
                    let cn = store.get(system, c)?;
                    let is_loc = if cn.kind == Kind::List && cn.first != NO_NODE {
                        let cf = store.get(system, cn.first)?;
                        store.is(system, &cf, b"loc")?
                    } else {
                        false
                    };
                    if !is_loc {
                        if last != NO_NODE {
                            return Ok(None);
                        }
                        last = c;
                    }
                    c = cn.next;
                }
                self.eval_const_nullary_in(system, store, last, depth + 1)
            }
            b"add" | b"add.wrap" | b"sub" | b"sub.wrap" | b"mul" | b"mul.wrap" => {
                let a = hd.next;
                let b = if a != NO_NODE {
                    store.get(system, a)?.next
                } else {
                    NO_NODE
                };
                if let Some(av) = self.eval_const_nullary_in(system, store, a, depth + 1)?
                    && let Some(bv) = self.eval_const_nullary_in(system, store, b, depth + 1)?
                {
                    let res = match h {
                        b"add" | b"add.wrap" => av.wrapping_add(bv),
                        b"sub" | b"sub.wrap" => av.wrapping_sub(bv),
                        _ => av.wrapping_mul(bv),
                    };
                    return Ok(Some(res));
                }
                Ok(None)
            }
            _ => {
                if hd.next == NO_NODE
                    && let Some((r, _)) = self.inline_root(system, h)?
                    && r != NO_NODE
                {
                    return self.inline_const_nullary_in(system, store, r, depth + 1);
                }
                Ok(None)
            }
        }
    }

    pub(super) fn inline_const_nullary(
        &mut self,
        system: &mut System,
        root: u32,
    ) -> Result<Option<i128>, Error> {
        let mut store = match self.inlines.take() {
            Some(s) => s,
            None => return Ok(None),
        };
        let res = self.inline_const_nullary_in(system, &mut store, root, 0);
        self.inlines = Some(store);
        res
    }

    pub(super) fn inline_const_nullary_in(
        &mut self,
        system: &mut System,
        store: &mut Nodes,
        root: u32,
        depth: u8,
    ) -> Result<Option<i128>, Error> {
        if depth > 16 {
            return Ok(None);
        }
        let defun = store.get(system, root)?;
        let name = store.get(system, defun.first)?.next;
        let attrs = store.get(system, name)?.next;
        let params_idx = store.get(system, attrs)?.next;
        if store.get(system, params_idx)?.first != NO_NODE {
            return Ok(None);
        }
        let result_idx = store.get(system, params_idx)?.next;
        let rty = self.parse_type(system, store, result_idx)?;
        if rty == UNKNOWN {
            return Ok(None);
        }
        let rinfo = self.info(system, rty)?;
        let is_int = rinfo.shape == Shape::Signed
            || rinfo.shape == Shape::Unsigned
            || rinfo.shape == Shape::Bool;
        if !is_int || rinfo.size > self.xlen {
            return Ok(None);
        }
        let body_first = store.get(system, result_idx)?.next;
        let mut expr = NO_NODE;
        let mut c = body_first;
        while c != NO_NODE {
            let cn = store.get(system, c)?;
            let is_loc = if cn.kind == Kind::List && cn.first != NO_NODE {
                let cf = store.get(system, cn.first)?;
                store.is(system, &cf, b"loc")?
            } else {
                false
            };
            if !is_loc {
                if expr != NO_NODE {
                    return Ok(None);
                }
                expr = c;
            }
            c = cn.next;
        }
        self.eval_const_nullary_in(system, store, expr, depth + 1)
    }

    fn is_pure_cap_is_valid(h: &[u8]) -> bool {
        let suffix = b"8is_validEv";
        h.len() >= suffix.len()
            && &h[h.len() - suffix.len()..] == suffix
            && Self::contains_slice(h, b"10CapabilityI")
            && !Self::contains_slice(h, b"10CapabilityIV")
    }

    fn is_uninit(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<bool, Error> {
        if index == NO_NODE {
            return Ok(false);
        }
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(false);
        }
        let h = nodes.get(system, n.first)?;
        if h.kind != Kind::Symbol {
            return Ok(false);
        }
        if nodes.is(system, &h, b"uninit")? {
            return Ok(true);
        }
        if nodes.is(system, &h, b"the")? && h.next != NO_NODE {
            let expr = nodes.get(system, h.next)?.next;
            return Lower::is_uninit(system, nodes, expr);
        }
        Ok(false)
    }

    fn mentions_mutation(
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        name: &[u8],
        depth: u32,
    ) -> Result<bool, Error> {
        if index == NO_NODE || depth > 64 {
            return Ok(false);
        }
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(false);
        }
        let head = nodes.get(system, node.first)?;
        if head.kind == Kind::Symbol {
            let mut hb = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &head, &mut hb)?;
            let h = &hb[..hl];
            if h == b"set!" || h == b"addr-of" || h == b"borrow-mut" {
                let dst = head.next;
                if dst != NO_NODE {
                    let dn = nodes.get(system, dst)?;
                    if dn.kind == Kind::Symbol && nodes.is(system, &dn, name)? {
                        return Ok(true);
                    }
                }
            }
        }
        let mut c = node.first;
        while c != NO_NODE {
            if Lower::mentions_mutation(system, nodes, c, name, depth + 1)? {
                return Ok(true);
            }
            c = nodes.get(system, c)?.next;
        }
        Ok(false)
    }

    pub(super) fn repeat(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        node: &Node,
        condition: bool,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let head = nodes.get(system, node.first)?;
        if self.loop_count == LOOPS {
            self.unsupported(
                system,
                nodes,
                report,
                node.first,
                b"loops nested more than 64 deep",
            )?;
            return Ok(Value::Unit);
        }
        let top = self.label();
        let end = self.label();
        self.put_label(system, out, top)?;
        let mut body = head.next;
        if condition {
            self.line(system, out, &[b"scope-push"])?;
            if let Value::Reg(c) = self.expression(system, nodes, out, head.next, BOOL, report)? {
                let mut ck = Key::new();
                rd(c, &mut ck);
                let mut lk = Key::new();
                self.label_text(end, &mut lk);
                self.line(system, out, &[b"beq", ck.get(), b"zero", lk.get()])?;
            }
            self.line(system, out, &[b"scope-pop"])?;
            body = nodes.get(system, head.next)?.next;
        }
        self.loops[self.loop_count] = (end, top);
        let mark = self.scope.mark();
        self.loop_marks[self.loop_count] = (mark, mark);
        self.loop_count += 1;
        self.valid_tag_count = 0;
        self.line(system, out, &[b"scope-push"])?;
        self.body_with(system, nodes, out, body, UNKNOWN, true, report)?;
        self.line(system, out, &[b"scope-pop"])?;
        self.valid_tag_count = 0;
        self.loop_count -= 1;
        self.jump(system, out, top)?;
        self.put_label(system, out, end)?;
        Ok(Value::Unit)
    }

    fn resolve_fn_expr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<Option<Ty>, Error> {
        if index == NO_NODE || depth > 16 {
            return Ok(None);
        }
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Symbol {
            let mut w = [0u8; NAME_BYTES];
            let l = text(system, nodes, &n, &mut w)?;
            let word = &w[..l];
            if let Ok(Some(v)) = self.check.declarations.value(system, word)
                && v.function
            {
                let ft = self
                    .check
                    .types
                    .fn_type_from_decl(system, v.params, v.first, v.ty, v.variadic)?;
                return Ok(Some(ft));
            }
            return Ok(None);
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, n.first)?;
        if head.kind != Kind::Symbol {
            return Ok(None);
        }
        let mut hb = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut hb)?;
        let h = &hb[..hl];
        if h == b"if" {
            let cond = head.next;
            if cond == NO_NODE {
                return Ok(None);
            }
            let then = nodes.get(system, cond)?.next;
            if let Some(ft) = self.resolve_fn_expr(system, nodes, then, depth + 1)? {
                return Ok(Some(ft));
            }
            if then != NO_NODE {
                let other = nodes.get(system, then)?.next;
                return self.resolve_fn_expr(system, nodes, other, depth + 1);
            }
            return Ok(None);
        }
        if h == b"begin" || h == b"unsafe" || h == b"meta" {
            let mut last = NO_NODE;
            let mut c = head.next;
            while c != NO_NODE {
                last = c;
                c = nodes.get(system, c)?.next;
            }
            return self.resolve_fn_expr(system, nodes, last, depth + 1);
        }
        Ok(None)
    }

    fn scan_const_bools(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if index == NO_NODE || depth > 96 {
            return Ok(());
        }
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, node.first)?;
        if head.kind == Kind::Symbol {
            let mut hb = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &head, &mut hb)?;
            let h = &hb[..hl];
            if h == b"let" {
                let bindings = head.next;
                if bindings != NO_NODE {
                    let bn = nodes.get(system, bindings)?;
                    let mut c = bn.first;
                    while c != NO_NODE {
                        let (name_at, _, is_ghost) =
                            crate::shape::shape::binding_name_any(system, nodes, c)?;
                        let init = nodes.get(system, c)?.next;
                        if is_ghost {
                            if init != NO_NODE {
                                c = nodes.get(system, init)?.next;
                                continue;
                            }
                            break;
                        }
                        let vn = nodes.get(system, name_at)?;
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = if vn.kind == Kind::Symbol {
                            text(system, nodes, &vn, &mut nb)?
                        } else {
                            0
                        };
                        if nl > 0 {
                            if init != NO_NODE && Lower::is_uninit(system, nodes, init)? {
                                self.const_bool_declare(&nb[..nl], 2);
                            } else if init != NO_NODE {
                                let val = match self
                                    .constant_int_inner(system, nodes, init, b"", 0, false, 0)?
                                {
                                    Some(0) => 0,
                                    Some(1) => 1,
                                    _ => -1,
                                };
                                self.const_bool_declare(&nb[..nl], val);
                            } else {
                                self.const_bool_declare(&nb[..nl], -1);
                            }
                        }
                        if init != NO_NODE {
                            self.scan_const_bools(system, nodes, init, depth + 1)?;
                            c = nodes.get(system, init)?.next;
                        } else {
                            break;
                        }
                    }
                    let body = bn.next;
                    self.scan_const_bools_seq(system, nodes, body, depth + 1)?;
                }
                return Ok(());
            }
            if h == b"set!" {
                let dst = head.next;
                if dst != NO_NODE {
                    let dn = nodes.get(system, dst)?;
                    let expr = dn.next;
                    if dn.kind == Kind::Symbol {
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &dn, &mut nb)?;
                        let val = if expr != NO_NODE {
                            match self.constant_int_inner(system, nodes, expr, b"", 0, false, 0)? {
                                Some(0) => 0,
                                Some(1) => 1,
                                _ => -1,
                            }
                        } else {
                            -1
                        };
                        self.const_bool_update(&nb[..nl], val);
                    } else {
                        self.scan_const_bools(system, nodes, dst, depth + 1)?;
                    }
                    if expr != NO_NODE {
                        self.scan_const_bools(system, nodes, expr, depth + 1)?;
                    }
                }
                return Ok(());
            }
            if h == b"addr-of" || h == b"borrow" || h == b"borrow-mut" {
                let target = head.next;
                if target != NO_NODE {
                    let tn = nodes.get(system, target)?;
                    if tn.kind == Kind::Symbol {
                        let mut nb = [0u8; NAME_BYTES];
                        let nl = text(system, nodes, &tn, &mut nb)?;
                        self.const_bool_update(&nb[..nl], -1);
                    } else {
                        self.scan_const_bools(system, nodes, target, depth + 1)?;
                    }
                }
                return Ok(());
            }
        }
        let mut c = node.first;
        while c != NO_NODE {
            self.scan_const_bools(system, nodes, c, depth + 1)?;
            c = nodes.get(system, c)?.next;
        }
        Ok(())
    }

    pub(super) fn scan_const_bools_params(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        params: u32,
    ) -> Result<(), Error> {
        if params == NO_NODE {
            return Ok(());
        }
        let p = nodes.get(system, params)?;
        let mut c = p.first;
        while c != NO_NODE {
            let cn = nodes.get(system, c)?;
            if cn.kind == Kind::Symbol {
                let mut w = [0u8; NAME_BYTES];
                let l = text(system, nodes, &cn, &mut w)?;
                self.const_bool_declare(&w[..l], -1);
            }
            c = crate::shape::shape::next_pair(system, nodes, c)?;
        }
        Ok(())
    }

    pub(super) fn scan_const_bools_seq(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut at: u32,
        depth: u32,
    ) -> Result<(), Error> {
        while at != NO_NODE {
            self.scan_const_bools(system, nodes, at, depth)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }

    fn single_expr_skipping_loc(
        system: &mut System,
        nodes: &mut Nodes,
        mut at: u32,
    ) -> Result<u32, Error> {
        let mut found = NO_NODE;
        while at != NO_NODE {
            let n = nodes.get(system, at)?;
            let is_loc = if n.kind == Kind::List && n.first != NO_NODE {
                let h = nodes.get(system, n.first)?;
                h.kind == Kind::Symbol && nodes.is(system, &h, b"loc")?
            } else {
                false
            };
            if !is_loc {
                if found != NO_NODE {
                    return Ok(NO_NODE);
                }
                found = at;
            }
            at = n.next;
        }
        Ok(found)
    }

    pub(super) fn switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let value_ty = self.type_of(system, nodes, index, want, report)?;
        let has_value = value_ty != UNIT && value_ty != NEVER && value_ty != UNKNOWN;
        let head = nodes.get(system, node.first)?;
        let ty = self.type_of(system, nodes, head.next, UNKNOWN, report)?;
        let (v, v_hi) = match self.expression(system, nodes, out, head.next, ty, report)? {
            Value::Reg(r) => (r, 0),
            Value::Pair(l, h) => (l, h),
            Value::Never => return Ok(Value::Never),
            _ => {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    head.next,
                    b"a switch on a value kept in memory",
                )?;
                return Ok(Value::Unit);
            }
        };
        let dest = if !has_value {
            Value::Unit
        } else if self.class(system, value_ty)? == b"memory" {
            if self.refuse_memory(system, nodes, report, index, value_ty)? {
                return Ok(Value::Unit);
            }
            let info = self.info(system, value_ty)?;
            Value::Addr(self.temporary(system, out, info.size, info.align)?)
        } else if self.class(system, value_ty)? == b"pair" {
            let l = self.vreg();
            let h = self.vreg();
            Value::Pair(l, h)
        } else if self.class(system, value_ty)? == b"cap" {
            Value::Reg(self.cap_vreg())
        } else {
            Value::Reg(self.vreg())
        };
        let end = self.label();
        let first_label = self.labels + 1;
        let mut clause = nodes.get(system, head.next)?.next;
        while clause != NO_NODE {
            self.label();
            clause = nodes.get(system, clause)?.next;
        }
        let mut count = 0u32;
        let mut default = 0u32;
        let mut clause = nodes.get(system, head.next)?.next;
        while clause != NO_NODE {
            let c = nodes.get(system, clause)?;
            let label = first_label + count;
            count += 1;
            let ch = nodes.get(system, c.first)?;
            if nodes.is(system, &ch, b"default")? {
                default = label;
            } else {
                let value = nodes.get(system, ch.next)?;
                let mut named = None;
                if value.kind == Kind::Symbol {
                    let mut w = [0u8; NAME_BYTES];
                    let wl = text(system, nodes, &value, &mut w)?;
                    named = self.named_constant(system, &w[..wl])?;
                }
                let k = match self.keyword_case(system, nodes, &value, ty)? {
                    Some(k) => k,
                    None => match named {
                        Some((_, v)) if ty != UNKNOWN && ty != LITERAL => {
                            let mut info = self.info(system, ty)?;
                            if info.shape == Shape::Enum {
                                info = self.info(system, info.element)?;
                            }
                            self.fit(v, &info)
                        }
                        Some((_, v)) => v,
                        None => self.canonical(system, &value, ty)?,
                    },
                };
                let mut l = Key::new();
                self.label_text(label, &mut l);
                let mut a = Key::new();
                rd(v, &mut a);
                if v_hi != 0 {
                    let (klo, khi) = self.halves(k);
                    let hr = self.li(system, out, khi)?;
                    let next = self.label();
                    let mut ah = Key::new();
                    rd(v_hi, &mut ah);
                    let mut bh = Key::new();
                    rd(hr, &mut bh);
                    let mut nl = Key::new();
                    self.label_text(next, &mut nl);
                    self.line(system, out, &[b"bne", ah.get(), bh.get(), nl.get()])?;
                    let kr = self.li(system, out, klo)?;
                    let mut b = Key::new();
                    rd(kr, &mut b);
                    self.line(system, out, &[b"beq", a.get(), b.get(), l.get()])?;
                    self.put_label(system, out, next)?;
                } else {
                    let kr = self.li(system, out, k)?;
                    let mut b = Key::new();
                    rd(kr, &mut b);
                    self.line(system, out, &[b"beq", a.get(), b.get(), l.get()])?;
                }
            }
            clause = c.next;
        }
        if default == 0 && has_value {
            self.trap_jump(system, out, Trap::T07)?;
        } else {
            self.jump(system, out, if default != 0 { default } else { end })?;
        }
        let mut all_never = true;
        let (outer_end, outer_top) = if self.loop_count > 0 {
            self.loops[self.loop_count - 1]
        } else {
            (end, end)
        };
        let _ = outer_end;
        if self.loop_count == LOOPS {
            self.unsupported(
                system,
                nodes,
                report,
                node.first,
                b"loops and switches nested more than 64 deep",
            )?;
            return Ok(Value::Unit);
        }
        self.loops[self.loop_count] = (end, outer_top);
        let mark = self.scope.mark();
        let outer = if self.loop_count > 0 {
            self.loop_marks[self.loop_count - 1].1
        } else {
            mark
        };
        self.loop_marks[self.loop_count] = (mark, outer);
        self.loop_count += 1;
        let mut clause = nodes.get(system, head.next)?.next;
        let vt_saved = self.valid_tag_count;
        let mut i = 0;
        while clause != NO_NODE {
            let c = nodes.get(system, clause)?;
            self.put_label(system, out, first_label + i)?;
            let ch = nodes.get(system, c.first)?;
            let body = if nodes.is(system, &ch, b"default")? {
                ch.next
            } else {
                nodes.get(system, ch.next)?.next
            };
            let value = if has_value {
                let v = self.body_with(system, nodes, out, body, value_ty, false, report)?;
                self.copy_to(system, out, dest, v, value_ty)?;
                v
            } else {
                self.body_with(system, nodes, out, body, UNKNOWN, true, report)?
            };
            if self.valid_tag_count > vt_saved {
                self.valid_tag_count = vt_saved;
            }
            if value != Value::Never {
                all_never = false;
            }
            let last = c.last;
            let ln = nodes.get(system, last)?;
            let mut falls = false;
            if ln.kind == Kind::List && ln.first != NO_NODE {
                let lh = nodes.get(system, ln.first)?;
                falls = nodes.is(system, &lh, b"fallthrough")?;
            }
            if !falls && value != Value::Never {
                self.jump(system, out, end)?;
            }
            i += 1;
            clause = c.next;
        }
        let _ = count;
        self.loop_count -= 1;
        self.put_label(system, out, end)?;
        if has_value {
            return Ok(if all_never { Value::Never } else { dest });
        }
        Ok(Value::Unit)
    }

    pub(super) fn tagbody(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        node: &Node,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let head = nodes.get(system, node.first)?;
        self.valid_tag_count = 0;
        let mark = self.tag_count;
        let mut at = head.next;
        while at != NO_NODE {
            let item = nodes.get(system, at)?;
            if item.kind == Kind::Symbol {
                if self.tag_count == TAGS {
                    self.unsupported(system, nodes, report, at, b"more than 128 tags")?;
                    break;
                }
                let mut t = [0u8; NAME_BYTES];
                let l = text(system, nodes, &item, &mut t)?;
                let label = self.label();
                let id = self.check.spell(system, &t[..l])?;
                self.tags[self.tag_count] = (id, label);
                self.tag_marks[self.tag_count] = self.scope.mark();
                self.tag_count += 1;
            }
            at = item.next;
        }
        let mut at = head.next;
        let mut k = mark;
        while at != NO_NODE {
            let item = nodes.get(system, at)?;
            if item.kind == Kind::Symbol {
                let label = self.tags[k].1;
                self.put_label(system, out, label)?;
                k += 1;
            } else {
                let v = self.expression(system, nodes, out, at, UNKNOWN, report)?;
                self.discard(system, nodes, out, at, v, report)?;
            }
            at = item.next;
        }
        self.tag_count = mark;
        Ok(Value::Unit)
    }

    pub(super) fn valid_tag_escape(&mut self, si: u32) {
        let idx = (si >> 6) as usize;
        if idx < self.valid_tag_escaped.len() {
            self.valid_tag_escaped[idx] |= 1u64.wrapping_shl(si & 63);
        }
        self.valid_tag_invalidate(si);
    }

    pub(super) fn valid_tag_invalidate(&mut self, si: u32) {
        let mut i = 0usize;
        while i < self.valid_tag_count {
            if self.valid_tag_cache[i].0 == si {
                self.valid_tag_cache[i].0 = u32::MAX;
            }
            i += 1;
        }
    }

    pub(super) fn valid_tag_invalidate_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut idx: u32,
    ) -> Result<(), Error> {
        let mut depth = 0u8;
        while idx != NO_NODE && depth < 12 {
            depth += 1;
            let n = nodes.get(system, idx)?;
            if n.kind == Kind::Symbol {
                let mut b = [0u8; NAME_BYTES];
                let l = text(system, nodes, &n, &mut b)?;
                if let Some((_, si)) = self.scope.find_slot(&b[..l]) {
                    self.valid_tag_invalidate(si);
                }
                return Ok(());
            }
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(());
            }
            let h = nodes.get(system, n.first)?;
            if nodes.is(system, &h, b"field")?
                || nodes.is(system, &h, b"index")?
                || nodes.is(system, &h, b"the")?
            {
                idx = h.next;
                if nodes.is(system, &h, b"the")? && idx != NO_NODE {
                    idx = nodes.get(system, idx)?.next;
                }
            } else {
                return Ok(());
            }
        }
        Ok(())
    }

    pub(super) fn valid_tag_is_escaped(&self, si: u32) -> bool {
        let idx = (si >> 6) as usize;
        if idx < self.valid_tag_escaped.len() {
            (self.valid_tag_escaped[idx] & 1u64.wrapping_shl(si & 63)) != 0
        } else {
            true
        }
    }

    fn valid_tag_lookup(&self, si: u32) -> Option<u32> {
        if self.valid_tag_is_escaped(si) {
            return None;
        }
        let mut i = self.valid_tag_count;
        while i > 0 {
            i -= 1;
            if self.valid_tag_cache[i].0 == si {
                return Some(self.valid_tag_cache[i].1);
            }
        }
        None
    }

    fn valid_tag_record(&mut self, si: u32, reg: u32) {
        if self.valid_tag_is_escaped(si) {
            return;
        }
        if self.valid_tag_count < self.valid_tag_cache.len() {
            self.valid_tag_cache[self.valid_tag_count] = (si, reg);
            self.valid_tag_count += 1;
        }
    }
}
