// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape::FORM_META;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{NEVER, UNIT, text};

use super::{INLINES, InlineReturn, Lower, Value};

impl Lower {
    pub(super) fn classify_auto_inline(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<u8, Error> {
        let root = nodes.get(system, 0)?;
        let name_at = nodes.get(system, root.first)?.next;
        if name_at == NO_NODE {
            return Ok(0);
        }
        let name_node = nodes.get(system, name_at)?;
        let mut self_buf = [0u8; NAME_BYTES];
        let self_len = text(system, nodes, &name_node, &mut self_buf)?;
        let self_name = &self_buf[..self_len];
        let attrs_at = nodes.get(system, name_at)?.next;
        if attrs_at == NO_NODE {
            return Ok(0);
        }
        let attrs_node = nodes.get(system, attrs_at)?;
        if attrs_node.kind != Kind::List || attrs_node.bracket != Bracket::Curly {
            return Ok(0);
        }
        let mut t = [0u8; NAME_BYTES];
        let is_priv =
            match crate::shape::shape::attr_text(system, nodes, attrs_at, b":private", &mut t)? {
                Some(n) => &t[..n] == b"true",
                None => false,
            } || match crate::shape::shape::attr_text(
                system,
                nodes,
                attrs_at,
                b":visibility",
                &mut t,
            )? {
                Some(n) => &t[..n] == b"internal",
                None => false,
            };
        let is_in_class = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs_at,
            b":cpp/in-class",
            &mut t,
        )? {
            Some(n) => &t[..n] == b"true",
            None => false,
        };
        let is_cpp_inline = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs_at,
            b":cpp/inline",
            &mut t,
        )? {
            Some(n) => &t[..n] == b"true",
            None => false,
        };
        let is_cpp_template = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs_at,
            b":cpp/template",
            &mut t,
        )? {
            Some(n) => &t[..n] == b"true",
            None => false,
        };
        let is_const_cpp = self.c_or_cpp
            && match crate::shape::shape::attr_text(system, nodes, attrs_at, b":const", &mut t)? {
                Some(n) => &t[..n] == b"true",
                None => false,
            };
        let is_inline_hint = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs_at,
            b":inline",
            &mut t,
        )? {
            Some(n) => &t[..n] == b"hint" || &t[..n] == b"true",
            None => false,
        };
        if !is_priv
            && !is_inline_hint
            && !is_in_class
            && !is_cpp_inline
            && !is_cpp_template
            && !is_const_cpp
        {
            return Ok(0);
        }
        let forbidden: [&[u8]; 10] = [
            b":entry",
            b":libcall",
            b":noinline",
            b":naked",
            b":interrupt",
            b":section",
            b":cpp/virtual",
            b":export",
            b":alias",
            b":variadic",
        ];
        let mut fi = 0;
        while fi < forbidden.len() {
            if crate::shape::shape::get(system, nodes, attrs_at, forbidden[fi])?.is_some() {
                return Ok(0);
            }
            fi += 1;
        }
        if let Some(n) =
            crate::shape::shape::attr_text(system, nodes, attrs_at, b":inline", &mut t)?
            && &t[..n] == b"never"
        {
            return Ok(0);
        }
        let params_at = attrs_node.next;
        if params_at == NO_NODE {
            return Ok(0);
        }
        let result_at = nodes.get(system, params_at)?.next;
        if result_at == NO_NODE {
            return Ok(0);
        }
        let result_ty = self.parse_type(system, nodes, result_at)?;
        let body_first = nodes.get(system, result_at)?.next;
        let mut pat = nodes.get(system, params_at)?.first;
        while pat != NO_NODE {
            let pn = nodes.get(system, pat)?;
            let pl = text(system, nodes, &pn, &mut t)?;
            if &t[..pl] == b"&" {
                return Ok(0);
            }
            pat = crate::shape::shape::next_field(system, nodes, pat)?;
        }
        if result_ty == UNIT && Lower::is_empty_seq(system, nodes, body_first, 0)? {
            return Ok(2);
        }
        if result_ty == UNIT && Lower::is_pure_this_ctor(system, nodes, params_at, body_first)? {
            return Ok(8);
        }
        let mut pcount = 0usize;
        let mut pa = nodes.get(system, params_at)?.first;
        while pa != NO_NODE {
            pcount += 1;
            pa = crate::shape::shape::next_field(system, nodes, pa)?;
        }
        if pcount <= 5
            && self.is_tiny_inline_body(system, nodes, body_first, self_name, pcount <= 2, false)?
        {
            return Ok(1);
        }
        if result_ty == UNIT
            && pcount <= 5
            && self.is_tiny_inline_body(system, nodes, body_first, self_name, true, true)?
        {
            return Ok(1);
        }
        if result_ty == UNIT
            && pcount <= 12
            && self.is_tiny_inline_body_with(
                system, nodes, body_first, self_name, false, true, true,
            )?
        {
            return Ok(1);
        }
        let mut cname = [0u8; NAME_BYTES];
        if Lower::pure_value_ctor_callee(system, nodes, body_first, &mut cname)?.is_some() {
            return Ok(4);
        }
        Ok(0)
    }

    pub(super) fn copy_tree(
        system: &mut System,
        from: &mut Nodes,
        to: &mut Nodes,
        index: u32,
        parent: u32,
    ) -> Result<u32, Error> {
        let node = from.get(system, index)?;
        if node.kind == Kind::List
            && node.bracket == Bracket::Round
            && node.children == 3
            && node.first != NO_NODE
        {
            let h = from.get(system, node.first)?;
            if from.is(system, &h, b"meta")? && h.next != NO_NODE {
                let m = from.get(system, h.next)?;
                if m.kind == Kind::List && m.bracket == Bracket::Curly && m.next != NO_NODE {
                    let f = from.get(system, m.next)?;
                    if f.kind == Kind::List && f.bracket == Bracket::Round {
                        let me = Lower::copy_tree(system, from, to, m.next, parent)?;
                        let mut bare = node;
                        bare.parent = NO_NODE;
                        bare.first = NO_NODE;
                        bare.last = NO_NODE;
                        bare.next = NO_NODE;
                        bare.children = 0;
                        bare.synthetic = true;
                        bare.length = 0;
                        let w2 = to.add(system, &bare)?;
                        Lower::copy_tree(system, from, to, node.first, w2)?;
                        Lower::copy_tree(system, from, to, h.next, w2)?;
                        let mut me_node = to.get(system, me)?;
                        me_node.value = FORM_META | (w2 as u128 + 1);
                        to.set(system, me, &me_node)?;
                        return Ok(me);
                    }
                }
            }
        }
        let mut copy = node;
        copy.parent = parent;
        copy.first = NO_NODE;
        copy.last = NO_NODE;
        copy.next = NO_NODE;
        copy.children = 0;
        copy.synthetic = true;
        copy.length = 0;
        if node.text_length > 0 {
            let mut i = 0u64;
            let mut chunk = [0u8; 256];
            let mut start = None;
            while i < node.text_length {
                let mut k = 0;
                while k < 256 && i < node.text_length {
                    chunk[k] = from.value(system, &node, i)?;
                    k += 1;
                    i += 1;
                }
                let at = to.add_value(system, &chunk[..k])?;
                if start.is_none() {
                    start = Some(at);
                }
            }
            copy.text = start.unwrap_or(0);
        }
        if node.kind == Kind::List && node.value & FORM_META != 0 {
            let w = from.get(system, ((node.value & !FORM_META) - 1) as u32)?;
            let mut bare = w;
            bare.parent = NO_NODE;
            bare.first = NO_NODE;
            bare.last = NO_NODE;
            bare.next = NO_NODE;
            bare.children = 0;
            let w2 = to.add(system, &bare)?;
            Lower::copy_tree(system, from, to, w.first, w2)?;
            let meta = from.get(system, w.first)?.next;
            Lower::copy_tree(system, from, to, meta, w2)?;
            copy.value = FORM_META | (w2 as u128 + 1);
        }
        let me = to.add(system, &copy)?;
        let mut at = node.first;
        while at != NO_NODE {
            Lower::copy_tree(system, from, to, at, me)?;
            at = from.get(system, at)?.next;
        }
        Ok(me)
    }

    pub(super) fn inline_always(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<bool, Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let attrs_at = nodes.get(system, name)?.next;
        if attrs_at == NO_NODE {
            return Ok(false);
        }
        if crate::shape::shape::get(system, nodes, attrs_at, b":variadic")?.is_some() {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        match crate::shape::shape::attr_text(system, nodes, attrs_at, b":inline", &mut t)? {
            Some(n) => Ok(&t[..n] == b"always"),
            None => Ok(false),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn inline_body(
        &mut self,
        system: &mut System,
        callee: &mut Nodes,
        out: &mut Output,
        index: u32,
        root: u32,
        values: &[Value; 64],
        arg_slots: &[Option<u32>; 64],
        count: usize,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let _ = index;
        let defun = callee.get(system, root)?;
        let name = callee.get(system, defun.first)?.next;
        let attrs = callee.get(system, name)?.next;
        let params = callee.get(system, attrs)?.next;
        let result_index = callee.get(system, params)?.next;
        let ty = self.parse_type(system, callee, result_index)?;
        let mark = self.scope.mark();
        let typed_mark = self.check.typed.mark();
        let scope_floor = self.scope.raise_floor();
        let typed_floor = self.check.typed.raise_floor();
        let incoming_sret = self.sret_slot.take();
        let mut caller_sret = false;
        let mut dest_slot = None;
        let has_value = ty != UNIT && ty != NEVER && ty != UNKNOWN;
        let dest = if !has_value {
            Value::Unit
        } else if self.class(system, ty)? == b"memory" {
            if let Some((si, sty)) = incoming_sret
                && sty == ty
            {
                caller_sret = true;
                dest_slot = Some(si);
                let mut sk = Key::new();
                self.scope.slot_name(si, &mut sk);
                Value::Addr(self.slot_address_raw(system, out, sk.get())?)
            } else {
                let info = self.info(system, ty)?;
                let (si, addr) = self.temporary_slot(system, out, info.size, info.align)?;
                dest_slot = si;
                Value::Addr(addr)
            }
        } else if self.class(system, ty)? == b"pair" {
            let l = self.vreg();
            let h = self.vreg();
            Value::Pair(l, h)
        } else if self.class(system, ty)? == b"cap" {
            Value::Reg(self.cap_vreg())
        } else {
            Value::Reg(self.vreg())
        };
        self.line(system, out, &[b"scope-push"])?;
        let body = callee.get(system, result_index)?.next;
        let mut at = callee.get(system, params)?.first;
        let mut i = 0;
        while at != NO_NODE && i < count {
            let pn = callee.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, callee, &pn, &mut t)?;
            let pty = self.parse_type(system, callee, pn.next)?;
            let owns = self.check.types.holds_owner(system, pty)?;
            let pclass = self.class(system, pty)?;
            let raw_usage = Lower::inline_param_use(system, callee, body, &t[..l], 0)?;
            let usage = if owns {
                2
            } else if raw_usage == 0 {
                0
            } else if pclass == b"memory" {
                2
            } else {
                raw_usage
            };
            let is_reg = match values[i] {
                Value::Reg(_) | Value::Pair(..) => true,
                _ => false,
            };
            if usage == 0 {
            } else if usage == 1 && is_reg {
                if !self.scope.bind_value(&t[..l], pty, values[i]) {
                    self.slots_full = true;
                }
                self.check.typed.bind_typed(&t[..l], pty);
            } else if let Some(pre_si) = arg_slots[i] {
                if !self.scope.bind_reserved(&t[..l], pty, pre_si) {
                    self.slots_full = true;
                }
                self.check.typed.bind_typed(&t[..l], pty);
            } else {
                let info = self.info(system, pty)?;
                let mut slot = Key::new();
                if !self.scope.bind(&t[..l], pty, &mut slot) {
                    self.slots_full = true;
                }
                self.slot_line(system, out, b"slot", &slot, info.size, info.align, b"")?;
                if let Value::Reg(_) | Value::Pair(..) | Value::Addr(_) = values[i] {
                    self.store(system, out, &slot, pty, values[i])?;
                }
                self.check.typed.bind_typed(&t[..l], pty);
            }
            at = crate::shape::shape::next_field(system, callee, at)?;
            i += 1;
        }
        let end = self.label();
        let saved = self.inline_return;
        self.inline_return = Some(InlineReturn {
            end,
            dest,
            dest_slot,
            ty,
            mark,
        });
        if (self.inline_depth as usize) < self.inline_stack.len() {
            self.inline_stack[self.inline_depth as usize] = root;
        }
        let saved_vt_cache = self.valid_tag_cache;
        let saved_vt_count = self.valid_tag_count;
        self.valid_tag_count = 0;
        self.inline_depth += 1;
        if let Some(si) = dest_slot {
            self.sret_slot = Some((si, ty));
            self.sret_used = false;
        }
        let v = self.body(system, callee, out, body, ty, report);
        let body_wrote_dest = dest_slot.is_some() && self.sret_used;
        self.sret_slot = None;
        self.inline_depth -= 1;
        self.valid_tag_cache = saved_vt_cache;
        self.valid_tag_count = saved_vt_count;
        self.inline_return = saved;
        let mut v = v?;
        if v != Value::Never {
            if self.scope_owns(system, mark)? {
                if !body_wrote_dest {
                    v = self.kept(system, out, v, ty)?;
                }
                self.release_scope(system, out, mark)?;
            }
            if has_value && !body_wrote_dest {
                self.copy_to(system, out, dest, v, ty)?;
            }
        }
        self.put_label(system, out, end)?;
        self.line(system, out, &[b"scope-pop"])?;
        self.scope.leave(mark);
        self.scope.set_floor(scope_floor);
        self.check.typed.leave(typed_mark);
        self.check.typed.set_floor(typed_floor);
        self.sret_used = caller_sret;
        Ok(dest)
    }

    pub(super) fn inline_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        root: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let mut values = [Value::Unit; 64];
        let mut types = [UNKNOWN; 64];
        let mut used = [true; 64];
        let head = nodes.get(system, node.first)?;
        let n = if self.inline_depth == 0 {
            let mut store = self.inlines.take();
            let res = match store.as_mut() {
                Some(s) => self.inline_param_types(system, s, root, &mut types, &mut used),
                None => Ok(0),
            };
            self.inlines = store;
            res?
        } else {
            self.inline_param_types(system, nodes, root, &mut types, &mut used)?
        };
        let saved_sret = self.sret_slot.take();
        let mut arg_slots: [Option<u32>; 64] = [None; 64];
        let mut arg = head.next;
        let mut count = 0;
        while arg != NO_NODE && count < n {
            if !used[count] && self.is_side_effect_free(system, nodes, arg, 0)? {
                values[count] = Value::Unit;
            } else if used[count]
                && types[count] != UNKNOWN
                && self.class(system, types[count])? == b"memory"
                && !self.check.types.holds_owner(system, types[count])?
            {
                let info = self.info(system, types[count])?;
                let (si, addr) = self.temporary_slot(system, out, info.size, info.align)?;
                if let Some(slot_i) = si {
                    arg_slots[count] = Some(slot_i);
                    self.sret_slot = Some((slot_i, types[count]));
                    self.sret_used = false;
                    let v = self.expression(system, nodes, out, arg, types[count], report)?;
                    let wrote = self.sret_used;
                    self.sret_slot = None;
                    self.sret_used = false;
                    if v == Value::Never {
                        return Ok(Value::Never);
                    }
                    if !wrote {
                        let mut sk = Key::new();
                        self.scope.slot_name(slot_i, &mut sk);
                        self.store(system, out, &sk, types[count], v)?;
                    }
                    values[count] = Value::Addr(addr);
                } else {
                    let v = self.expression(system, nodes, out, arg, types[count], report)?;
                    values[count] = self.kept(system, out, v, types[count])?;
                }
            } else {
                let v = self.expression(system, nodes, out, arg, types[count], report)?;
                if !used[count] {
                    self.discard(system, nodes, out, arg, v, report)?;
                    values[count] = Value::Unit;
                } else {
                    values[count] = self.kept(system, out, v, types[count])?;
                }
            }
            arg = nodes.get(system, arg)?.next;
            count += 1;
        }
        let mut taken = if self.inline_depth == 0 {
            self.inlines.take()
        } else {
            None
        };
        self.sret_slot = saved_sret;
        let v = match taken.as_mut() {
            Some(store) => self.inline_body(
                system, store, out, index, root, &values, &arg_slots, count, report,
            ),
            None => self.inline_body(
                system, nodes, out, index, root, &values, &arg_slots, count, report,
            ),
        };
        if taken.is_some() {
            self.inlines = taken;
            let (why, w) = self.inline_failed;
            if why != 0 {
                self.inline_failed = (0, 0);
                let mut t = [0u8; NAME_BYTES];
                let tl = self.check.spelling(system, w, &mut t)?;
                return self.inline_error(system, nodes, report, index, why, &t[..tl]);
            }
        }
        v
    }

    pub(super) fn inline_error(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        index: u32,
        why: u8,
        name: &[u8],
    ) -> Result<Value, Error> {
        let mut m = crate::shape::message::Message::new();
        m.put(b"`").put(name);
        if why == 1 {
            m.put(b"` is {:inline :always}, but its body comes after this call; define it before");
        } else if why == 3 {
            m.put(b"` is {:inline :always} and calls itself, which cannot be inlined");
        } else {
            m.put(b"` is {:inline :always}, but inlining it nests more than 16 deep (is it recursive?)");
        }
        report.error(system, nodes, b"E009", index, m.get());
        Ok(Value::Unit)
    }

    pub(super) fn inline_param_types(
        &mut self,
        system: &mut System,
        callee: &mut Nodes,
        root: u32,
        types: &mut [crate::types::info::Ty; 64],
        used: &mut [bool; 64],
    ) -> Result<usize, Error> {
        let mut n = 0;
        let defun = callee.get(system, root)?;
        let name = callee.get(system, defun.first)?.next;
        let attrs = callee.get(system, name)?.next;
        let params_idx = callee.get(system, attrs)?.next;
        let result_idx = callee.get(system, params_idx)?.next;
        let body_first = callee.get(system, result_idx)?.next;
        let mut at = callee.get(system, params_idx)?.first;
        let mut t = [0u8; NAME_BYTES];
        while at != NO_NODE && n < 64 {
            let pn = callee.get(system, at)?;
            let pl = text(system, callee, &pn, &mut t)?;
            let pty = self.parse_type(system, callee, pn.next)?;
            types[n] = pty;
            let owns = self.check.types.holds_owner(system, pty)?;
            used[n] =
                owns || Lower::inline_param_use(system, callee, body_first, &t[..pl], 0)? != 0;
            n += 1;
            at = crate::shape::shape::next_field(system, callee, at)?;
        }
        Ok(n)
    }

    fn inline_param_use(
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        name: &[u8],
        depth: u32,
    ) -> Result<u8, Error> {
        if depth > 64 {
            return Ok(2);
        }
        let mut usage = 0u8;
        let mut at = first;
        let mut t = [0u8; NAME_BYTES];
        while at != NO_NODE {
            let n = nodes.get(system, at)?;
            if n.kind == Kind::Symbol {
                let l = text(system, nodes, &n, &mut t)?;
                if &t[..l] == name && usage < 1 {
                    usage = 1;
                }
            } else if n.kind == Kind::List && n.first != NO_NODE {
                let h = nodes.get(system, n.first)?;
                let mut needs_direct = false;
                let mut needs_any = false;
                if n.bracket == Bracket::Round && h.kind == Kind::Symbol {
                    let hl = text(system, nodes, &h, &mut t)?;
                    let hw = &t[..hl];
                    if hw == b"loc" {
                        at = n.next;
                        continue;
                    }
                    if hw == b"set!"
                        || hw == b"addr-of"
                        || hw == b"borrow"
                        || hw == b"borrow-mut"
                        || hw == b"move"
                        || hw == b"forget"
                        || hw == b"field"
                        || hw == b"index"
                        || hw == b"slice"
                    {
                        needs_direct = true;
                    } else if hw == b"asm" || hw == b"asm-operands" {
                        needs_any = true;
                    }
                }
                if needs_direct && h.next != NO_NODE {
                    let arg = nodes.get(system, h.next)?;
                    if arg.kind == Kind::Symbol {
                        let al = text(system, nodes, &arg, &mut t)?;
                        if &t[..al] == name {
                            return Ok(2);
                        }
                    }
                }
                let sub = Lower::inline_param_use(system, nodes, n.first, name, depth + 1)?;
                if sub != 0 && needs_any {
                    return Ok(2);
                }
                if sub > usage {
                    usage = sub;
                    if usage == 2 {
                        return Ok(2);
                    }
                }
            }
            at = n.next;
        }
        Ok(usage)
    }

    pub(super) fn inline_return_statement(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let r = match self.inline_return {
            Some(r) => r,
            None => return Ok(Value::Never),
        };
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        if head.next != NO_NODE
            && let Value::Addr(dst) = r.dest
            && !self.scope_owns(system, r.mark)?
        {
            let mut inner = head.next;
            let vn0 = nodes.get(system, inner)?;
            if vn0.kind == Kind::List && vn0.children == 3 {
                let vh0 = nodes.get(system, vn0.first)?;
                if nodes.is(system, &vh0, b"the")? {
                    inner = vn0.last;
                }
            }
            let in_node = nodes.get(system, inner)?;
            if in_node.kind == Kind::List && in_node.first != NO_NODE {
                let ih = nodes.get(system, in_node.first)?;
                if nodes.is(system, &ih, b"make")?
                    && self.type_of(system, nodes, inner, r.ty, report)? == r.ty
                {
                    let info = self.info(system, r.ty)?;
                    if info.size > 0
                        && (info.shape == crate::types::info::Shape::Record
                            || info.shape == crate::types::info::Shape::Union
                            || info.shape == crate::types::info::Shape::Array
                            || info.shape == crate::types::info::Shape::Tuple)
                    {
                        self.zero_fill(system, out, dst, info.size, info.align)?;
                        if self
                            .make_into(system, nodes, out, dst, 0, r.ty, inner, &in_node, report)?
                        {
                            self.jump(system, out, r.end)?;
                        }
                        return Ok(Value::Never);
                    }
                }
            }
        }
        let mut v = Value::Unit;
        let mut wrote_dest = false;
        if head.next != NO_NODE {
            if let Some(si) = r.dest_slot {
                self.sret_slot = Some((si, r.ty));
                self.sret_used = false;
            }
            v = self.expression(system, nodes, out, head.next, r.ty, report)?;
            wrote_dest = r.dest_slot.is_some() && self.sret_used;
            self.sret_slot = None;
            if v == Value::Never {
                return Ok(Value::Never);
            }
        }
        if self.scope_owns(system, r.mark)? {
            if !wrote_dest {
                v = self.kept(system, out, v, r.ty)?;
            }
            self.release_scope(system, out, r.mark)?;
        }
        if r.dest != Value::Unit && !wrote_dest {
            self.copy_to(system, out, r.dest, v, r.ty)?;
        }
        self.jump(system, out, r.end)?;
        Ok(Value::Never)
    }

    pub(super) fn inline_root(
        &mut self,
        system: &mut System,
        h: &[u8],
    ) -> Result<Option<(u32, u8)>, Error> {
        let id = match self.check.spelled_as(system, h)? {
            Some(id) => id,
            None => return Ok(None),
        };
        let mut i = self.inline_count;
        while i > 0 {
            i -= 1;
            if self.inline_names[i].0 == id {
                return Ok(Some((self.inline_names[i].1, self.inline_names[i].2)));
            }
        }
        Ok(None)
    }

    fn inline_sig_known(
        &mut self,
        system: &mut System,
        store: &mut Nodes,
        root: u32,
        rflags: u8,
    ) -> Result<bool, Error> {
        if rflags & 128 != 0 {
            return Ok(false);
        }
        let defun = store.get(system, root)?;
        let name = store.get(system, defun.first)?.next;
        let attrs = store.get(system, name)?.next;
        let params_idx = store.get(system, attrs)?.next;
        let result_idx = store.get(system, params_idx)?.next;
        let rty = self.parse_type(system, store, result_idx)?;
        if rty == UNKNOWN || self.info(system, rty)?.shape == Shape::Lease {
            return Ok(false);
        }
        let mut at = store.get(system, params_idx)?.first;
        if rty != UNIT && at != NO_NODE && (rflags & 16 != 0) && (rflags & 4 == 0) {
            return Ok(false);
        }
        while at != NO_NODE {
            let ty_idx = store.get(system, at)?.next;
            if ty_idx == NO_NODE {
                return Ok(false);
            }
            let pty = self.parse_type(system, store, ty_idx)?;
            if pty == UNKNOWN || (rty != UNIT && self.info(system, pty)?.shape == Shape::Lease) {
                return Ok(false);
            }
            at = crate::shape::shape::next_field(system, store, at)?;
        }
        Ok(true)
    }

    fn is_bare_trap(
        system: &mut System,
        nodes: &mut Nodes,
        idx: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if idx == NO_NODE || depth > 8 {
            return Ok(false);
        }
        let n = nodes.get(system, idx)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(false);
        }
        let hd = nodes.get(system, n.first)?;
        let mut t = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &hd, &mut t)?;
        let h = &t[..hl];
        if h == b"trap" && hd.next == NO_NODE {
            return Ok(true);
        }
        if h == b"begin" {
            let mut single = NO_NODE;
            let mut scan = hd.next;
            while scan != NO_NODE {
                let sn = nodes.get(system, scan)?;
                let mut skip = false;
                if sn.kind == Kind::List && sn.first != NO_NODE {
                    let sh = nodes.get(system, sn.first)?;
                    let shl = text(system, nodes, &sh, &mut t)?;
                    if &t[..shl] == b"loc" || (&t[..shl] == b"begin" && sh.next == NO_NODE) {
                        skip = true;
                    }
                }
                if !skip {
                    if single != NO_NODE {
                        return Ok(false);
                    }
                    single = scan;
                }
                scan = sn.next;
            }
            if single != NO_NODE {
                return Lower::is_bare_trap(system, nodes, single, depth + 1);
            }
        }
        Ok(false)
    }

    fn is_bool_param_test(
        system: &mut System,
        nodes: &mut Nodes,
        idx: u32,
        param: &[u8],
        negated: bool,
        depth: u8,
    ) -> Result<bool, Error> {
        if idx == NO_NODE || depth > 8 {
            return Ok(false);
        }
        let n = nodes.get(system, idx)?;
        let mut t = [0u8; NAME_BYTES];
        if n.kind == Kind::Symbol {
            let l = text(system, nodes, &n, &mut t)?;
            return Ok(!negated && &t[..l] == param);
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(false);
        }
        let hd = nodes.get(system, n.first)?;
        let hl = text(system, nodes, &hd, &mut t)?;
        let h = &t[..hl];
        if h == b"not" && hd.next != NO_NODE {
            return Lower::is_bool_param_test(system, nodes, hd.next, param, !negated, depth + 1);
        }
        if (h == b"eq" || h == b"ne") && hd.next != NO_NODE {
            let a = hd.next;
            let b = nodes.get(system, a)?.next;
            if b != NO_NODE && Lower::is_zero_atom(system, nodes, b)? {
                let flip = h == b"eq";
                return Lower::is_bool_param_test(
                    system,
                    nodes,
                    a,
                    param,
                    if flip { !negated } else { negated },
                    depth + 1,
                );
            }
        }
        if h == b"if" && hd.next != NO_NODE {
            let c = hd.next;
            let t_arm = nodes.get(system, c)?.next;
            let e_arm = if t_arm != NO_NODE {
                nodes.get(system, t_arm)?.next
            } else {
                NO_NODE
            };
            if t_arm != NO_NODE
                && e_arm != NO_NODE
                && Lower::is_one_atom(system, nodes, t_arm)?
                && Lower::is_zero_atom(system, nodes, e_arm)?
            {
                return Lower::is_bool_param_test(system, nodes, c, param, negated, depth + 1);
            }
        }
        Ok(false)
    }

    fn is_cold_cond_trap(
        system: &mut System,
        nodes: &mut Nodes,
        params_at: u32,
        body_first: u32,
    ) -> Result<u8, Error> {
        let p0 = nodes.get(system, params_at)?.first;
        if p0 == NO_NODE {
            return Ok(0);
        }
        let p1 = crate::shape::shape::next_field(system, nodes, p0)?;
        if p1 == NO_NODE {
            return Ok(0);
        }
        let p1n = nodes.get(system, p1)?;
        if p1n.kind != Kind::Symbol || p1n.next == NO_NODE {
            return Ok(0);
        }
        let p1ty = nodes.get(system, p1n.next)?;
        if !nodes.is(system, &p1ty, b"bool")? {
            return Ok(0);
        }
        let mut p1t = [0u8; NAME_BYTES];
        let p1l = text(system, nodes, &p1n, &mut p1t)?;
        let mut cur = body_first;
        let mut depth = 0u8;
        let mut t = [0u8; NAME_BYTES];
        while depth < 8 {
            let mut single = NO_NODE;
            let mut scan = cur;
            while scan != NO_NODE {
                let n = nodes.get(system, scan)?;
                let mut skip = false;
                if n.kind == Kind::List && n.first != NO_NODE {
                    let hd = nodes.get(system, n.first)?;
                    let hl = text(system, nodes, &hd, &mut t)?;
                    let h = &t[..hl];
                    if h == b"loc"
                        || (h == b"begin" && hd.next == NO_NODE)
                        || (h == b"return" && hd.next == NO_NODE)
                    {
                        skip = true;
                    }
                }
                if !skip {
                    if single != NO_NODE {
                        return Ok(0);
                    }
                    single = scan;
                }
                scan = n.next;
            }
            if single == NO_NODE {
                return Ok(0);
            }
            let sn = nodes.get(system, single)?;
            if sn.kind != Kind::List || sn.first == NO_NODE {
                return Ok(0);
            }
            let hd = nodes.get(system, sn.first)?;
            let hl = text(system, nodes, &hd, &mut t)?;
            let h = &t[..hl];
            if h == b"begin" {
                cur = hd.next;
                depth += 1;
                continue;
            }
            if h == b"unsafe" && hd.next != NO_NODE {
                cur = nodes.get(system, hd.next)?.next;
                depth += 1;
                continue;
            }
            if h == b"let" && hd.next != NO_NODE {
                let binds = nodes.get(system, hd.next)?;
                if binds.kind != Kind::List {
                    return Ok(0);
                }
                let mut b = binds.first;
                while b != NO_NODE {
                    let init_at = nodes.get(system, b)?.next;
                    if init_at == NO_NODE {
                        return Ok(0);
                    }
                    let mut val_at = init_at;
                    let init0 = nodes.get(system, val_at)?;
                    if init0.kind == Kind::List && init0.first != NO_NODE {
                        let ih = nodes.get(system, init0.first)?;
                        if nodes.is(system, &ih, b"the")? && ih.next != NO_NODE {
                            let inner = nodes.get(system, ih.next)?.next;
                            if inner != NO_NODE {
                                val_at = inner;
                            }
                        }
                    }
                    let init = nodes.get(system, val_at)?;
                    if init.kind != Kind::Symbol
                        && init.kind != Kind::Integer
                        && init.kind != Kind::Boolean
                    {
                        return Ok(0);
                    }
                    b = crate::shape::shape::next_pair(system, nodes, b)?;
                }
                cur = binds.next;
                depth += 1;
                continue;
            }
            if h == b"if" && hd.next != NO_NODE {
                let cond = hd.next;
                let then_arm = nodes.get(system, cond)?.next;
                if then_arm == NO_NODE || nodes.get(system, then_arm)?.next != NO_NODE {
                    return Ok(0);
                }
                if !Lower::is_bool_param_test(system, nodes, cond, &p1t[..p1l], true, 0)? {
                    return Ok(0);
                }
                if Lower::is_bare_trap(system, nodes, then_arm, 0)? {
                    return Ok(64);
                }
                return Ok(32);
            }
            return Ok(0);
        }
        Ok(0)
    }

    fn is_empty_seq(
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if depth > 16 {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        let mut cur = first;
        while cur != NO_NODE {
            let cn = nodes.get(system, cur)?;
            if cn.kind != Kind::List || cn.first == NO_NODE {
                return Ok(false);
            }
            let hd = nodes.get(system, cn.first)?;
            let hl = text(system, nodes, &hd, &mut t)?;
            if &t[..hl] == b"loc" {
                cur = cn.next;
                continue;
            }
            if &t[..hl] == b"return" && hd.next == NO_NODE {
                return Ok(true);
            }
            if &t[..hl] == b"begin" {
                if !Lower::is_empty_seq(system, nodes, hd.next, depth + 1)? {
                    return Ok(false);
                }
                cur = cn.next;
                continue;
            }
            if &t[..hl] == b"unsafe" {
                let mut sub = hd.next;
                if sub != NO_NODE {
                    let sn = nodes.get(system, sub)?;
                    if sn.kind == Kind::List && sn.bracket == Bracket::Curly {
                        sub = sn.next;
                    }
                }
                if !Lower::is_empty_seq(system, nodes, sub, depth + 1)? {
                    return Ok(false);
                }
                cur = cn.next;
                continue;
            }
            return Ok(false);
        }
        Ok(true)
    }

    fn is_one_atom(system: &mut System, nodes: &mut Nodes, idx: u32) -> Result<bool, Error> {
        let n = nodes.get(system, idx)?;
        if n.kind == Kind::Integer && n.value == 1 && !n.negative {
            return Ok(true);
        }
        if n.kind == Kind::List && n.first != NO_NODE {
            let hd = nodes.get(system, n.first)?;
            if nodes.is(system, &hd, b"the")? && hd.next != NO_NODE {
                let val = nodes.get(system, hd.next)?.next;
                if val != NO_NODE {
                    return Lower::is_one_atom(system, nodes, val);
                }
            }
        }
        Ok(false)
    }

    fn is_pre_inline_leaf(
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        pnames: &[[u8; NAME_BYTES]; 6],
        plens: &[usize; 6],
        pcount: usize,
        own_name: &[u8],
    ) -> Result<u8, Error> {
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        let mut cur = first;
        while cur != NO_NODE {
            if sp >= stack.len() {
                return Ok(0);
            }
            stack[sp] = cur;
            sp += 1;
            cur = nodes.get(system, cur)?.next;
        }
        let mut count = 0usize;
        let mut cxx_calls = 0usize;
        let mut has_global = false;
        let mut lnames = [[0u8; NAME_BYTES]; 4];
        let mut llens = [0usize; 4];
        let mut lcount = 0usize;
        let mut t = [0u8; NAME_BYTES];
        while sp > 0 {
            sp -= 1;
            let idx = stack[sp];
            count += 1;
            if count > 48 {
                return Ok(0);
            }
            let n = nodes.get(system, idx)?;
            if n.kind == Kind::Symbol {
                let l = text(system, nodes, &n, &mut t)?;
                let sym = &t[..l];
                if sym == b"nil" || sym == b"true" || sym == b"false" {
                    continue;
                }
                let mut found = false;
                let mut pi = 0;
                while pi < pcount {
                    if sym == &pnames[pi][..plens[pi]] {
                        found = true;
                        break;
                    }
                    pi += 1;
                }
                if !found {
                    let mut li = 0;
                    while li < lcount {
                        if sym == &lnames[li][..llens[li]] {
                            found = true;
                            break;
                        }
                        li += 1;
                    }
                }
                if !found {
                    has_global = true;
                }
                continue;
            }
            if n.kind != Kind::List || n.first == NO_NODE {
                continue;
            }
            if n.bracket != Bracket::Round {
                return Ok(0);
            }
            let hd = nodes.get(system, n.first)?;
            let hl = text(system, nodes, &hd, &mut t)?;
            let h = &t[..hl];
            if h == b"loc" {
                count -= 1;
                continue;
            }
            let mut ch = hd.next;
            let is_builtin = match h {
                b"return"
                | b"begin"
                | b"if"
                | b"set!"
                | b"deref"
                | b"addr-of"
                | b"index"
                | b"borrow"
                | b"borrow-mut"
                | b"move"
                | b"add"
                | b"add.wrap"
                | b"add.trap"
                | b"sub"
                | b"sub.wrap"
                | b"sub.trap"
                | b"mul"
                | b"mul.wrap"
                | b"mul.trap"
                | b"div"
                | b"div.trap"
                | b"rem"
                | b"rem.trap"
                | b"shl"
                | b"shl.wrap"
                | b"shl.trap"
                | b"shr"
                | b"shr.wrap"
                | b"shr.trap"
                | b"and"
                | b"or"
                | b"xor"
                | b"not"
                | b"bit-not"
                | b"neg"
                | b"eq"
                | b"ne"
                | b"lt"
                | b"le"
                | b"gt"
                | b"ge"
                | b"cap-address"
                | b"cap-base"
                | b"cap-length"
                | b"cap-top"
                | b"cap-perms"
                | b"cap-tag"
                | b"cap-valid?"
                | b"cap-type"
                | b"cap-set-address"
                | b"cap-with-address"
                | b"cap-add"
                | b"cap-set-bounds"
                | b"cap-set-bounds-exact"
                | b"cap-narrow"
                | b"cap-narrow-round"
                | b"cap-clear-tag"
                | b"cap-and-perms"
                | b"cap-offset"
                | b"cap-subset"
                | b"cap-subset?"
                | b"cap-is-equal-exact"
                | b"cap-equal-exact"
                | b"representable-mask"
                | b"representable-length"
                | b"unreachable" => true,
                b"uninit" | b"sizeof" => {
                    continue;
                }
                b"let" => {
                    if ch == NO_NODE {
                        return Ok(0);
                    }
                    let bn = nodes.get(system, ch)?;
                    if bn.kind != Kind::List || bn.bracket != Bracket::Square {
                        return Ok(0);
                    }
                    let mut bat = bn.first;
                    while bat != NO_NODE {
                        let val_at = nodes.get(system, bat)?.next;
                        if val_at == NO_NODE {
                            return Ok(0);
                        }
                        let (name_at, _, is_ghost) =
                            crate::shape::shape::binding_name_any(system, nodes, bat)?;
                        if !is_ghost {
                            if lcount >= lnames.len() {
                                return Ok(0);
                            }
                            let nm = nodes.get(system, name_at)?;
                            let nl = text(system, nodes, &nm, &mut t)?;
                            lnames[lcount][..nl].copy_from_slice(&t[..nl]);
                            llens[lcount] = nl;
                            lcount += 1;
                            if sp >= stack.len() {
                                return Ok(0);
                            }
                            stack[sp] = val_at;
                            sp += 1;
                        }
                        bat = crate::shape::shape::next_pair(system, nodes, bat)?;
                    }
                    ch = bn.next;
                    true
                }
                b"make" => {
                    if ch != NO_NODE {
                        let mut arg = nodes.get(system, ch)?.next;
                        while arg != NO_NODE {
                            let an = nodes.get(system, arg)?;
                            if an.kind == Kind::List && an.bracket == Bracket::Curly {
                                let mut mk = an.first;
                                while mk != NO_NODE {
                                    let mv = nodes.get(system, mk)?.next;
                                    if mv == NO_NODE {
                                        break;
                                    }
                                    if sp >= stack.len() {
                                        return Ok(0);
                                    }
                                    stack[sp] = mv;
                                    sp += 1;
                                    mk = nodes.get(system, mv)?.next;
                                }
                            } else {
                                if sp >= stack.len() {
                                    return Ok(0);
                                }
                                stack[sp] = arg;
                                sp += 1;
                            }
                            arg = an.next;
                        }
                    }
                    continue;
                }
                b"the" | b"cast" => {
                    if ch != NO_NODE {
                        ch = nodes.get(system, ch)?.next;
                    }
                    true
                }
                b"unsafe" | b"meta" => {
                    if ch != NO_NODE {
                        let cn = nodes.get(system, ch)?;
                        if cn.kind == Kind::List && cn.bracket == Bracket::Curly {
                            ch = cn.next;
                        }
                    }
                    true
                }
                b"field" => {
                    if ch != NO_NODE {
                        if sp >= stack.len() {
                            return Ok(0);
                        }
                        stack[sp] = ch;
                        sp += 1;
                    }
                    continue;
                }
                _ => {
                    if h.starts_with(b"cxx/") && h != own_name && cxx_calls < 4 {
                        cxx_calls += 1;
                        true
                    } else {
                        false
                    }
                }
            };
            if !is_builtin {
                return Ok(0);
            }
            while ch != NO_NODE {
                if sp >= stack.len() {
                    return Ok(0);
                }
                stack[sp] = ch;
                sp += 1;
                ch = nodes.get(system, ch)?.next;
            }
        }
        if count == 0 {
            Ok(0)
        } else {
            let base = if cxx_calls > 0 || has_global { 2 } else { 1 };
            Ok(if lcount > 0 { base | 4 } else { base })
        }
    }

    pub(super) fn is_private_defn(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<bool, Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let attrs_at = nodes.get(system, name)?.next;
        if attrs_at == NO_NODE {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        match crate::shape::shape::attr_text(system, nodes, attrs_at, b":private", &mut t)? {
            Some(n) => Ok(&t[..n] == b"true"),
            None => Ok(false),
        }
    }

    fn is_pure_this_ctor(
        system: &mut System,
        nodes: &mut Nodes,
        params_at: u32,
        first: u32,
    ) -> Result<bool, Error> {
        let p0 = nodes.get(system, params_at)?.first;
        if p0 == NO_NODE {
            return Ok(false);
        }
        let p0n = nodes.get(system, p0)?;
        let mut p0t = [0u8; NAME_BYTES];
        let p0l = text(system, nodes, &p0n, &mut p0t)?;
        let mut t = [0u8; NAME_BYTES];
        let mut cur = first;
        let mut sets = 0usize;
        while cur != NO_NODE {
            let n = nodes.get(system, cur)?;
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(false);
            }
            let hd = nodes.get(system, n.first)?;
            let hl = text(system, nodes, &hd, &mut t)?;
            let h = &t[..hl];
            if h == b"loc"
                || (h == b"begin" && hd.next == NO_NODE)
                || (h == b"return" && hd.next == NO_NODE)
            {
                cur = n.next;
                continue;
            }
            if h != b"set!" || hd.next == NO_NODE {
                return Ok(false);
            }
            let place = nodes.get(system, hd.next)?;
            let rhs_idx = place.next;
            if rhs_idx == NO_NODE || nodes.get(system, rhs_idx)?.next != NO_NODE {
                return Ok(false);
            }
            let rhs = nodes.get(system, rhs_idx)?;
            match rhs.kind {
                Kind::Symbol | Kind::Integer | Kind::Boolean | Kind::Character | Kind::Decimal => {}
                _ => return Ok(false),
            }
            if place.kind != Kind::List || place.first == NO_NODE {
                return Ok(false);
            }
            let pf = nodes.get(system, place.first)?;
            let pfl = text(system, nodes, &pf, &mut t)?;
            if &t[..pfl] != b"field" || pf.next == NO_NODE {
                return Ok(false);
            }
            let deref = nodes.get(system, pf.next)?;
            if deref.kind != Kind::List || deref.first == NO_NODE {
                return Ok(false);
            }
            let dh = nodes.get(system, deref.first)?;
            let dhl = text(system, nodes, &dh, &mut t)?;
            if &t[..dhl] != b"deref" || dh.next == NO_NODE {
                return Ok(false);
            }
            let target = nodes.get(system, dh.next)?;
            if target.kind != Kind::Symbol {
                return Ok(false);
            }
            let tl = text(system, nodes, &target, &mut t)?;
            if t[..tl] != p0t[..p0l] {
                return Ok(false);
            }
            sets += 1;
            cur = n.next;
        }
        Ok(sets > 0)
    }

    pub(super) fn is_side_effect_free(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if depth > 12 || index == NO_NODE {
            return Ok(false);
        }
        let n = nodes.get(system, index)?;
        match n.kind {
            Kind::Integer
            | Kind::Decimal
            | Kind::Boolean
            | Kind::Character
            | Kind::Text
            | Kind::Symbol => Ok(true),
            Kind::List => {
                if n.first == NO_NODE {
                    return Ok(true);
                }
                let hd = nodes.get(system, n.first)?;
                let mut t = [0u8; NAME_BYTES];
                let hl = text(system, nodes, &hd, &mut t)?;
                let h = &t[..hl];
                if h == b"the" || h == b"cast" || h == b"bitcast" {
                    let arg = nodes.get(system, hd.next)?.next;
                    return self.is_side_effect_free(system, nodes, arg, depth + 1);
                }
                if h == b"addr"
                    || h == b"addr-of"
                    || h == b"borrow"
                    || h == b"borrow-mut"
                    || h == b"field"
                    || h == b"not"
                    || h == b"neg"
                    || h == b"bit-not"
                {
                    return self.is_side_effect_free(system, nodes, hd.next, depth + 1);
                }
                if h == b"index" && hd.next != NO_NODE {
                    let base = hd.next;
                    let idx = nodes.get(system, base)?.next;
                    if idx != NO_NODE && Lower::is_zero_atom(system, nodes, idx)? {
                        return self.is_side_effect_free(system, nodes, base, depth + 1);
                    }
                    return Ok(false);
                }
                if h == b"eq"
                    || h == b"ne"
                    || h == b"lt"
                    || h == b"le"
                    || h == b"gt"
                    || h == b"ge"
                    || h == b"add.wrap"
                    || h == b"sub.wrap"
                    || h == b"bit-and"
                    || h == b"bit-or"
                    || h == b"bit-xor"
                    || h == b"and"
                    || h == b"or"
                {
                    let mut cur = hd.next;
                    while cur != NO_NODE {
                        if !self.is_side_effect_free(system, nodes, cur, depth + 1)? {
                            return Ok(false);
                        }
                        cur = nodes.get(system, cur)?.next;
                    }
                    return Ok(true);
                }
                if let Some((root, flags)) = self.inline_root(system, h)? {
                    let mut pure_call = flags & 2 != 0;
                    if !pure_call && flags & 4 != 0 && root != NO_NODE {
                        let mut cname = [0u8; NAME_BYTES];
                        let cl = if self.inline_depth == 0 {
                            let mut store = self.inlines.take();
                            let res = match store.as_mut() {
                                Some(s) => {
                                    let defun = s.get(system, root)?;
                                    let nm = s.get(system, defun.first)?.next;
                                    let at = s.get(system, nm)?.next;
                                    let pa = s.get(system, at)?.next;
                                    let rt = s.get(system, pa)?.next;
                                    let bf = s.get(system, rt)?.next;
                                    Lower::pure_value_ctor_callee(system, s, bf, &mut cname)
                                }
                                None => Ok(None),
                            };
                            self.inlines = store;
                            res?
                        } else {
                            let defun = nodes.get(system, root)?;
                            let nm = nodes.get(system, defun.first)?.next;
                            let at = nodes.get(system, nm)?.next;
                            let pa = nodes.get(system, at)?.next;
                            let rt = nodes.get(system, pa)?.next;
                            let bf = nodes.get(system, rt)?.next;
                            Lower::pure_value_ctor_callee(system, nodes, bf, &mut cname)?
                        };
                        if let Some(cl) = cl
                            && let Some((_, cflags)) = self.inline_root(system, &cname[..cl])?
                            && cflags & 8 != 0
                        {
                            pure_call = true;
                        }
                    }
                    if pure_call {
                        let mut cur = hd.next;
                        while cur != NO_NODE {
                            if !self.is_side_effect_free(system, nodes, cur, depth + 1)? {
                                return Ok(false);
                            }
                            cur = nodes.get(system, cur)?.next;
                        }
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            _ => Ok(false),
        }
    }

    fn is_tiny_inline_body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        self_name: &[u8],
        allow_let: bool,
        allow_if: bool,
    ) -> Result<bool, Error> {
        self.is_tiny_inline_body_with(system, nodes, first, self_name, allow_let, allow_if, false)
    }

    fn is_tiny_inline_body_with(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        self_name: &[u8],
        allow_let: bool,
        allow_if: bool,
        trap_only: bool,
    ) -> Result<bool, Error> {
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        let mut cur = first;
        while cur != NO_NODE {
            if sp >= stack.len() {
                return Ok(false);
            }
            stack[sp] = cur;
            sp += 1;
            cur = nodes.get(system, cur)?.next;
        }
        let limit = 32usize;
        let mut count = 0usize;
        let mut t = [0u8; NAME_BYTES];
        while sp > 0 {
            sp -= 1;
            let idx = stack[sp];
            count += 1;
            if count > limit {
                return Ok(false);
            }
            let n = nodes.get(system, idx)?;
            if n.kind == Kind::Text || n.kind == Kind::Bytes {
                return Ok(false);
            }
            if n.kind == Kind::List && n.first != NO_NODE {
                if n.bracket == Bracket::Curly {
                    let mut ch = n.first;
                    while ch != NO_NODE {
                        if sp >= stack.len() {
                            return Ok(false);
                        }
                        stack[sp] = ch;
                        sp += 1;
                        ch = nodes.get(system, ch)?.next;
                    }
                    continue;
                }
                let hd = nodes.get(system, n.first)?;
                let hl = text(system, nodes, &hd, &mut t)?;
                let h = &t[..hl];
                if h == b"loc" {
                    count -= 1;
                    continue;
                }
                if !trap_only
                    && h.starts_with(b"cxx/")
                    && let Some((_, flags)) = self.inline_root(system, h)?
                    && flags & 2 != 0
                {
                    count -= 1;
                    continue;
                }
                if !self_name.is_empty() && h == self_name {
                    return Ok(false);
                }
                if h == b"while"
                    || h == b"loop"
                    || h == b"tagbody"
                    || h == b"asm"
                    || h == b"cond"
                    || h == b"match"
                    || h == b"switch"
                    || h == b"bytes"
                    || h == b"include-bytes"
                    || (!allow_if && h == b"if")
                    || (!allow_let && h == b"let")
                {
                    return Ok(false);
                }
                if trap_only
                    && h != b"if"
                    && h != b"trap"
                    && h != b"begin"
                    && h != b"unsafe"
                    && h != b"return"
                    && h != b"the"
                    && h != b"cast"
                    && h != b"eq"
                    && h != b"ne"
                    && h != b"lt"
                    && h != b"le"
                    && h != b"gt"
                    && h != b"ge"
                    && h != b"not"
                    && h != b"and"
                    && h != b"or"
                {
                    return Ok(false);
                }
                let mut ch = hd.next;
                if h == b"begin" || h == b"return" {
                    count -= 1;
                } else if (h == b"unsafe" || h == b"meta") && ch != NO_NODE {
                    count -= 1;
                    let cn = nodes.get(system, ch)?;
                    if cn.kind == Kind::List && cn.bracket == Bracket::Curly {
                        ch = cn.next;
                    }
                } else if (h == b"the" || h == b"cast" || h == b"make") && ch != NO_NODE {
                    count -= 1;
                    ch = nodes.get(system, ch)?.next;
                }
                while ch != NO_NODE {
                    if sp >= stack.len() {
                        return Ok(false);
                    }
                    stack[sp] = ch;
                    sp += 1;
                    ch = nodes.get(system, ch)?.next;
                }
            }
        }
        Ok(count > 0)
    }

    fn is_zero_atom(system: &mut System, nodes: &mut Nodes, idx: u32) -> Result<bool, Error> {
        let n = nodes.get(system, idx)?;
        if n.kind == Kind::Integer && n.value == 0 {
            return Ok(true);
        }
        if n.kind == Kind::Boolean && n.value == 0 {
            return Ok(true);
        }
        if n.kind == Kind::List && n.first != NO_NODE {
            let hd = nodes.get(system, n.first)?;
            if nodes.is(system, &hd, b"the")? && hd.next != NO_NODE {
                let val = nodes.get(system, hd.next)?.next;
                if val != NO_NODE {
                    return Lower::is_zero_atom(system, nodes, val);
                }
            }
        }
        Ok(false)
    }

    pub(super) fn keep_inline(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        flags: u8,
    ) -> Result<(), Error> {
        if self.inline_count == INLINES {
            return Ok(());
        }
        if flags & 2 != 0 {
            return self.note_inline(system, nodes, NO_NODE, flags);
        }
        let mut store = match self.inlines.take() {
            Some(s) => s,
            None => return Ok(()),
        };
        let copied = Lower::copy_tree(system, nodes, &mut store, 0, NO_NODE);
        self.inlines = Some(store);
        let at = copied?;
        self.note_inline(system, nodes, at, flags)
    }

    pub(super) fn note_inline(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
        flags: u8,
    ) -> Result<(), Error> {
        if self.inline_count == INLINES {
            return Ok(());
        }
        let root = nodes.get(system, 0)?;
        let name_at = nodes.get(system, root.first)?.next;
        let n = nodes.get(system, name_at)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &n, &mut t)?;
        let word = self.check.spell(system, &t[..l])?;
        let mut ei = 0usize;
        while ei < self.inline_count {
            if self.inline_names[ei].0 == word {
                let prev = self.inline_names[ei].2;
                let merged = if flags == 4 && prev & 16 != 0 {
                    prev | 4
                } else if (prev == 32 || prev == 64) && flags == 0 {
                    prev
                } else {
                    flags
                };
                self.inline_names[ei] = (word, at, merged);
                return Ok(());
            }
            ei += 1;
        }
        self.inline_names[self.inline_count] = (word, at, flags);
        self.inline_count += 1;
        Ok(())
    }

    pub(super) fn note_out_of_line(
        &mut self,
        system: &mut System,
        name: &[u8],
    ) -> Result<(), Error> {
        let key = self.check.spell(system, name)? + 1;
        let mask = self.out_of_line.len() - 1;
        let mut idx = (key as usize).wrapping_mul(2654435761) & mask;
        let mut step = 0;
        while step < self.out_of_line.len() {
            let cur = self.out_of_line[idx];
            if cur == 0 {
                self.out_of_line[idx] = key;
                return Ok(());
            }
            if cur == key {
                return Ok(());
            }
            idx = (idx + 1) & mask;
            step += 1;
        }
        self.out_of_line_full = true;
        Ok(())
    }

    pub(super) fn pre_inline_callees_ready(
        &mut self,
        system: &mut System,
        root: u32,
    ) -> Result<bool, Error> {
        let mut store = match self.inlines.take() {
            Some(s) => s,
            None => return Ok(false),
        };
        let res = self.pre_inline_callees_ready_in(system, &mut store, root, 0);
        self.inlines = Some(store);
        res
    }

    pub(super) fn pre_inline_callees_ready_in(
        &mut self,
        system: &mut System,
        store: &mut Nodes,
        root: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if depth > 6 {
            return Ok(false);
        }
        let rn = store.get(system, root)?;
        let name_at = store.get(system, rn.first)?.next;
        let attrs_at = store.get(system, name_at)?.next;
        let params_at = store.get(system, attrs_at)?.next;
        let result_at = store.get(system, params_at)?.next;
        let body_first = store.get(system, result_at)?.next;
        let mut pnames = [[0u8; NAME_BYTES]; 6];
        let mut plens = [0usize; 6];
        let mut pcount = 0usize;
        let mut lnames = [[0u8; NAME_BYTES]; 4];
        let mut llens = [0usize; 4];
        let mut lcount = 0usize;
        let mut t = [0u8; NAME_BYTES];
        let mut pat = store.get(system, params_at)?.first;
        while pat != NO_NODE && pcount < 6 {
            let pn = store.get(system, pat)?;
            let pl = text(system, store, &pn, &mut t)?;
            pnames[pcount][..pl].copy_from_slice(&t[..pl]);
            plens[pcount] = pl;
            pcount += 1;
            pat = crate::shape::shape::next_field(system, store, pat)?;
        }
        let mut stack = [0u32; 64];
        let mut sp = 0usize;
        let mut cur = body_first;
        while cur != NO_NODE && sp < stack.len() {
            stack[sp] = cur;
            sp += 1;
            cur = store.get(system, cur)?.next;
        }
        while sp > 0 {
            sp -= 1;
            let idx = stack[sp];
            let n = store.get(system, idx)?;
            if n.kind == Kind::Symbol {
                let l = text(system, store, &n, &mut t)?;
                let sym = &t[..l];
                if sym == b"nil" || sym == b"true" || sym == b"false" {
                    continue;
                }
                let mut is_param = false;
                let mut pi = 0;
                while pi < pcount {
                    if sym == &pnames[pi][..plens[pi]] {
                        is_param = true;
                        break;
                    }
                    pi += 1;
                }
                if !is_param {
                    let mut li = 0;
                    while li < lcount {
                        if sym == &lnames[li][..llens[li]] {
                            is_param = true;
                            break;
                        }
                        li += 1;
                    }
                }
                if !is_param {
                    let declared = match self.check.declarations.find(system, sym) {
                        Ok(Some(_)) => true,
                        _ => false,
                    };
                    if !declared {
                        return Ok(false);
                    }
                }
                continue;
            }
            if n.kind != Kind::List || n.first == NO_NODE || n.bracket != Bracket::Round {
                continue;
            }
            let hd = store.get(system, n.first)?;
            let mut ch = hd.next;
            if hd.kind == Kind::Symbol {
                let hl = text(system, store, &hd, &mut t)?;
                let h = &t[..hl];
                if h == b"loc" || h == b"unreachable" {
                    continue;
                }
                if h == b"uninit" || h == b"sizeof" {
                    if ch == NO_NODE || self.parse_type(system, store, ch)? == UNKNOWN {
                        return Ok(false);
                    }
                    continue;
                }
                if h == b"let" {
                    if ch == NO_NODE {
                        return Ok(false);
                    }
                    let bn = store.get(system, ch)?;
                    if bn.kind != Kind::List || bn.bracket != Bracket::Square {
                        return Ok(false);
                    }
                    let mut bat = bn.first;
                    while bat != NO_NODE {
                        let val_at = store.get(system, bat)?.next;
                        if val_at == NO_NODE {
                            return Ok(false);
                        }
                        let (name_at, _, is_ghost) =
                            crate::shape::shape::binding_name_any(system, store, bat)?;
                        if !is_ghost {
                            if lcount >= lnames.len() {
                                return Ok(false);
                            }
                            let nm = store.get(system, name_at)?;
                            let nl = text(system, store, &nm, &mut t)?;
                            lnames[lcount][..nl].copy_from_slice(&t[..nl]);
                            llens[lcount] = nl;
                            lcount += 1;
                            if sp < stack.len() {
                                stack[sp] = val_at;
                                sp += 1;
                            }
                        }
                        bat = crate::shape::shape::next_pair(system, store, bat)?;
                    }
                    ch = bn.next;
                } else if h == b"the" || h == b"cast" {
                    if ch != NO_NODE {
                        if self.parse_type(system, store, ch)? == UNKNOWN {
                            return Ok(false);
                        }
                        ch = store.get(system, ch)?.next;
                    }
                } else if h == b"make" {
                    if ch != NO_NODE {
                        let mut arg = store.get(system, ch)?.next;
                        while arg != NO_NODE {
                            let an = store.get(system, arg)?;
                            if an.kind == Kind::List && an.bracket == Bracket::Curly {
                                let mut mk = an.first;
                                while mk != NO_NODE {
                                    let mv = store.get(system, mk)?.next;
                                    if mv == NO_NODE {
                                        break;
                                    }
                                    if sp < stack.len() {
                                        stack[sp] = mv;
                                        sp += 1;
                                    }
                                    mk = store.get(system, mv)?.next;
                                }
                            } else if sp < stack.len() {
                                stack[sp] = arg;
                                sp += 1;
                            }
                            arg = an.next;
                        }
                    }
                    continue;
                } else if h == b"unsafe" || h == b"meta" {
                    if ch != NO_NODE {
                        let cn = store.get(system, ch)?;
                        if cn.kind == Kind::List && cn.bracket == Bracket::Curly {
                            ch = cn.next;
                        }
                    }
                } else if h == b"field" || h == b"index" || h == b"deref" || h == b"addr-of" {
                    let is_field = h == b"field";
                    if ch != NO_NODE {
                        let cn = store.get(system, ch)?;
                        if cn.kind == Kind::List && cn.first != NO_NODE && cn.bracket == Bracket::Round {
                            let chd = store.get(system, cn.first)?;
                            if chd.kind == Kind::Symbol {
                                let chl = text(system, store, &chd, &mut t)?;
                                let chs = &t[..chl];
                                if chs.starts_with(b"cxx/") {
                                    let declared = match self.check.declarations.find(system, chs) {
                                        Ok(Some(_)) => true,
                                        _ => false,
                                    };
                                    if !declared {
                                        return Ok(false);
                                    }
                                }
                            }
                        }
                        if sp < stack.len() {
                            stack[sp] = ch;
                            sp += 1;
                        }
                    }
                    if is_field {
                        continue;
                    }
                    if ch != NO_NODE {
                        ch = store.get(system, ch)?.next;
                    }
                } else if h.starts_with(b"cxx/") {
                    let declared = match self.check.declarations.find(system, h) {
                        Ok(Some(_)) => true,
                        _ => false,
                    };
                    if let Some((r, rflags)) = self.inline_root(system, h)?
                        && r != NO_NODE
                        && r != root
                    {
                        if !declared && !self.inline_sig_known(system, store, r, rflags)? {
                            return Ok(false);
                        }
                        if (rflags & 16 != 0 || !declared)
                            && !self.pre_inline_callees_ready_in(system, store, r, depth + 1)?
                        {
                            return Ok(false);
                        }
                    } else if !declared {
                        return Ok(false);
                    }
                }
            }
            while ch != NO_NODE && sp < stack.len() {
                stack[sp] = ch;
                sp += 1;
                ch = store.get(system, ch)?.next;
            }
        }
        Ok(true)
    }

    fn pure_value_ctor_callee(
        system: &mut System,
        nodes: &mut Nodes,
        first: u32,
        out_name: &mut [u8; NAME_BYTES],
    ) -> Result<Option<usize>, Error> {
        let mut t = [0u8; NAME_BYTES];
        let mut cur = first;
        let mut ret_node = NO_NODE;
        while cur != NO_NODE {
            let n = nodes.get(system, cur)?;
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(None);
            }
            let hd = nodes.get(system, n.first)?;
            let hl = text(system, nodes, &hd, &mut t)?;
            if &t[..hl] == b"loc" {
                cur = n.next;
                continue;
            }
            if &t[..hl] == b"return" && ret_node == NO_NODE && hd.next != NO_NODE {
                ret_node = hd.next;
                cur = n.next;
                continue;
            }
            return Ok(None);
        }
        if ret_node == NO_NODE {
            return Ok(None);
        }
        let mut inner = ret_node;
        let rn = nodes.get(system, inner)?;
        if rn.kind == Kind::List && rn.first != NO_NODE {
            let hd = nodes.get(system, rn.first)?;
            let hl = text(system, nodes, &hd, &mut t)?;
            if &t[..hl] == b"begin"
                && hd.next != NO_NODE
                && nodes.get(system, hd.next)?.next == NO_NODE
            {
                inner = hd.next;
            }
        }
        let ln = nodes.get(system, inner)?;
        if ln.kind != Kind::List || ln.first == NO_NODE {
            return Ok(None);
        }
        let lh = nodes.get(system, ln.first)?;
        let lhl = text(system, nodes, &lh, &mut t)?;
        if &t[..lhl] != b"let" || lh.next == NO_NODE {
            return Ok(None);
        }
        let binds = nodes.get(system, lh.next)?;
        if binds.first == NO_NODE {
            return Ok(None);
        }
        let (x_at, _) = crate::shape::shape::binding_name(system, nodes, binds.first)?;
        let xn = nodes.get(system, x_at)?;
        let mut xt = [0u8; NAME_BYTES];
        let xl = text(system, nodes, &xn, &mut xt)?;
        if crate::shape::shape::next_pair(system, nodes, binds.first)? != NO_NODE {
            return Ok(None);
        }
        let mut call_at = binds.next;
        if call_at == NO_NODE {
            return Ok(None);
        }
        if nodes.get(system, call_at)?.next == NO_NODE {
            let un = nodes.get(system, call_at)?;
            if un.kind == Kind::List && un.first != NO_NODE {
                let uh = nodes.get(system, un.first)?;
                let uhl = text(system, nodes, &uh, &mut t)?;
                if &t[..uhl] == b"unsafe" && uh.next != NO_NODE {
                    let mut ubody = uh.next;
                    let ubn = nodes.get(system, ubody)?;
                    if ubn.kind == Kind::List && ubn.bracket == Bracket::Curly {
                        ubody = ubn.next;
                    }
                    if ubody != NO_NODE {
                        call_at = ubody;
                    }
                }
            }
        }
        let move_at = nodes.get(system, call_at)?.next;
        if move_at == NO_NODE || nodes.get(system, move_at)?.next != NO_NODE {
            return Ok(None);
        }
        let mn = nodes.get(system, move_at)?;
        if mn.kind != Kind::List || mn.first == NO_NODE {
            return Ok(None);
        }
        let mh = nodes.get(system, mn.first)?;
        let mhl = text(system, nodes, &mh, &mut t)?;
        if &t[..mhl] != b"move" || mh.next == NO_NODE {
            return Ok(None);
        }
        let mx = nodes.get(system, mh.next)?;
        let mxl = text(system, nodes, &mx, &mut t)?;
        if t[..mxl] != xt[..xl] {
            return Ok(None);
        }
        let cn = nodes.get(system, call_at)?;
        if cn.kind != Kind::List || cn.first == NO_NODE {
            return Ok(None);
        }
        let ch = nodes.get(system, cn.first)?;
        if ch.kind != Kind::Symbol || ch.next == NO_NODE {
            return Ok(None);
        }
        let cl = text(system, nodes, &ch, out_name)?;
        let a0 = nodes.get(system, ch.next)?;
        if a0.kind != Kind::List || a0.first == NO_NODE {
            return Ok(None);
        }
        let a0h = nodes.get(system, a0.first)?;
        let a0hl = text(system, nodes, &a0h, &mut t)?;
        if (&t[..a0hl] != b"borrow-mut" && &t[..a0hl] != b"addr-of") || a0h.next == NO_NODE {
            return Ok(None);
        }
        let a0x = nodes.get(system, a0h.next)?;
        let a0xl = text(system, nodes, &a0x, &mut t)?;
        if t[..a0xl] != xt[..xl] {
            return Ok(None);
        }
        let mut arg = a0.next;
        while arg != NO_NODE {
            let an = nodes.get(system, arg)?;
            match an.kind {
                Kind::Symbol | Kind::Integer | Kind::Boolean | Kind::Character | Kind::Decimal => {}
                Kind::List if an.first != NO_NODE => {
                    let ah = nodes.get(system, an.first)?;
                    let ahl = text(system, nodes, &ah, &mut t)?;
                    let ok_op = &t[..ahl] == b"borrow-mut"
                        || &t[..ahl] == b"borrow"
                        || &t[..ahl] == b"addr-of";
                    if !ok_op || ah.next == NO_NODE || nodes.get(system, ah.next)?.next != NO_NODE {
                        return Ok(None);
                    }
                    let inner = nodes.get(system, ah.next)?;
                    if inner.kind != Kind::Symbol {
                        if inner.kind != Kind::List || inner.first == NO_NODE {
                            return Ok(None);
                        }
                        let ih = nodes.get(system, inner.first)?;
                        let ihl = text(system, nodes, &ih, &mut t)?;
                        if &t[..ihl] != b"deref"
                            || ih.next == NO_NODE
                            || nodes.get(system, ih.next)?.kind != Kind::Symbol
                        {
                            return Ok(None);
                        }
                    }
                }
                _ => return Ok(None),
            }
            arg = an.next;
        }
        Ok(Some(cl))
    }

    fn scan_addr_taken(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        is_head: bool,
        depth: u32,
    ) -> Result<(), Error> {
        if index == NO_NODE || depth > 96 || self.out_of_line_full {
            return Ok(());
        }
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Symbol {
            if !is_head {
                let mut w = [0u8; NAME_BYTES];
                let l = text(system, nodes, &n, &mut w)?;
                if l > 0 && w[0] != b':' {
                    self.note_out_of_line(system, &w[..l])?;
                }
            }
            return Ok(());
        }
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(());
        }
        let mut c = n.first;
        let round = n.bracket == Bracket::Round;
        let mut first_child = true;
        while c != NO_NODE {
            self.scan_addr_taken(system, nodes, c, round && first_child, depth + 1)?;
            first_child = false;
            c = nodes.get(system, c)?.next;
        }
        Ok(())
    }

    pub(super) fn scan_pre_inline(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        if root.kind != Kind::List || root.first == NO_NODE {
            return Ok(());
        }
        let h = nodes.get(system, root.first)?;
        if nodes.is(system, &h, b"def")? {
            let name_at = h.next;
            let attrs_at = if name_at != NO_NODE {
                nodes.get(system, name_at)?.next
            } else {
                NO_NODE
            };
            let ty_at = if attrs_at != NO_NODE {
                nodes.get(system, attrs_at)?.next
            } else {
                NO_NODE
            };
            let init_at = if ty_at != NO_NODE {
                nodes.get(system, ty_at)?.next
            } else {
                NO_NODE
            };
            if init_at != NO_NODE {
                self.scan_addr_taken(system, nodes, init_at, false, 0)?;
            }
            return Ok(());
        }
        if !nodes.is(system, &h, b"defn")? {
            return Ok(());
        }
        {
            let name_at = h.next;
            let mut next_at = if name_at != NO_NODE {
                nodes.get(system, name_at)?.next
            } else {
                NO_NODE
            };
            if next_at != NO_NODE {
                let n = nodes.get(system, next_at)?;
                if n.kind == Kind::List && n.bracket == Bracket::Curly {
                    next_at = n.next;
                }
            }
            let params_at = next_at;
            let res_at = if params_at != NO_NODE {
                nodes.get(system, params_at)?.next
            } else {
                NO_NODE
            };
            let mut body_at = if res_at != NO_NODE {
                nodes.get(system, res_at)?.next
            } else {
                NO_NODE
            };
            while body_at != NO_NODE {
                self.scan_addr_taken(system, nodes, body_at, false, 0)?;
                body_at = nodes.get(system, body_at)?.next;
            }
        }
        if self.inline_count >= INLINES {
            return Ok(());
        }
        let is_always = self.inline_always(system, nodes)?;
        if is_always && !self.c_or_cpp {
            return Ok(());
        }
        let name_at = h.next;
        if name_at == NO_NODE {
            return Ok(());
        }
        let attrs_at = nodes.get(system, name_at)?.next;
        if attrs_at == NO_NODE {
            return Ok(());
        }
        let attrs_node = nodes.get(system, attrs_at)?;
        if attrs_node.kind != Kind::List || attrs_node.bracket != Bracket::Curly {
            return Ok(());
        }
        let mut t = [0u8; NAME_BYTES];
        let is_priv =
            match crate::shape::shape::attr_text(system, nodes, attrs_at, b":private", &mut t)? {
                Some(n) => &t[..n] == b"true",
                None => false,
            } || match crate::shape::shape::attr_text(
                system,
                nodes,
                attrs_at,
                b":visibility",
                &mut t,
            )? {
                Some(n) => &t[..n] == b"internal",
                None => false,
            };
        let is_in_class = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs_at,
            b":cpp/in-class",
            &mut t,
        )? {
            Some(n) => &t[..n] == b"true",
            None => false,
        };
        let is_cpp_inline = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs_at,
            b":cpp/inline",
            &mut t,
        )? {
            Some(n) => &t[..n] == b"true",
            None => false,
        };
        let is_cpp_template = match crate::shape::shape::attr_text(
            system,
            nodes,
            attrs_at,
            b":cpp/template",
            &mut t,
        )? {
            Some(n) => &t[..n] == b"true",
            None => false,
        };
        let is_const =
            match crate::shape::shape::attr_text(system, nodes, attrs_at, b":const", &mut t)? {
                Some(n) => &t[..n] == b"true",
                None => false,
            };
        let mut own_name = [0u8; NAME_BYTES];
        let own_node = nodes.get(system, name_at)?;
        let own_len = text(system, nodes, &own_node, &mut own_name)?;
        let is_std_move_fwd = own_name[..own_len].starts_with(b"cxx/_ZNSt3__14move")
            || own_name[..own_len].starts_with(b"cxx/_ZNSt3__17forward");
        let params_node0 = attrs_node.next;
        let is_const_nullary = is_const
            && params_node0 != NO_NODE
            && nodes.get(system, params_node0)?.first == NO_NODE;
        let is_const_cpp = is_const && self.c_or_cpp;
        if !is_always
            && !is_priv
            && !is_in_class
            && !is_cpp_inline
            && !is_cpp_template
            && !is_const_nullary
            && !is_const_cpp
            && !is_std_move_fwd
        {
            return Ok(());
        }
        let forbidden: [&[u8]; 10] = [
            b":entry",
            b":libcall",
            b":noinline",
            b":naked",
            b":interrupt",
            b":section",
            b":cpp/virtual",
            b":export",
            b":alias",
            b":variadic",
        ];
        let mut fi = 0;
        while fi < forbidden.len() {
            if crate::shape::shape::get(system, nodes, attrs_at, forbidden[fi])?.is_some() {
                return Ok(());
            }
            fi += 1;
        }
        if let Some(n) =
            crate::shape::shape::attr_text(system, nodes, attrs_at, b":inline", &mut t)?
            && &t[..n] == b"never"
        {
            return Ok(());
        }
        let params_at = attrs_node.next;
        if params_at == NO_NODE {
            return Ok(());
        }
        let result_at = nodes.get(system, params_at)?.next;
        if result_at == NO_NODE {
            return Ok(());
        }
        let is_cap_method = is_std_move_fwd
            || own_name[..own_len].starts_with(b"cxx/_ZN5CHERI10Capability")
            || own_name[..own_len].starts_with(b"cxx/_ZNK5CHERI10Capability")
            || own_name[..own_len].starts_with(b"cxx/_ZN12_GLOBAL__N_114SourceLocation")
            || own_name[..own_len].starts_with(b"cxx/_ZNKSt16initializer_list");
        let rn = nodes.get(system, result_at)?;
        if !is_cap_method && rn.kind == Kind::List && rn.first != NO_NODE {
            let rh = nodes.get(system, rn.first)?;
            if nodes.is(system, &rh, b"lease")? {
                return Ok(());
            }
        }
        let body_first = rn.next;
        if rn.kind == Kind::Symbol && nodes.is(system, &rn, b"unit")? {
            if Lower::is_empty_seq(system, nodes, body_first, 0)? {
                return self.note_inline(system, nodes, NO_NODE, 2);
            }
            let trap_flag = Lower::is_cold_cond_trap(system, nodes, params_at, body_first)?;
            if trap_flag != 0 {
                return self.note_inline(system, nodes, NO_NODE, trap_flag);
            }
        }
        let mut pnames = [[0u8; NAME_BYTES]; 6];
        let mut plens = [0usize; 6];
        let mut pcount = 0usize;
        let mut pat = nodes.get(system, params_at)?.first;
        while pat != NO_NODE {
            let pn = nodes.get(system, pat)?;
            let pl = text(system, nodes, &pn, &mut t)?;
            if &t[..pl] == b"&" || pcount >= 6 {
                return Ok(());
            }
            pnames[pcount][..pl].copy_from_slice(&t[..pl]);
            plens[pcount] = pl;
            pcount += 1;
            pat = crate::shape::shape::next_field(system, nodes, pat)?;
        }
        let kind = Lower::is_pre_inline_leaf(
            system,
            nodes,
            body_first,
            &pnames,
            &plens,
            pcount,
            &own_name[..own_len],
        )?;
        let mut cname = [0u8; NAME_BYTES];
        let is_cap_value_ctor = is_cap_method
            && Lower::pure_value_ctor_callee(system, nodes, body_first, &mut cname)?.is_some();
        let mut flags = if (kind & 3) == 2 { 16 } else { 0 };
        if (kind & 4) != 0 && !is_always && !is_cap_value_ctor {
            flags |= 128;
        }
        if is_cap_method && Lower::is_pure_this_ctor(system, nodes, params_at, body_first)? {
            flags |= 8;
        }
        if is_cap_value_ctor {
            flags |= 20;
        }
        if kind != 0 || flags != 0 {
            return self.keep_inline(system, nodes, flags);
        }
        Ok(())
    }

    pub(super) fn was_called_out_of_line(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<bool, Error> {
        if self.out_of_line_full {
            return Ok(true);
        }
        let root = nodes.get(system, 0)?;
        let name_at = nodes.get(system, root.first)?.next;
        let node = nodes.get(system, name_at)?;
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &node, &mut t)?;
        let key = self.check.spell(system, &t[..n])? + 1;
        let mask = self.out_of_line.len() - 1;
        let mut idx = (key as usize).wrapping_mul(2654435761) & mask;
        let mut step = 0;
        while step < self.out_of_line.len() {
            let cur = self.out_of_line[idx];
            if cur == 0 {
                return Ok(false);
            }
            if cur == key {
                return Ok(true);
            }
            idx = (idx + 1) & mask;
            step += 1;
        }
        Ok(true)
    }
}
