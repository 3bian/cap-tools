// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::analyze::analyze::{Check, text};
use crate::analyze::passes::lease::Lease;
use crate::report::Report;
use crate::shape::message::Message;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{DECIMAL, INTEGER, Shape, Ty, UNKNOWN};
use crate::types::types::{FROM, REGIONS};

use super::{
    ASSIGN, BORROW, DEREF, FREE, Frame, GLOBALS, HOLDER, INITIALIZES, IS_GLOBAL, IS_PARAM, LITERAL,
    LOOPS, Loan, MOVE, NONE, NOP, OUT, OWN, PARAM, PART_VAGUE, PATH, Place, READ, RETURN, SUBSET,
    TAGS, THROUGH, UNINIT, UNREAD, USE, WRITE, initializes, keyed_pointer, matches_scalar, unread,
};

impl Check {
    pub(super) fn absent(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        root: &[u8],
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 256 {
            return Ok(false);
        }
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            return Ok(!nodes.is(system, &node, root)?);
        }
        if node.kind != Kind::List {
            return Ok(true);
        }
        let mut c = node.first;
        while c != NO_NODE {
            if !self.absent(system, nodes, c, root, depth + 1)? {
                return Ok(false);
            }
            c = nodes.get(system, c)?.next;
        }
        Ok(true)
    }

    fn all_static_leases(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        let info = self.types.info(system, ty)?;
        if (info.shape == Shape::Lease || info.shape == Shape::Slice)
            && info.mode == crate::types::info::WRITE
        {
            return Ok(false);
        }
        let mut regs = [0u32; REGIONS];
        let (rn, elided) = self.types.lease_regions(system, ty, &mut regs)?;
        if rn == 0 || elided {
            return Ok(false);
        }
        let mut i = 0;
        while i < rn {
            let w = regs[i];
            if w & FROM != 0 {
                return Ok(false);
            }
            let mut buf = [0u8; NAME_BYTES];
            let f = crate::types::info::Field::new(w, UNKNOWN);
            let n = self.types.field_name(system, &f, &mut buf)?;
            if &buf[..n] != b"static" {
                return Ok(false);
            }
            i += 1;
        }
        Ok(true)
    }

    fn body_const_return_kind(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut at: u32,
    ) -> Result<u8, Error> {
        let mut expr = NO_NODE;
        while at != NO_NODE {
            let n = nodes.get(system, at)?;
            let is_loc = if n.kind == Kind::List && n.first != NO_NODE {
                let h = nodes.get(system, n.first)?;
                nodes.is(system, &h, b"loc")?
            } else {
                false
            };
            if !is_loc {
                if expr != NO_NODE {
                    return Ok(0);
                }
                expr = at;
            }
            at = n.next;
        }
        if expr == NO_NODE {
            return Ok(0);
        }
        let en = nodes.get(system, expr)?;
        if en.kind == Kind::List && en.first != NO_NODE {
            let eh = nodes.get(system, en.first)?;
            if en.children == 2 && nodes.is(system, &eh, b"return")? {
                return self.const_int_kind(system, nodes, en.last);
            }
            if nodes.is(system, &eh, b"begin")? {
                return self.body_const_return_kind(system, nodes, eh.next);
            }
        }
        self.const_int_kind(system, nodes, expr)
    }

    fn const_int_kind(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut index: u32,
    ) -> Result<u8, Error> {
        let mut depth = 0;
        while index != NO_NODE && depth < 8 {
            let n = nodes.get(system, index)?;
            if n.kind == Kind::Integer {
                return Ok(if n.value == 0 { 1 } else { 2 });
            }
            if n.kind == Kind::Boolean {
                return Ok(if n.value == 0 { 1 } else { 2 });
            }
            if n.kind == Kind::List && n.first != NO_NODE {
                let h = nodes.get(system, n.first)?;
                if (n.children == 3 && nodes.is(system, &h, b"the")?)
                    || nodes.is(system, &h, b"unsafe")?
                {
                    index = n.last;
                    depth += 1;
                    continue;
                }
                if h.kind == Kind::Symbol {
                    let mut w = [0u8; NAME_BYTES];
                    let l = text(system, nodes, &h, &mut w)?;
                    let k = self.leases.lookup_const_fn(&w[..l]);
                    if k != 0 {
                        return Ok(k);
                    }
                }
            }
            break;
        }
        Ok(0)
    }

    pub(super) fn element_key(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<(u32, u32)>, Error> {
        let e = self.without_the(system, nodes, index)?;
        if let Some(k) = self.small(system, nodes, e)? {
            return Ok(Some((LITERAL, k)));
        }
        let l = self.index_local(system, nodes, e)?;
        if l != NONE {
            return Ok(Some((l, 0)));
        }
        let node = nodes.get(system, e)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, node.first)?;
        if !nodes.is(system, &head, b"add.trap")? || head.next == NO_NODE {
            return Ok(None);
        }
        let a = self.without_the(system, nodes, head.next)?;
        let b_at = nodes.get(system, head.next)?.next;
        if b_at == NO_NODE || nodes.get(system, b_at)?.next != NO_NODE {
            return Ok(None);
        }
        let b = self.without_the(system, nodes, b_at)?;
        let la = self.index_local(system, nodes, a)?;
        if la != NONE
            && let Some(k) = self.small(system, nodes, b)?
        {
            return Ok(Some((la, k)));
        }
        let lb = self.index_local(system, nodes, b)?;
        if lb != NONE
            && let Some(k) = self.small(system, nodes, a)?
        {
            return Ok(Some((lb, k)));
        }
        Ok(None)
    }

    pub(super) fn explicit_move(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Error> {
        let original = nodes.get(system, index)?;
        if original.parent != NO_NODE {
            let parent = nodes.get(system, original.parent)?;
            if parent.kind == Kind::List && parent.first != index {
                let head = nodes.get(system, parent.first)?;
                if nodes.is(system, &head, b"move")? {
                    return Ok(());
                }
            }
        }
        let mut list = original;
        list.kind = Kind::List;
        list.first = NO_NODE;
        list.last = NO_NODE;
        list.children = 0;
        list.text = 0;
        list.text_length = 0;
        list.synthetic = true;
        nodes.set(system, index, &list)?;
        let mut word = Node::new(Kind::Symbol, index, 0, original.start);
        word.synthetic = true;
        word.text = nodes.add_value(system, b"move")?;
        word.text_length = 4;
        nodes.add(system, &word)?;
        let mut copy = original;
        copy.parent = index;
        copy.next = NO_NODE;
        let c = nodes.add(system, &copy)?;
        let mut child = original.first;
        while child != NO_NODE {
            let mut k = nodes.get(system, child)?;
            k.parent = c;
            nodes.set(system, child, &k)?;
            child = k.next;
        }
        self.edited = true;
        Ok(())
    }

    pub(super) fn flow(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        if self.depth >= crate::shape::shape::NESTING {
            self.leases.full = true;
            return Ok(NONE);
        }
        self.depth += 1;
        let r = self.flow_node(system, nodes, index);
        self.depth -= 1;
        r
    }

    pub(super) fn flow_all(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let mut at = index;
        let mut last = NONE;
        while at != NO_NODE {
            last = self.flow(system, nodes, at)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(last)
    }

    pub(super) fn flow_call(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        h: &[u8],
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let callee = self.leases.find(system, h)?;
        if callee != NONE {
            let pid = self.leases.add_place(system, &Place::new(callee))?;
            self.leases.emit(system, READ, pid, 0, node.first)?;
        }
        let mut holders = [NONE; 64];
        let callee_value = if callee == NONE {
            match self.declarations.value(system, h) {
                Ok(v) => v,
                Err(e) => return Err(Error::Window(e)),
            }
        } else {
            None
        };
        let mut args = [NO_NODE; 64];
        let mut count = 0;
        let mut at = head.next;
        while at != NO_NODE {
            if count < 64 {
                args[count] = at;
            }
            count += 1;
            at = nodes.get(system, at)?.next;
        }
        let mut order = [0usize; 64];
        let listed = if count < 64 { count } else { 64 };
        let mut k = 0;
        while k < listed {
            order[k] = k;
            k += 1;
        }
        if listed > 1 {
            let mut deferred = [false; 64];
            let mut w_idx = 0;
            while w_idx + 1 < listed {
                if self.two_phase_at(system, nodes, &args[..listed], w_idx, callee_value)? {
                    deferred[w_idx] = true;
                }
                w_idx += 1;
            }
            let mut out = 0;
            let mut k = 0;
            while k < listed {
                if !deferred[k] {
                    order[out] = k;
                    out += 1;
                }
                k += 1;
            }
            let mut k = 0;
            while k < listed {
                if deferred[k] {
                    order[out] = k;
                    out += 1;
                }
                k += 1;
            }
        }
        let mut step = 0;
        while step < listed {
            let count = order[step];
            let at = args[count];
            step += 1;
            if let Some(cv) = callee_value
                && cv.function
                && (count as u32) < cv.params
            {
                let root = self.passed_pointee(system, nodes, at)?;
                let width = self.types.field(system, cv.first + count as u64)?.width;
                let keyed = width & (INITIALIZES | UNREAD) != 0;
                if root != NONE && (keyed || width & super::fills::WRITES != 0) {
                    let covered = if keyed {
                        self.parameter_covers(system, cv.first, count, root)?
                    } else {
                        self.contract_covers(system, nodes, cv.first, count, index, root)?
                    };
                    self.leases.unread += 1;
                    let v = self.flow(system, nodes, at);
                    self.leases.unread -= 1;
                    holders[count] = v?;
                    if width & UNREAD == 0 {
                        if covered {
                            self.leases.assign_parts(system, root, at)?;
                        } else {
                            self.leases.vaguely_root(root);
                        }
                    }
                    continue;
                }
            }
            if let Some(cv) = callee_value
                && cv.function
                && (count as u32) < cv.params
                && self.types.field(system, cv.first + count as u64)?.width & INITIALIZES != 0
            {
                let an = nodes.get(system, at)?;
                if an.kind == Kind::List && an.first != NO_NODE {
                    let ah = nodes.get(system, an.first)?;
                    let lends = nodes.is(system, &ah, b"borrow-mut")?;
                    if (lends || nodes.is(system, &ah, b"addr-of")?) && ah.next != NO_NODE {
                        let (place, ty) = self.flow_place(system, nodes, ah.next)?;
                        if place.root != NONE {
                            let pid = self.leases.add_place(system, &place)?;
                            self.leases.emit(system, WRITE, pid, 0, at)?;
                            let root_ty = self.leases.local_type(system, place.root)?;
                            let whole_array_decay = place.indexed
                                && place.length == 0
                                && place.key == LITERAL
                                && place.offset == 0
                                && self.shape(system, root_ty)? == Some(Shape::Array);
                            if (place.length == 0 && !place.indexed) || whole_array_decay {
                                self.leases.emit(system, ASSIGN, place.root, 0, at)?;
                                self.leases.last_init_local = place.root;
                            }
                        }
                        if lends {
                            holders[count] = self.lend_place(system, &place, ty, true, at)?;
                        }
                        continue;
                    }
                }
            }
            if let Some(cv) = callee_value
                && cv.function
                && (count as u32) < cv.params
                && self.types.field(system, cv.first + count as u64)?.width & UNREAD != 0
                && self.named_address(system, nodes, at)?
            {
                self.leases.unread += 1;
                let v = self.flow(system, nodes, at);
                self.leases.unread -= 1;
                holders[count] = v?;
                continue;
            }
            if let Some(cv) = callee_value
                && cv.function
                && (count as u32) < cv.params
            {
                let l = self.contract_fill(system, nodes, cv.first, count, index)?;
                if l != NONE {
                    if (l as usize) < 512 {
                        self.leases.const_int[l as usize] = 0;
                    }
                    let pid = self.leases.add_place(system, &Place::new(l))?;
                    self.leases.emit(system, WRITE, pid, 0, at)?;
                    self.leases.emit(system, ASSIGN, l, 0, at)?;
                    continue;
                }
            }
            let outer = self.leases.group;
            self.leases.group = if self.keeps_no_leases(system, nodes, index, callee_value)? {
                index
            } else {
                NONE
            };
            let mut want_read = false;
            if let Some(cv) = callee_value
                && cv.function
                && (count as u32) < cv.params
            {
                let pty = self.types.field(system, cv.first + count as u64)?.ty;
                let ps = self.shape(system, pty)?;
                if (ps == Some(Shape::Lease) || ps == Some(Shape::Slice))
                    && self.types.info(system, pty)?.mode != crate::types::info::WRITE
                {
                    want_read = true;
                }
            }
            let v = if want_read && nodes.get(system, at)?.kind == Kind::Symbol {
                let l = self.index_local(system, nodes, at)?;
                if l != NONE {
                    self.local_value_mode(system, l, at, true, true)?
                } else {
                    self.flow(system, nodes, at)?
                }
            } else {
                self.flow(system, nodes, at)?
            };
            self.leases.group = outer;
            holders[count] = v;
        }
        let mut at = if count > 64 { args[63] } else { NO_NODE };
        if at != NO_NODE {
            at = nodes.get(system, at)?.next;
        }
        while at != NO_NODE {
            self.flow(system, nodes, at)?;
            at = nodes.get(system, at)?.next;
        }
        let mut i = 0;
        while i < count && i < 64 {
            if holders[i] != NONE {
                self.leases.emit(system, USE, holders[i], 0, index)?;
            }
            i += 1;
        }
        let value = if callee == NONE {
            match self.declarations.value(system, h) {
                Ok(v) => v,
                Err(e) => return Err(Error::Window(e)),
            }
        } else {
            None
        };
        let v = match value {
            Some(v) if v.function => v,
            _ => return Ok(NONE),
        };
        if !self.types.holds_lease(system, v.ty)? || self.all_static_leases(system, v.ty)? {
            return Ok(NONE);
        }
        let t = self.leases.temp(system, index)?;
        if t == NONE {
            return Ok(NONE);
        }
        self.leases.emit(system, ASSIGN, t, 0, index)?;
        let mut wanted = [0u32; REGIONS];
        let (n, _) = self.types.lease_regions(system, v.ty, &mut wanted)?;
        let mut leases = 0;
        let mut i = 0;
        while i < v.params as u64 {
            let f = self.types.field(system, v.first + i)?;
            if self.types.holds_lease(system, f.ty)? {
                leases += 1;
            }
            i += 1;
        }
        let mut i = 0;
        while i < v.params as u64 && (i as usize) < count && (i as usize) < 64 {
            let f = self.types.field(system, v.first + i)?;
            let holder = holders[i as usize];
            if holder != NONE && self.types.holds_lease(system, f.ty)? {
                let mut r = [0u32; REGIONS];
                let (pn, _) = self.types.lease_regions(system, f.ty, &mut r)?;
                let mut flows = n == 0;
                let mut explicit_from = false;
                let mut k = 0;
                while k < n {
                    let w = wanted[k];
                    if w & FROM != 0 {
                        if f.name == w & !FROM {
                            flows = true;
                            explicit_from = true;
                        }
                    } else {
                        let mut j = 0;
                        while j < pn {
                            flows = flows || r[j] == w;
                            j += 1;
                        }
                    }
                    k += 1;
                }
                if flows || (n == 0 && leases != 1) {
                    let mut source = holder;
                    let ret_info = self.types.info(system, v.ty)?;
                    let ret_read = (ret_info.shape == Shape::Slice
                        || ret_info.shape == Shape::Lease)
                        && ret_info.mode != crate::types::info::WRITE;
                    let ret_write = (ret_info.shape == Shape::Slice
                        || ret_info.shape == Shape::Lease)
                        && ret_info.mode == crate::types::info::WRITE;
                    let param_info = self.types.info(system, f.ty)?;
                    if !explicit_from
                        && ret_write
                        && param_info.shape == Shape::Lease
                        && param_info.mode != crate::types::info::WRITE
                        && !self.types.holds_lease(system, param_info.element)?
                    {
                        i += 1;
                        continue;
                    }
                    if ret_read
                        && param_info.shape == Shape::Lease
                        && self.types.holds_lease(system, param_info.element)?
                    {
                        let arg_node = args[i as usize];
                        let an = nodes.get(system, arg_node)?;
                        let target = if an.kind == Kind::List && an.first != NO_NODE {
                            let ah = nodes.get(system, an.first)?;
                            if (nodes.is(system, &ah, b"borrow")?
                                || nodes.is(system, &ah, b"borrow-mut")?)
                                && ah.next != NO_NODE
                            {
                                ah.next
                            } else {
                                arg_node
                            }
                        } else {
                            arg_node
                        };
                        let (place, _) = self.flow_place(system, nodes, target)?;
                        let inner = place.root;
                        if inner != NONE && self.leases.local_flags(system, inner)? & HOLDER != 0 {
                            source = inner;
                        }
                    }
                    self.leases.emit(system, SUBSET, source, t, index)?;
                }
            }
            i += 1;
        }
        Ok(t)
    }

    pub(super) fn flow_if(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let c = head.next;
        if c == NO_NODE {
            return Ok(NONE);
        }
        self.flow(system, nodes, c)?;
        let mut const_branch: u8 = 0;
        {
            let cn = nodes.get(system, c)?;
            if cn.kind == Kind::List && cn.children == 3 {
                let ch = nodes.get(system, cn.first)?;
                let is_ne = nodes.is(system, &ch, b"ne")?;
                let is_eq =
                    !is_ne && (nodes.is(system, &ch, b"eq")? || nodes.is(system, &ch, b"eq?")?);
                if is_ne || is_eq {
                    let lhs = ch.next;
                    let rhs = cn.last;
                    let lhs_zero = self.const_int_kind(system, nodes, lhs)? == 1;
                    let rhs_zero = self.const_int_kind(system, nodes, rhs)? == 1;
                    let sym_node = if rhs_zero {
                        lhs
                    } else if lhs_zero {
                        rhs
                    } else {
                        NO_NODE
                    };
                    if sym_node != NO_NODE {
                        let sn = nodes.get(system, sym_node)?;
                        if sn.kind == Kind::Symbol {
                            let mut w = [0u8; NAME_BYTES];
                            let n = text(system, nodes, &sn, &mut w)?;
                            let lid = self.root(system, &w[..n])?;
                            if lid != NONE && (lid as usize) < 512 {
                                let k = self.leases.const_int[lid as usize];
                                if k == 2 {
                                    const_branch = if is_ne { 1 } else { 2 };
                                } else if k == 1 {
                                    const_branch = if is_eq { 1 } else { 2 };
                                }
                            }
                        }
                    }
                }
            }
        }
        let fork = self.leases.current;
        let then = nodes.get(system, c)?.next;
        let mut guard_flag = NONE;
        let mut guard_ne = false;
        if self.leases.guarded_count > 0 {
            let cn = nodes.get(system, c)?;
            if cn.kind == Kind::List && cn.children == 3 {
                let ch = nodes.get(system, cn.first)?;
                let is_ne = nodes.is(system, &ch, b"ne")?;
                let is_eq =
                    !is_ne && (nodes.is(system, &ch, b"eq")? || nodes.is(system, &ch, b"eq?")?);
                if is_ne || is_eq {
                    let lhs = ch.next;
                    let rhs = cn.last;
                    let ln = nodes.get(system, lhs)?;
                    let rn = nodes.get(system, rhs)?;
                    let sym_node = if rn.kind == Kind::Symbol && nodes.is(system, &rn, b"nil")? {
                        lhs
                    } else if ln.kind == Kind::Symbol && nodes.is(system, &ln, b"nil")? {
                        rhs
                    } else {
                        NO_NODE
                    };
                    if sym_node != NO_NODE {
                        let sn = nodes.get(system, sym_node)?;
                        if sn.kind == Kind::Symbol {
                            let mut w = [0u8; NAME_BYTES];
                            let n = text(system, nodes, &sn, &mut w)?;
                            guard_flag = self.root(system, &w[..n])?;
                            guard_ne = is_ne;
                        }
                    }
                }
            }
        }
        if guard_flag != NONE && guard_ne {
            let mut gi = 0;
            while gi < self.leases.guarded_count {
                if self.leases.guarded_by[gi].0 == guard_flag {
                    let target = self.leases.guarded_by[gi].1;
                    self.leases.emit(system, ASSIGN, target, 0, c)?;
                }
                gi += 1;
            }
        }
        let mut result = NONE;
        let ht = if const_branch == 2 {
            self.leases.current = NONE;
            NONE
        } else {
            self.flow(system, nodes, then)?
        };
        if ht != NONE {
            result = self.leases.temp(system, index)?;
            self.leases.emit(system, ASSIGN, result, 0, index)?;
            self.leases.emit(system, SUBSET, ht, result, index)?;
        }
        let mut end_then = self.leases.current;
        self.leases.current = fork;
        if guard_flag != NONE && !guard_ne {
            let mut gi = 0;
            while gi < self.leases.guarded_count {
                if self.leases.guarded_by[gi].0 == guard_flag {
                    let target = self.leases.guarded_by[gi].1;
                    self.leases.emit(system, ASSIGN, target, 0, c)?;
                }
                gi += 1;
            }
        }
        let other = if then == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, then)?.next
        };
        let he = if const_branch == 1 {
            self.leases.current = NONE;
            NONE
        } else {
            self.flow_all(system, nodes, other)?
        };
        if he != NONE {
            if result == NONE {
                result = self.leases.temp(system, index)?;
            }
            self.leases.emit(system, ASSIGN, result, 0, index)?;
            self.leases.emit(system, SUBSET, he, result, index)?;
        }
        let mut end_else = self.leases.current;
        self.leases.const_int = [0; 512];
        if result != NONE {
            if ht == NONE && end_then != NONE {
                self.leases.current = end_then;
                self.leases.emit(system, ASSIGN, result, 0, index)?;
                end_then = self.leases.current;
            }
            if he == NONE && end_else != NONE {
                self.leases.current = end_else;
                self.leases.emit(system, ASSIGN, result, 0, index)?;
                end_else = self.leases.current;
            }
        }
        if end_then == NONE && end_else == NONE {
            self.leases.current = NONE;
            return Ok(result);
        }
        let join = self.leases.detached(system, NOP, 0, 0, index)?;
        self.leases.edge(system, end_then, join)?;
        self.leases.edge(system, end_else, join)?;
        self.leases.current = join;
        Ok(result)
    }

    pub(super) fn flow_if_some(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        if head.next == NO_NODE {
            return Ok(NONE);
        }
        let b = nodes.get(system, head.next)?;
        if !crate::shape::shape::is_vector(&b) || b.children != 2 {
            return Ok(NONE);
        }
        let v = self.flow(system, nodes, b.last)?;
        let fork = self.leases.current;
        let mark = self.leases.scope_count;
        let name = nodes.get(system, b.first)?;
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &name, &mut t)?;
        let ty = self.leases.type_at(system, b.first)?;
        let shape = self.shape(system, ty)?;
        let mut flags = 0;
        if shape == Some(Shape::Lease) || v != NONE {
            flags |= HOLDER;
        }
        if self.types.holds_owner(system, ty)? {
            flags |= OWN;
        }
        let l = self.leases.local(system, &t[..n], ty, flags, b.first)?;
        self.leases.emit(system, ASSIGN, l, 0, b.first)?;
        if v != NONE && l != NONE {
            self.leases.emit(system, SUBSET, v, l, b.first)?;
        }
        self.leases.bind(system, &t[..n], l)?;
        let then = b.next;
        let mut result = NONE;
        let ht = self.flow(system, nodes, then)?;
        if ht != NONE {
            result = self.leases.temp(system, index)?;
            self.leases.emit(system, ASSIGN, result, 0, index)?;
            self.leases.emit(system, SUBSET, ht, result, index)?;
        }
        if self.leases.current != NONE {
            self.leases.kill_scope(system, mark, index)?;
        }
        self.leases.scope_count = mark;
        let mut end_then = self.leases.current;
        self.leases.current = fork;
        let other = if then == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, then)?.next
        };
        let he = self.flow_all(system, nodes, other)?;
        if he != NONE {
            if result == NONE {
                result = self.leases.temp(system, index)?;
            }
            self.leases.emit(system, ASSIGN, result, 0, index)?;
            self.leases.emit(system, SUBSET, he, result, index)?;
        }
        let mut end_else = self.leases.current;
        if result != NONE {
            if ht == NONE && end_then != NONE {
                self.leases.current = end_then;
                self.leases.emit(system, ASSIGN, result, 0, index)?;
                end_then = self.leases.current;
            }
            if he == NONE && end_else != NONE {
                self.leases.current = end_else;
                self.leases.emit(system, ASSIGN, result, 0, index)?;
                end_else = self.leases.current;
            }
        }
        if end_then == NONE && end_else == NONE {
            self.leases.current = NONE;
            return Ok(result);
        }
        let join = self.leases.detached(system, NOP, 0, 0, index)?;
        self.leases.edge(system, end_then, join)?;
        self.leases.edge(system, end_else, join)?;
        self.leases.current = join;
        Ok(result)
    }

    pub(super) fn flow_let(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        if head.next == NO_NODE {
            return Ok(NONE);
        }
        let bindings = nodes.get(system, head.next)?;
        let mark = self.leases.scope_count;
        let mut first_local = NONE;
        let mut at = if crate::shape::shape::is_vector(&bindings) {
            bindings.first
        } else {
            NO_NODE
        };
        while at != NO_NODE {
            let (_, _, is_ghost) = crate::shape::shape::binding_name_any(system, nodes, at)?;
            if is_ghost {
                at = crate::shape::shape::next_pair(system, nodes, at)?;
                continue;
            }
            let name = nodes.get(system, at)?;
            let value_at = name.next;
            if value_at != NO_NODE {
                let mut inner = value_at;
                let mut value = nodes.get(system, inner)?;
                if value.kind == Kind::List && value.children == 3 {
                    let vh = nodes.get(system, value.first)?;
                    if nodes.is(system, &vh, b"the")? {
                        inner = value.last;
                        value = nodes.get(system, inner)?;
                    }
                }
                let mut uninit = false;
                if value.kind == Kind::List && value.first != NO_NODE {
                    let vh = nodes.get(system, value.first)?;
                    uninit = nodes.is(system, &vh, b"uninit")?;
                }
                let v = if uninit {
                    NONE
                } else {
                    self.flow(system, nodes, value_at)?
                };
                let (name_at, _) = crate::shape::shape::binding_name(system, nodes, at)?;
                let name = nodes.get(system, name_at)?;
                let mut t = [0u8; NAME_BYTES];
                let n = text(system, nodes, &name, &mut t)?;
                let b_first = at;
                let ty = self.leases.type_at(system, b_first)?;
                let shape = self.shape(system, ty)?;
                let mut flags = 0;
                if shape == Some(Shape::Lease) || v != NONE || self.types.holds_lease(system, ty)? {
                    flags |= HOLDER;
                }
                if self.types.holds_owner(system, ty)? {
                    flags |= OWN;
                }
                let l = self.leases.local(system, &t[..n], ty, flags, b_first)?;
                if first_local == NONE {
                    first_local = l;
                }
                if !uninit && (l as usize) < 64 {
                    let mut nnode = value;
                    while nnode.kind == Kind::List && nnode.children == 3 {
                        let nh = nodes.get(system, nnode.first)?;
                        if nodes.is(system, &nh, b"cast")? || nodes.is(system, &nh, b"the")? {
                            nnode = nodes.get(system, nnode.last)?;
                        } else {
                            break;
                        }
                    }
                    if nnode.kind == Kind::Symbol && nodes.is(system, &nnode, b"nil")? {
                        self.leases.nil_init[l as usize] = true;
                    }
                }
                if uninit && ty != UNKNOWN {
                    let info = self.types.info(system, ty)?;
                    let record = if info.shape == Shape::Uninit {
                        info.element
                    } else {
                        ty
                    };
                    self.leases
                        .track(system, &mut self.types, l, &t[..n], record, false)?;
                }
                let proven = uninit
                    && l != NONE
                    && shape == Some(Shape::Array)
                    && self.prefix_proof(system, nodes, b_first, &t[..n])?;
                self.leases.emit(
                    system,
                    if uninit && !proven { UNINIT } else { ASSIGN },
                    l,
                    0,
                    b_first,
                )?;
                if v != NONE && l != NONE {
                    self.leases.emit(system, SUBSET, v, l, b_first)?;
                }
                self.leases.bind(system, &t[..n], l)?;
            }
            at = crate::shape::shape::next_pair(system, nodes, at)?;
        }
        let mut v = self.flow_all(system, nodes, bindings.next)?;
        if v != NONE && first_local != NONE && v >= first_local {
            let t = self.leases.temp(system, index)?;
            self.leases.emit(system, ASSIGN, t, 0, index)?;
            self.leases.emit(system, SUBSET, v, t, index)?;
            v = t;
        }
        if self.leases.current != NONE {
            self.leases.kill_scope(system, mark, index)?;
        }
        self.leases.scope_count = mark;
        Ok(v)
    }

    pub(super) fn flow_loop(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        test: bool,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        self.leases.const_int = [0; 512];
        let filled = if test {
            self.counted_fill(system, nodes, index)?
        } else {
            None
        };
        let top = self.leases.emit(system, NOP, 0, 0, index)?;
        let exit = self.leases.detached(system, NOP, 0, 0, index)?;
        if !self.push_frame(top, exit) {
            return Ok(NONE);
        }
        let mut body = head.next;
        if test && body != NO_NODE {
            self.flow(system, nodes, body)?;
            let c = self.leases.current;
            self.leases.edge(system, c, exit)?;
            body = nodes.get(system, body)?.next;
        }
        self.flow_all(system, nodes, body)?;
        let c = self.leases.current;
        self.leases.edge(system, c, top)?;
        self.leases.frame_count -= 1;
        let f = self.leases.frames[self.leases.frame_count];
        self.leases.current = exit;
        if let Some((first, count)) = filled {
            let mut l = first;
            while l < first + count {
                self.leases.emit(system, ASSIGN, l, 0, index)?;
                l += 1;
            }
        }
        Ok(f.temp)
    }

    pub(super) fn flow_make(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        if head.next == NO_NODE {
            return Ok(NONE);
        }
        let shape = match self.types.parse(system, nodes, head.next)? {
            crate::types::types::Parsed::Type(t) => Some(self.types.info(system, t)?.shape),
            crate::types::types::Parsed::Bad(_) => None,
        };
        let mut record = shape == Some(Shape::Record);
        let mut result = NONE;
        let mut at = nodes.get(system, head.next)?.next;
        if shape == Some(Shape::Variant) && at != NO_NODE {
            let vn = nodes.get(system, at)?;
            if crate::shape::shape::is_vector(&vn) && vn.first != NO_NODE {
                at = nodes.get(system, vn.first)?.next;
                if at != NO_NODE && crate::shape::shape::is_map(&nodes.get(system, at)?) {
                    record = true;
                }
            }
        }
        if record && at != NO_NODE && crate::shape::shape::is_map(&nodes.get(system, at)?) {
            at = nodes.get(system, at)?.first;
        }
        while at != NO_NODE {
            let p = nodes.get(system, at)?;
            let value = if record { p.next } else { at };
            if value == NO_NODE {
                break;
            }
            let v = self.flow(system, nodes, value)?;
            if v != NONE {
                if result == NONE {
                    result = self.leases.temp(system, index)?;
                    self.leases.emit(system, ASSIGN, result, 0, index)?;
                }
                self.leases.emit(system, SUBSET, v, result, value)?;
            }
            at = if record {
                crate::shape::shape::next_pair(system, nodes, at)?
            } else {
                p.next
            };
        }
        Ok(result)
    }

    pub(super) fn flow_node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        if index == NO_NODE {
            return Ok(NONE);
        }
        let mut t = [0u8; NAME_BYTES];
        let mut w = [0u8; NAME_BYTES];
        let node = nodes.get(system, index)?;
        match node.kind {
            Kind::Symbol => {
                let n = text(system, nodes, &node, &mut t)?;
                let l = self.root(system, &t[..n])?;
                if l == NONE {
                    return Ok(NONE);
                }
                let v = self.local_value(system, l, index, true)?;
                let flags = self.leases.local_flags(system, l)?;
                let global_owner = flags & IS_GLOBAL != 0 && {
                    let ty = self.leases.local_type(system, l)?;
                    self.types.holds_owner(system, ty)?
                };
                if flags & OWN != 0 || global_owner {
                    self.explicit_move(system, nodes, index)?;
                }
                return Ok(v);
            }
            Kind::List => {}
            _ => return Ok(NONE),
        }
        if node.first == NO_NODE {
            return Ok(NONE);
        }
        let head = nodes.get(system, node.first)?;
        if head.kind != Kind::Symbol {
            return self.flow_all(system, nodes, node.first);
        }
        let n = text(system, nodes, &head, &mut t)?;
        let h = &t[..n];
        match h {
            b"ghost" | b"old" | b"new" => Ok(NONE),
            b"with-region" => {
                if head.next == NO_NODE {
                    return Ok(NONE);
                }
                let body = nodes.get(system, head.next)?.next;
                self.flow_all(system, nodes, body)
            }
            b"region-alloc" => {
                if head.next == NO_NODE {
                    return Ok(NONE);
                }
                let ty = nodes.get(system, head.next)?.next;
                if ty != NO_NODE {
                    let init = nodes.get(system, ty)?.next;
                    if init != NO_NODE {
                        self.flow(system, nodes, init)?;
                    }
                }
                Ok(NONE)
            }
            b"with-provider" => {
                if head.next == NO_NODE {
                    return Ok(NONE);
                }
                let body = nodes.get(system, head.next)?.next;
                self.flow_all(system, nodes, body)
            }
            b"fail" => {
                self.leases.current = NONE;
                Ok(NONE)
            }
            b"handle" => {
                if head.next == NO_NODE {
                    return Ok(NONE);
                }
                let body = nodes.get(system, head.next)?.next;
                self.flow_all(system, nodes, body)
            }
            b"spawn" => {
                if head.next == NO_NODE {
                    return Ok(NONE);
                }
                let args = nodes.get(system, head.next)?.next;
                self.flow_all(system, nodes, args)?;
                Ok(NONE)
            }
            b"let" => self.flow_let(system, nodes, index),
            b"begin" => self.flow_all(system, nodes, head.next),
            b"unsafe" => {
                if head.next == NO_NODE {
                    return Ok(NONE);
                }
                let attrs = nodes.get(system, head.next)?;
                self.leases.exempt += 1;
                let v = self.flow_all(system, nodes, attrs.next);
                self.leases.exempt -= 1;
                v
            }
            b"the" | b"cast" | b"bitcast" => {
                if head.next == NO_NODE {
                    return Ok(NONE);
                }
                let e = nodes.get(system, head.next)?.next;
                let v = self.flow(system, nodes, e)?;
                let ty = self.leases.type_at(system, index)?;
                if ty != crate::types::info::UNKNOWN && self.all_static_leases(system, ty)? {
                    return Ok(NONE);
                }
                Ok(v)
            }
            b"if" => self.flow_if(system, nodes, index),
            b"make" => self.flow_make(system, nodes, index),
            b"some?" => {
                let e = head.next;
                if e == NO_NODE {
                    return Ok(NONE);
                }
                let en = nodes.get(system, e)?;
                let mut is_place = en.kind == Kind::Symbol;
                if en.kind == Kind::List && en.first != NO_NODE {
                    let eh = nodes.get(system, en.first)?;
                    is_place = nodes.is(system, &eh, b"field")?
                        || nodes.is(system, &eh, b"index")?
                        || nodes.is(system, &eh, b"deref")?;
                }
                if is_place {
                    let (place, _) = self.flow_place(system, nodes, e)?;
                    if place.root != NONE {
                        let pid = self.leases.add_place(system, &place)?;
                        self.leases.emit(system, READ, pid, 0, index)?;
                        return Ok(NONE);
                    }
                }
                let v = self.flow(system, nodes, e)?;
                if v != NONE {
                    self.leases.emit(system, USE, v, 0, e)?;
                }
                Ok(NONE)
            }
            b"if-some" => self.flow_if_some(system, nodes, index),
            b"while" | b"loop" => self.flow_loop(system, nodes, index, h == b"while"),
            b"break" => {
                let v = self.flow_all(system, nodes, head.next)?;
                self.jump(system, true, v, index)?;
                Ok(NONE)
            }
            b"continue" => {
                self.jump(system, false, NONE, index)?;
                Ok(NONE)
            }
            b"return" => {
                let v = self.flow_all(system, nodes, head.next)?;
                self.leases.emit(system, RETURN, v, 0, index)?;
                self.leases.current = NONE;
                Ok(NONE)
            }
            b"unreachable" | b"trap" => {
                self.flow_all(system, nodes, head.next)?;
                self.leases.current = NONE;
                Ok(NONE)
            }
            b"switch" => self.flow_switch(system, nodes, index),
            b"tagbody" => self.flow_tagbody(system, nodes, index),
            b"go" => {
                let target = nodes.get(system, head.next)?;
                let tn = text(system, nodes, &target, &mut w)?;
                let id = self.leases.interned(system, &w[..tn])?;
                let mut i = if id == NONE { 0 } else { self.leases.tag_count };
                while i > 0 {
                    i -= 1;
                    if self.leases.tags[i].0 == id {
                        let (_, point, mark) = self.leases.tags[i];
                        self.leases.kill_scope(system, mark, index)?;
                        let c = self.leases.current;
                        self.leases.edge(system, c, point)?;
                        break;
                    }
                }
                self.leases.current = NONE;
                Ok(NONE)
            }
            b"go-indirect" => self.flow_go_indirect(system, nodes, index),
            b"label-address" | b"return-address" => Ok(NONE),
            b"reset!"
            | b"reset-vals!"
            | b"compare-and-set!"
            | b"compare-and-set-vals!"
            | b"swap!"
            | b"swap-vals!"
            | b"vreset!"
            | b"vswap!" => self.flow_access(system, nodes, index, h),
            b"borrow" | b"borrow-mut" | b"borrow-rref" | b"forward" => self.lend(
                system,
                nodes,
                head.next,
                h == b"borrow-mut" || h == b"borrow-rref" || h == b"forward",
                index,
            ),
            b"move" => {
                let arg = head.next;
                if arg == NO_NODE {
                    return Ok(NONE);
                }
                let a = nodes.get(system, arg)?;
                if a.kind != Kind::Symbol {
                    return self.flow(system, nodes, arg);
                }
                let an = text(system, nodes, &a, &mut w)?;
                let l = self.root(system, &w[..an])?;
                if l == NONE {
                    return Ok(NONE);
                }
                let pid = self.leases.add_place(system, &Place::new(l))?;
                self.leases.emit(system, READ, pid, 0, arg)?;
                let flags = self.leases.local_flags(system, l)?;
                let mut v = NONE;
                if flags & HOLDER != 0 {
                    v = self.leases.temp(system, index)?;
                    self.leases.emit(system, ASSIGN, v, 0, index)?;
                    self.leases.emit(system, SUBSET, l, v, index)?;
                }
                self.leases.emit(system, MOVE, l, 0, arg)?;
                Ok(v)
            }
            b"copy" => {
                let arg = head.next;
                if arg == NO_NODE {
                    return Ok(NONE);
                }
                let a = nodes.get(system, arg)?;
                if a.kind == Kind::Symbol {
                    let an = text(system, nodes, &a, &mut w)?;
                    let l = self.root(system, &w[..an])?;
                    if l != NONE {
                        return self.local_value(system, l, arg, false);
                    }
                    return Ok(NONE);
                }
                self.flow(system, nodes, arg)
            }
            b"cap-free" | b"drop" | b"drop-in-place" => {
                let arg = head.next;
                if arg != NO_NODE {
                    let a = nodes.get(system, arg)?;
                    if a.kind == Kind::Symbol && (h == b"drop" || h == b"drop-in-place") {
                        let al = text(system, nodes, &a, &mut w)?;
                        let l = self.root(system, &w[..al])?;
                        if l != NONE {
                            self.leases.emit(system, FREE, l, 0, arg)?;
                            return Ok(NONE);
                        }
                    }
                    if a.kind == Kind::List && a.first != NO_NODE {
                        let ah = nodes.get(system, a.first)?;
                        let x = ah.next;
                        if nodes.is(system, &ah, b"move")? && x != NO_NODE {
                            let xn = nodes.get(system, x)?;
                            let xl = text(system, nodes, &xn, &mut w)?;
                            let l = self.root(system, &w[..xl])?;
                            if xn.kind == Kind::Symbol && l != NONE {
                                self.leases.emit(system, FREE, l, 0, x)?;
                                return Ok(NONE);
                            }
                        }
                    }
                }
                self.flow_all(system, nodes, arg)?;
                Ok(NONE)
            }
            b"setjmp" | b"va-start" | b"va-copy" => {
                if head.next != NO_NODE {
                    let arg = nodes.get(system, head.next)?;
                    let target = if arg.kind == Kind::List && arg.first != NO_NODE {
                        let af = nodes.get(system, arg.first)?;
                        if nodes.is(system, &af, b"addr-of")? {
                            af.next
                        } else {
                            head.next
                        }
                    } else {
                        head.next
                    };
                    let (place, _) = self.flow_place(system, nodes, target)?;
                    if place.root != NONE {
                        let pid = self.leases.add_place(system, &place)?;
                        self.leases.emit(system, WRITE, pid, 0, head.next)?;
                        if place.length == 0 && !place.indexed {
                            self.leases.emit(system, ASSIGN, place.root, 0, head.next)?;
                        }
                    }
                    if arg.next != NO_NODE {
                        self.flow_all(system, nodes, arg.next)?;
                    }
                }
                Ok(NONE)
            }
            b"try" => {
                if head.next != NO_NODE {
                    self.flow_node(system, nodes, head.next)?;
                    let mut clause = nodes.get(system, head.next)?.next;
                    while clause != NO_NODE {
                        let cn = nodes.get(system, clause)?;
                        if cn.kind == Kind::List && cn.first != NO_NODE {
                            let ch = nodes.get(system, cn.first)?;
                            let mut ct = [0u8; NAME_BYTES];
                            let cl = text(system, nodes, &ch, &mut ct)?;
                            if &ct[..cl] == b"catch" {
                                let spec = ch.next;
                                if spec != NO_NODE {
                                    let sn = nodes.get(system, spec)?;
                                    let body_start = if crate::shape::shape::is_vector(&sn) {
                                        sn.next
                                    } else {
                                        spec
                                    };
                                    if body_start != NO_NODE {
                                        self.flow_all(system, nodes, body_start)?;
                                    }
                                }
                            } else if &ct[..cl] == b"catch-all" || &ct[..cl] == b"finally" {
                                if ch.next != NO_NODE {
                                    self.flow_all(system, nodes, ch.next)?;
                                }
                            } else {
                                self.flow_node(system, nodes, clause)?;
                            }
                        } else {
                            self.flow_node(system, nodes, clause)?;
                        }
                        clause = cn.next;
                    }
                }
                Ok(NONE)
            }
            b"catch-unwind" | b"defer" | b"scope-exit" | b"lambda" | b"async-block"
            | b"gen-block" | b"await" | b"co-await" | b"co-yield" | b"yield" | b"pin-new"
            | b"pin-project" | b"placement-new" | b"vla-alloc" | b"vla-restore" | b"longjmp"
            | b"asm-block" => {
                self.flow_all(system, nodes, head.next)?;
                Ok(NONE)
            }
            b"set!" => self.flow_set(system, nodes, index),
            b"field" | b"index" | b"deref" | b"addr-of" => {
                let target = if h == b"addr-of" { head.next } else { index };
                let (place, ty) = self.flow_place(system, nodes, target)?;
                if h == b"addr-of" && (place.root as usize) < 512 {
                    self.leases.const_int[place.root as usize] = 0;
                }
                let pid = self.leases.add_place(system, &place)?;
                self.leases.emit(system, READ, pid, 0, index)?;
                if h != b"addr-of" && self.types.holds_owner(system, ty)? && place.root != NONE {
                    if place.through_deref() {
                        self.leases.emit(system, OUT, pid, 0, index)?;
                    } else {
                        self.leases.emit(system, MOVE, place.root, 0, index)?;
                        self.explicit_move(system, nodes, index)?;
                    }
                }
                if h != b"addr-of"
                    && self.types.holds_lease(system, ty)?
                    && place.root != NONE
                    && !self.all_static_leases(system, ty)?
                {
                    let flags = self.leases.local_flags(system, place.root)?;
                    if flags & HOLDER != 0 {
                        return Ok(place.root);
                    }
                }
                Ok(NONE)
            }
            b"bytes" => {
                let v = self.flow(system, nodes, head.next)?;
                Ok(v)
            }
            b"subslice" => {
                let ty = self.leases.type_at(system, index)?;
                let write = ty != UNKNOWN
                    && ty != INTEGER
                    && ty != DECIMAL
                    && self.types.info(system, ty)?.mode == crate::types::info::WRITE;
                if !write && head.next != NO_NODE {
                    let src_ty = self.leases.type_at(system, head.next)?;
                    let static_src = src_ty != UNKNOWN
                        && src_ty != INTEGER
                        && src_ty != DECIMAL
                        && ((self.types.info(system, src_ty)?.shape == Shape::Array
                            && self.types.info(system, src_ty)?.size == 0)
                            || (self.types.info(system, src_ty)?.mode
                                != crate::types::info::WRITE
                                && {
                                    let mut r = [0u8; NAME_BYTES];
                                    let (from, rl) = self.types.region(system, src_ty, &mut r)?;
                                    !from && &r[..rl] == b"static"
                                }));
                    if static_src {
                        let mut at = head.next;
                        while at != NO_NODE {
                            let v = self.flow(system, nodes, at)?;
                            if v != NONE {
                                self.leases.emit(system, USE, v, 0, at)?;
                            }
                            at = nodes.get(system, at)?.next;
                        }
                        return Ok(NONE);
                    }
                }
                self.lend(system, nodes, index, write, index)
            }
            b"asm" => {
                let (attrs, operands) = crate::shape::shape::asm_parts(system, nodes, node.first)?;
                if attrs != NO_NODE {
                    let mut a = nodes.get(system, attrs)?.first;
                    while a != NO_NODE {
                        let k = nodes.get(system, a)?;
                        if k.next == NO_NODE {
                            break;
                        }
                        let v = nodes.get(system, k.next)?;
                        if nodes.is(system, &k, b":goto")? && v.kind == Kind::List {
                            let mut l = v.first;
                            while l != NO_NODE {
                                let ln = nodes.get(system, l)?;
                                let tn = text(system, nodes, &ln, &mut w)?;
                                let id = self.leases.interned(system, &w[..tn])?;
                                let mut i = if id == NONE { 0 } else { self.leases.tag_count };
                                while i > 0 {
                                    i -= 1;
                                    if self.leases.tags[i].0 == id {
                                        let point = self.leases.tags[i].1;
                                        let c = self.leases.current;
                                        self.leases.edge(system, c, point)?;
                                        break;
                                    }
                                }
                                l = ln.next;
                            }
                        }
                        a = v.next;
                    }
                }
                if operands == NO_NODE {
                    return Ok(NONE);
                }
                let mut at = nodes.get(system, operands)?.first;
                while at != NO_NODE {
                    let o = nodes.get(system, at)?;
                    at = o.next;
                    if o.kind != Kind::List || o.first == NO_NODE || o.last == o.first {
                        continue;
                    }
                    let oh = nodes.get(system, o.first)?;
                    if !nodes.is(system, &oh, b"out")? {
                        continue;
                    }
                    let mut both = false;
                    let mut early = false;
                    let mut c = oh.next;
                    while c != o.last {
                        let cn = nodes.get(system, c)?;
                        if cn.kind == Kind::Text {
                            let n = text(system, nodes, &cn, &mut w)?;
                            let mut k = 0;
                            while k < n {
                                both |= w[k] == b'+';
                                early |= w[k] == b'&';
                                k += 1;
                            }
                        }
                        c = cn.next;
                    }
                    let (place, _) = self.flow_place(system, nodes, o.last)?;
                    if place.root == NONE {
                        continue;
                    }
                    let pid = self.leases.add_place(system, &place)?;
                    if both && !early {
                        self.leases.emit(system, READ, pid, 0, o.last)?;
                    }
                    self.leases.emit(system, WRITE, pid, 0, o.last)?;
                    if place.length == 0 && !place.indexed {
                        self.leases.emit(system, ASSIGN, place.root, 0, o.last)?;
                    }
                }
                Ok(NONE)
            }
            b"sizeof" | b"alignof" | b"offsetof" | b"feature-present?" => Ok(NONE),
            b"uninit" => Ok(NONE),
            _ => {
                if self.forms.expression(h).is_some() {
                    let mut at = head.next;
                    while at != NO_NODE {
                        let v = self.flow(system, nodes, at)?;
                        if v != NONE {
                            self.leases.emit(system, USE, v, 0, at)?;
                        }
                        at = nodes.get(system, at)?.next;
                    }
                    return Ok(NONE);
                }
                self.flow_call(system, nodes, index, h)
            }
        }
    }

    pub(super) fn flow_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(Place, Ty), Error> {
        if index == NO_NODE {
            return Ok((Place::new(NONE), UNKNOWN));
        }
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            let mut t = [0u8; NAME_BYTES];
            let n = text(system, nodes, &node, &mut t)?;
            let l = self.root(system, &t[..n])?;
            if l != NONE {
                let ty = self.leases.local_type(system, l)?;
                let mut place = Place::new(l);
                self.leases.part_start(&mut place);
                return Ok((place, ty));
            }
            let ty = self.leases.type_at(system, index)?;
            return Ok((Place::new(NONE), ty));
        }
        if node.kind == Kind::List && node.first != NO_NODE {
            let head = nodes.get(system, node.first)?;
            let is_field = nodes.is(system, &head, b"field")?;
            let is_index = nodes.is(system, &head, b"index")?;
            let is_deref = nodes.is(system, &head, b"deref")?;
            if (is_field || is_index || is_deref) && head.next != NO_NODE {
                if is_deref {
                    let inner = nodes.get(system, head.next)?;
                    if inner.kind == Kind::List && inner.first != NO_NODE {
                        let ih = nodes.get(system, inner.first)?;
                        if nodes.is(system, &ih, b"addr-of")?
                            && ih.next != NO_NODE
                            && nodes.get(system, ih.next)?.next == NO_NODE
                        {
                            return self.flow_place(system, nodes, ih.next);
                        }
                    }
                }
                let (mut place, mut ty) = self.flow_place(system, nodes, head.next)?;
                if is_deref && self.wrapped(system, ty)?.is_some() {
                    ty = self.types.info(system, ty)?.element;
                    return Ok((place, ty));
                }
                let shape = self.shape(system, ty)?;
                let pointer = match shape {
                    Some(Shape::Ptr)
                    | Some(Shape::Own)
                    | Some(Shape::Lease)
                    | Some(Shape::Slice)
                    | Some(Shape::Cap)
                    | Some(Shape::Interior) => true,
                    _ => false,
                };
                if is_deref || pointer {
                    place.key = NONE;
                    self.leases.part_deref(&mut place);
                    place.push(DEREF);
                    ty = if ty == UNKNOWN {
                        UNKNOWN
                    } else {
                        self.types.info(system, ty)?.element
                    };
                }
                if is_field {
                    let name_index = nodes.get(system, head.next)?.next;
                    let mut position = 0u16;
                    let whole = ty;
                    let mut found = None;
                    if ty != UNKNOWN && name_index != NO_NODE {
                        let name_node = nodes.get(system, name_index)?;
                        let mut t = [0u8; NAME_BYTES];
                        let n = text(system, nodes, &name_node, &mut t)?;
                        ty = match self.types.select(system, ty, &t[..n])? {
                            Some((i, f)) => {
                                position = i as u16;
                                found = Some(i);
                                f.ty
                            }
                            None => UNKNOWN,
                        };
                    } else {
                        ty = UNKNOWN;
                    }
                    let whole = if found.is_some() { whole } else { UNKNOWN };
                    self.leases.part_step(
                        system,
                        &mut self.types,
                        &mut place,
                        whole,
                        found,
                        None,
                    )?;
                    let whole_shape = if whole != UNKNOWN {
                        Some(self.types.info(system, whole)?.shape)
                    } else {
                        None
                    };
                    if whole_shape == Some(Shape::Union) || whole_shape == Some(Shape::Variant) {
                        place.collapsed = true;
                        place.key = NONE;
                    } else if !place.collapsed {
                        place.push(position);
                    }
                } else if is_index {
                    let i = nodes.get(system, head.next)?.next;
                    let v = self.flow(system, nodes, i)?;
                    if v != NONE {
                        self.leases.emit(system, USE, v, 0, i)?;
                    }
                    let named = super::fills::bare(system, nodes, i)?;
                    let named = nodes.get(system, named)?;
                    let local = named.kind == Kind::Symbol && {
                        let mut w = [0u8; NAME_BYTES];
                        let n = text(system, nodes, &named, &mut w)?;
                        self.leases.find(system, &w[..n])? != NONE
                    };
                    let element = if local {
                        None
                    } else {
                        self.amount(system, nodes, i)?
                    };
                    if !(pointer && element == Some(0)) {
                        self.leases.part_step(
                            system,
                            &mut self.types,
                            &mut place,
                            ty,
                            None,
                            element,
                        )?;
                    }
                    let outer = !place.indexed
                        && !place.collapsed
                        && place.key == NONE
                        && place.length < PATH;
                    place.key = NONE;
                    if outer && let Some((key, offset)) = self.element_key(system, nodes, i)? {
                        let group = if key == LITERAL {
                            LITERAL
                        } else {
                            self.leases.group
                        };
                        if group != NONE {
                            place.key = key;
                            place.offset = offset;
                            place.at = place.length as u8;
                            place.group = group;
                        }
                    }
                    place.indexed = true;
                    ty = if ty == UNKNOWN {
                        UNKNOWN
                    } else {
                        self.types.info(system, ty)?.element
                    };
                }
                return Ok((place, ty));
            }
            if nodes.is(system, &head, b"subslice")? && head.next != NO_NODE {
                let (mut place, ty) = self.flow_place(system, nodes, head.next)?;
                let shape = self.shape(system, ty)?;
                if let Some(Shape::Ptr) | Some(Shape::Own) | Some(Shape::Lease)
                | Some(Shape::Slice) = shape
                {
                    place.push(DEREF);
                }
                let mut at = nodes.get(system, head.next)?.next;
                while at != NO_NODE {
                    let v = self.flow(system, nodes, at)?;
                    if v != NONE {
                        self.leases.emit(system, USE, v, 0, at)?;
                    }
                    at = nodes.get(system, at)?.next;
                }
                place.indexed = true;
                place.part_flags |= PART_VAGUE;
                let ty = self.leases.type_at(system, index)?;
                return Ok((place, ty));
            }
        }
        let v = self.flow(system, nodes, index)?;
        let ty = self.leases.type_at(system, index)?;
        let mut place = Place::new(NONE);
        if v != NONE {
            place = Place::new(v);
        }
        Ok((place, ty))
    }

    pub(super) fn flow_set(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let target = head.next;
        if target == NO_NODE {
            return Ok(NONE);
        }
        let value = nodes.get(system, target)?.next;
        self.leases.last_init_local = NONE;
        let v = self.flow(system, nodes, value)?;
        let inited = self.leases.last_init_local;
        let tn = nodes.get(system, target)?;
        if tn.kind == Kind::Symbol {
            let mut t = [0u8; NAME_BYTES];
            let n = text(system, nodes, &tn, &mut t)?;
            let l = self.root(system, &t[..n])?;
            if l == NONE {
                return Ok(NONE);
            }
            if (l as usize) < 64 && self.leases.nil_init[l as usize] {
                if inited != NONE {
                    if self.leases.guarded_count < 16 {
                        self.leases.guarded_by[self.leases.guarded_count] = (l, inited);
                        self.leases.guarded_count += 1;
                    }
                } else {
                    self.leases.nil_init[l as usize] = false;
                    let mut gi = 0;
                    while gi < self.leases.guarded_count {
                        if self.leases.guarded_by[gi].0 == l {
                            self.leases.guarded_by[gi] = (NONE, NONE);
                        }
                        gi += 1;
                    }
                }
            }
            if (l as usize) < 512 {
                self.leases.const_int[l as usize] = self.const_int_kind(system, nodes, value)?;
            }
            let pid = self.leases.add_place(system, &Place::new(l))?;
            self.leases.emit(system, WRITE, pid, 0, target)?;
            self.leases.emit(system, ASSIGN, l, 0, target)?;
            if v != NONE {
                self.leases.emit(system, SUBSET, v, l, target)?;
            }
            return Ok(NONE);
        }
        let (place, ty) = self.flow_place(system, nodes, target)?;
        self.through_read(system, &place, ty, target)?;
        let pid = self.leases.add_place(system, &place)?;
        self.leases.emit(system, WRITE, pid, 0, target)?;
        if place.root != NONE
            && (place.length == 1 || (place.length == 0 && place.collapsed))
            && !place.indexed
            && (place.length == 0 || place.path[0] != DEREF)
            && ty != UNKNOWN
        {
            let whole = self.leases.local_type(system, place.root)?;
            if whole != UNKNOWN {
                let u = self.types.info(system, whole)?;
                if u.shape == Shape::Union && self.types.info(system, ty)?.size == u.size {
                    self.leases.emit(system, ASSIGN, place.root, 0, target)?;
                }
            }
        }
        if v != NONE && place.root != NONE {
            let flags = self.leases.local_flags(system, place.root)?;
            if flags & HOLDER != 0 {
                self.leases.emit(system, SUBSET, v, place.root, target)?;
            }
        }
        Ok(NONE)
    }

    pub(super) fn flow_switch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        if head.next == NO_NODE {
            return Ok(NONE);
        }
        self.flow(system, nodes, head.next)?;
        let fork = self.leases.current;
        let exit = self.leases.detached(system, NOP, 0, 0, index)?;
        if !self.push_frame(NONE, exit) {
            return Ok(NONE);
        }
        let mut default = false;
        let mut falling = NONE;
        let mut clause = nodes.get(system, head.next)?.next;
        while clause != NO_NODE {
            let c = nodes.get(system, clause)?;
            if c.kind != Kind::List || c.first == NO_NODE {
                clause = c.next;
                continue;
            }
            let ch = nodes.get(system, c.first)?;
            let is_default = nodes.is(system, &ch, b"default")?;
            default |= is_default;
            let body = if is_default {
                ch.next
            } else if ch.next == NO_NODE {
                NO_NODE
            } else {
                nodes.get(system, ch.next)?.next
            };
            let start = self.leases.detached(system, NOP, 0, 0, clause)?;
            self.leases.edge(system, fork, start)?;
            self.leases.edge(system, falling, start)?;
            self.leases.current = start;
            self.flow_all(system, nodes, body)?;
            let ln = nodes.get(system, c.last)?;
            let mut falls = false;
            if ln.kind == Kind::List && ln.first != NO_NODE {
                let lh = nodes.get(system, ln.first)?;
                falls = nodes.is(system, &lh, b"fallthrough")?;
            }
            let end = self.leases.current;
            if falls {
                falling = end;
            } else {
                falling = NONE;
                self.leases.edge(system, end, exit)?;
            }
            clause = c.next;
        }
        self.leases.edge(system, falling, exit)?;
        if !default {
            self.leases.edge(system, fork, exit)?;
        }
        self.leases.frame_count -= 1;
        let f = self.leases.frames[self.leases.frame_count];
        self.leases.current = exit;
        Ok(f.temp)
    }

    pub(super) fn flow_tagbody(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        self.leases.const_int = [0; 512];
        let mark = self.leases.tag_count;
        let mut at = head.next;
        while at != NO_NODE {
            let item = nodes.get(system, at)?;
            if item.kind == Kind::Symbol {
                if self.leases.tag_count == TAGS {
                    self.leases.full = true;
                    break;
                }
                let mut t = [0u8; NAME_BYTES];
                let l = text(system, nodes, &item, &mut t)?;
                let p = self.leases.detached(system, NOP, 0, 0, at)?;
                let id = self.leases.intern(system, &t[..l])?;
                self.leases.tags[self.leases.tag_count] = (id, p, self.leases.scope_count);
                self.leases.tag_count += 1;
            }
            at = item.next;
        }
        let mut at = head.next;
        let mut k = mark;
        while at != NO_NODE {
            let item = nodes.get(system, at)?;
            if item.kind == Kind::Symbol {
                if k < self.leases.tag_count {
                    let p = self.leases.tags[k].1;
                    let c = self.leases.current;
                    self.leases.edge(system, c, p)?;
                    self.leases.current = p;
                }
                k += 1;
            } else {
                self.flow(system, nodes, at)?;
            }
            at = item.next;
        }
        self.leases.tag_count = mark;
        Ok(NONE)
    }

    pub(super) fn index_local(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::Symbol {
            return Ok(NONE);
        }
        let mut t = [0u8; NAME_BYTES];
        let n = text(system, nodes, &node, &mut t)?;
        self.root(system, &t[..n])
    }

    pub(super) fn jump(
        &mut self,
        system: &mut System,
        out: bool,
        v: u32,
        node: u32,
    ) -> Result<(), Error> {
        let mut i = self.leases.frame_count;
        while i > 0 {
            i -= 1;
            let f = self.leases.frames[i];
            if out || f.head != NONE {
                if out && v != NONE {
                    let mut t = f.temp;
                    if t == NONE {
                        t = self.leases.temp(system, node)?;
                        self.leases.frames[i].temp = t;
                    }
                    self.leases.emit(system, ASSIGN, t, 0, node)?;
                    self.leases.emit(system, SUBSET, v, t, node)?;
                }
                self.leases.kill_scope(system, f.scope, node)?;
                let c = self.leases.current;
                self.leases
                    .edge(system, c, if out { f.exit } else { f.head })?;
                break;
            }
        }
        self.leases.current = NONE;
        Ok(())
    }

    pub(super) fn keeps_no_leases(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        callee: Option<crate::analyze::declarations::Value>,
    ) -> Result<bool, Error> {
        let v = match callee {
            Some(v) if v.function => v,
            _ => return Ok(false),
        };
        if !self.scalar(system, v.ty)? {
            return Ok(false);
        }
        let node = nodes.get(system, index)?;
        let mut at = nodes.get(system, node.first)?.next;
        let mut i = 0u64;
        while at != NO_NODE {
            if i >= v.params as u64 || !self.pure(system, nodes, at)? {
                return Ok(false);
            }
            let f = self.types.field(system, v.first + i)?;
            let mut ty = f.ty;
            if self.shape(system, ty)? == Some(Shape::Lease) {
                ty = self.types.info(system, ty)?.element;
            }
            if !self.scalar(system, ty)? {
                return Ok(false);
            }
            i += 1;
            at = nodes.get(system, at)?.next;
        }
        Ok(i == v.params as u64)
    }

    pub(crate) fn lease_check(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        form: u32,
        result: Ty,
        report: &mut Report,
    ) -> Result<(), Error> {
        self.leases.reset();
        self.leases.result = result;
        let root = nodes.get(system, form)?;
        let name = nodes.get(system, root.first)?.next;
        {
            let nn = nodes.get(system, name)?;
            let mut t = [0u8; NAME_BYTES];
            let n = text(system, nodes, &nn, &mut t)?;
            self.leases.function[..n].copy_from_slice(&t[..n]);
            self.leases.function_length = n;
        }
        let attrs = nodes.get(system, name)?.next;
        let params = nodes.get(system, attrs)?.next;
        self.leases.emit(system, NOP, 0, 0, form)?;
        let list = nodes.get(system, params)?;
        let mut at = list.first;
        while at != NO_NODE {
            let pn = nodes.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            let n = text(system, nodes, &pn, &mut t)?;
            let ty = self.leases.type_at(system, at)?;
            let mut flags = IS_PARAM;
            let shape = self.shape(system, ty)?;
            if self.types.holds_lease(system, ty)? {
                flags |= HOLDER;
            }
            if self.types.holds_owner(system, ty)? {
                flags |= OWN;
            }
            let l = self.leases.local(system, &t[..n], ty, flags, at)?;
            self.leases.bind(system, &t[..n], l)?;
            let init = initializes(system, nodes, at)?;
            if (init || unread(system, nodes, at)?)
                && (shape == Some(Shape::Ptr) || shape == Some(Shape::Lease))
                && l != NONE
            {
                let record = self.types.info(system, ty)?.element;
                if self
                    .leases
                    .track(system, &mut self.types, l, &t[..n], record, true)?
                {
                    self.leases.tracks[self.leases.track_count - 1].returns_written =
                        init && keyed_pointer(system, &mut self.types, ty, true)?;
                    let tr = self.leases.tracks[self.leases.track_count - 1];
                    let mut f = tr.first;
                    while f < tr.first + tr.count {
                        self.leases.emit(system, UNINIT, f, 0, at)?;
                        f += 1;
                    }
                }
            }
            if flags & HOLDER != 0 && l != NONE {
                let place = Place::new(l);
                let pid = self.leases.add_place(system, &place)?;
                let loan = self.leases.add_loan(
                    system,
                    &Loan {
                        place: pid,
                        mode: Lease::Read,
                        param: true,
                        origin: l,
                        point: NONE,
                        node: at,
                    },
                )?;
                if loan != NONE {
                    let pt = self.leases.emit(system, PARAM, loan, l, at)?;
                    self.leases.set_loan_point(system, loan, pt)?;
                }
            }
            at = crate::shape::shape::next_field(system, nodes, at)?;
        }
        let result_node = nodes.get(system, params)?.next;
        let first_body = nodes.get(system, result_node)?.next;
        let ret_kind = self.body_const_return_kind(system, nodes, first_body)?;
        if ret_kind != 0 {
            let mut fn_buf = [0u8; NAME_BYTES];
            let fl = self.leases.function_length;
            fn_buf[..fl].copy_from_slice(&self.leases.function[..fl]);
            self.leases.note_const_fn(&fn_buf[..fl], ret_kind);
        }
        let mut body = first_body;
        let mut last = NONE;
        let mut last_node = form;
        while body != NO_NODE {
            last = self.flow(system, nodes, body)?;
            last_node = body;
            body = nodes.get(system, body)?.next;
        }
        if self.leases.current != NONE {
            self.leases.emit(system, RETURN, last, 0, last_node)?;
        }
        if self.leases.full {
            let mut m = Message::new();
            m.put(b"the lease check of a function handles at most 1024 locals and temporaries, 512 leases and 512 locals in scope");
            return self.error(system, nodes, report, b"R010", form, &mut m);
        }
        self.analyse(system, nodes, report)?;
        let in_check = match &self.facts {
            Some(f) => f.stage == 0,
            None => false,
        };
        if in_check {
            self.write_facts(system, nodes)?;
        }
        let points = self.leases.points.length();
        self.leases.point_base += points;
        self.leases.loan_base += self.leases.loan_count as u64;
        Ok(())
    }

    pub(super) fn lend(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        target: u32,
        write: bool,
        index: u32,
    ) -> Result<u32, Error> {
        let (place, ty) = self.flow_place(system, nodes, target)?;
        if !write && place.root == NONE {
            let mut cur = target;
            while cur != NO_NODE {
                let cn = nodes.get(system, cur)?;
                if cn.kind != Kind::List || cn.first == NO_NODE {
                    break;
                }
                let ch = nodes.get(system, cn.first)?;
                if nodes.is(system, &ch, b"deref")? && ch.next != NO_NODE {
                    let src_ty = self.leases.type_at(system, ch.next)?;
                    if src_ty != UNKNOWN
                        && src_ty != INTEGER
                        && src_ty != DECIMAL
                        && self.all_static_leases(system, src_ty)?
                    {
                        return Ok(NONE);
                    }
                    break;
                }
                if (nodes.is(system, &ch, b"field")? || nodes.is(system, &ch, b"index")?)
                    && ch.next != NO_NODE
                {
                    cur = ch.next;
                } else {
                    break;
                }
            }
        }
        self.lend_place(system, &place, ty, write, index)
    }

    pub(super) fn lend_place(
        &mut self,
        system: &mut System,
        place: &Place,
        ty: Ty,
        write: bool,
        index: u32,
    ) -> Result<u32, Error> {
        if write {
            self.through_read(system, place, ty, index)?;
        }
        let t = self.leases.temp(system, index)?;
        if t == NONE {
            return Ok(NONE);
        }
        let pid = self.leases.add_place(system, place)?;
        let mode = if write { Lease::Write } else { Lease::Read };
        let loan = self.leases.add_loan(
            system,
            &Loan {
                place: pid,
                mode,
                param: false,
                origin: t,
                point: NONE,
                node: index,
            },
        )?;
        if loan == NONE {
            return Ok(NONE);
        }
        let p = self.leases.emit(system, BORROW, loan, t, index)?;
        self.leases.set_loan_point(system, loan, p)?;
        if place.through_deref() && place.root != NONE {
            let flags = self.leases.local_flags(system, place.root)?;
            if flags & HOLDER != 0 {
                self.leases.emit(system, SUBSET, place.root, t, index)?;
            }
        }
        Ok(t)
    }

    pub(super) fn local_value(
        &mut self,
        system: &mut System,
        l: u32,
        index: u32,
        owner_moves: bool,
    ) -> Result<u32, Error> {
        self.local_value_mode(system, l, index, owner_moves, false)
    }

    pub(super) fn local_value_mode(
        &mut self,
        system: &mut System,
        l: u32,
        index: u32,
        owner_moves: bool,
        want_read: bool,
    ) -> Result<u32, Error> {
        let pid = self.leases.add_place(system, &Place::new(l))?;
        self.leases.emit(system, READ, pid, 0, index)?;
        let flags = self.leases.local_flags(system, l)?;
        if flags & OWN != 0 && owner_moves {
            self.leases.emit(system, MOVE, l, 0, index)?;
        }
        if flags & HOLDER == 0 {
            return Ok(NONE);
        }
        let ty = self.leases.local_type(system, l)?;
        let shape = self.shape(system, ty)?;
        if (shape != Some(Shape::Lease) && shape != Some(Shape::Slice))
            || self.types.info(system, ty)?.mode != crate::types::info::WRITE
        {
            return Ok(l);
        }
        let mut place = Place::new(l);
        place.push(DEREF);
        let pid = self.leases.add_place(system, &place)?;
        let t = self.leases.temp(system, index)?;
        if t == NONE {
            return Ok(NONE);
        }
        let loan = self.leases.add_loan(
            system,
            &Loan {
                place: pid,
                mode: if want_read { Lease::Read } else { Lease::Write },
                param: false,
                origin: t,
                point: NONE,
                node: index,
            },
        )?;
        if loan == NONE {
            return Ok(NONE);
        }
        let p = self.leases.emit(system, BORROW, loan, t, index)?;
        self.leases.set_loan_point(system, loan, p)?;
        self.leases.emit(system, SUBSET, l, t, index)?;
        Ok(t)
    }

    fn named_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<bool, Error> {
        let an = nodes.get(system, at)?;
        if an.kind != Kind::List || an.first == NO_NODE {
            return Ok(false);
        }
        let ah = nodes.get(system, an.first)?;
        if !(nodes.is(system, &ah, b"addr-of")?
            || nodes.is(system, &ah, b"borrow")?
            || nodes.is(system, &ah, b"borrow-mut")?)
        {
            return Ok(false);
        }
        let mut x = ah.next;
        while x != NO_NODE {
            let xn = nodes.get(system, x)?;
            if xn.kind == Kind::Symbol {
                return Ok(true);
            }
            if xn.kind != Kind::List || xn.first == NO_NODE {
                return Ok(false);
            }
            let xh = nodes.get(system, xn.first)?;
            if nodes.is(system, &xh, b"deref")? {
                return Ok(
                    xh.next != NO_NODE && self.passed_pointee(system, nodes, xh.next)? != NONE
                );
            }
            if !nodes.is(system, &xh, b"field")? {
                return Ok(false);
            }
            x = xh.next;
        }
        Ok(false)
    }

    fn passed_pointee(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        at: u32,
    ) -> Result<u32, Error> {
        let at = super::fills::bare(system, nodes, at)?;
        let an = nodes.get(system, at)?;
        if an.kind != Kind::Symbol {
            return Ok(NONE);
        }
        let mut w = [0u8; NAME_BYTES];
        let n = text(system, nodes, &an, &mut w)?;
        let l = self.leases.find(system, &w[..n])?;
        Ok(match self.leases.track_of(l) {
            Some(t) if t.deref => l,
            _ => NONE,
        })
    }

    pub(super) fn pure(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List {
            return Ok(true);
        }
        if node.first == NO_NODE {
            return Ok(false);
        }
        let head = nodes.get(system, node.first)?;
        let mut at = head.next;
        if nodes.is(system, &head, b"the")? {
            if at == NO_NODE {
                return Ok(false);
            }
            at = nodes.get(system, at)?.next;
        } else if !(nodes.is(system, &head, b"borrow")?
            || nodes.is(system, &head, b"borrow-mut")?
            || nodes.is(system, &head, b"field")?
            || nodes.is(system, &head, b"index")?
            || nodes.is(system, &head, b"deref")?
            || nodes.is(system, &head, b"add.trap")?)
        {
            return Ok(false);
        }
        while at != NO_NODE {
            if !self.pure(system, nodes, at)? {
                return Ok(false);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(true)
    }

    pub(super) fn push_frame(&mut self, head: u32, exit: u32) -> bool {
        if self.leases.frame_count == LOOPS {
            self.leases.full = true;
            return false;
        }
        self.leases.frames[self.leases.frame_count] = Frame {
            head,
            exit,
            scope: self.leases.scope_count,
            temp: NONE,
        };
        self.leases.frame_count += 1;
        true
    }

    pub(super) fn reads_fields_only(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        root: &[u8],
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 256 {
            return Ok(false);
        }
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            return Ok(!nodes.is(system, &node, root)?);
        }
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(true);
        }
        let h = nodes.get(system, node.first)?;
        if nodes.is(system, &h, b"field")? && h.next != NO_NODE {
            let mut p = nodes.get(system, h.next)?;
            let mut steps = 0;
            loop {
                if p.kind == Kind::Symbol {
                    if nodes.is(system, &p, root)? {
                        return Ok(true);
                    }
                    break;
                }
                if p.kind != Kind::List || p.first == NO_NODE || steps > 64 {
                    break;
                }
                let ph = nodes.get(system, p.first)?;
                if (nodes.is(system, &ph, b"field")? || nodes.is(system, &ph, b"deref")?)
                    && ph.next != NO_NODE
                {
                    p = nodes.get(system, ph.next)?;
                    steps += 1;
                    continue;
                }
                break;
            }
        }
        if nodes.is(system, &h, b"borrow")?
            || nodes.is(system, &h, b"borrow-mut")?
            || nodes.is(system, &h, b"addr-of")?
            || nodes.is(system, &h, b"set!")?
        {
            return self.absent(system, nodes, index, root, depth + 1);
        }
        let mut c = h.next;
        while c != NO_NODE {
            if !self.reads_fields_only(system, nodes, c, root, depth + 1)? {
                return Ok(false);
            }
            c = nodes.get(system, c)?.next;
        }
        Ok(true)
    }

    fn reads_only(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        root: &[u8],
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 256 {
            return Ok(false);
        }
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            return Ok(!nodes.is(system, &node, root)?);
        }
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(true);
        }
        let h = nodes.get(system, node.first)?;
        if nodes.is(system, &h, b"borrow-mut")?
            || nodes.is(system, &h, b"addr-of")?
            || nodes.is(system, &h, b"set!")?
        {
            return self.absent(system, nodes, index, root, depth + 1);
        }
        if nodes.is(system, &h, b"borrow")? && h.next != NO_NODE {
            let inner = nodes.get(system, h.next)?;
            if inner.kind == Kind::Symbol && nodes.is(system, &inner, root)? {
                return Ok(true);
            }
            return self.reads_only(system, nodes, h.next, root, depth + 1);
        }
        if nodes.is(system, &h, b"field")? && h.next != NO_NODE {
            let mut p = nodes.get(system, h.next)?;
            let mut steps = 0;
            loop {
                if p.kind == Kind::Symbol {
                    if nodes.is(system, &p, root)? {
                        return Ok(true);
                    }
                    break;
                }
                if p.kind != Kind::List || p.first == NO_NODE || steps > 64 {
                    break;
                }
                let ph = nodes.get(system, p.first)?;
                if (nodes.is(system, &ph, b"field")? || nodes.is(system, &ph, b"deref")?)
                    && ph.next != NO_NODE
                {
                    p = nodes.get(system, ph.next)?;
                    steps += 1;
                    continue;
                }
                break;
            }
        }
        let mut callee = None;
        if h.kind == Kind::Symbol {
            let mut name = [0u8; NAME_BYTES];
            let nl = text(system, nodes, &h, &mut name)?;
            if nl > 0 {
                callee = match self.declarations.value(system, &name[..nl]) {
                    Ok(v) => v,
                    Err(e) => return Err(Error::Window(e)),
                };
            }
        }
        let mut c = h.next;
        let mut arg_i = 0u32;
        while c != NO_NODE {
            let cn = nodes.get(system, c)?;
            if cn.kind == Kind::Symbol && nodes.is(system, &cn, root)? {
                let mut ok = false;
                if let Some(cv) = callee
                    && cv.function
                    && arg_i < cv.params
                {
                    let pty = self.types.field(system, cv.first + arg_i as u64)?.ty;
                    if self.shape(system, pty)? == Some(Shape::Lease)
                        && self.types.info(system, pty)?.mode == crate::types::info::READ
                    {
                        ok = true;
                    }
                }
                if !ok {
                    return Ok(false);
                }
            } else if !self.reads_only(system, nodes, c, root, depth + 1)? {
                return Ok(false);
            }
            c = cn.next;
            arg_i += 1;
        }
        Ok(true)
    }

    fn result_independent_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        root: &[u8],
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 64 {
            return Ok(false);
        }
        let ty = self.leases.type_at(system, index)?;
        if ty != crate::types::info::UNKNOWN
            && ty != crate::types::info::INTEGER
            && ty != crate::types::info::DECIMAL
            && !self.types.holds_lease(system, ty)?
        {
            return Ok(true);
        }
        if self.absent(system, nodes, index, root, 0)? {
            return Ok(true);
        }
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(false);
        }
        let h = nodes.get(system, node.first)?;
        if nodes.is(system, &h, b"if")? {
            let cond = h.next;
            let then_ = if cond == NO_NODE {
                NO_NODE
            } else {
                nodes.get(system, cond)?.next
            };
            let else_ = if then_ == NO_NODE {
                NO_NODE
            } else {
                nodes.get(system, then_)?.next
            };
            let ok_then = then_ == NO_NODE
                || self.result_independent_of(system, nodes, then_, root, depth + 1)?;
            let ok_else = else_ == NO_NODE
                || self.result_independent_of(system, nodes, else_, root, depth + 1)?;
            return Ok(ok_then && ok_else);
        }
        if nodes.is(system, &h, b"borrow")? && h.next != NO_NODE {
            return self.result_independent_of(system, nodes, h.next, root, depth + 1);
        }
        let mut at = h.next;
        while at != NO_NODE {
            if !self.result_independent_of(system, nodes, at, root, depth + 1)? {
                return Ok(false);
            }
            at = nodes.get(system, at)?.next;
        }
        Ok(true)
    }

    pub(super) fn root(&mut self, system: &mut System, name: &[u8]) -> Result<u32, Error> {
        let l = self.leases.find(system, name)?;
        if l != NONE {
            return Ok(l);
        }
        let id = self.leases.interned(system, name)?;
        let mut i = 0;
        while id != NONE && i < self.leases.global_count {
            if self.leases.globals[i].0 == id {
                return Ok(self.leases.globals[i].1);
            }
            i += 1;
        }
        let kind = match self.declarations.find(system, name) {
            Ok(k) => k,
            Err(e) => return Err(Error::Window(e)),
        };
        if kind != Some(crate::analyze::declarations::GLOBAL) {
            return Ok(NONE);
        }
        let ty = match self.declarations.value(system, name) {
            Ok(Some(v)) => v.ty,
            Ok(None) => UNKNOWN,
            Err(e) => return Err(Error::Window(e)),
        };
        if self.leases.global_count == GLOBALS {
            self.leases.full = true;
            return Ok(NONE);
        }
        let l = self.leases.local(system, name, ty, IS_GLOBAL, NO_NODE)?;
        let id = self.leases.intern(system, name)?;
        self.leases.globals[self.leases.global_count] = (id, l);
        self.leases.global_count += 1;
        Ok(l)
    }

    pub(super) fn scalar(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        Ok(matches_scalar(self.shape(system, ty)?))
    }

    pub(super) fn shape(&mut self, system: &mut System, ty: Ty) -> Result<Option<Shape>, Error> {
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(None);
        }
        Ok(Some(self.types.info(system, ty)?.shape))
    }

    pub(super) fn small(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<u32>, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Integer && !node.negative && node.value < 1 << 31 {
            return Ok(Some(node.value as u32));
        }
        Ok(None)
    }

    pub(super) fn through_read(
        &mut self,
        system: &mut System,
        place: &Place,
        ty: Ty,
        node: u32,
    ) -> Result<(), Error> {
        if place.root == NONE || place.length == 0 || place.path[0] != DEREF {
            return Ok(());
        }
        let rt = self.leases.local_type(system, place.root)?;
        let shape = self.shape(system, rt)?;
        if (shape != Some(Shape::Lease) && shape != Some(Shape::Slice))
            || self.types.info(system, rt)?.mode == crate::types::info::WRITE
        {
            return Ok(());
        }
        let element = self.types.info(system, rt)?.element;
        if self.shape(system, element)? == Some(Shape::Interior)
            || self.shape(system, ty)? == Some(Shape::Interior)
        {
            return Ok(());
        }
        let mut cur = element;
        let mut i = 1;
        while i < place.length {
            let step = place.path[i];
            if step == DEREF {
                let s = self.shape(system, cur)?;
                let write = cur != UNKNOWN
                    && cur != INTEGER
                    && cur != DECIMAL
                    && self.types.info(system, cur)?.mode == crate::types::info::WRITE;
                if s == Some(Shape::Ptr)
                    || s == Some(Shape::Own)
                    || s == Some(Shape::Cap)
                    || (s == Some(Shape::Lease) && write)
                    || (s == Some(Shape::Slice) && write)
                {
                    return Ok(());
                }
                if cur != UNKNOWN && cur != INTEGER && cur != DECIMAL {
                    cur = self.types.info(system, cur)?.element;
                }
            } else if cur != UNKNOWN && cur != INTEGER && cur != DECIMAL {
                let info = self.types.info(system, cur)?;
                if (step as u32) < info.fields {
                    cur = self.types.field(system, info.first + step as u64)?.ty;
                } else {
                    cur = UNKNOWN;
                }
            }
            i += 1;
        }
        let pid = self.leases.add_place(system, place)?;
        self.leases.emit(system, THROUGH, pid, 0, node)?;
        Ok(())
    }

    pub(super) fn two_phase_at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        args: &[u32],
        w_idx: usize,
        callee: Option<crate::analyze::declarations::Value>,
    ) -> Result<bool, Error> {
        if let Some(cv) = callee
            && cv.function
            && (w_idx as u32) < cv.params
        {
            let pty = self.types.field(system, cv.first + w_idx as u64)?.ty;
            let ps = self.shape(system, pty)?;
            if (ps == Some(Shape::Lease) || ps == Some(Shape::Slice))
                && self.types.info(system, pty)?.mode != crate::types::info::WRITE
            {
                return Ok(false);
            }
        }
        let first = nodes.get(system, args[w_idx])?;
        let mut root = [0u8; NAME_BYTES];
        let rl = if first.kind == Kind::Symbol {
            let n = text(system, nodes, &first, &mut root)?;
            let l = self.root(system, &root[..n])?;
            if l == NONE {
                return Ok(false);
            }
            let ty = self.leases.local_type(system, l)?;
            if self.shape(system, ty)? != Some(Shape::Lease)
                || self.types.info(system, ty)?.mode != crate::types::info::WRITE
            {
                return Ok(false);
            }
            n
        } else if first.kind == Kind::List && first.first != NO_NODE {
            let h = nodes.get(system, first.first)?;
            if !nodes.is(system, &h, b"borrow-mut")? || h.next == NO_NODE {
                return Ok(false);
            }
            let mut cur = nodes.get(system, h.next)?;
            let mut steps = 0;
            loop {
                if cur.kind == Kind::Symbol {
                    break;
                }
                if cur.kind != Kind::List || cur.first == NO_NODE || steps > 64 {
                    return Ok(false);
                }
                let ch = nodes.get(system, cur.first)?;
                if (nodes.is(system, &ch, b"field")? || nodes.is(system, &ch, b"deref")?)
                    && ch.next != NO_NODE
                {
                    cur = nodes.get(system, ch.next)?;
                    steps += 1;
                    continue;
                }
                return Ok(false);
            }
            text(system, nodes, &cur, &mut root)?
        } else {
            return Ok(false);
        };
        if rl == 0 || rl > NAME_BYTES {
            return Ok(false);
        }
        let mut any_use = false;
        let mut k = w_idx + 1;
        while k < args.len() {
            if self.absent(system, nodes, args[k], &root[..rl], 0)? {
                k += 1;
                continue;
            }
            any_use = true;
            if !self.reads_fields_only(system, nodes, args[k], &root[..rl], 0)? {
                let mut no_lease_result = false;
                if let Some(cv) = callee
                    && cv.function
                    && (k as u32) < cv.params
                {
                    let pty = self.types.field(system, cv.first + k as u64)?.ty;
                    if pty != crate::types::info::UNKNOWN && !self.types.holds_lease(system, pty)? {
                        no_lease_result = true;
                    }
                }
                if !no_lease_result {
                    no_lease_result =
                        self.result_independent_of(system, nodes, args[k], &root[..rl], 0)?;
                }
                if !no_lease_result || !self.reads_only(system, nodes, args[k], &root[..rl], 0)? {
                    return Ok(false);
                }
            }
            k += 1;
        }
        Ok(any_use)
    }

    pub(super) fn without_the(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<u32, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::List && node.first != NO_NODE {
            let head = nodes.get(system, node.first)?;
            if nodes.is(system, &head, b"the")? && head.next != NO_NODE {
                let e = nodes.get(system, head.next)?.next;
                if e != NO_NODE {
                    return self.without_the(system, nodes, e);
                }
            }
        }
        Ok(index)
    }
}
