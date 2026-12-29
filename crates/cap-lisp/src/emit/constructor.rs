// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{NEVER, UNIT, text};

use super::{Lower, NO_DESCRIPTOR, Place, Value, matches_value, rd, v_next};

impl Lower {
    pub(super) fn if_some(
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
        let b = nodes.get(system, head.next)?;
        let lease = self.check.lease_binder(system, nodes, b.last)?;
        let mut soft = None;
        let found = match lease {
            Some(write) => {
                let x = nodes.get(system, b.last)?.last;
                let errors = report.errors;
                let found = if self.check.realisation.soft() {
                    match self.soft_option_lease(system, nodes, out, x, write, report)? {
                        Some((a, flag, ty, d)) => {
                            soft = Some(d);
                            Some((a, flag, ty))
                        }
                        None => None,
                    }
                } else {
                    self.option_in_place(system, nodes, out, x, report)?
                };
                match found {
                    Some(f) => Some(f),
                    None => {
                        if report.errors == errors {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                x,
                                b"if-some over a lease of an option that is not a place",
                            )?;
                        }
                        return Ok(Value::Unit);
                    }
                }
            }
            None => self.option_flag(system, nodes, out, b.last, false, report)?,
        };
        let (a, flag, oty) = match found {
            Some(x) => x,
            None => return Ok(Value::Never),
        };
        let oinfo = self.info(system, oty)?;
        let payload = oinfo.element;
        let inner = match lease {
            Some(write) => self.check.types.lease(system, payload, write)?,
            None => payload,
        };
        let e = self.info(system, inner)?;
        let pinfo = self.info(system, payload)?;
        let offset = if oinfo.size == pinfo.size {
            0
        } else if pinfo.align < 1 {
            1
        } else {
            pinfo.align
        };
        let other = self.label();
        let end = self.label();
        let dest = if !has_value {
            Value::Unit
        } else if self.class(system, ty)? == b"memory" {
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
        self.branch_zero(system, out, flag, other)?;
        let name = nodes.get(system, b.first)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &name, &mut t)?;
        let mark = self.scope.mark();
        let typed_mark = self.check.typed.mark();
        let value = match lease {
            Some(write) => {
                let at = self.add_offset(system, out, a, offset)?;
                match soft {
                    Some(d) => self.soft_payload_lease(system, out, at, d, pinfo.size)?,
                    None => Value::Reg(self.payload_lease(system, out, at, pinfo.size, write)?),
                }
            }
            None => self.load_place(system, out, Place::new(a, offset, inner))?,
        };
        let mut slot = Key::new();
        if !self.scope.bind(&t[..l], inner, &mut slot) {
            self.slots_full = true;
        }
        self.slot_line(system, out, b"slot", &slot, e.size, e.align, b"")?;
        if let Value::Reg(_) | Value::Pair(..) | Value::Addr(_) = value {
            self.store(system, out, &slot, inner, value)?;
        }
        self.check.typed.bind_typed(&t[..l], inner);
        let then = b.next;
        let mut v = if then == NO_NODE {
            Value::Unit
        } else {
            self.expression(system, nodes, out, then, ty, report)?
        };
        if !has_value && then != NO_NODE {
            self.discard(system, nodes, out, then, v, report)?;
        }
        if v != Value::Never && self.scope_owns(system, mark)? {
            if let Value::Addr(_) = v {
                v = self.kept(system, out, v, ty)?;
            }
            self.release_scope(system, out, mark)?;
        }
        self.scope.leave(mark);
        self.check.typed.leave(typed_mark);
        self.copy_to(system, out, dest, v, ty)?;
        if v != Value::Never {
            self.jump(system, out, end)?;
        }
        self.put_label(system, out, other)?;
        let otherwise = if then == NO_NODE {
            NO_NODE
        } else {
            nodes.get(system, then)?.next
        };
        let w = if otherwise == NO_NODE {
            Value::Unit
        } else {
            self.expression(system, nodes, out, otherwise, ty, report)?
        };
        if !has_value && otherwise != NO_NODE {
            self.discard(system, nodes, out, otherwise, w, report)?;
        }
        self.copy_to(system, out, dest, w, ty)?;
        self.put_label(system, out, end)?;
        if v == Value::Never && w == Value::Never {
            return Ok(Value::Never);
        }
        Ok(dest)
    }

    pub(super) fn make(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let saved_sret = self.sret_slot.take();
        let head = nodes.get(system, node.first)?;
        let ty = self.type_of(system, nodes, index, want, report)?;
        if ty == UNKNOWN || head.next == NO_NODE {
            return Ok(Value::Unit);
        }
        let info = self.info(system, ty)?;
        let is_mem = self.class(system, ty)? == b"memory";
        if is_mem && self.refuse_memory(system, nodes, report, index, ty)? {
            return Ok(Value::Unit);
        }
        let align = if info.align < self.xlen {
            self.xlen
        } else {
            info.align
        };
        let mut used_sret = false;
        let dst = if is_mem
            && info.size > 0
            && let Some((si, sty)) = saved_sret
            && sty == ty
        {
            used_sret = true;
            let mut sk = Key::new();
            self.scope.slot_name(si, &mut sk);
            self.slot_address_raw(system, out, sk.get())?
        } else {
            self.temporary(system, out, info.size, align)?
        };
        self.zero_fill(system, out, dst, info.size, align)?;
        if !self.make_into(system, nodes, out, dst, 0, ty, index, node, report)? {
            return Ok(Value::Never);
        }
        if used_sret {
            self.sret_used = true;
            return Ok(Value::Addr(dst));
        }
        self.load_place(system, out, Place::new(dst, 0, ty))
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn make_into(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        dst: u32,
        base_offset: u64,
        ty: Ty,
        index: u32,
        node: &Node,
        report: &mut Report,
    ) -> Result<bool, Error> {
        let head = nodes.get(system, node.first)?;
        let info = self.info(system, ty)?;
        if info.shape == Shape::Variant {
            let part = nodes.get(system, head.next)?.next;
            if base_offset == 0 {
                return self.make_variant(system, nodes, out, dst, ty, part, report);
            }
            let sub = self.add_offset(system, out, dst, base_offset)?;
            return self.make_variant(system, nodes, out, sub, ty, part, report);
        }
        let mut i = 0u64;
        let mut at = nodes.get(system, head.next)?.next;
        let record = info.shape == Shape::Record || info.shape == Shape::Union;
        if record && at != NO_NODE {
            at = nodes.get(system, at)?.first;
        }
        while at != NO_NODE {
            let p = nodes.get(system, at)?;
            let (place, value) = match info.shape {
                Shape::Record | Shape::Union => {
                    let mut k = [0u8; NAME_BYTES];
                    let kl = text(system, nodes, &p, &mut k)?;
                    let mut t = [0u8; NAME_BYTES];
                    let l = if kl > 0 && k[0] == b':' { kl - 1 } else { kl };
                    t[..l].copy_from_slice(&k[kl - l..kl]);
                    let mut place = None;
                    let mut is_ghost = false;
                    let mut k = 0;
                    while k < info.fields as u64 {
                        let f = self.check.types.field(system, info.first + k)?;
                        if f.name == self.check.types.find_word(system, &t[..l])? {
                            if f.ghost {
                                is_ghost = true;
                                break;
                            }
                            let mut pl = Place::new(dst, base_offset + f.offset / 8, f.ty);
                            if f.bitfield {
                                let unit_bits = self.info(system, f.ty)?.size * 8;
                                let start = f.offset / unit_bits * unit_bits;
                                pl.offset = base_offset + start / 8;
                                pl.bit = (f.offset - start) as u32;
                                pl.width = f.width;
                                if unit_bits > self.xlen * 8
                                    || pl.bit as u64 + f.width as u64 > unit_bits
                                {
                                    self.unsupported(
                                        system,
                                        nodes,
                                        report,
                                        at,
                                        b"this bit-field in make",
                                    )?;
                                    return Ok(true);
                                }
                            }
                            place = Some(pl);
                            break;
                        }
                        k += 1;
                    }
                    if is_ghost {
                        at = v_next(system, nodes, at)?;
                        continue;
                    }
                    match place {
                        Some(pl) if p.next != NO_NODE => (pl, p.next),
                        _ => return Ok(true),
                    }
                }
                Shape::Array => {
                    let size = self.info(system, info.element)?.size;
                    (Place::new(dst, base_offset + i * size, info.element), at)
                }
                Shape::Tuple => {
                    let f = self.check.types.part(system, info.first + i)?;
                    (Place::new(dst, base_offset + f.offset / 8, f.ty), at)
                }
                Shape::Option => {
                    let e = self.info(system, info.element)?;
                    if info.size == e.size {
                        (Place::new(dst, base_offset, info.element), at)
                    } else {
                        let one = self.li(system, out, 1)?;
                        self.raw_store(system, out, 1, one, dst, base_offset)?;
                        let off = if e.align < 1 { 1 } else { e.align };
                        (Place::new(dst, base_offset + off, info.element), at)
                    }
                }
                _ => {
                    self.unsupported(system, nodes, report, index, b"make of this type")?;
                    return Ok(true);
                }
            };
            let vn = nodes.get(system, value)?;
            let mut in_place_make = false;
            if place.width == 0 && vn.kind == Kind::List && vn.first != NO_NODE {
                let vf = nodes.get(system, vn.first)?;
                if nodes.is(system, &vf, b"make")? {
                    let vty = self.type_of(system, nodes, value, place.ty, report)?;
                    if vty == place.ty {
                        let vi = self.info(system, vty)?;
                        if vi.shape == Shape::Record
                            || vi.shape == Shape::Union
                            || vi.shape == Shape::Array
                            || vi.shape == Shape::Tuple
                        {
                            in_place_make = true;
                        }
                    }
                }
            }
            if in_place_make {
                if !self.make_into(
                    system,
                    nodes,
                    out,
                    dst,
                    place.offset,
                    place.ty,
                    value,
                    &vn,
                    report,
                )? {
                    return Ok(false);
                }
            } else {
                let v = self.expression(system, nodes, out, value, place.ty, report)?;
                if v == Value::Never {
                    return Ok(false);
                }
                if let Value::Reg(_) | Value::Pair(..) | Value::Addr(_) = v {
                    self.store_place(system, out, place, v)?;
                }
            }
            i += 1;
            at = if record {
                v_next(system, nodes, at)?
            } else {
                p.next
            };
        }
        Ok(true)
    }

    pub(super) fn option_flag(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        in_place: bool,
        report: &mut Report,
    ) -> Result<Option<(u32, u32, Ty)>, Error> {
        let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
        if ty == UNKNOWN {
            return Ok(None);
        }
        let info = self.info(system, ty)?;
        let mut at = None;
        if in_place
            && let Some(p) = self.place_raw(system, nodes, out, index, report)?
            && p.descriptor == NO_DESCRIPTOR
            && p.width == 0
        {
            at = Some(self.add_offset(system, out, p.base, p.offset)?);
        }
        let v = match at {
            Some(a) => Value::Addr(a),
            None => self.expression(system, nodes, out, index, ty, report)?,
        };
        let a = match v {
            Value::Addr(a) => a,
            Value::Reg(_) | Value::Pair(..) => {
                let t = self.temporary(system, out, info.size, info.align)?;
                self.store_place(system, out, Place::new(t, 0, ty), v)?;
                t
            }
            _ => return Ok(None),
        };
        let e = self.info(system, info.element)?;
        let flag = if info.size == e.size {
            let unit = if e.size < self.xlen {
                e.size
            } else {
                self.xlen
            };
            let w = self.raw_load(system, out, unit, a, 0)?;
            let zero = self.li(system, out, 0)?;
            self.register_op(system, out, b"sltu", zero, w)?
        } else {
            self.raw_load(system, out, 1, a, 0)?
        };
        Ok(Some((a, flag, ty)))
    }

    pub(super) fn option_in_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Option<(u32, u32, Ty)>, Error> {
        let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
        if ty == UNKNOWN {
            return Ok(None);
        }
        let p = match self.place_raw(system, nodes, out, index, report)? {
            Some(p) if p.descriptor == NO_DESCRIPTOR && p.width == 0 => p,
            _ => return Ok(None),
        };
        let a = self.add_offset(system, out, p.base, p.offset)?;
        let flag = self.some_flag(system, out, a, ty)?;
        Ok(Some((a, flag, ty)))
    }

    pub(super) fn place_root(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let mut at = index;
        loop {
            let n = nodes.get(system, at)?;
            if n.kind == Kind::Symbol {
                return Ok(true);
            }
            if n.kind != Kind::List || n.first == NO_NODE {
                return Ok(false);
            }
            let h = nodes.get(system, n.first)?;
            if !(nodes.is(system, &h, b"field")?
                || nodes.is(system, &h, b"index")?
                || nodes.is(system, &h, b"deref")?)
            {
                return Ok(false);
            }
            if nodes.is(system, &h, b"deref")? {
                return Ok(true);
            }
            at = h.next;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn repeat_array(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        node: &Node,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let ty = self.type_of(system, nodes, index, want, report)?;
        let head = nodes.get(system, node.first)?;
        let x = nodes.get(system, head.next)?.next;
        if ty == UNKNOWN || x == NO_NODE {
            return Ok(Value::Unit);
        }
        let info = self.info(system, ty)?;
        if self.class(system, ty)? == b"memory"
            && self.refuse_memory(system, nodes, report, index, ty)?
        {
            return Ok(Value::Unit);
        }
        let e = self.info(system, info.element)?;
        let align = if info.align < self.xlen {
            self.xlen
        } else {
            info.align
        };
        let dst = self.temporary(system, out, info.size, align)?;
        let v = self.expression(system, nodes, out, x, info.element, report)?;
        if v == Value::Never {
            return Ok(Value::Never);
        }
        let stored = matches_value(v);
        if !stored && e.size > 0 {
            self.unsupported(
                system,
                nodes,
                report,
                x,
                b"a repeated element that lowers to no value",
            )?;
            return Ok(Value::Unit);
        }
        if info.count > 16 && e.size > 0 && (e.size <= 2047 || !self.check.realisation.hardware()) {
            let pointer = self.pointer_copy(system, out, dst)?;
            let mut pk = Key::new();
            rd(pointer, &mut pk);
            let stride = if e.size > 2047 {
                Some(self.li(system, out, e.size as i128)?)
            } else {
                None
            };
            let n = self.li(system, out, info.count as i128)?;
            let mut nk = Key::new();
            rd(n, &mut nk);
            let top = self.label();
            self.put_label(system, out, top)?;
            self.store_place(system, out, Place::new(pointer, 0, info.element), v)?;
            if let Some(sr) = stride {
                let mut sk = Key::new();
                rd(sr, &mut sk);
                self.line(system, out, &[b"add", pk.get(), pk.get(), sk.get()])?;
            } else {
                let step = self.pointer_step(pointer);
                let mut ek = Key::new();
                ek.number(e.size as u128, false);
                self.line(system, out, &[step, pk.get(), pk.get(), ek.get()])?;
            }
            self.line(system, out, &[b"addi", nk.get(), nk.get(), b"-1"])?;
            let mut tk = Key::new();
            self.label_text(top, &mut tk);
            self.line(system, out, &[b"bne", nk.get(), b"zero", tk.get()])?;
        } else if info.count > 16 && e.size > 0 {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"a repeat of elements this large",
            )?;
            return Ok(Value::Unit);
        } else if e.size > 0 {
            let mut i = 0;
            while i < info.count {
                self.store_place(system, out, Place::new(dst, i * e.size, info.element), v)?;
                i += 1;
            }
        }
        self.load_place(system, out, Place::new(dst, 0, ty))
    }

    pub(super) fn soft_option_lease(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        write: bool,
        report: &mut Report,
    ) -> Result<Option<(u32, u32, Ty, u32)>, Error> {
        let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
        if ty == UNKNOWN || !self.place_root(system, nodes, index)? {
            return Ok(None);
        }
        let (a, d) = match self.borrow(system, nodes, out, index, write, report)? {
            Value::Pair(a, d) => (a, d),
            _ => return Ok(None),
        };
        let flag = self.some_flag(system, out, a, ty)?;
        Ok(Some((a, flag, ty, d)))
    }

    pub(super) fn some_flag(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        ty: Ty,
    ) -> Result<u32, Error> {
        let info = self.info(system, ty)?;
        let e = self.info(system, info.element)?;
        Ok(if info.size == e.size {
            let unit = if e.size < self.xlen {
                e.size
            } else {
                self.xlen
            };
            let w = self.raw_load(system, out, unit, a, 0)?;
            let zero = self.li(system, out, 0)?;
            self.register_op(system, out, b"sltu", zero, w)?
        } else {
            self.raw_load(system, out, 1, a, 0)?
        })
    }

    pub(super) fn some_test(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        if index == NO_NODE {
            return Ok(Value::Unit);
        }
        let placed = self.place_root(system, nodes, index)?;
        match self.option_flag(system, nodes, out, index, true, report)? {
            Some((a, flag, ty)) => {
                if !placed && self.check.types.holds_owner(system, ty)? {
                    self.owners(system, out, a, 0, ty, true)?;
                }
                Ok(Value::Reg(flag))
            }
            None => Ok(Value::Never),
        }
    }

    pub(super) fn zero_fill(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        size: u64,
        align: u64,
    ) -> Result<(), Error> {
        if self.check.realisation == crate::emit::realisation::Realisation::Cheriot
            && align >= 8
            && size >= 8
            && size <= 128
            && size.is_multiple_of(8)
        {
            let mut at = 0u64;
            while at < size {
                let mut mk = Key::new();
                mk.put(b"(mem ");
                rd(base, &mut mk);
                mk.put(b" ").number(at as u128, false).put(b")");
                self.line(system, out, &[b"sc", b"zero", mk.get()])?;
                at += 8;
            }
            return Ok(());
        }
        let zero = self.li(system, out, 0)?;
        let mut unit = if align < self.xlen { align } else { self.xlen };
        if unit < 1 {
            unit = 1;
        }
        let mut at = 0;
        let words = size / unit;
        if words > 16 {
            let pointer = self.pointer_copy(system, out, base)?;
            let mut pk = Key::new();
            rd(pointer, &mut pk);
            let n = self.li(system, out, words as i128)?;
            let mut nk = Key::new();
            rd(n, &mut nk);
            let top = self.label();
            self.put_label(system, out, top)?;
            self.raw_store(system, out, unit, zero, pointer, 0)?;
            let step = self.pointer_step(pointer);
            let mut ek = Key::new();
            ek.number(unit as u128, false);
            self.line(system, out, &[step, pk.get(), pk.get(), ek.get()])?;
            self.line(system, out, &[b"addi", nk.get(), nk.get(), b"-1"])?;
            let mut tk = Key::new();
            self.label_text(top, &mut tk);
            self.line(system, out, &[b"bne", nk.get(), b"zero", tk.get()])?;
            at = words * unit;
        }
        while at < size {
            while at + unit > size {
                unit /= 2;
            }
            self.raw_store(system, out, unit, zero, base, at)?;
            at += unit;
        }
        Ok(())
    }
}
