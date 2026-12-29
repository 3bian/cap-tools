// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::realisation::Realisation;
use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{INTEGER as LITERAL, Info, Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{BOOL, NEVER, UNIT, USIZE, text};

use super::{Binding, CAP_BASE, Lower, NO_DESCRIPTOR, Place, Value, rd};

impl Lower {
    fn arg_no_temp_addr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if index == NO_NODE || depth > 8 {
            return Ok(false);
        }
        let n = nodes.get(system, index)?;
        match n.kind {
            Kind::Symbol
            | Kind::Integer
            | Kind::Boolean
            | Kind::Character
            | Kind::Decimal
            | Kind::Text => return Ok(true),
            Kind::List if n.first != NO_NODE && n.bracket == Bracket::Round => {}
            _ => return Ok(false),
        }
        let hd = nodes.get(system, n.first)?;
        if hd.kind != Kind::Symbol {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &hd, &mut t)?;
        let h = &t[..hl];
        if h == b"the" || h == b"cast" || h == b"bitcast" {
            let arg = if hd.next != NO_NODE {
                nodes.get(system, hd.next)?.next
            } else {
                NO_NODE
            };
            return self.arg_no_temp_addr(system, nodes, arg, depth + 1);
        }
        if h == b"addr-of" || h == b"borrow" || h == b"borrow-mut" {
            return self.is_existing_place(system, nodes, hd.next, depth + 1);
        }
        if h == b"deref" || h == b"field" || h == b"index" {
            return Ok(true);
        }
        if h == b"begin" || h == b"let" || h == b"make" || h == b"repeat" || h == b"uninit" {
            return Ok(false);
        }
        let mut arg = hd.next;
        while arg != NO_NODE {
            if !self.arg_no_temp_addr(system, nodes, arg, depth + 1)? {
                return Ok(false);
            }
            arg = nodes.get(system, arg)?.next;
        }
        Ok(true)
    }

    pub(super) fn assign(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        node: &Node,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let head = nodes.get(system, node.first)?;
        let place = nodes.get(system, head.next)?;
        let mut t = [0u8; NAME_BYTES];
        let l = if place.kind == Kind::Symbol {
            text(system, nodes, &place, &mut t)?
        } else {
            0
        };
        let mut slot = Key::new();
        let local = if place.kind == Kind::Symbol {
            if let Some((_, si)) = self.scope.find_slot(&t[..l]) {
                self.valid_tag_invalidate(si);
            }
            self.scope.find(&t[..l], &mut slot)
        } else {
            self.valid_tag_invalidate_place(system, nodes, head.next)?;
            None
        };
        let ty = match local {
            Some(ty) => ty,
            None => {
                let ty = self.type_of(system, nodes, head.next, UNKNOWN, report)?;
                if ty == UNKNOWN || self.refuse_memory(system, nodes, report, head.next, ty)? {
                    return Ok(Value::Unit);
                }
                let place_shape = self.info(system, ty)?.shape;
                if place.kind == Kind::List
                    && place.first != NO_NODE
                    && (place_shape == Shape::Tuple || place_shape == Shape::Array)
                {
                    let ph = nodes.get(system, place.first)?;
                    if nodes.is(system, &ph, b"make")? && ph.next != NO_NODE {
                        let v = self.expression(system, nodes, out, place.next, ty, report)?;
                        if v == Value::Never {
                            return Ok(Value::Never);
                        }
                        let ty_info = self.info(system, ty)?;
                        let addr = match v {
                            Value::Addr(a) => a,
                            _ => {
                                let mut tmp = Key::new();
                                if !self.scope.fresh(b"tmp", &mut tmp) {
                                    self.slots_full = true;
                                    tmp.put(b"tmp");
                                }
                                let alloc_size = if ty_info.size == 0 { 1 } else { ty_info.size };
                                let alloc_align =
                                    if ty_info.align == 0 { 1 } else { ty_info.align };
                                self.slot_line(
                                    system,
                                    out,
                                    b"slot",
                                    &tmp,
                                    alloc_size,
                                    alloc_align,
                                    b"",
                                )?;
                                self.store(system, out, &tmp, ty, v)?;
                                self.slot_address(system, out, tmp.get())?
                            }
                        };
                        let arr_elem_size = if place_shape == Shape::Array {
                            self.info(system, ty_info.element)?.size
                        } else {
                            0
                        };
                        let mut elem_at = nodes.get(system, ph.next)?.next;
                        let mut idx = 0u64;
                        while elem_at != NO_NODE {
                            let elem_info = if place_shape == Shape::Array {
                                Some((idx * arr_elem_size, ty_info.element))
                            } else {
                                let mut d = [0u8; 12];
                                let dl = cap_common::text::number::decimal(idx, &mut d);
                                match self.check.types.select(system, ty, &d[..dl])? {
                                    Some((_, field)) => Some((field.offset / 8, field.ty)),
                                    None => None,
                                }
                            };
                            if let Some((e_off, e_ty)) = elem_info {
                                let ev =
                                    self.load_place(system, out, Place::new(addr, e_off, e_ty))?;
                                let en = nodes.get(system, elem_at)?;
                                let mut assigned_local = false;
                                if en.kind == Kind::Symbol {
                                    let mut nt = [0u8; NAME_BYTES];
                                    let nl = text(system, nodes, &en, &mut nt)?;
                                    let mut lslot = Key::new();
                                    if self.scope.find(&nt[..nl], &mut lslot).is_some() {
                                        self.store(system, out, &lslot, e_ty, ev)?;
                                        assigned_local = true;
                                    }
                                }
                                if !assigned_local {
                                    if let Some(ep) =
                                        self.place_raw(system, nodes, out, elem_at, report)?
                                    {
                                        self.store_place(system, out, ep, ev)?;
                                    } else {
                                        self.unsupported(
                                            system,
                                            nodes,
                                            report,
                                            elem_at,
                                            b"assignment to what is not a place",
                                        )?;
                                    }
                                }
                            }
                            idx += 1;
                            elem_at = nodes.get(system, elem_at)?.next;
                        }
                        return Ok(Value::Unit);
                    }
                }
                let p = match self.place_raw(system, nodes, out, head.next, report)? {
                    Some(p) => p,
                    None => {
                        self.unsupported(
                            system,
                            nodes,
                            report,
                            head.next,
                            b"assignment to what is not a place",
                        )?;
                        return Ok(Value::Unit);
                    }
                };
                let v = self.expression(system, nodes, out, place.next, ty, report)?;
                if v == Value::Never {
                    return Ok(Value::Never);
                }
                if self.check.types.holds_owner(system, ty)? {
                    let v = self.kept(system, out, v, ty)?;
                    if p.descriptor != NO_DESCRIPTOR {
                        self.soft_access(system, out, p.base, p.descriptor, p.offset, ty, false)?;
                        self.soft_access(system, out, p.base, p.descriptor, p.offset, ty, true)?;
                    }
                    self.owners(system, out, p.base, p.offset, ty, true)?;
                    self.store_place(system, out, p, v)?;
                    return Ok(Value::Unit);
                }
                self.store_place(system, out, p, v)?;
                return Ok(Value::Unit);
            }
        };
        let mut sret_assigned = false;
        let is_cap_temp =
            (l >= 10 && &t[..10] == b"__cap_copy") || (l >= 9 && &t[..9] == b"__cap_tmp");
        if is_cap_temp
            && !self.check.types.holds_owner(system, ty)?
            && self.class(system, ty)? == b"memory"
            && let Some((_, si)) = self.scope.find_slot(&t[..l])
        {
            self.sret_slot = Some((si, ty));
            self.sret_used = false;
            sret_assigned = true;
        }
        let rhs = self.expression(system, nodes, out, place.next, ty, report)?;
        let wrote_direct = sret_assigned && self.sret_used;
        self.sret_slot = None;
        self.sret_used = false;
        if wrote_direct {
            return Ok(Value::Unit);
        }
        match rhs {
            Value::Never => return Ok(Value::Never),
            Value::Unit => {}
            v => {
                let v = if self.check.types.holds_owner(system, ty)? {
                    let v = self.kept(system, out, v, ty)?;
                    let a = self.slot_address(system, out, slot.get())?;
                    self.owners(system, out, a, 0, ty, true)?;
                    v
                } else {
                    v
                };
                self.store(system, out, &slot, ty, v)?
            }
        }
        Ok(Value::Unit)
    }

    pub(super) fn binding(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let outer_sret = self.sret_slot.take();
        let head = nodes.get(system, node.first)?;
        let bindings = nodes.get(system, head.next)?;
        let let_ty = if want == UNKNOWN || want == LITERAL {
            self.type_of(system, nodes, index, want, report)?
        } else {
            want
        };
        if let Some((outer_si, outer_ty)) = outer_sret
            && outer_ty == let_ty
            && bindings.first != NO_NODE
            && crate::shape::shape::next_pair(system, nodes, bindings.first)? == NO_NODE
            && bindings.next != NO_NODE
        {
            let value_at = nodes.get(system, bindings.first)?.next;
            let (name_at, _) = crate::shape::shape::binding_name(system, nodes, bindings.first)?;
            let name = nodes.get(system, name_at)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &name, &mut t)?;
            let mut inner = value_at;
            {
                let v = nodes.get(system, value_at)?;
                if v.kind == Kind::List && v.children == 3 {
                    let h = nodes.get(system, v.first)?;
                    if nodes.is(system, &h, b"the")? {
                        inner = v.last;
                    }
                }
            }
            let ty = self.type_of(system, nodes, value_at, UNKNOWN, report)?;
            if ty == outer_ty
                && !(self.check.types.holds_value_owner(system, ty)?
                    && !self.has_noop_destructor(system, ty)?)
            {
                let info = self.info(system, ty)?;
                if self.wide_uninit(system, nodes, inner, &info)? {
                    let mut tail = bindings.next;
                    let mut derefed = 0u32;
                    let mut unwrap_steps = 0;
                    while unwrap_steps < 16 {
                        unwrap_steps += 1;
                        loop {
                            let nxt = nodes.get(system, tail)?.next;
                            if nxt == NO_NODE {
                                break;
                            }
                            tail = nxt;
                        }
                        let tn0 = nodes.get(system, tail)?;
                        if tn0.kind == Kind::List && tn0.first != NO_NODE {
                            let th0 = nodes.get(system, tn0.first)?;
                            if nodes.is(system, &th0, b"the")? && tn0.children == 3 {
                                tail = tn0.last;
                                continue;
                            }
                            if (nodes.is(system, &th0, b"move")?
                                || nodes.is(system, &th0, b"copy")?
                                || nodes.is(system, &th0, b"begin")?)
                                && th0.next != NO_NODE
                            {
                                tail = th0.next;
                                continue;
                            }
                            if nodes.is(system, &th0, b"deref")? && th0.next != NO_NODE {
                                derefed += 1;
                                tail = th0.next;
                                continue;
                            }
                            if derefed > 0
                                && nodes.is(system, &th0, b"addr-of")?
                                && th0.next != NO_NODE
                            {
                                derefed -= 1;
                                tail = th0.next;
                                continue;
                            }
                            if nodes.is(system, &th0, b"unsafe")? && th0.next != NO_NODE {
                                let after_attrs = nodes.get(system, th0.next)?.next;
                                if after_attrs != NO_NODE {
                                    tail = after_attrs;
                                    continue;
                                }
                            }
                        }
                        break;
                    }
                    let tn = nodes.get(system, tail)?;
                    if derefed == 0 && tn.kind == Kind::Symbol {
                        let mut tt = [0u8; NAME_BYTES];
                        let tl = text(system, nodes, &tn, &mut tt)?;
                        if tl == l && tt[..tl] == t[..l] {
                            self.line(system, out, &[b"scope-push"])?;
                            let mark = self.scope.mark();
                            let typed_mark = self.check.typed.mark();
                            if !self.scope.bind_reserved(&t[..l], ty, outer_si) {
                                self.slots_full = true;
                            }
                            self.check.typed.bind_typed(&t[..l], ty);
                            let v = self.body(system, nodes, out, bindings.next, want, report)?;
                            if v != Value::Never && self.scope_owns(system, mark)? {
                                self.release_scope(system, out, mark)?;
                            }
                            self.scope.leave(mark);
                            self.check.typed.leave(typed_mark);
                            self.line(system, out, &[b"scope-pop"])?;
                            if v == Value::Never {
                                return Ok(Value::Never);
                            }
                            let mut sk = Key::new();
                            self.scope.slot_name(outer_si, &mut sk);
                            let addr = self.slot_address_raw(system, out, sk.get())?;
                            self.sret_used = true;
                            return Ok(Value::Addr(addr));
                        }
                    }
                }
            }
        }
        let sret_matches = match outer_sret {
            Some((_, sty)) => sty == let_ty,
            None => false,
        };
        let mut pop_let =
            if want == UNIT || sret_matches || let_ty == UNIT || let_ty == NEVER {
            true
        } else if let_ty != UNKNOWN && let_ty != LITERAL {
            match self.info(system, let_ty)?.shape {
                crate::types::info::Shape::Bool
                | crate::types::info::Shape::Signed
                | crate::types::info::Shape::Unsigned
                | crate::types::info::Shape::Char
                | crate::types::info::Shape::Float
                | crate::types::info::Shape::Unit
                | crate::types::info::Shape::Never
                | crate::types::info::Shape::Enum => true,
                _ => false,
            }
        } else {
            false
        };
        let mut all_cap_copy = bindings.first != NO_NODE;
        let mut scan = bindings.first;
        while scan != NO_NODE {
            let (name_at, _, is_ghost) = crate::shape::shape::binding_name_any(system, nodes, scan)?;
            if is_ghost {
                scan = crate::shape::shape::next_pair(system, nodes, scan)?;
                continue;
            }
            let name = nodes.get(system, name_at)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &name, &mut t)?;
            if l >= 9 && &t[..9] == b"__cap_ref" {
                pop_let = false;
            }
            if !(l >= 10 && &t[..10] == b"__cap_copy") && !(l >= 9 && &t[..9] == b"__cap_il.") {
                all_cap_copy = false;
            }
            scan = crate::shape::shape::next_pair(system, nodes, scan)?;
        }
        if all_cap_copy
            && !pop_let
            && let_ty != UNKNOWN
            && let_ty != LITERAL
            && self.info(system, let_ty)?.shape == crate::types::info::Shape::Ptr
        {
            pop_let = true;
        }
        if pop_let {
            self.line(system, out, &[b"scope-push"])?;
        }
        let mark = self.scope.mark();
        let typed_mark = self.check.typed.mark();
        let mut at = bindings.first;
        while at != NO_NODE {
            let value_at = nodes.get(system, at)?.next;
            let next = crate::shape::shape::next_pair(system, nodes, at)?;
            let (name_at, _, is_ghost) = crate::shape::shape::binding_name_any(system, nodes, at)?;
            if is_ghost {
                at = next;
                continue;
            }
            let name = nodes.get(system, name_at)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &name, &mut t)?;
            let mut inner = value_at;
            {
                let v = nodes.get(system, value_at)?;
                if v.kind == Kind::List && v.children == 3 {
                    let h = nodes.get(system, v.first)?;
                    if nodes.is(system, &h, b"the")? {
                        inner = v.last;
                    }
                }
            }
            if inner != value_at {
                self.check.atom_place = value_at;
            }
            let ty = self.type_of(system, nodes, value_at, UNKNOWN, report)?;
            if ty == UNKNOWN {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    at,
                    b"a binding whose type is not known",
                )?;
                at = next;
                continue;
            }
            if self.refuse_memory(system, nodes, report, at, ty)? {
                at = next;
                continue;
            }
            let info = self.info(system, ty)?;
            let has_owner_flag = self.check.types.holds_value_owner(system, ty)?
                && !self.has_noop_destructor(system, ty)?;
            if self.c_or_cpp && !has_owner_flag {
                let in_node = nodes.get(system, inner)?;
                if in_node.kind == Kind::Symbol {
                    let mut vt = [0u8; NAME_BYTES];
                    let vl = text(system, nodes, &in_node, &mut vt)?;
                    if vl == l && vt[..vl] == t[..l] && self.scope.is_param_slot(&t[..l], ty) {
                        self.check.typed.bind_typed(&t[..l], ty);
                        at = next;
                        continue;
                    }
                }
            }
            let mut slot = Key::new();
            let reserved = self.scope.reserve(&t[..l], &mut slot);
            if reserved.is_none() {
                self.slots_full = true;
            }
            let pop_init = if info.shape == crate::types::info::Shape::Lease
                || info.shape == crate::types::info::Shape::Slice
            {
                false
            } else if info.shape == crate::types::info::Shape::Ptr {
                self.ptr_init_no_temp_escape(system, nodes, value_at, 0)?
            } else {
                true
            };
            let mut direct_make = false;
            if info.size > 0
                && (info.shape == crate::types::info::Shape::Record
                    || info.shape == crate::types::info::Shape::Union
                    || info.shape == crate::types::info::Shape::Array
                    || info.shape == crate::types::info::Shape::Tuple)
            {
                let in_node = nodes.get(system, inner)?;
                if in_node.kind == Kind::List && in_node.first != NO_NODE {
                    let ih = nodes.get(system, in_node.first)?;
                    if nodes.is(system, &ih, b"make")?
                        && self.type_of(system, nodes, inner, ty, report)? == ty
                    {
                        direct_make = true;
                    }
                }
            }
            let wide_uninit = self.wide_uninit(system, nodes, inner, &info)?;
            let can_sret = !direct_make
                && !wide_uninit
                && info.size > 0
                && reserved.is_some()
                && self.class(system, ty)? == b"memory";
            let defer_slot = self.c_or_cpp && pop_init && !direct_make && !wide_uninit && !can_sret;
            let mut flag = Key::new();
            let mut flag_idx = None;
            if !defer_slot {
                self.slot_line(system, out, b"slot", &slot, info.size, info.align, b"")?;
                if has_owner_flag {
                    flag_idx = self.scope.reserve(b"drop", &mut flag);
                    if flag_idx.is_none() {
                        self.slots_full = true;
                    } else {
                        self.slot_line(system, out, b"slot", &flag, 1, 1, b"")?;
                    }
                }
            }
            if pop_init {
                self.line(system, out, &[b"scope-push"])?;
            }
            let mut init_wrote_slot = false;
            let value = if wide_uninit {
                Value::Unit
            } else if direct_make {
                let in_node = nodes.get(system, inner)?;
                let dst = self.slot_address_raw(system, out, slot.get())?;
                self.zero_fill(system, out, dst, info.size, info.align)?;
                if self.make_into(system, nodes, out, dst, 0, ty, inner, &in_node, report)? {
                    Value::Unit
                } else {
                    Value::Never
                }
            } else {
                if let Some(ri) = reserved
                    && can_sret
                {
                    self.sret_slot = Some((ri, ty));
                    self.sret_used = false;
                }
                let r = self.expression(system, nodes, out, value_at, ty, report)?;
                if can_sret && self.sret_used {
                    init_wrote_slot = true;
                }
                self.sret_slot = None;
                self.sret_used = false;
                r
            };
            let value_is_addr = match value {
                Value::Addr(_) => true,
                _ => false,
            };
            let popped_early = if defer_slot && !value_is_addr {
                self.line(system, out, &[b"scope-pop"])?;
                self.slot_line(system, out, b"slot", &slot, info.size, info.align, b"")?;
                if has_owner_flag {
                    flag_idx = self.scope.reserve(b"drop", &mut flag);
                    if flag_idx.is_none() {
                        self.slots_full = true;
                    } else {
                        self.slot_line(system, out, b"slot", &flag, 1, 1, b"")?;
                    }
                }
                true
            } else {
                if defer_slot {
                    self.slot_line(system, out, b"slot", &slot, info.size, info.align, b"")?;
                    if has_owner_flag {
                        flag_idx = self.scope.reserve(b"drop", &mut flag);
                        if flag_idx.is_none() {
                            self.slots_full = true;
                        } else {
                            self.slot_line(system, out, b"slot", &flag, 1, 1, b"")?;
                        }
                    }
                }
                false
            };
            if let Some(ri) = reserved
                && !self.scope.bind_reserved(&t[..l], ty, ri)
            {
                self.slots_full = true;
            }
            if let Some(fi) = flag_idx {
                self.scope.set_last_flag(fi);
                let one = self.li(system, out, 1)?;
                let mut rk = Key::new();
                rd(one, &mut rk);
                let mut m = Key::new();
                m.put(b"(slot ").put(flag.get()).put(b" 0)");
                self.line(system, out, &[b"sb", rk.get(), m.get()])?;
            }
            if !init_wrote_slot && let Value::Reg(_) | Value::Pair(..) | Value::Addr(_) = value {
                self.store(system, out, &slot, ty, value)?;
            } else if !direct_make
                && !init_wrote_slot
                && value == Value::Unit
                && self.check.types.holds_owner(system, ty)?
                && !self.has_noop_destructor(system, ty)?
            {
                let a = self.slot_address_raw(system, out, slot.get())?;
                self.owners(system, out, a, 0, ty, false)?;
            }
            if pop_init && !popped_early {
                self.line(system, out, &[b"scope-pop"])?;
            }
            self.check.typed.bind_typed(&t[..l], ty);
            at = next;
        }
        if pop_let && sret_matches {
            self.sret_slot = outer_sret;
            self.sret_used = false;
        }
        let mut v = self.body(system, nodes, out, bindings.next, want, report)?;
        let body_wrote_outer = pop_let && sret_matches && self.sret_used;
        self.sret_slot = None;
        if v != Value::Never
            && pop_let
            && sret_matches
            && !body_wrote_outer
            && let Some((outer_si, outer_ty)) = outer_sret
        {
            let mut sk = Key::new();
            self.scope.slot_name(outer_si, &mut sk);
            let dst = Value::Addr(self.slot_address_raw(system, out, sk.get())?);
            self.copy_to(system, out, dst, v, outer_ty)?;
            v = dst;
        }
        if v != Value::Never && self.scope_owns(system, mark)? {
            if !sret_matches && let Value::Addr(_) = v {
                let ty = self.type_of(system, nodes, index, want, report)?;
                v = self.kept(system, out, v, ty)?;
            }
            self.release_scope(system, out, mark)?;
        }
        self.scope.leave(mark);
        self.check.typed.leave(typed_mark);
        if pop_let {
            self.line(system, out, &[b"scope-pop"])?;
        }
        if v != Value::Never && pop_let && sret_matches {
            self.sret_used = true;
        }
        Ok(v)
    }

    pub(super) fn branch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let head = nodes.get(system, node.first)?;
        let ty = self.type_of(system, nodes, index, want, report)?;
        let has_value = ty != UNIT && ty != NEVER && ty != UNKNOWN;
        if let Some(taken) = self.constant_condition(system, nodes, head.next)? {
            let then = nodes.get(system, head.next)?.next;
            let arm = if taken || then == NO_NODE {
                then
            } else {
                nodes.get(system, then)?.next
            };
            if arm == NO_NODE {
                return Ok(Value::Unit);
            }
            let v = self.expression(system, nodes, out, arm, ty, report)?;
            if !has_value {
                self.discard(system, nodes, out, arm, v, report)?;
                if v == Value::Never {
                    return Ok(Value::Never);
                }
                return Ok(Value::Unit);
            }
            return Ok(v);
        }
        self.line(system, out, &[b"scope-push"])?;
        let c_val = self.expression(system, nodes, out, head.next, BOOL, report)?;
        self.line(system, out, &[b"scope-pop"])?;
        let c = match c_val {
            Value::Reg(r) => r,
            _ => return Ok(Value::Never),
        };
        let other = self.label();
        let end = self.label();
        let memory = has_value && self.class(system, ty)? == b"memory";
        let dest = if !has_value {
            Value::Unit
        } else if memory {
            if self.refuse_memory(system, nodes, report, index, ty)? {
                return Ok(Value::Unit);
            }
            let info = self.info(system, ty)?;
            Value::Addr(self.temporary(system, out, info.size, info.align)?)
        } else if self.class(system, ty)? == b"pair" {
            let l = self.vreg();
            let h = self.vreg();
            Value::Pair(l, h)
        } else if self.class(system, ty)? == b"cap" {
            Value::Reg(self.cap_vreg())
        } else {
            Value::Reg(self.vreg())
        };
        let mut ck = Key::new();
        rd(c, &mut ck);
        let mut lk = Key::new();
        self.label_text(other, &mut lk);
        self.line(system, out, &[b"beq", ck.get(), b"zero", lk.get()])?;
        let then = nodes.get(system, head.next)?.next;
        let vt_saved = self.valid_tag_count;
        if !has_value {
            self.line(system, out, &[b"scope-push"])?;
        }
        let a = self.expression(system, nodes, out, then, ty, report)?;
        if !has_value {
            self.discard(system, nodes, out, then, a, report)?;
            self.line(system, out, &[b"scope-pop"])?;
        }
        if self.valid_tag_count > vt_saved {
            self.valid_tag_count = vt_saved;
        }
        self.copy_to(system, out, dest, a, ty)?;
        if a != Value::Never {
            self.jump(system, out, end)?;
        }
        self.put_label(system, out, other)?;
        let otherwise = if then == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, then)?.next
        };
        let b = if otherwise == NO_NODE {
            Value::Unit
        } else {
            if !has_value {
                self.line(system, out, &[b"scope-push"])?;
            }
            let bv = self.expression(system, nodes, out, otherwise, ty, report)?;
            if !has_value {
                self.discard(system, nodes, out, otherwise, bv, report)?;
                self.line(system, out, &[b"scope-pop"])?;
            }
            if self.valid_tag_count > vt_saved {
                self.valid_tag_count = vt_saved;
            }
            bv
        };
        self.copy_to(system, out, dest, b, ty)?;
        self.put_label(system, out, end)?;
        if a == Value::Never && b == Value::Never {
            return Ok(Value::Never);
        }
        Ok(dest)
    }

    pub(crate) fn expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        if self.depth >= 2 * crate::shape::shape::NESTING {
            if !self.too_deep {
                self.too_deep = true;
                report.error(
                    system,
                    nodes,
                    b"R010",
                    index,
                    b"expressions nested deeper than 1024 levels with the bodies inlined into them",
                );
            }
            return Ok(Value::Unit);
        }
        self.depth += 1;
        let saved_unbounded = self.place_unbounded;
        let saved_addressed = self.place_addressed;
        self.place_unbounded = false;
        self.place_addressed = false;
        let r = self.expression_node(system, nodes, out, index, want, report);
        self.place_unbounded = saved_unbounded;
        self.place_addressed = saved_addressed;
        self.depth -= 1;
        r
    }

    pub(super) fn expression_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let sret = self.sret_slot.take();
        self.sret_used = false;
        let node = nodes.get(system, index)?;
        match node.kind {
            Kind::Integer | Kind::Boolean | Kind::Character => {
                let ty = if node.kind == Kind::Boolean {
                    BOOL
                } else {
                    want
                };
                let v = self.canonical(system, &node, ty)?;
                return self.literal(system, out, v, ty);
            }
            Kind::Decimal => {
                return match self.decimal(system, nodes, report, index, want)? {
                    Some(v) => self.literal(system, out, v, want),
                    None => Ok(Value::Unit),
                };
            }
            Kind::Symbol => {
                if nodes.is(system, &node, b"nil")? && self.check.typed.ty(b"nil").is_none() {
                    let ty = if want == UNKNOWN || want == LITERAL {
                        self.check.types.nil
                    } else {
                        want
                    };
                    return self.null(system, out, ty);
                }
                if let Some(k) = self.keyword_case(system, nodes, &node, want)? {
                    return self.literal(system, out, k, want);
                }
                return self.symbol(system, nodes, out, index, &node, report);
            }
            Kind::Text => return self.string_literal(system, nodes, out, index, report),
            Kind::Bytes => {
                let n = node.text_length;
                let t = self.temporary(system, out, n, 1)?;
                let mut i = 0;
                while i < n {
                    let b = nodes.value(system, &node, i)?;
                    let r = self.li(system, out, b as i128)?;
                    self.raw_store(system, out, 1, r, t, i)?;
                    i += 1;
                }
                return Ok(Value::Addr(t));
            }
            Kind::List => {}
        }
        if node.first == NO_NODE || node.quote != Quote::None {
            self.unsupported(system, nodes, report, index, b"a quoted or empty list")?;
            return Ok(Value::Unit);
        }
        let head = nodes.get(system, node.first)?;
        let mut t = [0u8; NAME_BYTES];
        let mut w = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut t)?;
        let h = &t[..hl];
        match h {
            b"ghost" | b"old" | b"new" => Ok(Value::Unit),
            b"with-region" => {
                self.line(system, out, &[b"scope-push"])?;
                let body = if head.next != NO_NODE {
                    nodes.get(system, head.next)?.next
                } else {
                    NO_NODE
                };
                let mark = self.scope.mark();
                let typed_mark = self.check.typed.mark();
                self.sret_slot = sret;
                let v = self.body(system, nodes, out, body, want, report)?;
                if v != Value::Never && self.scope_owns(system, mark)? {
                    self.release_scope(system, out, mark)?;
                }
                self.scope.leave(mark);
                self.check.typed.leave(typed_mark);
                self.line(system, out, &[b"scope-pop"])?;
                Ok(v)
            }
            b"region-alloc" => {
                let ty_node = if head.next != NO_NODE {
                    nodes.get(system, head.next)?.next
                } else {
                    NO_NODE
                };
                if ty_node == NO_NODE {
                    return Ok(Value::Unit);
                }
                let ty = self.parse_type(system, nodes, ty_node)?;
                let info = self.info(system, ty)?;
                let align = if info.align < 1 { 1 } else { info.align };
                let size = if info.size < 1 { 1 } else { info.size };
                let addr = self.temporary_bounded(system, out, size, align)?;
                let init = nodes.get(system, ty_node)?.next;
                if init != NO_NODE {
                    let v = self.expression(system, nodes, out, init, ty, report)?;
                    if v == Value::Never {
                        return Ok(Value::Never);
                    }
                    if let Value::Reg(_) | Value::Pair(..) | Value::Addr(_) = v {
                        self.store_place(system, out, Place::new(addr, 0, ty), v)?;
                    }
                } else {
                    self.zero_fill(system, out, addr, info.size, align)?;
                }
                if self.soft_pointers() {
                    let d =
                        self.soft_root(system, out, addr, size, crate::emit::capabilities::STACK)?;
                    return Ok(Value::Pair(addr, d));
                }
                Ok(Value::Reg(addr))
            }
            b"with-provider" => {
                if head.next == NO_NODE {
                    return Ok(Value::Unit);
                }
                let saved = self.check.push_providers_node(system, nodes, head.next, None)?;
                let body = nodes.get(system, head.next)?.next;
                self.sret_slot = sret;
                let v = self.body(system, nodes, out, body, want, report)?;
                self.check.provided_count = saved;
                Ok(v)
            }
            b"fail" => {
                self.trap_jump(system, out, Trap::T09)?;
                Ok(Value::Never)
            }
            b"handle" => {
                if head.next == NO_NODE {
                    return Ok(Value::Unit);
                }
                let body = nodes.get(system, head.next)?.next;
                self.sret_slot = sret;
                self.body(system, nodes, out, body, want, report)
            }
            b"spawn" => {
                if head.next != NO_NODE {
                    let mut arg = nodes.get(system, head.next)?.next;
                    while arg != NO_NODE {
                        let v = self.expression(system, nodes, out, arg, UNKNOWN, report)?;
                        if v == Value::Never {
                            return Ok(Value::Never);
                        }
                        arg = nodes.get(system, arg)?.next;
                    }
                }
                Ok(Value::Unit)
            }
            b"let" => {
                self.sret_slot = sret;
                self.binding(system, nodes, out, index, &node, want, report)
            }
            b"begin" => {
                self.sret_slot = sret;
                self.body(system, nodes, out, head.next, want, report)
            }
            b"bytes" => self.expression(system, nodes, out, head.next, UNKNOWN, report),
            b"unsafe" => {
                let attrs = head.next;
                let first = if attrs == NO_NODE {
                    NO_NODE
                } else {
                    nodes.get(system, attrs)?.next
                };
                self.sret_slot = sret;
                self.body(system, nodes, out, first, want, report)
            }
            b"the" | b"compound-lit" => {
                let ty = self.parse_type(system, nodes, head.next)?;
                let e = nodes.get(system, head.next)?.next;
                if let Some((_, sty)) = sret
                    && sty == ty
                {
                    self.sret_slot = sret;
                }
                self.expression(system, nodes, out, e, ty, report)
            }
            b"move" => self.move_out(system, nodes, out, head.next, want, report),
            b"copy" => {
                self.sret_slot = sret;
                self.expression(system, nodes, out, head.next, want, report)
            }
            b"forget" => {
                self.expression(system, nodes, out, head.next, UNKNOWN, report)?;
                Ok(Value::Unit)
            }
            b"set!" => self.assign(system, nodes, out, &node, report),
            b"if" => self.branch(system, nodes, out, index, &node, want, report),
            b"make" => {
                self.sret_slot = sret;
                self.make(system, nodes, out, index, &node, want, report)
            }
            b"repeat" => self.repeat_array(system, nodes, out, index, &node, want, report),
            b"some?" => self.some_test(system, nodes, out, head.next, report),
            b"if-some" => self.if_some(system, nodes, out, index, &node, want, report),
            b"while" | b"loop" => self.repeat(system, nodes, out, &node, h == b"while", report),
            b"break" | b"continue" => {
                if self.loop_count == 0 {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        index,
                        b"break or continue outside a loop",
                    )?;
                    return Ok(Value::Never);
                }
                let (end, top) = self.loops[self.loop_count - 1];
                let (break_mark, continue_mark) = self.loop_marks[self.loop_count - 1];
                let target = if h == b"break" { end } else { top };
                let mark = if h == b"break" {
                    break_mark
                } else {
                    continue_mark
                };
                self.release_scope(system, out, mark)?;
                self.jump(system, out, target)?;
                Ok(Value::Never)
            }
            b"return" if self.inline_return.is_some() => {
                self.inline_return_statement(system, nodes, out, index, report)
            }
            b"return" => {
                self.line(system, out, &[b"scope-push"])?;
                let mut v = Value::Unit;
                if head.next != NO_NODE {
                    let want = self.result;
                    v = self.expression(system, nodes, out, head.next, want, report)?;
                    if v == Value::Never {
                        self.line(system, out, &[b"scope-pop"])?;
                        return Ok(Value::Never);
                    }
                }
                self.mismatch(system, nodes, report, index, v)?;
                self.return_with(system, out, v)?;
                self.line(system, out, &[b"scope-pop"])?;
                Ok(Value::Never)
            }
            b"loc" => {
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b"loc")?;
                let mut at = head.next;
                while at != NO_NODE {
                    let a = nodes.get(system, at)?;
                    if a.kind == Kind::Text {
                        let mut t = [0u8; 1024];
                        let n = nodes.text(system, &a, &mut t)?.min(1024);
                        self.emitter.text(system, out, &t[..n])?;
                    } else if a.kind == Kind::Integer {
                        let v = if a.negative {
                            (a.value as i128).wrapping_neg()
                        } else {
                            a.value as i128
                        };
                        self.emitter.number(system, out, v)?;
                    }
                    at = a.next;
                }
                self.emitter.close(system, out)?;
                Ok(Value::Unit)
            }
            b"unreachable" => {
                self.trap_jump(system, out, Trap::T07)?;
                Ok(Value::Never)
            }
            b"return-address" => {
                let d = if self.check.realisation.hardware() {
                    self.cap_vreg()
                } else {
                    self.vreg()
                };
                let mut dk = Key::new();
                rd(d, &mut dk);
                self.line(system, out, &[b"return-address", dk.get()])?;
                Ok(Value::Reg(d))
            }
            b"trap" => {
                let n = if head.next == NO_NODE {
                    0
                } else {
                    nodes.get(system, head.next)?.value as i128
                };
                let mut k = Key::new();
                k.number(n as u128, false);
                self.line(system, out, &[b"li", b"t1", k.get()])?;
                self.trap_jump(system, out, Trap::T09)?;
                Ok(Value::Never)
            }
            b"switch" => self.switch(system, nodes, out, index, &node, want, report),
            b"count" | b"subslice" => self.slice_form(system, nodes, out, index, h, report),
            b"tag" => self.tag_value(system, nodes, out, index, report),
            b"include-bytes" => {
                let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
                self.include_value(system, nodes, out, index, ty, report)
            }
            b"?" => self.question(system, nodes, out, index, report),
            b"tagbody" => self.tagbody(system, nodes, out, &node, report),
            b"go" => {
                let tag = nodes.get(system, head.next)?;
                let tl = text(system, nodes, &tag, &mut w)?;
                let id = self.check.spelled_as(system, &w[..tl])?;
                let mut i = if id.is_some() { self.tag_count } else { 0 };
                while i > 0 {
                    i -= 1;
                    if Some(self.tags[i].0) == id {
                        let label = self.tags[i].1;
                        let mark = self.tag_marks[i];
                        self.release_scope(system, out, mark)?;
                        self.jump(system, out, label)?;
                        return Ok(Value::Never);
                    }
                }
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"go to a tag not in an enclosing tagbody",
                )?;
                Ok(Value::Never)
            }
            b"fallthrough" => Ok(Value::Unit),
            b"feature-present?" => {
                let f = nodes.get(system, head.next)?;
                let fl = text(system, nodes, &f, &mut w)?;
                let v = self.check.target.has(&w[..fl]) as i128;
                let r = self.li(system, out, v)?;
                Ok(Value::Reg(r))
            }
            b"deref" if self.wraps(system, nodes, head.next, report)? => {
                self.memory_expression(system, nodes, out, index, h, report)
            }
            b"field" | b"index" | b"deref" => {
                let ty = self.type_of(system, nodes, index, want, report)?;
                if ty != UNKNOWN && self.refuse_memory(system, nodes, report, index, ty)? {
                    return Ok(Value::Unit);
                }
                let before = report.errors;
                match self.place_raw(system, nodes, out, index, report)? {
                    Some(p) => self.load_place(system, out, p),
                    None => {
                        if report.errors == before {
                            self.unsupported(system, nodes, report, index, b"this place")?;
                        }
                        Ok(Value::Unit)
                    }
                }
            }
            b"borrow" | b"borrow-mut" => self.borrow_wanted(
                system,
                nodes,
                out,
                head.next,
                h == b"borrow-mut",
                want,
                report,
            ),
            b"cap-alloc" | b"cap-free" | b"copy-caps" | b"copy-bytes" => {
                self.memory_form(system, nodes, out, index, h, report)
            }
            b"addr-of" => match self.addressed(system, nodes, out, head.next, report)? {
                Some(p) => {
                    if p.width != 0 {
                        self.unsupported(
                            system,
                            nodes,
                            report,
                            index,
                            b"the address of a bit-field",
                        )?;
                        return Ok(Value::Unit);
                    }
                    let a = self.add_offset(system, out, p.base, p.offset)?;
                    if self.soft_pointers() {
                        return self.soft_address(
                            system,
                            nodes,
                            out,
                            head.next,
                            a,
                            p.descriptor,
                            report,
                        );
                    }
                    Ok(Value::Reg(a))
                }
                None => {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        index,
                        b"the address of what is not a place",
                    )?;
                    Ok(Value::Unit)
                }
            },
            b"uninit" | b"undef" => {
                let ty = self.parse_type(system, nodes, head.next)?;
                let info = self.info(system, ty)?;
                if !info.caps && Lower::scalar(&info) && info.size <= self.xlen {
                    let r = self.li(system, out, 0)?;
                    return Ok(Value::Reg(r));
                }
                Ok(Value::Addr(
                    self.temporary(system, out, info.size, info.align)?,
                ))
            }
            b"go-indirect"
            | b"label-address"
            | b"offsetof"
            | b"reset!"
            | b"reset-vals!"
            | b"compare-and-set!"
            | b"compare-and-set-vals!"
            | b"swap!"
            | b"swap-vals!"
            | b"vreset!"
            | b"vswap!"
            | b"asm"
            | b"asm-block" => self.memory_expression(system, nodes, out, index, h, report),
            b"fadd" | b"fsub" | b"fmul" | b"fdiv" | b"frem" | b"fma" | b"fsqrt" | b"fneg"
            | b"fabs" | b"fmin" | b"fmax" | b"fcmp.ord" | b"fcmp.unord" | b"fclassify"
            | b"fe-get-round" | b"fe-set-round" | b"fe-test-except" | b"fe-clear-except" => {
                self.extended_float(system, nodes, out, index, h, want, report)
            }
            b"complex-make" | b"complex-real" | b"complex-imag" | b"complex-conj"
            | b"complex-add" | b"complex-sub" | b"complex-mul" | b"complex-div"
            | b"complex-abs" => self.complex_form(system, nodes, out, index, h, want, report),
            b"vla-alloc" | b"vla-restore" | b"alloca" => {
                self.vla_form(system, nodes, out, index, h, report)
            }
            b"va-start" | b"va-end" | b"va-copy" | b"va-arg" => {
                self.va_form(system, nodes, out, index, h, report)
            }
            b"setjmp" | b"longjmp" => self.setjmp_form(system, nodes, out, index, h, report),
            b"try" | b"throw" | b"rethrow" | b"landing-pad" | b"unwind-resume"
            | b"catch-unwind" | b"panic" | b"noexcept-expr" => {
                self.exception_form(system, nodes, out, index, h, want, report)
            }
            b"async-block" | b"await" | b"gen-block" | b"yield" | b"coro-create"
            | b"coro-suspend" | b"co-await" | b"co-yield" | b"co-return" | b"coro-resume"
            | b"coro-destroy" | b"coro-done?" | b"coro-promise" => {
                self.coroutine_form(system, nodes, out, index, h, want, report)
            }
            b"compiler-fence" => Ok(Value::Unit),
            b"atomic-fence" => {
                self.line(system, out, &[b"fence", b"rw", b"rw"])?;
                Ok(Value::Unit)
            }
            b"atomic-load" => {
                let mut arg = head.next;
                let mut order = [0u8; NAME_BYTES];
                let mut ol = 0usize;
                if arg != NO_NODE {
                    let an = nodes.get(system, arg)?;
                    if an.kind == Kind::List && an.first != NO_NODE {
                        let ah = nodes.get(system, an.first)?;
                        if nodes.is(system, &ah, b"meta")? && ah.next != NO_NODE {
                            let map = ah.next;
                            if let Some(ov) =
                                crate::shape::shape::get(system, nodes, map, b":order")?
                            {
                                let on = nodes.get(system, ov)?;
                                ol = text(system, nodes, &on, &mut order)?;
                            }
                            arg = nodes.get(system, map)?.next;
                        }
                    }
                }
                let pt = self.type_of(system, nodes, arg, UNKNOWN, report)?;
                let elem = if pt != UNKNOWN {
                    let pi = self.info(system, pt)?;
                    if pi.element != UNKNOWN {
                        pi.element
                    } else {
                        want
                    }
                } else {
                    want
                };
                let pv = self.expression(system, nodes, out, arg, pt, report)?;
                let place = match pv {
                    Value::Reg(r) => Place::new(r, 0, elem),
                    Value::Pair(a, d) => Place::with_descriptor(a, 0, elem, d),
                    Value::Never => return Ok(Value::Never),
                    _ => return Ok(Value::Unit),
                };
                let ord = &order[..ol];
                if ord.is_empty() || ord == b":seq-cst" {
                    self.line(system, out, &[b"fence", b"rw", b"rw"])?;
                }
                let v = self.load_place(system, out, place)?;
                if ord.is_empty() || ord == b":seq-cst" || ord == b":acquire" || ord == b":acq-rel"
                {
                    self.line(system, out, &[b"fence", b"r", b"rw"])?;
                }
                Ok(v)
            }
            b"atomic-store" => {
                let mut arg = head.next;
                let mut order = [0u8; NAME_BYTES];
                let mut ol = 0usize;
                let val_node = if arg != NO_NODE {
                    let an = nodes.get(system, arg)?;
                    let next = an.next;
                    if an.kind == Kind::List && an.first != NO_NODE {
                        let ah = nodes.get(system, an.first)?;
                        if nodes.is(system, &ah, b"meta")? && ah.next != NO_NODE {
                            let map = ah.next;
                            if let Some(ov) =
                                crate::shape::shape::get(system, nodes, map, b":order")?
                            {
                                let on = nodes.get(system, ov)?;
                                ol = text(system, nodes, &on, &mut order)?;
                            }
                            arg = nodes.get(system, map)?.next;
                        }
                    }
                    next
                } else {
                    NO_NODE
                };
                let pt = self.type_of(system, nodes, arg, UNKNOWN, report)?;
                let elem = if pt != UNKNOWN {
                    let pi = self.info(system, pt)?;
                    if pi.element != UNKNOWN {
                        pi.element
                    } else {
                        USIZE
                    }
                } else {
                    USIZE
                };
                let pv = self.expression(system, nodes, out, arg, pt, report)?;
                let vv = if val_node != NO_NODE {
                    self.expression(system, nodes, out, val_node, elem, report)?
                } else {
                    Value::Unit
                };
                let place = match pv {
                    Value::Reg(r) => Place::new(r, 0, elem),
                    Value::Pair(a, d) => Place::with_descriptor(a, 0, elem, d),
                    Value::Never => return Ok(Value::Never),
                    _ => return Ok(Value::Unit),
                };
                let ord = &order[..ol];
                if ord.is_empty() || ord == b":seq-cst" || ord == b":release" || ord == b":acq-rel"
                {
                    self.line(system, out, &[b"fence", b"rw", b"w"])?;
                }
                self.store_place(system, out, place, vv)?;
                if ord.is_empty() || ord == b":seq-cst" {
                    self.line(system, out, &[b"fence", b"rw", b"rw"])?;
                }
                Ok(Value::Unit)
            }
            b"sizeof" | b"alignof" => {
                let v = self.layout_value(system, nodes, index, h)?.unwrap_or(0);
                let r = self.li(system, out, v as i128)?;
                Ok(Value::Reg(r))
            }
            b"zero-init"
            | b"cast.ptr"
            | b"cast.const"
            | b"cast.static"
            | b"cast.dynamic"
            | b"cast.reinterpret"
            | b"unsized-coerce"
            | b"base-cast"
            | b"sizeof-val"
            | b"alignof-val"
            | b"type-trait"
            | b"pretty-function"
            | b"ptr-offset"
            | b"ptr-diff"
            | b"slice-from-raw"
            | b"cap-alloc-aligned"
            | b"cap-realloc"
            | b"mem-zero"
            | b"mem-move"
            | b"mem-cmp"
            | b"atomic-rmw"
            | b"atomic-is-lock-free?"
            | b"neg.wrap"
            | b"neg.trap"
            | b"abs"
            | b"clz"
            | b"ctz"
            | b"popcnt"
            | b"bswap"
            | b"bitrev"
            | b"rotl"
            | b"rotr"
            | b"min"
            | b"max"
            | b"select"
                if self
                    .check
                    .declarations
                    .find(system, h)
                    .map_err(Error::Window)?
                    != Some(crate::analyze::declarations::FUNCTION) =>
            {
                self.extended_misc(system, nodes, out, index, h, want, report)
            }
            b"spaceship" | b"add.overflow" | b"sub.overflow" | b"mul.overflow" | b"add.carry"
            | b"mul.wide" | b"fn-ref" | b"const-eval" | b"let-pat" | b"let-static" | b"match"
            | b"if-let" | b"while-let" | b"for-iter" | b"if-consteval" | b"defer"
            | b"scope-exit" | b"drop" | b"drop-in-place" | b"placement-new" | b"borrow-rref"
            | b"forward" | b"pin-new" | b"pin-project" | b"member-access" | b"member-call"
            | b"typeid" | b"lambda" | b"trait-call" | b"vcall" | b"vec-load" | b"vec-store"
            | b"vec-splat" | b"vec-extract" | b"vec-insert" | b"vec-shuffle" | b"vec-mask"
            | b"vec-select" | b"vec-reduce" => {
                self.extended_misc(system, nodes, out, index, h, want, report)
            }
            _ => {
                let is_local_fn = match self.scope.find_value(h) {
                    Some((t, _))
                        if self.info(system, t)?.shape == crate::types::info::Shape::Fn =>
                    {
                        true
                    }
                    _ => {
                        let mut fn_slot = Key::new();
                        match self.scope.find(h, &mut fn_slot) {
                            Some(t)
                                if self.info(system, t)?.shape == crate::types::info::Shape::Fn =>
                            {
                                true
                            }
                            _ => false,
                        }
                    }
                };
                let is_declared_fn = self
                    .check
                    .declarations
                    .find(system, h)
                    .map_err(Error::Window)?
                    == Some(crate::analyze::declarations::FUNCTION);
                if !is_local_fn && !is_declared_fn && self.check.forms.expression(h).is_some() {
                    return self.operation(system, nodes, out, index, h, want, report);
                }
                if !is_local_fn && !is_declared_fn && self.check.capabilities.find(h).is_some() {
                    return self.capability(system, nodes, out, &node, h, report);
                }
                self.sret_slot = sret;
                self.call(system, nodes, out, index, &node, h, report)
            }
        }
    }

    fn is_existing_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if index == NO_NODE || depth > 8 {
            return Ok(false);
        }
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Symbol {
            return Ok(true);
        }
        if n.kind != Kind::List || n.first == NO_NODE || n.bracket != Bracket::Round {
            return Ok(false);
        }
        let hd = nodes.get(system, n.first)?;
        if hd.kind != Kind::Symbol {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &hd, &mut t)?;
        let h = &t[..hl];
        if h == b"deref" {
            return self.ptr_init_no_temp_escape(system, nodes, hd.next, depth + 1);
        }
        if h == b"field" || h == b"index" {
            return self.is_existing_place(system, nodes, hd.next, depth + 1);
        }
        Ok(false)
    }

    pub(super) fn load(
        &mut self,
        system: &mut System,
        out: &mut Output,
        slot: &Key,
        ty: Ty,
    ) -> Result<Value, Error> {
        if ty == UNIT || ty == NEVER || self.info(system, ty)?.size == 0 {
            return Ok(Value::Unit);
        }
        if self.class(system, ty)? == b"pair" {
            let mut a = Binding::new();
            Lower::mem(slot, 0, &mut a);
            let lo = self.internal(system, out, b"load", USIZE, &[a])?;
            let mut b = Binding::new();
            Lower::mem(slot, self.xlen, &mut b);
            let hi = self.internal(system, out, b"load", USIZE, &[b])?;
            if let (Value::Reg(l), Value::Reg(h)) = (lo, hi) {
                return Ok(Value::Pair(l, h));
            }
            return Ok(Value::Unit);
        }
        let mut a = Binding::new();
        Lower::mem(slot, 0, &mut a);
        self.internal(system, out, b"load", ty, &[a])
    }

    pub(super) fn mem(slot: &Key, offset: u64, out: &mut Binding) {
        let mut k = Key::new();
        k.put(b"(slot ")
            .put(slot.get())
            .put(b" ")
            .number(offset as u128, false)
            .put(b")");
        let n = k.get().len();
        out.text[..n].copy_from_slice(k.get());
        out.text_length = n;
    }

    fn ptr_init_no_temp_escape(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if index == NO_NODE || depth > 8 {
            return Ok(false);
        }
        let n = nodes.get(system, index)?;
        match n.kind {
            Kind::Symbol | Kind::Integer | Kind::Boolean | Kind::Character | Kind::Decimal => {
                return Ok(true);
            }
            Kind::List if n.first != NO_NODE && n.bracket == Bracket::Round => {}
            _ => return Ok(false),
        }
        let hd = nodes.get(system, n.first)?;
        if hd.kind != Kind::Symbol {
            return Ok(false);
        }
        let mut t = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &hd, &mut t)?;
        let h = &t[..hl];
        if h == b"the" || h == b"cast" || h == b"bitcast" {
            let arg = if hd.next != NO_NODE {
                nodes.get(system, hd.next)?.next
            } else {
                NO_NODE
            };
            return self.ptr_init_no_temp_escape(system, nodes, arg, depth + 1);
        }
        if h == b"unsafe" && hd.next != NO_NODE {
            let body = nodes.get(system, hd.next)?.next;
            if body != NO_NODE && nodes.get(system, body)?.next == NO_NODE {
                return self.ptr_init_no_temp_escape(system, nodes, body, depth + 1);
            }
            return Ok(false);
        }
        if h == b"deref" || h == b"field" || h == b"index" {
            return Ok(true);
        }
        if h == b"addr-of"
            || h == b"borrow"
            || h == b"borrow-mut"
            || h == b"begin"
            || h == b"let"
            || h == b"if"
            || h == b"switch"
            || h == b"make"
            || h == b"repeat"
            || h == b"uninit"
            || h == b"call"
        {
            return Ok(false);
        }
        let mut arg = hd.next;
        while arg != NO_NODE {
            if !self.arg_no_temp_addr(system, nodes, arg, depth + 1)? {
                return Ok(false);
            }
            arg = nodes.get(system, arg)?.next;
        }
        Ok(true)
    }

    pub(super) fn store(
        &mut self,
        system: &mut System,
        out: &mut Output,
        slot: &Key,
        ty: Ty,
        value: Value,
    ) -> Result<(), Error> {
        let (halves, count, ty) = match value {
            Value::Reg(r) => ([r, 0], 1, ty),
            Value::Pair(l, h) => ([l, h], 2, USIZE),
            Value::Addr(src) => {
                let info = self.info(system, ty)?;
                let dst = self.slot_address_raw(system, out, slot.get())?;
                return self.copy(system, out, dst, src, info.size, info.align);
            }
            _ => return Ok(()),
        };
        let mut i = 0;
        while i < count {
            let mut a = Binding::new();
            Lower::mem(slot, i as u64 * self.xlen, &mut a);
            let mut v = Binding::new();
            v.reg = halves[i];
            self.internal(system, out, b"store", ty, &[a, v])?;
            i += 1;
        }
        Ok(())
    }

    pub(super) fn symbol(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, node, &mut t)?;
        let word = &t[..l];
        if let Some((_, v)) = self.scope.find_value(word) {
            return Ok(v);
        }
        let mut slot = Key::new();
        if let Some(ty) = self.scope.find(word, &mut slot) {
            if self.class(system, ty)? == b"memory" {
                if self.refuse_memory(system, nodes, report, index, ty)? {
                    return Ok(Value::Unit);
                }
                let a = self.slot_address_raw(system, out, slot.get())?;
                return Ok(Value::Addr(a));
            }
            return self.load(system, out, &slot, ty);
        }
        if word == b"unit" {
            return Ok(Value::Unit);
        }
        if let Some((ty, v)) = self.named_constant(system, word)? {
            let v = if ty != UNKNOWN && ty != LITERAL {
                let mut info = self.info(system, ty)?;
                if info.shape == Shape::Enum {
                    info = self.info(system, info.element)?;
                }
                if info.shape == Shape::Signed || info.shape == Shape::Unsigned {
                    self.fit(v, &info)
                } else {
                    v
                }
            } else {
                v
            };
            return self.literal(system, out, v, ty);
        }
        if let Ok(Some(v)) = self.check.declarations.value(system, word) {
            if v.function {
                let mut w = [0u8; NAME_BYTES];
                w[..l].copy_from_slice(word);
                self.note_out_of_line(system, &w[..l])?;
                let kind: &[u8] = if self.check.realisation == Realisation::Cheriot {
                    b"entry"
                } else {
                    b"function"
                };
                let r = self.named_address(system, out, kind, &w[..l])?;
                if r >= CAP_BASE && self.check.realisation == Realisation::Rvy {
                    let d = self.cap_vreg();
                    let mut dk = Key::new();
                    rd(d, &mut dk);
                    let mut rk = Key::new();
                    rd(r, &mut rk);
                    self.line(system, out, &[b"yseale", dk.get(), rk.get()])?;
                    return Ok(Value::Reg(d));
                }
                if self.soft_pointers() {
                    let d =
                        self.soft_root(system, out, r, 0, crate::emit::capabilities::FUNCTION)?;
                    return Ok(Value::Pair(r, d));
                }
                return Ok(Value::Reg(r));
            }
            if let Ok(Some(crate::analyze::declarations::MMIO)) =
                self.check.declarations.find(system, word)
            {
                let mut w = [0u8; NAME_BYTES];
                w[..l].copy_from_slice(word);
                let r = self.named_address(system, out, b"mmio", &w[..l])?;
                if self.soft_pointers() {
                    let element = self.info(system, v.ty)?.element;
                    let size = if element == UNKNOWN {
                        0
                    } else {
                        self.info(system, element)?.size
                    };
                    let d =
                        self.soft_root(system, out, r, size, crate::emit::capabilities::GLOBAL)?;
                    return Ok(Value::Pair(r, d));
                }
                return Ok(Value::Reg(r));
            }
            if self.refuse_memory(system, nodes, report, index, v.ty)? {
                return Ok(Value::Unit);
            }
            let mut w = [0u8; NAME_BYTES];
            w[..l].copy_from_slice(word);
            let base = self.named_address(system, out, b"global", &w[..l])?;
            return self.load_place(system, out, Place::new(base, 0, v.ty));
        }
        let mut m = crate::shape::message::Message::new();
        m.put(b"`")
            .put(word)
            .put(b"` is not a local, constant or global");
        report.error(system, nodes, b"E003", index, m.get());
        Ok(Value::Unit)
    }

    pub(super) fn trap_jump(
        &mut self,
        system: &mut System,
        out: &mut Output,
        trap: Trap,
    ) -> Result<(), Error> {
        self.traps |= 1 << (trap.number() - 1);
        let mut l = Key::new();
        self.trap_label(trap, &mut l);
        self.line(system, out, &[b"jal", b"zero", l.get()])
    }

    pub(super) fn wide_uninit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        info: &Info,
    ) -> Result<bool, Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(false);
        }
        let head = nodes.get(system, node.first)?;
        if !nodes.is(system, &head, b"uninit")? {
            return Ok(false);
        }
        Ok(info.caps || !Lower::scalar(info) || info.size > self.xlen)
    }
}
