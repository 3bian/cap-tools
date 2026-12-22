// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use super::{
    CAP_BASE, INLINE_DEPTH, LOOPS, Lower, TAGS, Value, arg_text, linker, matches_imported, rd,
};
use crate::emit::float::{Choice, Counts, Flat};
use crate::emit::realisation::Realisation;
use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{INTEGER as LITERAL, Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{BOOL, NEVER, UNIT, text};

impl Lower {
    pub(super) fn constant_condition(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<bool>, Error> {
        if index == NO_NODE {
            return Ok(None);
        }
        let mut node = nodes.get(system, index)?;
        if node.kind == Kind::List && node.first != NO_NODE {
            let head = nodes.get(system, node.first)?;
            if head.kind == Kind::Symbol && nodes.is(system, &head, b"if")? {
                let cond = head.next;
                if let Some(taken) = self.constant_condition(system, nodes, cond)? {
                    let then = nodes.get(system, cond)?.next;
                    let arm = if taken || then == NO_NODE {
                        then
                    } else {
                        nodes.get(system, then)?.next
                    };
                    return self.constant_condition(system, nodes, arm);
                }
                return Ok(None);
            }
            if head.kind != Kind::Symbol || !nodes.is(system, &head, b"the")? {
                return Ok(None);
            }
            let ty = nodes.get(system, head.next)?;
            if ty.next == NO_NODE {
                return Ok(None);
            }
            node = nodes.get(system, ty.next)?;
        }
        if node.kind == Kind::Boolean {
            return Ok(Some(node.value != 0));
        }
        Ok(None)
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
        self.line(system, out, &[b"scope-push"])?;
        self.body_with(system, nodes, out, body, UNKNOWN, true, report)?;
        self.line(system, out, &[b"scope-pop"])?;
        self.loop_count -= 1;
        self.jump(system, out, top)?;
        self.put_label(system, out, end)?;
        Ok(Value::Unit)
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
            }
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
                    && (flags & 16 == 0
                        || if self.inline_depth > 0 {
                            self.pre_inline_callees_ready_in(system, nodes, root, 0)?
                        } else {
                            self.pre_inline_callees_ready(system, root)?
                        })
                {
                    self.sret_slot = saved_sret;
                    return self.inline_call(system, nodes, out, index, node, root, report);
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
        let mut cold_skip: Option<u32> = None;
        if cold_cond_guard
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
            let t = self.temporary(system, out, words * self.xlen, align)?;
            let regs = match dest {
                Value::Reg(r) => [r, 0],
                Value::Pair(l, h) => [l, h],
                _ => return Ok(Value::Unit),
            };
            let mut w = 0;
            while w < words {
                let unit = self.xlen;
                self.raw_store(system, out, unit, regs[w as usize], t, w * self.xlen)?;
                w += 1;
            }
            return Ok(Value::Addr(t));
        }
        Ok(dest)
    }
}
