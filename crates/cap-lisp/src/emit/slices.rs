// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, Ty, UNKNOWN};
use crate::types::types::USIZE;

use super::{Binding, CAP_BASE, Lower, NO_DESCRIPTOR, Place, Value};

impl Lower {
    fn array_pieces(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        e: u32,
        report: &mut Report,
    ) -> Result<Option<(Value, u32, Ty)>, Error> {
        let et = self.type_of(system, nodes, e, UNKNOWN, report)?;
        if et == UNKNOWN {
            return Ok(None);
        }
        let info = self.info(system, et)?;
        let (array, through) = match info.shape {
            Shape::Array => (et, false),
            Shape::Ptr | Shape::Lease | Shape::Own if info.element != UNKNOWN => {
                (info.element, true)
            }
            _ => return Ok(None),
        };
        let ainfo = self.info(system, array)?;
        if ainfo.shape != Shape::Array {
            return Ok(None);
        }
        let write = info.shape == Shape::Lease && info.mode == crate::types::info::WRITE;
        let slice = self.check.types.slice_type(system, ainfo.element, write)?;
        let address = if through {
            match self.expression(system, nodes, out, e, et, report)? {
                Value::Reg(p) => Value::Reg(p),
                Value::Pair(a, d) => Value::Pair(a, d),
                _ => return Ok(None),
            }
        } else if let Some(p) = self.place(system, nodes, out, e, report)? {
            let a = self.add_offset(system, out, p.base, p.offset)?;
            if self.soft_pointers() {
                self.soft_address(system, nodes, out, e, a, p.descriptor, report)?
            } else {
                Value::Reg(a)
            }
        } else {
            match self.expression(system, nodes, out, e, et, report)? {
                Value::Addr(a) => {
                    if self.soft_pointers() {
                        let d = self.soft_root(
                            system,
                            out,
                            a,
                            ainfo.size,
                            crate::emit::capabilities::STACK,
                        )?;
                        Value::Pair(a, d)
                    } else {
                        Value::Reg(a)
                    }
                }
                _ => return Ok(None),
            }
        };
        let len = self.li(system, out, ainfo.count as i128)?;
        Ok(Some((address, len, slice)))
    }

    pub(crate) fn bytes_literal_ptr(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
    ) -> Result<Option<Value>, Error> {
        let node = nodes.get(system, index)?;
        let n = node.text_length;
        if n == 0 || self.literal_count == super::LITERALS {
            return Ok(None);
        }
        let mut name = [0u8; NAME_BYTES];
        let nl = self.literal_name(self.literal_count, &mut name);
        if nl == 0 {
            return Ok(None);
        }
        self.literals[self.literal_count] = index;
        self.literal_count += 1;
        let start = self.named_address(system, out, b"global", &name[..nl])?;
        if self.soft_pointers() {
            let d = self.soft_root(system, out, start, n, crate::emit::capabilities::GLOBAL)?;
            let bounded = self.soft_read_only(system, out, Value::Pair(start, d))?;
            return Ok(Some(bounded));
        }
        if self.check.realisation.hardware() && start >= CAP_BASE {
            let len = self.li(system, out, n as i128)?;
            let bounded = self.cap_bounds(system, out, start, len)?;
            let bounded = self.read_only(system, out, bounded)?;
            return Ok(Some(Value::Reg(bounded)));
        }
        Ok(Some(Value::Reg(start)))
    }

    fn element_at(
        &mut self,
        system: &mut System,
        out: &mut Output,
        ptr: Value,
        a: u32,
        esize: u64,
    ) -> Result<Option<Value>, Error> {
        let s = match self.scaled(system, out, a, esize)? {
            Some(s) => s,
            None => return Ok(None),
        };
        if s == 0 {
            return Ok(Some(ptr));
        }
        match ptr {
            Value::Pair(addr, desc) => {
                let moved = self.register_op(system, out, b"add", addr, s)?;
                let stepped = self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_set_address",
                    &[Value::Pair(addr, desc), Value::Reg(moved)],
                    true,
                )?;
                Ok(Some(stepped))
            }
            Value::Reg(p) if p >= CAP_BASE => {
                Ok(Some(Value::Reg(self.cap_step(system, out, p, s)?)))
            }
            Value::Reg(p) => Ok(Some(Value::Reg(
                self.register_op(system, out, b"add", p, s)?,
            ))),
            _ => Ok(None),
        }
    }

    fn is_mut_borrow(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let parent = nodes.get(system, index)?.parent;
        if parent == NO_NODE {
            return Ok(false);
        }
        let pn = nodes.get(system, parent)?;
        if pn.kind == Kind::List && pn.first != NO_NODE {
            let ph = nodes.get(system, pn.first)?;
            return nodes.is(system, &ph, b"borrow-mut");
        }
        Ok(false)
    }

    pub(super) fn literal_globals(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
    ) -> Result<(), Error> {
        let mut k = 0;
        while k < self.literal_count {
            let index = self.literals[k];
            let mut name = [0u8; NAME_BYTES];
            let nl = self.literal_name(k, &mut name);
            let n = nodes.get(system, index)?.text_length;
            let ty = self.check.types.bytes(system, n)?;
            let (size, align) = self.padded(n, 1);
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b"global")?;
            self.emitter.atom(system, out, super::linker(&name[..nl]))?;
            self.emitter.open_map(system, out)?;
            self.emitter.atom(system, out, b":read-only")?;
            self.emitter.atom(system, out, b"true")?;
            self.private_entry(system, out)?;
            self.emitter.close(system, out)?;
            self.emitter.number(system, out, size as i128)?;
            self.emitter.number(system, out, align as i128)?;
            self.read_only_part = true;
            let r = self.global_data(system, nodes, out, report, index, ty, size);
            self.read_only_part = false;
            r?;
            k += 1;
        }
        self.literal_count = 0;
        Ok(())
    }

    fn literal_name(&self, k: usize, out: &mut [u8; NAME_BYTES]) -> usize {
        let n = self.name_length;
        if n + 5 + 3 > NAME_BYTES {
            return 0;
        }
        out[..n].copy_from_slice(&self.name[..n]);
        out[n..n + 5].copy_from_slice(b".str.");
        let mut l = n + 5;
        let mut digits = [0u8; 3];
        let mut d = 0;
        let mut v = k + 1;
        while v > 0 && d < 3 {
            digits[d] = b'0' + (v % 10) as u8;
            v /= 10;
            d += 1;
        }
        while d > 0 {
            d -= 1;
            out[l] = digits[d];
            l += 1;
        }
        l
    }

    pub(super) fn pointer_element(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        base: Place,
        selector: u32,
        report: &mut Report,
    ) -> Result<Option<Place>, Error> {
        let it = self.type_of(system, nodes, selector, USIZE, report)?;
        let i = match self.expression(system, nodes, out, selector, it, report)? {
            Value::Reg(r) => r,
            _ => return Ok(None),
        };
        let esize = self.info(system, base.ty)?.size;
        let start = self.add_offset(system, out, base.base, base.offset)?;
        let mut p = base;
        p.offset = 0;
        match self.scaled(system, out, i, esize)? {
            Some(0) => p.base = start,
            Some(s) if start >= CAP_BASE => p.base = self.cap_step(system, out, start, s)?,
            Some(s) if base.descriptor != NO_DESCRIPTOR => {
                let moved = self.register_op(system, out, b"add", start, s)?;
                match self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_set_address",
                    &[Value::Pair(start, base.descriptor), Value::Reg(moved)],
                    true,
                )? {
                    Value::Pair(a, d) => {
                        p.base = a;
                        p.descriptor = d;
                    }
                    _ => return Ok(None),
                }
            }
            Some(s) => p.base = self.register_op(system, out, b"add", start, s)?,
            None => return Ok(None),
        }
        Ok(Some(p))
    }

    fn scaled(
        &mut self,
        system: &mut System,
        out: &mut Output,
        i: u32,
        size: u64,
    ) -> Result<Option<u32>, Error> {
        if size == 0 {
            return Ok(Some(0));
        }
        if size & (size - 1) == 0 {
            if size == 1 {
                return Ok(Some(i));
            }
            let r = self.immediate(system, out, b"slli", i, size.trailing_zeros() as i128)?;
            return Ok(Some(r));
        }
        let s = self.li(system, out, size as i128)?;
        let mut a = Binding::new();
        a.reg = i;
        let mut b = Binding::new();
        b.reg = s;
        match self.internal(system, out, b"mul.wrap", USIZE, &[a, b])? {
            Value::Reg(r) => Ok(Some(r)),
            _ => Ok(None),
        }
    }

    pub(super) fn slice_at(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        e: u32,
        report: &mut Report,
    ) -> Result<Option<(Place, Ty)>, Error> {
        let et = self.type_of(system, nodes, e, UNKNOWN, report)?;
        if et == UNKNOWN {
            return Ok(None);
        }
        let info = self.info(system, et)?;
        let (slice, through) = match info.shape {
            Shape::Slice => (et, false),
            Shape::Ptr | Shape::Lease | Shape::Own if info.element != UNKNOWN => {
                (info.element, true)
            }
            _ => return Ok(None),
        };
        let sinfo = self.info(system, slice)?;
        if sinfo.shape != Shape::Slice {
            return Ok(None);
        }
        if through {
            return match self.expression(system, nodes, out, e, et, report)? {
                Value::Reg(p) => Ok(Some((Place::new(p, 0, slice), slice))),
                Value::Pair(a, d) => Ok(Some((Place::with_descriptor(a, 0, slice, d), slice))),
                _ => Ok(None),
            };
        }
        if let Some(p) = self.place(system, nodes, out, e, report)? {
            return Ok(Some((p, slice)));
        }
        match self.expression(system, nodes, out, e, et, report)? {
            Value::Addr(a) => Ok(Some((Place::new(a, 0, slice), slice))),
            _ => Ok(None),
        }
    }

    pub(super) fn slice_element(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        p: Place,
        selector: u32,
        addressed: bool,
        report: &mut Report,
    ) -> Result<Option<Place>, Error> {
        let (ptr, len) = self.slice_parts(system, out, p)?;
        let i = match self.usize_operand(system, nodes, out, selector, report)? {
            Some(r) => r,
            None => return Ok(None),
        };
        if addressed {
            self.trap_branch(system, out, b"bltu", len, i, Trap::T01)?;
        } else {
            self.trap_branch(system, out, b"bgeu", i, len, Trap::T01)?;
        }
        let element = self.info(system, p.ty)?.element;
        let esize = self.info(system, element)?.size;
        match self.element_at(system, out, ptr, i, esize)? {
            Some(Value::Reg(at)) => Ok(Some(Place::new(at, 0, element))),
            Some(Value::Pair(at, d)) => Ok(Some(Place::with_descriptor(at, 0, element, d))),
            _ => Ok(None),
        }
    }

    pub(super) fn slice_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let e = nodes.get(system, node.first)?.next;
        let et = self.type_of(system, nodes, e, UNKNOWN, report)?;
        let on_array =
            h == b"subslice" && et != UNKNOWN && self.check.array_of(system, et)? != UNKNOWN;
        let (ptr, len, slice) = if on_array {
            match self.array_pieces(system, nodes, out, e, report)? {
                Some(x) => x,
                None => return Ok(Value::Unit),
            }
        } else {
            let (p, slice) = match self.slice_at(system, nodes, out, e, report)? {
                Some(x) => x,
                None => return Ok(Value::Unit),
            };
            let (ptr, len) = self.slice_parts(system, out, p)?;
            (ptr, len, slice)
        };
        if h == b"count" {
            return Ok(Value::Reg(len));
        }
        let a_at = nodes.get(system, e)?.next;
        let a = match self.usize_operand(system, nodes, out, a_at, report)? {
            Some(r) => r,
            None => return Ok(Value::Unit),
        };
        let b_at = nodes.get(system, a_at)?.next;
        let b = if b_at == NO_NODE {
            len
        } else {
            match self.usize_operand(system, nodes, out, b_at, report)? {
                Some(r) => r,
                None => return Ok(Value::Unit),
            }
        };
        if b != len {
            self.trap_branch(system, out, b"bltu", len, b, Trap::T01)?;
        }
        self.trap_branch(system, out, b"bltu", b, a, Trap::T01)?;
        let element = self.info(system, slice)?.element;
        let esize = self.info(system, element)?.size;
        let start = match self.element_at(system, out, ptr, a, esize)? {
            Some(v) => v,
            None => return Ok(Value::Unit),
        };
        let n = self.register_op(system, out, b"sub", b, a)?;
        let x = self.xlen;
        match start {
            Value::Pair(sa, sd) => {
                let bytes = match self.scaled(system, out, n, esize)? {
                    Some(0) => self.li(system, out, 0)?,
                    Some(r) => r,
                    None => return Ok(Value::Unit),
                };
                let mut bounded = self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_narrow_round",
                    &[Value::Pair(sa, sd), Value::Reg(bytes)],
                    true,
                )?;
                let result = self.type_of(system, nodes, index, UNKNOWN, report)?;
                let keep_write = self.is_mut_borrow(system, nodes, index)?
                    || (et != UNKNOWN && self.info(system, et)?.mode == crate::types::info::WRITE)
                    || (result != UNKNOWN
                        && self.info(system, result)?.mode == crate::types::info::WRITE);
                if !keep_write {
                    bounded = self.soft_read_only(system, out, bounded)?;
                }
                let cap = self.check.types.cap;
                let t = self.temporary(system, out, 2 * cap, cap)?;
                let pointer = self.check.types.pointer_to(system, element)?;
                self.store_place(system, out, Place::new(t, 0, pointer), bounded)?;
                self.raw_store(system, out, x, n, t, cap)?;
                Ok(Value::Addr(t))
            }
            Value::Reg(s) if self.check.realisation.hardware() && s >= CAP_BASE => {
                let bytes = match self.scaled(system, out, n, esize)? {
                    Some(0) => self.li(system, out, 0)?,
                    Some(r) => r,
                    None => return Ok(Value::Unit),
                };
                let mut bounded = self.cap_bounds(system, out, s, bytes)?;
                let result = self.type_of(system, nodes, index, UNKNOWN, report)?;
                let keep_write = self.is_mut_borrow(system, nodes, index)?
                    || (et != UNKNOWN && self.info(system, et)?.mode == crate::types::info::WRITE)
                    || (result != UNKNOWN
                        && self.info(system, result)?.mode == crate::types::info::WRITE);
                if !keep_write {
                    bounded = self.read_only(system, out, bounded)?;
                }
                let cap = self.check.types.cap;
                let t = self.temporary(system, out, 2 * cap, cap)?;
                let pointer = self.check.types.pointer_to(system, element)?;
                self.store_place(system, out, Place::new(t, 0, pointer), Value::Reg(bounded))?;
                self.raw_store(system, out, x, n, t, cap)?;
                Ok(Value::Addr(t))
            }
            Value::Reg(s) => {
                let t = self.temporary(system, out, 2 * x, x)?;
                self.raw_store(system, out, x, s, t, 0)?;
                self.raw_store(system, out, x, n, t, x)?;
                Ok(Value::Addr(t))
            }
            _ => Ok(Value::Unit),
        }
    }

    pub(super) fn slice_parts(
        &mut self,
        system: &mut System,
        out: &mut Output,
        p: Place,
    ) -> Result<(Value, u32), Error> {
        let x = self.xlen;
        if self.check.types.capabilities {
            let element = self.info(system, p.ty)?.element;
            let pointer = self.check.types.pointer_to(system, element)?;
            let ptr = self.load_place(
                system,
                out,
                Place::with_descriptor(p.base, p.offset, pointer, p.descriptor),
            )?;
            let cap = self.check.types.cap;
            let len = if p.descriptor != NO_DESCRIPTOR {
                match self.load_place(
                    system,
                    out,
                    Place::with_descriptor(p.base, p.offset + cap, USIZE, p.descriptor),
                )? {
                    Value::Reg(r) => r,
                    _ => return Err(Error::BadToken),
                }
            } else {
                self.raw_load(system, out, x, p.base, p.offset + cap)?
            };
            return Ok((ptr, len));
        }
        let ptr = self.raw_load(system, out, x, p.base, p.offset)?;
        let len = self.raw_load(system, out, x, p.base, p.offset + x)?;
        Ok((Value::Reg(ptr), len))
    }

    pub(super) fn string_literal(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let mut name = [0u8; NAME_BYTES];
        let nl = self.literal_name(self.literal_count, &mut name);
        if self.literal_count == super::LITERALS || nl == 0 {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"more than 1024 string literals in one function, or one in a function whose name is longer than 252 bytes",
            )?;
            return Ok(Value::Unit);
        }
        self.literals[self.literal_count] = index;
        self.literal_count += 1;
        let n = node.text_length;
        let start = self.named_address(system, out, b"global", &name[..nl])?;
        let len = self.li(system, out, n as i128)?;
        let x = self.xlen;
        if self.soft_pointers() {
            let d = self.soft_root(system, out, start, n, crate::emit::capabilities::GLOBAL)?;
            let bounded = self.soft_read_only(system, out, Value::Pair(start, d))?;
            let cap = self.check.types.cap;
            let t = self.temporary(system, out, 2 * cap, cap)?;
            let pointer = self
                .check
                .types
                .pointer_to(system, crate::types::types::U8)?;
            self.store_place(system, out, Place::new(t, 0, pointer), bounded)?;
            self.raw_store(system, out, x, len, t, cap)?;
            return Ok(Value::Addr(t));
        }
        if self.check.realisation.hardware() && start >= CAP_BASE {
            let bounded = self.cap_bounds(system, out, start, len)?;
            let bounded = self.read_only(system, out, bounded)?;
            let cap = self.check.types.cap;
            let t = self.temporary(system, out, 2 * cap, cap)?;
            let pointer = self
                .check
                .types
                .pointer_to(system, crate::types::types::U8)?;
            self.store_place(system, out, Place::new(t, 0, pointer), Value::Reg(bounded))?;
            self.raw_store(system, out, x, len, t, cap)?;
            return Ok(Value::Addr(t));
        }
        let t = self.temporary(system, out, 2 * x, x)?;
        self.raw_store(system, out, x, start, t, 0)?;
        self.raw_store(system, out, x, len, t, x)?;
        Ok(Value::Addr(t))
    }

    fn usize_operand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        at: u32,
        report: &mut Report,
    ) -> Result<Option<u32>, Error> {
        match self.expression(system, nodes, out, at, USIZE, report)? {
            Value::Reg(r) => Ok(Some(r)),
            _ => Ok(None),
        }
    }
}
