// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::realisation::Realisation;
use crate::emit::scope::SLOT_NAME;
use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{NEVER, UNIT, USIZE, text};

use super::{Binding, CAP_BASE, Lower, NO_DESCRIPTOR, Place, SLOT_SIZE, Value, linker, rd, signed};

impl Lower {
    pub(crate) fn add_offset(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        offset: u64,
    ) -> Result<u32, Error> {
        if offset == 0 {
            return Ok(base);
        }
        if base >= CAP_BASE {
            return self.cap_offset(system, out, base, offset as i128);
        }
        let r = self.vreg();
        let mut d = Key::new();
        rd(r, &mut d);
        let mut b = Key::new();
        rd(base, &mut b);
        if offset < 2048 {
            let mut n = Key::new();
            n.number(offset as u128, false);
            self.line(system, out, &[b"addi", d.get(), b.get(), n.get()])?;
        } else {
            let o = self.li(system, out, offset as i128)?;
            let mut ok = Key::new();
            rd(o, &mut ok);
            self.line(system, out, &[b"add", d.get(), b.get(), ok.get()])?;
        }
        Ok(r)
    }

    pub(super) fn aggregate(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        e: u32,
        report: &mut Report,
    ) -> Result<Option<Place>, Error> {
        let et = self.type_of(system, nodes, e, UNKNOWN, report)?;
        if et == UNKNOWN {
            return Ok(None);
        }
        let einfo = self.info(system, et)?;
        let pointer = match einfo.shape {
            Shape::Ptr | Shape::Cap | Shape::Own | Shape::Lease => true,
            _ => false,
        };
        let through_capability = pointer && self.class(system, et)? == b"cap";
        let base = if (pointer && !einfo.caps) || through_capability {
            match self.expression(system, nodes, out, e, et, report)? {
                Value::Reg(p) => Place::new(p, 0, einfo.element),
                _ => return Ok(None),
            }
        } else if pointer && einfo.caps {
            match self.expression(system, nodes, out, e, et, report)? {
                Value::Pair(a, d) => {
                    let mut p = Place::new(a, 0, einfo.element);
                    p.descriptor = d;
                    p
                }
                _ => return Ok(None),
            }
        } else {
            match self.place(system, nodes, out, e, report)? {
                Some(p) => p,
                None => match self.expression(system, nodes, out, e, et, report)? {
                    Value::Addr(a) => Place::new(a, 0, et),
                    _ => return Ok(None),
                },
            }
        };
        Ok(Some(base))
    }

    pub(super) fn capability_class(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        if ty == UNIT || ty == NEVER || ty == UNKNOWN {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        Ok(info.caps && Lower::one_capability(&info, self.check.types.cap))
    }

    pub(super) fn copy(
        &mut self,
        system: &mut System,
        out: &mut Output,
        dst: u32,
        src: u32,
        size: u64,
        align: u64,
    ) -> Result<(), Error> {
        self.copy_with(system, out, dst, src, size, align, true)
    }

    pub(crate) fn copy_with(
        &mut self,
        system: &mut System,
        out: &mut Output,
        dst: u32,
        src: u32,
        size: u64,
        align: u64,
        keep_tags: bool,
    ) -> Result<(), Error> {
        let cap = self.check.types.cap;
        let cap_units = keep_tags
            && self.check.realisation.hardware()
            && align >= cap
            && size.is_multiple_of(cap);
        let low = if size == 0 {
            align
        } else {
            size.isolate_lowest_one()
        };
        let unit = if cap_units {
            cap
        } else {
            self.unit(align.min(low))
        };
        let count = size / unit;
        if count <= 16 {
            let mut i = 0;
            while i < count {
                let t = self.unit_load(system, out, cap_units, unit, src, i * unit)?;
                self.unit_store(system, out, cap_units, unit, t, dst, i * unit)?;
                i += 1;
            }
            return Ok(());
        }
        let n = self.li(system, out, count as i128)?;
        let s = self.pointer_copy(system, out, src)?;
        let d = self.pointer_copy(system, out, dst)?;
        let top = self.label();
        let end = self.label();
        self.put_label(system, out, top)?;
        let mut nk = Key::new();
        rd(n, &mut nk);
        let mut ek = Key::new();
        self.label_text(end, &mut ek);
        self.line(system, out, &[b"beq", nk.get(), b"zero", ek.get()])?;
        let t = self.unit_load(system, out, cap_units, unit, s, 0)?;
        self.unit_store(system, out, cap_units, unit, t, d, 0)?;
        let mut u = Key::new();
        u.number(unit as u128, false);
        let mut sk = Key::new();
        rd(s, &mut sk);
        let mut dk = Key::new();
        rd(d, &mut dk);
        let step_s = self.pointer_step(s);
        let step_d = self.pointer_step(d);
        self.line(system, out, &[step_s, sk.get(), sk.get(), u.get()])?;
        self.line(system, out, &[step_d, dk.get(), dk.get(), u.get()])?;
        self.line(system, out, &[b"addi", nk.get(), nk.get(), b"-1"])?;
        self.jump(system, out, top)?;
        self.put_label(system, out, end)
    }

    fn has_fam(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        let info = self.info(system, ty)?;
        if info.shape != Shape::Record || info.fields == 0 {
            return Ok(false);
        }
        let last = self
            .check
            .types
            .field(system, info.first + info.fields as u64 - 1)?;
        let finfo = self.info(system, last.ty)?;
        Ok(finfo.shape == Shape::Array && finfo.count == 0)
    }

    pub(super) fn immediate(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        a: u32,
        n: i128,
    ) -> Result<u32, Error> {
        let d = self.vreg();
        let mut dk = Key::new();
        rd(d, &mut dk);
        let mut ak = Key::new();
        rd(a, &mut ak);
        let mut nk = Key::new();
        nk.number(n.unsigned_abs(), n < 0);
        self.line(system, out, &[op, dk.get(), ak.get(), nk.get()])?;
        Ok(d)
    }

    pub(crate) fn load_place(
        &mut self,
        system: &mut System,
        out: &mut Output,
        p: Place,
    ) -> Result<Value, Error> {
        let class = self.class(system, p.ty)?;
        if p.descriptor != NO_DESCRIPTOR {
            self.soft_access(system, out, p.base, p.descriptor, p.offset, p.ty, false)?;
        }
        if p.width != 0 {
            let info = self.info(system, p.ty)?;
            let xbits = (self.xlen * 8) as i128;
            let t = self.raw_load(system, out, info.size, p.base, p.offset)?;
            let up = self.immediate(
                system,
                out,
                b"slli",
                t,
                xbits - p.bit as i128 - p.width as i128,
            )?;
            let signed = info.shape == Shape::Signed
                || (info.shape == Shape::Enum
                    && info.first != 0
                    && self.info(system, info.first as u32)?.shape == Shape::Signed);
            let op: &[u8] = if signed { b"srai" } else { b"srli" };
            let mut d = self.immediate(system, out, op, up, xbits - p.width as i128)?;
            if !signed && p.width == 32 && self.xlen == 8 {
                d = self.immediate(system, out, b"addiw", d, 0)?;
            }
            return Ok(Value::Reg(d));
        }
        if class == b"int" || class == b"cap" {
            let mut a = Binding::new();
            let mut k = Key::new();
            self.mem_operand(system, out, p.base, p.offset, &mut k)?;
            let n = k.get().len();
            a.text[..n].copy_from_slice(k.get());
            a.text_length = n;
            return self.internal(system, out, b"load", p.ty, &[a]);
        }
        if class == b"pair" {
            let mut halves = [0u32; 2];
            let mut i = 0;
            while i < 2 {
                let mut a = Binding::new();
                let mut k = Key::new();
                self.mem_operand(system, out, p.base, p.offset + i as u64 * self.xlen, &mut k)?;
                let n = k.get().len();
                a.text[..n].copy_from_slice(k.get());
                a.text_length = n;
                if let Value::Reg(r) = self.internal(system, out, b"load", USIZE, &[a])? {
                    halves[i] = r;
                }
                i += 1;
            }
            if p.descriptor != NO_DESCRIPTOR && self.info(system, p.ty)?.caps {
                let filtered = Value::Pair(self.vreg(), self.vreg());
                self.helper_call(
                    system,
                    out,
                    b"__cap_soft_load_filter",
                    &[Value::Pair(halves[0], halves[1]), Value::Reg(p.descriptor)],
                    filtered,
                )?;
                return Ok(filtered);
            }
            return Ok(Value::Pair(halves[0], halves[1]));
        }
        let a = self.add_offset(system, out, p.base, p.offset)?;
        if p.descriptor != NO_DESCRIPTOR && self.info(system, p.ty)?.caps {
            let v = self.kept(system, out, Value::Addr(a), p.ty)?;
            if let Value::Addr(t) = v {
                self.filter_capabilities(system, out, t, p.ty, p.descriptor, false)?;
            }
            return Ok(v);
        }
        Ok(Value::Addr(a))
    }

    pub(crate) fn mem_operand(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        offset: u64,
        out_key: &mut Key,
    ) -> Result<(), Error> {
        if offset < 2048 {
            Lower::mem_text(base, offset, out_key);
        } else {
            let shifted = self.add_offset(system, out, base, offset)?;
            Lower::mem_text(shifted, 0, out_key);
        }
        Ok(())
    }

    pub(super) fn mem_text(base: u32, offset: u64, out: &mut Key) {
        out.put(b"(mem ");
        rd(base, out);
        out.put(b" ").number(offset as u128, false).put(b")");
    }

    pub(super) fn named_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        kind: &[u8],
        name: &[u8],
    ) -> Result<u32, Error> {
        let r = if self.check.realisation.hardware() && self.check.types.purecap {
            self.cap_vreg()
        } else {
            self.vreg()
        };
        let mut d = Key::new();
        rd(r, &mut d);
        if kind == b"global"
            && let Some(m) = self.check.declarations.import(name)
        {
            let mut s = Key::new();
            s.put(if m.shared { b"(shared " } else { b"(mmio " })
                .put(&m.target[..m.target_length])
                .put(b" ")
                .put(&m.permissions[..m.permission_length])
                .put(b")");
            self.line(system, out, &[b"addr", d.get(), s.get()])?;
            return Ok(r);
        }
        if kind == b"global" && self.check.declarations.sealed(name).is_some() {
            let mut real = [0u8; NAME_BYTES];
            let rl = self.link_name(system, name, &mut real)?;
            let total = if let Ok(Some(v)) = self.check.declarations.value(system, name) {
                let info = self.info(system, v.ty)?;
                let a = if info.align < 8 { 8 } else { info.align };
                let (padded, _) = self.padded(8 + info.size, a);
                padded
            } else {
                8
            };
            let mut s = Key::new();
            s.put(b"(sealed ")
                .put(linker(&real[..rl]))
                .put(b" ")
                .number(total as u128, false)
                .put(b")");
            self.line(system, out, &[b"addr", d.get(), s.get()])?;
            return Ok(r);
        }
        let mut real = [0u8; NAME_BYTES];
        let rl = self.link_name(system, name, &mut real)?;
        let mut s = Key::new();
        s.put(b"(")
            .put(kind)
            .put(b" ")
            .put(linker(&real[..rl]))
            .put(b")");
        self.line(system, out, &[b"addr", d.get(), s.get()])?;
        if r >= CAP_BASE
            && kind == b"global"
            && !self.place_unbounded
            && let Ok(Some(v)) = self.check.declarations.value(system, name)
            && (!v.external
                || self.check.realisation == crate::emit::realisation::Realisation::Cheriot)
        {
            let size = self.info(system, v.ty)?.size;
            if size != 0 && !self.has_fam(system, v.ty)? {
                let (padded, _) = self.padded(size, 1);
                return self.bounded(system, out, r, padded);
            }
        }
        Ok(r)
    }

    pub(super) fn pack(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        offset: u64,
        size: u64,
        align: u64,
    ) -> Result<Value, Error> {
        let unit = self.unit(align);
        let mut regs = [0u32; 2];
        let words = if size > self.xlen { 2 } else { 1 };
        let mut w = 0;
        while w < words {
            let start = w * self.xlen;
            let end = if size < start + self.xlen {
                size
            } else {
                start + self.xlen
            };
            let mut acc = 0u32;
            let mut at = start;
            while at < end {
                let t = self.raw_load(system, out, unit, base, offset + at)?;
                let shifted = if at == start {
                    t
                } else {
                    self.immediate(system, out, b"slli", t, ((at - start) * 8) as i128)?
                };
                acc = if acc == 0 {
                    shifted
                } else {
                    self.register_op(system, out, b"or", acc, shifted)?
                };
                at += unit;
            }
            if acc == 0 {
                acc = self.li(system, out, 0)?;
            }
            regs[w as usize] = acc;
            w += 1;
        }
        if words == 2 {
            return Ok(Value::Pair(regs[0], regs[1]));
        }
        Ok(Value::Reg(regs[0]))
    }

    pub(crate) fn padded(&self, size: u64, align: u64) -> (u64, u64) {
        let r = self.check.realisation;
        if r == Realisation::Plain {
            return (size, align);
        }
        let m = crate::emit::capabilities::representable_mask(r, size);
        let need = 1u64 << (!m).trailing_ones().min(63);
        (
            crate::emit::capabilities::representable_length(r, size),
            align.max(need),
        )
    }

    pub(super) fn pass(
        &mut self,
        system: &mut System,
        out: &mut Output,
        value: Value,
        ty: Ty,
        fresh_temp: bool,
    ) -> Result<Value, Error> {
        let src = match value {
            Value::Addr(a) => a,
            v => return Ok(v),
        };
        let info = self.info(system, ty)?;
        let p = self.passing(system, ty)?;
        if p == b"int" || p == b"pair" {
            return self.pack(system, out, src, 0, info.size, info.align);
        }
        if p == b"ref" {
            if fresh_temp {
                return Ok(Value::Reg(src));
            }
            let t = self.temporary(system, out, info.size, info.align)?;
            self.copy(system, out, t, src, info.size, info.align)?;
            return Ok(Value::Reg(t));
        }
        Ok(Value::Unit)
    }

    pub(crate) fn passing(&mut self, system: &mut System, ty: Ty) -> Result<&'static [u8], Error> {
        let class = self.class(system, ty)?;
        if class != b"memory" {
            return Ok(class);
        }
        let info = self.info(system, ty)?;
        if !info.sized || !info.complete {
            return Ok(b"unsized");
        }
        if info.caps && self.check.realisation.hardware() {
            return Ok(if info.size == 0 { b"none" } else { b"ref" });
        }
        if !info.sized || !info.complete {
            return Ok(b"unsized");
        }
        if info.size == 0 {
            return Ok(b"none");
        }
        if Lower::scalar(&info) || info.size > 2 * self.xlen {
            return Ok(b"ref");
        }
        if info.size <= self.xlen {
            return Ok(b"int");
        }
        Ok(b"pair")
    }

    pub(super) fn place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Option<Place>, Error> {
        let node = nodes.get(system, index)?;
        if node.kind == Kind::Symbol {
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &node, &mut t)?;
            let mut slot = Key::new();
            if let Some(ty) = self.scope.find(&t[..l], &mut slot) {
                if self.place_addressed
                    && let Some((_, si)) = self.scope.find_slot(&t[..l])
                {
                    self.valid_tag_escape(si);
                }
                let must_bound = self.bounds_elision.must_bound(&t[..l]);
                let base = if (self.place_unbounded && !must_bound)
                    || (!self.place_addressed && self.bounds_elision.can_elide(&t[..l]))
                {
                    self.slot_address_raw(system, out, slot.get())?
                } else {
                    self.slot_address(system, out, slot.get())?
                };
                return Ok(Some(Place::new(base, 0, ty)));
            }
            if self.named_constant(system, &t[..l])?.is_some() {
                return Ok(None);
            }
            if let Ok(Some(v)) = self.check.declarations.value(system, &t[..l])
                && !v.function
            {
                let base = self.named_address(system, out, b"global", &t[..l])?;
                return Ok(Some(Place::new(base, 0, v.ty)));
            }
            return Ok(None);
        }
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, node.first)?;
        let mut ht = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut ht)?;
        let h = &ht[..hl];
        if h == b"deref" {
            self.check.atom_place = index;
            let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
            let pt = self.type_of(system, nodes, head.next, UNKNOWN, report)?;
            let pc = if pt == UNKNOWN {
                b"none" as &[u8]
            } else {
                self.class(system, pt)?
            };
            if pc != b"int" && pc != b"cap" && pc != b"pair" {
                return Ok(None);
            }
            return match self.expression(system, nodes, out, head.next, pt, report)? {
                Value::Reg(p) => Ok(Some(Place::new(p, 0, ty))),
                Value::Pair(a, d) if pc == b"pair" => {
                    let mut p = Place::new(a, 0, ty);
                    p.descriptor = d;
                    Ok(Some(p))
                }
                _ => Ok(None),
            };
        }
        if h == b"compound-lit" {
            let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
            if ty != UNKNOWN {
                let v = self.expression(system, nodes, out, index, ty, report)?;
                if let Value::Addr(a) = v {
                    return Ok(Some(Place::new(a, 0, ty)));
                }
                if v != Value::Never && v != Value::Unit {
                    let info = self.info(system, ty)?;
                    let a = self.temporary_bounded(system, out, info.size, info.align)?;
                    let p = Place::new(a, 0, ty);
                    self.store_place(system, out, p, v)?;
                    return Ok(Some(p));
                }
            }
            return Ok(None);
        }
        if h != b"field" && h != b"index" {
            return Ok(None);
        }
        let addressed = self.place_addressed;
        self.place_addressed = false;
        let e = head.next;
        let base = match self.aggregate(system, nodes, out, e, report)? {
            Some(b) => b,
            None => return Ok(None),
        };
        let info = self.info(system, base.ty)?;
        let selector = nodes.get(system, e)?.next;
        if h == b"field" {
            let sn = nodes.get(system, selector)?;
            let mut st = [0u8; NAME_BYTES];
            let sl = text(system, nodes, &sn, &mut st)?;
            if info.shape == Shape::Variant {
                return self.variant_field(system, out, base, &st[..sl]);
            }
            if info.shape == Shape::Tuple {
                return match self.check.types.select(system, base.ty, &st[..sl])? {
                    Some((_, f)) => {
                        let mut p = base;
                        p.ty = f.ty;
                        p.offset += f.offset / 8;
                        Ok(Some(p))
                    }
                    None => Ok(None),
                };
            }
            let mut i = 0;
            while i < info.fields as u64 {
                let f = self.check.types.field(system, info.first + i)?;
                if f.name == self.check.types.find_word(system, &st[..sl])? {
                    let mut p = base;
                    p.ty = f.ty;
                    if f.bitfield {
                        if self.info(system, f.ty)?.size > self.xlen {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                selector,
                                b"a bit-field of a type wider than XLEN",
                            )?;
                            return Ok(None);
                        }
                        p.width = f.width;
                        let unit_bits = self.info(system, f.ty)?.size * 8;
                        let start = f.offset / unit_bits * unit_bits;
                        p.offset = base.offset + start / 8;
                        p.bit = (f.offset - start) as u32;
                        if p.bit as u64 + f.width as u64 > unit_bits {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                selector,
                                b"a bit-field that crosses its type's unit",
                            )?;
                            return Ok(None);
                        }
                    } else {
                        p.offset += f.offset / 8;
                    }
                    return Ok(Some(p));
                }
                i += 1;
            }
            return Ok(None);
        }
        if self.type_of(system, nodes, e, UNKNOWN, report)? != UNKNOWN {
            let et = self.type_of(system, nodes, e, UNKNOWN, report)?;
            if self.info(system, et)?.shape == Shape::Ptr {
                return self.pointer_element(system, nodes, out, base, selector, report);
            }
        }
        if info.shape == Shape::Slice {
            return self.slice_element(system, nodes, out, base, selector, addressed, report);
        }
        if info.shape != Shape::Array {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"indexing what is not an array",
            )?;
            return Ok(None);
        }
        let element = info.element;
        let esize = self.info(system, element)?.size;
        let mut idx_node = selector;
        let mut const_idx: Option<u64> = None;
        let mut unwrap_depth = 0;
        while unwrap_depth < 4 && idx_node != NO_NODE {
            let sn = nodes.get(system, idx_node)?;
            if sn.kind == Kind::Integer && !sn.negative && sn.value <= u64::MAX as u128 {
                const_idx = Some(sn.value as u64);
                break;
            }
            if sn.kind == Kind::List && sn.first != NO_NODE {
                let sh = nodes.get(system, sn.first)?;
                if nodes.is(system, &sh, b"the")? && sh.next != NO_NODE {
                    idx_node = nodes.get(system, sh.next)?.next;
                    unwrap_depth += 1;
                    continue;
                }
            }
            break;
        }
        if let Some(k) = const_idx
            && (info.count == 0
                || if addressed {
                    k <= info.count
                } else {
                    k < info.count
                })
        {
            let mut p = base;
            p.ty = element;
            p.offset += k * esize;
            return Ok(Some(p));
        }
        let it = self.type_of(system, nodes, selector, USIZE, report)?;
        let iv = self.expression(system, nodes, out, selector, it, report)?;
        let i = match iv {
            Value::Reg(r) => r,
            Value::Pair(lo, hi) => {
                let mut hk = Key::new();
                rd(hi, &mut hk);
                let mut l = Key::new();
                self.trap_label(Trap::T01, &mut l);
                self.traps |= 1 << (Trap::T01.number() - 1);
                self.line(system, out, &[b"bne", hk.get(), b"zero", l.get()])?;
                lo
            }
            Value::Addr(a) => {
                let w0 = self.raw_load(system, out, 4, a, 0)?;
                let w1 = self.raw_load(system, out, 4, a, 4)?;
                let w2 = self.raw_load(system, out, 4, a, 8)?;
                let w3 = self.raw_load(system, out, 4, a, 12)?;
                let o1 = self.register_op(system, out, b"or", w1, w2)?;
                let o2 = self.register_op(system, out, b"or", o1, w3)?;
                let mut hk = Key::new();
                rd(o2, &mut hk);
                let mut l = Key::new();
                self.trap_label(Trap::T01, &mut l);
                self.traps |= 1 << (Trap::T01.number() - 1);
                self.line(system, out, &[b"bne", hk.get(), b"zero", l.get()])?;
                w0
            }
            _ => return Ok(None),
        };
        if info.count > 0 {
            let n = self.li(system, out, info.count as i128)?;
            let mut ik = Key::new();
            rd(i, &mut ik);
            let mut nk = Key::new();
            rd(n, &mut nk);
            let mut l = Key::new();
            self.trap_label(Trap::T01, &mut l);
            self.traps |= 1 << (Trap::T01.number() - 1);
            if addressed {
                self.line(system, out, &[b"bltu", nk.get(), ik.get(), l.get()])?;
            } else {
                self.line(system, out, &[b"bgeu", ik.get(), nk.get(), l.get()])?;
            }
        }
        let scaled = if esize == 0 {
            0
        } else if esize & (esize - 1) == 0 {
            if esize == 1 {
                i
            } else {
                self.immediate(system, out, b"slli", i, esize.trailing_zeros() as i128)?
            }
        } else {
            let s = self.li(system, out, esize as i128)?;
            let mut a = Binding::new();
            a.reg = i;
            let mut b = Binding::new();
            b.reg = s;
            match self.internal(system, out, b"mul.wrap", USIZE, &[a, b])? {
                Value::Reg(r) => r,
                _ => return Ok(None),
            }
        };
        let start = self.add_offset(system, out, base.base, base.offset)?;
        let at = if scaled == 0 {
            start
        } else if start >= CAP_BASE {
            self.cap_step(system, out, start, scaled)?
        } else {
            self.register_op(system, out, b"add", start, scaled)?
        };
        let mut p = Place::new(at, 0, element);
        p.descriptor = base.descriptor;
        Ok(Some(p))
    }

    pub(super) fn place_raw(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Option<Place>, Error> {
        let saved = self.place_unbounded;
        self.place_unbounded = true;
        let res = self.place(system, nodes, out, index, report);
        self.place_unbounded = saved;
        res
    }

    pub(crate) fn raw_load(
        &mut self,
        system: &mut System,
        out: &mut Output,
        unit: u64,
        base: u32,
        offset: u64,
    ) -> Result<u32, Error> {
        let d = self.vreg();
        let op: &[u8] = match unit {
            1 => b"lbu",
            2 => b"lhu",
            4 => {
                if self.xlen == 8 {
                    b"lwu"
                } else {
                    b"lw"
                }
            }
            _ => b"ld",
        };
        let mut dk = Key::new();
        rd(d, &mut dk);
        let mut m = Key::new();
        self.mem_operand(system, out, base, offset, &mut m)?;
        self.line(system, out, &[op, dk.get(), m.get()])?;
        Ok(d)
    }

    pub(crate) fn raw_store(
        &mut self,
        system: &mut System,
        out: &mut Output,
        unit: u64,
        value: u32,
        base: u32,
        offset: u64,
    ) -> Result<(), Error> {
        let op: &[u8] = match unit {
            1 => b"sb",
            2 => b"sh",
            4 => b"sw",
            _ => b"sd",
        };
        let mut v = Key::new();
        rd(value, &mut v);
        let mut m = Key::new();
        self.mem_operand(system, out, base, offset, &mut m)?;
        self.line(system, out, &[op, v.get(), m.get()])
    }

    pub(super) fn reference_type(&mut self, system: &mut System) -> Result<Ty, Error> {
        if self.check.realisation.hardware() && self.check.types.purecap {
            return self.check.types.pointer_to(system, USIZE);
        }
        Ok(USIZE)
    }

    pub(super) fn refuse_memory(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        index: u32,
        ty: Ty,
    ) -> Result<bool, Error> {
        let p = self.passing(system, ty)?;
        if p == b"caps" {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"a value holding capabilities (task 7.7)",
            )?;
            return Ok(true);
        }
        if p == b"unsized" {
            self.unsupported(system, nodes, report, index, b"a value of unknown size")?;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn register_op(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        a: u32,
        b: u32,
    ) -> Result<u32, Error> {
        let d = self.vreg();
        let mut dk = Key::new();
        rd(d, &mut dk);
        let mut ak = Key::new();
        rd(a, &mut ak);
        let mut bk = Key::new();
        rd(b, &mut bk);
        self.line(system, out, &[op, dk.get(), ak.get(), bk.get()])?;
        Ok(d)
    }

    pub(crate) fn scope_has(&self, name: &[u8]) -> bool {
        let mut slot = Key::new();
        if self.scope.find_value(name).is_some() {
            return true;
        }
        self.scope.find(name, &mut slot).is_some()
    }

    pub(super) fn shift_amount(
        &mut self,
        system: &mut System,
        out: &mut Output,
        v: Value,
        ty: Ty,
        to_pair: bool,
        trap: bool,
    ) -> Result<Value, Error> {
        let words: [u32; 4] = match v {
            Value::Reg(r) => {
                if !to_pair {
                    return Ok(v);
                }
                let signed = ty != UNKNOWN && self.info(system, ty)?.shape == Shape::Signed;
                let hi = if signed {
                    self.immediate(system, out, b"srai", r, (self.xlen * 8 - 1) as i128)?
                } else {
                    self.li(system, out, 0)?
                };
                return Ok(Value::Pair(r, hi));
            }
            Value::Pair(l, h) => {
                if to_pair {
                    return Ok(v);
                }
                [l, h, 0, 0]
            }
            Value::Addr(a) => {
                let mut w = [0u32; 4];
                let count = 16 / self.xlen;
                let mut i = 0;
                while i < count {
                    w[i as usize] = self.raw_load(system, out, self.xlen, a, i * self.xlen)?;
                    i += 1;
                }
                w
            }
            _ => return Ok(v),
        };
        let keep = if to_pair { 2 } else { 1 };
        if trap {
            let mut high = 0u32;
            let mut i = keep;
            while i < 4 {
                if words[i] != 0 {
                    high = if high == 0 {
                        words[i]
                    } else {
                        self.register_op(system, out, b"or", high, words[i])?
                    };
                }
                i += 1;
            }
            if high != 0 {
                let mut hk = Key::new();
                rd(high, &mut hk);
                let mut l = Key::new();
                self.trap_label(Trap::T05, &mut l);
                self.traps |= 1 << (Trap::T05.number() - 1);
                self.line(system, out, &[b"bne", hk.get(), b"zero", l.get()])?;
            }
        }
        if to_pair {
            return Ok(Value::Pair(words[0], words[1]));
        }
        Ok(Value::Reg(words[0]))
    }

    pub(super) fn slot_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        slot: &[u8],
    ) -> Result<u32, Error> {
        if self.check.realisation.hardware() && self.check.types.purecap {
            let c = self.cap_vreg();
            let mut d = Key::new();
            rd(c, &mut d);
            let mut s = Key::new();
            s.put(b"(slot ").put(slot).put(b" 0)");
            self.line(system, out, &[b"addr", d.get(), s.get()])?;
            return match self.slot_size(system, slot)? {
                Some(size) => self.bounded(system, out, c, size),
                None => Ok(c),
            };
        }
        let r = self.vreg();
        let mut d = Key::new();
        rd(r, &mut d);
        let mut s = Key::new();
        s.put(b"(slot ").put(slot).put(b" 0)");
        self.line(system, out, &[b"addr", d.get(), s.get()])?;
        Ok(r)
    }

    pub(super) fn slot_address_raw(
        &mut self,
        system: &mut System,
        out: &mut Output,
        slot: &[u8],
    ) -> Result<u32, Error> {
        let r = if self.check.realisation.hardware() && self.check.types.purecap {
            self.cap_vreg()
        } else {
            self.vreg()
        };
        let mut d = Key::new();
        rd(r, &mut d);
        let mut s = Key::new();
        s.put(b"(slot ").put(slot).put(b" 0)");
        self.line(system, out, &[b"addr", d.get(), s.get()])?;
        Ok(r)
    }

    pub(super) fn slot_line(
        &mut self,
        system: &mut System,
        out: &mut Output,
        head: &[u8],
        slot: &Key,
        size: u64,
        align: u64,
        class: &[u8],
    ) -> Result<(), Error> {
        let (size, align) = self.padded(size, align);
        if self.check.realisation.hardware() {
            let mut b = [0u8; SLOT_SIZE];
            let n = slot.get().len().min(SLOT_NAME);
            b[0] = n as u8;
            b[1..1 + n].copy_from_slice(&slot.get()[..n]);
            b[1 + SLOT_NAME..SLOT_SIZE].copy_from_slice(&size.to_le_bytes());
            self.slot_sizes.add(system, &b).map_err(Error::Window)?;
        }
        let mut sk = Key::new();
        sk.number(size as u128, false);
        let mut ak = Key::new();
        ak.number(align as u128, false);
        if class.is_empty() {
            self.line(system, out, &[head, slot.get(), sk.get(), ak.get()])
        } else {
            self.line(system, out, &[head, slot.get(), sk.get(), ak.get(), class])
        }
    }

    pub(super) fn slot_size(
        &mut self,
        system: &mut System,
        slot: &[u8],
    ) -> Result<Option<u64>, Error> {
        let mut i = self.slot_sizes.length();
        let mut b = [0u8; SLOT_SIZE];
        while i > 0 {
            i -= 1;
            self.slot_sizes
                .get(system, i, &mut b)
                .map_err(Error::Window)?;
            let n = b[0] as usize;
            if &b[1..1 + n] == slot {
                let mut s = [0u8; 8];
                s.copy_from_slice(&b[1 + SLOT_NAME..SLOT_SIZE]);
                return Ok(Some(u64::from_le_bytes(s)));
            }
        }
        Ok(None)
    }

    pub(crate) fn soft_pointers(&self) -> bool {
        self.check.realisation.soft() && self.check.types.purecap
    }

    pub(crate) fn store_place(
        &mut self,
        system: &mut System,
        out: &mut Output,
        p: Place,
        value: Value,
    ) -> Result<(), Error> {
        let mut value = value;
        if p.descriptor != NO_DESCRIPTOR {
            self.soft_access(system, out, p.base, p.descriptor, p.offset, p.ty, true)?;
            if self.info(system, p.ty)?.caps {
                value = match value {
                    Value::Pair(l, h) => {
                        let filtered = Value::Pair(self.vreg(), self.vreg());
                        self.helper_call(
                            system,
                            out,
                            b"__cap_soft_store_filter",
                            &[Value::Pair(l, h), Value::Reg(p.descriptor)],
                            filtered,
                        )?;
                        filtered
                    }
                    Value::Addr(_) => {
                        let v = self.kept(system, out, value, p.ty)?;
                        if let Value::Addr(t) = v {
                            self.filter_capabilities(system, out, t, p.ty, p.descriptor, true)?;
                        }
                        v
                    }
                    v => v,
                };
            }
        }
        if p.width != 0 {
            let v = match value {
                Value::Reg(r) => r,
                _ => return Ok(()),
            };
            let info = self.info(system, p.ty)?;
            let xbits = (self.xlen * 8) as i128;
            let field = ((1i128 << p.width) - 1) << p.bit;
            let keep = self.li(
                system,
                out,
                signed(!field & ((1i128 << xbits) - 1), xbits as u32),
            )?;
            let t = self.raw_load(system, out, info.size, p.base, p.offset)?;
            let kept = self.register_op(system, out, b"and", t, keep)?;
            let up = self.immediate(system, out, b"slli", v, xbits - p.width as i128)?;
            let placed = self.immediate(
                system,
                out,
                b"srli",
                up,
                xbits - p.width as i128 - p.bit as i128,
            )?;
            let both = self.register_op(system, out, b"or", kept, placed)?;
            return self.raw_store(system, out, info.size, both, p.base, p.offset);
        }
        match value {
            Value::Reg(r) => {
                let mut a = Binding::new();
                let mut k = Key::new();
                self.mem_operand(system, out, p.base, p.offset, &mut k)?;
                let n = k.get().len();
                a.text[..n].copy_from_slice(k.get());
                a.text_length = n;
                let mut v = Binding::new();
                v.reg = r;
                self.internal(system, out, b"store", p.ty, &[a, v])?;
            }
            Value::Pair(l, h) => {
                let halves = [l, h];
                let mut i = 0;
                while i < 2 {
                    let mut a = Binding::new();
                    let mut k = Key::new();
                    self.mem_operand(system, out, p.base, p.offset + i as u64 * self.xlen, &mut k)?;
                    let n = k.get().len();
                    a.text[..n].copy_from_slice(k.get());
                    a.text_length = n;
                    let mut v = Binding::new();
                    v.reg = halves[i];
                    self.internal(system, out, b"store", USIZE, &[a, v])?;
                    i += 1;
                }
            }
            Value::Addr(src) => {
                let info = self.info(system, p.ty)?;
                let dst = self.add_offset(system, out, p.base, p.offset)?;
                self.copy(system, out, dst, src, info.size, info.align)?;
            }
            _ => {}
        }
        Ok(())
    }

    pub(crate) fn temporary(
        &mut self,
        system: &mut System,
        out: &mut Output,
        size: u64,
        align: u64,
    ) -> Result<u32, Error> {
        let (_, addr) = self.temporary_slot(system, out, size, align)?;
        Ok(addr)
    }

    pub(crate) fn temporary_bounded(
        &mut self,
        system: &mut System,
        out: &mut Output,
        size: u64,
        align: u64,
    ) -> Result<u32, Error> {
        let mut slot = Key::new();
        if !self.scope.fresh(b"tmp", &mut slot) {
            self.slots_full = true;
            slot.put(b"tmp");
        }
        self.slot_line(system, out, b"slot", &slot, size, align, b"")?;
        self.slot_address(system, out, slot.get())
    }

    pub(crate) fn temporary_slot(
        &mut self,
        system: &mut System,
        out: &mut Output,
        size: u64,
        align: u64,
    ) -> Result<(Option<u32>, u32), Error> {
        let mut slot = Key::new();
        let idx = self.scope.reserve(b"tmp", &mut slot);
        if idx.is_none() {
            self.slots_full = true;
            slot.put(b"tmp");
        }
        self.slot_line(system, out, b"slot", &slot, size, align, b"")?;
        let addr = self.slot_address_raw(system, out, slot.get())?;
        Ok((idx, addr))
    }

    pub(super) fn unit(&self, align: u64) -> u64 {
        let mut u = if align == 0 { 1 } else { align };
        if u > self.xlen {
            u = self.xlen;
        }
        while u & (u - 1) != 0 {
            u &= u - 1;
        }
        u
    }
}
