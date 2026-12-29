// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::float::{Choice, Counts};
use crate::emit::trap::{TRAPS, Trap};
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{DECIMAL, INTEGER as LITERAL, Info, Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{NEVER, Parsed, UNIT, USIZE, text};

use super::{
    Binding, CAP_BASE, EMPTY, LOAD_FILTER, Lower, Place, RELEASE, STORE_FILTER, STRIP_TAGS, Value,
    linker, rd, signed, value_text,
};

impl Lower {
    pub(super) fn body(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        self.body_with(system, nodes, out, index, want, false, report)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn body_with(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        want: Ty,
        discard_last: bool,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let tail_sret = self.sret_slot.take();
        let mut value = Value::Unit;
        let mut at = index;
        while at != NO_NODE {
            let next = nodes.get(system, at)?.next;
            let w = if next == NO_NODE { want } else { UNKNOWN };
            let scope_wrap = (next != NO_NODE || discard_last || want == UNIT)
                && !self.has_cap_ref_let(system, nodes, at, 0)?;
            if scope_wrap {
                self.line(system, out, &[b"scope-push"])?;
            }
            if next == NO_NODE && !discard_last {
                self.sret_slot = tail_sret;
            }
            value = self.expression(system, nodes, out, at, w, report)?;
            if next != NO_NODE || discard_last {
                self.discard(system, nodes, out, at, value, report)?;
            }
            if scope_wrap {
                self.line(system, out, &[b"scope-pop"])?;
            }
            if let Value::Never = value {
                break;
            }
            at = next;
        }
        Ok(value)
    }

    pub(super) fn branch_zero(
        &mut self,
        system: &mut System,
        out: &mut Output,
        r: u32,
        label: u32,
    ) -> Result<(), Error> {
        let mut rk = Key::new();
        rd(r, &mut rk);
        let mut lk = Key::new();
        self.label_text(label, &mut lk);
        self.line(system, out, &[b"beq", rk.get(), b"zero", lk.get()])
    }

    pub(super) fn canonical(
        &mut self,
        system: &mut System,
        node: &Node,
        ty: Ty,
    ) -> Result<i128, Error> {
        if node.kind == Kind::Boolean {
            return Ok(if node.value != 0 { 1 } else { 0 });
        }
        let v = if node.negative {
            (node.value as i128).wrapping_neg()
        } else {
            node.value as i128
        };
        if ty == UNKNOWN || ty == LITERAL {
            return Ok(v);
        }
        let info = self.info(system, ty)?;
        Ok(self.fit(v, &info))
    }

    pub(crate) fn cap_vreg(&mut self) -> u32 {
        self.cap_vregs += 1;
        CAP_BASE + self.cap_vregs
    }

    pub(super) fn decimal(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        index: u32,
        ty: Ty,
    ) -> Result<Option<i128>, Error> {
        let info = if ty == UNKNOWN || ty == LITERAL || ty == UNIT || ty == NEVER {
            None
        } else {
            Some(self.info(system, ty)?)
        };
        let info = match info {
            Some(i) if i.shape == Shape::Float => i,
            _ => {
                report.error(
                    system,
                    nodes,
                    b"E005",
                    index,
                    b"a decimal literal is a float: write (the f32 x) or (the f64 x)",
                );
                return Ok(None);
            }
        };
        let node = nodes.get(system, index)?;
        let mut t = [0u8; 1024];
        let n = nodes.text(system, &node, &mut t)?;
        let num = cap_common::lisp::atom::Atom::number_part(&t[..n]);
        match crate::emit::decimal::bits(num, info.bits >= 64) {
            Ok(b) => {
                if info.bits == 128 {
                    let sign = (b >> 63) & 1;
                    let exp64 = (b >> 52) & 0x7ff;
                    let frac64 = b & 0x000f_ffff_ffff_ffff;
                    let (hi, lo): (u64, u64) = if exp64 == 0 {
                        if frac64 == 0 {
                            (sign << 63, 0)
                        } else {
                            let mut f = frac64;
                            let mut e: u64 = 16383 - 1022;
                            while (f & (1u64 << 52)) == 0 {
                                f <<= 1;
                                e -= 1;
                            }
                            let f52 = f & 0x000f_ffff_ffff_ffff;
                            ((sign << 63) | (e << 48) | (f52 >> 4), (f52 & 0xf) << 60)
                        }
                    } else if exp64 == 0x7ff {
                        (
                            (sign << 63) | (0x7fffu64 << 48) | (frac64 >> 4),
                            (frac64 & 0xf) << 60,
                        )
                    } else {
                        let exp128 = exp64 + (16383 - 1023);
                        (
                            (sign << 63) | (exp128 << 48) | (frac64 >> 4),
                            (frac64 & 0xf) << 60,
                        )
                    };
                    let bits128 = ((hi as u128) << 64) | (lo as u128);
                    Ok(Some(bits128 as i128))
                } else {
                    Ok(Some(self.fit(b as i128, &info)))
                }
            }
            Err(crate::emit::decimal::Refusal::Overflow) => {
                let message: &[u8] = if info.bits == 64 {
                    b"this decimal does not fit f64"
                } else {
                    b"this decimal does not fit f32"
                };
                report.error(system, nodes, b"E005", index, message);
                Ok(None)
            }
            Err(crate::emit::decimal::Refusal::Form) => {
                report.error(
                    system,
                    nodes,
                    b"E005",
                    index,
                    b"this decimal cannot be read",
                );
                Ok(None)
            }
        }
    }

    pub(crate) fn destroy(
        &mut self,
        system: &mut System,
        out: &mut Output,
        pointee: Ty,
        v: Value,
    ) -> Result<(), Error> {
        if pointee == UNKNOWN {
            return Ok(());
        }
        let mut d = [0u8; NAME_BYTES];
        let n = self.check.types.destructor(system, pointee, &mut d)?;
        if n > 0 {
            self.check_destructor(system, pointee, &d[..n])?;
            if let Some((_, flags)) = self.inline_root(system, &d[..n])?
                && flags & 2 != 0
            {
                return Ok(());
            }
            self.helper_call(system, out, linker(&d[..n]), &[v], Value::Unit)?;
        }
        Ok(())
    }

    pub(super) fn discard(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        v: Value,
        report: &mut Report,
    ) -> Result<(), Error> {
        if let Value::Unit | Value::Never = v {
            return Ok(());
        }
        if self.is_borrowed_place(system, nodes, index)? {
            return Ok(());
        }
        let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
        if !self.check.types.holds_owner(system, ty)? {
            return Ok(());
        }
        let a = match v {
            Value::Addr(a) => a,
            _ => {
                let info = self.info(system, ty)?;
                let a = self.temporary(system, out, info.size, info.align)?;
                self.store_place(system, out, Place::new(a, 0, ty), v)?;
                a
            }
        };
        self.owners(system, out, a, 0, ty, true)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn each_capability(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        offset: u64,
        ty: Ty,
        mode: u8,
        d: u32,
    ) -> Result<(), Error> {
        let release = mode != EMPTY;
        let filter = mode == LOAD_FILTER || mode == STORE_FILTER || mode == STRIP_TAGS;
        if ty == UNKNOWN || ty == UNIT || ty == NEVER {
            return Ok(());
        }
        let info = self.info(system, ty)?;
        if filter {
            if !info.caps {
                return Ok(());
            }
            if Lower::one_capability(&info, self.check.types.cap) {
                if mode == STRIP_TAGS {
                    let zero = self.li(system, out, 0)?;
                    return self.raw_store(system, out, self.xlen, zero, base, offset + self.xlen);
                }
                let a = self.add_offset(system, out, base, offset)?;
                let name: &[u8] = if mode == LOAD_FILTER {
                    b"__cap_soft_load_filter_at"
                } else {
                    b"__cap_soft_store_filter_at"
                };
                return self.helper_call(
                    system,
                    out,
                    name,
                    &[Value::Reg(a), Value::Reg(d)],
                    Value::Unit,
                );
            }
        } else if !self.check.types.holds_owner(system, ty)? {
            return Ok(());
        }
        if filter && info.shape == Shape::Slice {
            if mode == STRIP_TAGS {
                let zero = self.li(system, out, 0)?;
                return self.raw_store(system, out, self.xlen, zero, base, offset + self.xlen);
            }
            let a = self.add_offset(system, out, base, offset)?;
            let name: &[u8] = if mode == LOAD_FILTER {
                b"__cap_soft_load_filter_at"
            } else {
                b"__cap_soft_store_filter_at"
            };
            return self.helper_call(
                system,
                out,
                name,
                &[Value::Reg(a), Value::Reg(d)],
                Value::Unit,
            );
        }
        match info.shape {
            Shape::Own => {
                if release {
                    let a = self.raw_load(system, out, self.xlen, base, offset)?;
                    let skip = self.label();
                    self.branch_zero(system, out, a, skip)?;
                    let v = self.load_place(system, out, Place::new(base, offset, ty))?;
                    self.destroy(system, out, info.element, v)?;
                    self.helper_call(system, out, b"__cap_free", &[v], Value::Unit)?;
                    self.put_label(system, out, skip)?;
                } else {
                    let zero = self.li(system, out, 0)?;
                    let mut at = 0;
                    while at < info.size {
                        self.raw_store(system, out, self.xlen, zero, base, offset + at)?;
                        at += self.xlen;
                    }
                }
                Ok(())
            }
            Shape::Option => {
                let element = info.element;
                let e = self.info(system, element)?;
                if info.size == e.size {
                    return self.each_capability(system, out, base, offset, element, mode, d);
                }
                if !release {
                    let zero = self.li(system, out, 0)?;
                    return self.raw_store(system, out, 1, zero, base, offset);
                }
                let tag = self.raw_load(system, out, 1, base, offset)?;
                let skip = self.label();
                self.branch_zero(system, out, tag, skip)?;
                let at = if e.align < 1 { 1 } else { e.align };
                self.each_capability(system, out, base, offset + at, element, mode, d)?;
                self.put_label(system, out, skip)
            }
            Shape::Interior => {
                self.each_capability(system, out, base, offset, info.element, mode, d)
            }
            Shape::Record if !filter && self.check.types.has_destructor(system, ty)? => {
                if release {
                    let a = self.add_offset(system, out, base, offset)?;
                    self.destroy(system, out, ty, Value::Reg(a))?;
                }
                Ok(())
            }
            Shape::Record | Shape::Tuple => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = if info.shape == Shape::Record {
                        self.check.types.field(system, info.first + i)?
                    } else {
                        self.check.types.part(system, info.first + i)?
                    };
                    if !f.bitfield {
                        self.each_capability(
                            system,
                            out,
                            base,
                            offset + f.offset / 8,
                            f.ty,
                            mode,
                            d,
                        )?;
                    }
                    i += 1;
                }
                Ok(())
            }
            Shape::Array => {
                let element = info.element;
                let size = self.info(system, element)?.size;
                if info.count <= 4 || size >= 2048 {
                    let mut i = 0;
                    while i < info.count {
                        self.each_capability(
                            system,
                            out,
                            base,
                            offset + i * size,
                            element,
                            mode,
                            d,
                        )?;
                        i += 1;
                    }
                    return Ok(());
                }
                let p = self.add_offset(system, out, base, offset)?;
                let pointer = self.pointer_copy(system, out, p)?;
                let mut pk = Key::new();
                rd(pointer, &mut pk);
                let n = self.li(system, out, info.count as i128)?;
                let mut nk = Key::new();
                rd(n, &mut nk);
                let top = self.label();
                self.put_label(system, out, top)?;
                self.each_capability(system, out, pointer, 0, element, mode, d)?;
                let step = self.pointer_step(pointer);
                let mut ek = Key::new();
                ek.number(size as u128, false);
                self.line(system, out, &[step, pk.get(), pk.get(), ek.get()])?;
                self.line(system, out, &[b"addi", nk.get(), nk.get(), b"-1"])?;
                let mut tk = Key::new();
                self.label_text(top, &mut tk);
                self.line(system, out, &[b"bne", nk.get(), b"zero", tk.get()])
            }
            Shape::Variant => {
                let tb = crate::types::types::tag_bytes(info.count);
                let tag = self.raw_load(system, out, tb, base, offset)?;
                let mut tagk = Key::new();
                rd(tag, &mut tagk);
                let mut i = 0;
                while i < info.fields as u64 {
                    let m = self.check.types.case(system, info.first + i)?;
                    let mut wanted = false;
                    let mut k = 0;
                    while k < m.width as u64 {
                        let f = self.check.types.case(system, info.first + i + 1 + k)?;
                        wanted = wanted
                            || if filter {
                                self.info(system, f.ty)?.caps
                            } else {
                                self.check.types.holds_owner(system, f.ty)?
                            };
                        k += 1;
                    }
                    if wanted {
                        let skip = self.label();
                        let c = self.li(system, out, m.offset as i128)?;
                        let mut ck = Key::new();
                        rd(c, &mut ck);
                        let mut sk = Key::new();
                        self.label_text(skip, &mut sk);
                        self.line(system, out, &[b"bne", tagk.get(), ck.get(), sk.get()])?;
                        let mut k = 0;
                        while k < m.width as u64 {
                            let f = self.check.types.case(system, info.first + i + 1 + k)?;
                            self.each_capability(
                                system,
                                out,
                                base,
                                offset + f.offset / 8,
                                f.ty,
                                mode,
                                d,
                            )?;
                            k += 1;
                        }
                        self.put_label(system, out, skip)?;
                    }
                    i += 1 + m.width as u64;
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    pub(crate) fn filter_capabilities(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        ty: Ty,
        d: u32,
        store: bool,
    ) -> Result<(), Error> {
        let mode = if store { STORE_FILTER } else { LOAD_FILTER };
        self.each_capability(system, out, base, 0, ty, mode, d)
    }

    pub(super) fn fit(&self, v: i128, info: &Info) -> i128 {
        let bits = if info.bits == 0 { 64 } else { info.bits };
        if bits >= 128 {
            return v;
        }
        let mask = (1i128 << bits) - 1;
        let low = v & mask;
        let extend = info.shape == Shape::Signed || bits as u64 >= 32;
        if extend && low & (1i128 << (bits - 1)) != 0 {
            low - (1i128 << bits)
        } else {
            low
        }
    }

    pub(super) fn function(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        report: &mut Report,
    ) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        let name = nodes.get(system, root.first)?.next;
        let n = nodes.get(system, name)?;
        let attrs = n.next;
        let mut raw_name = [0u8; NAME_BYTES];
        let raw_len = text(system, nodes, &n, &mut raw_name)?;
        let mut link_name = [0u8; NAME_BYTES];
        let link_len =
            self.own_link_name(system, nodes, &raw_name[..raw_len], attrs, &mut link_name)?;
        self.name[..link_len].copy_from_slice(&link_name[..link_len]);
        self.name_length = link_len;
        self.current_always_inline = self.inline_always(system, nodes)?;
        self.vregs = 0;
        self.sret_slot = None;
        self.sret_used = false;
        self.cap_vregs = 0;
        self.vec_vregs = 0;
        self.slot_sizes.truncate(0);
        self.labels = 0;
        self.traps = 0;
        self.loop_count = 0;
        self.tag_count = 0;
        self.scope.clear();
        self.slots_full = false;
        self.literal_count = 0;
        self.valid_tag_count = 0;
        self.valid_tag_escaped = [0; 32];
        let params = nodes.get(system, attrs)?.next;
        let result_index = nodes.get(system, params)?.next;
        let fname = self.name;
        let fl = self.name_length;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"function")?;
        self.emitter.atom(system, out, linker(&fname[..fl]))?;
        self.attrs(system, nodes, out, attrs)?;
        self.emitter.close(system, out)?;
        let mark = self.check.typed.mark();
        self.result = self.parse_type(system, nodes, result_index)?;
        let result = self.result;
        let mut result_class = if result == UNIT || result == NEVER || result == UNKNOWN {
            b"none" as &[u8]
        } else {
            self.passing(system, result)?
        };
        self.result_choice = if result == UNIT || result == NEVER || result == UNKNOWN {
            Choice::Normal
        } else {
            self.choose(system, result, &mut Counts::new())?
        };
        match self.result_choice {
            Choice::Float => result_class = b"float",
            Choice::Flat(_) => result_class = b"flat",
            Choice::Normal => {}
        }
        let mut counts = Counts::new();
        let mut xk = Key::new();
        xk.number(self.xlen as u128, false);
        self.result_slot_length = 0;
        let reference = self.reference_type(system)?;
        let reference_size = self.info(system, reference)?.size;
        let reference_class = self.class(system, reference)?;
        if result_class == b"ref" {
            counts.ints = 1;
            let mut slot = Key::new();
            if !self.scope.bind_hidden(b"result", reference, &mut slot) {
                self.slots_full = true;
            }
            let n = slot.get().len();
            self.result_slot[..n].copy_from_slice(slot.get());
            self.result_slot_length = n;
            self.slot_line(
                system,
                out,
                b"param",
                &slot,
                reference_size,
                reference_size,
                reference_class,
            )?;
        } else if result_class == b"caps" || result_class == b"unsized" {
            self.refuse_memory(system, nodes, report, result_index, result)?;
        }
        let mut copies = [(0u32, [0u8; NAME_BYTES], 0usize); 64];
        let mut copy_count = 0;
        let mut at = nodes.get(system, params)?.first;
        while at != NO_NODE {
            let pn = nodes.get(system, at)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &pn, &mut t)?;
            let ty = self.parse_type(system, nodes, pn.next)?;
            let info = self.info(system, ty)?;
            let mut class = self.class(system, ty)?;
            let mut size = info.size;
            let mut align = info.align;
            let mut slot = Key::new();
            let choice = self.choose(system, ty, &mut counts)?;
            let mut flat_class = Key::new();
            match choice {
                Choice::Float => class = b"float",
                Choice::Flat(flat) => {
                    Lower::flat_class(&flat, true, &mut flat_class);
                    class = b"flat";
                }
                Choice::Normal => {}
            }
            if class == b"flat" {
                if !self.scope.bind(&t[..l], ty, &mut slot) {
                    self.slots_full = true;
                }
                self.check.typed.bind_typed(&t[..l], ty);
                let fc = flat_class;
                self.slot_line(system, out, b"param", &slot, size, align, fc.get())?;
                at = crate::shape::shape::next_field(system, nodes, at)?;
                continue;
            }
            if class == b"memory" {
                class = self.passing(system, ty)?;
                if class == b"int" || class == b"pair" {
                    size = if class == b"int" {
                        self.xlen
                    } else {
                        2 * self.xlen
                    };
                    if align < self.xlen {
                        align = self.xlen;
                    }
                } else if class == b"ref" && copy_count < 64 {
                    if !self.scope.bind_hidden(&t[..l], reference, &mut slot) {
                        self.slots_full = true;
                    }
                    let n = slot.get().len();
                    copies[copy_count].0 = at;
                    copies[copy_count].1[..n].copy_from_slice(slot.get());
                    copies[copy_count].2 = n;
                    copy_count += 1;
                    self.slot_line(
                        system,
                        out,
                        b"param",
                        &slot,
                        reference_size,
                        reference_size,
                        reference_class,
                    )?;
                    at = crate::shape::shape::next_field(system, nodes, at)?;
                    continue;
                } else if class != b"none" {
                    self.refuse_memory(system, nodes, report, at, ty)?;
                    class = b"memory";
                }
            }
            if !self.scope.bind(&t[..l], ty, &mut slot) {
                self.slots_full = true;
            }
            self.check.typed.bind_typed(&t[..l], ty);
            self.slot_line(system, out, b"param", &slot, size, align, class)?;
            at = crate::shape::shape::next_field(system, nodes, at)?;
        }
        let size = if result == UNIT || result == NEVER {
            0
        } else {
            self.info(system, result)?.size
        };
        let mut s = Key::new();
        s.number(size as u128, false);
        let mut rc = Key::new();
        if let Choice::Flat(flat) = self.result_choice {
            Lower::flat_class(&flat, false, &mut rc);
        } else {
            rc.put(result_class);
        }
        self.line(system, out, &[b"result", rc.get(), s.get()])?;
        let mut c = 0;
        while c < copy_count {
            let pn = nodes.get(system, copies[c].0)?;
            let mut t = [0u8; NAME_BYTES];
            let l = text(system, nodes, &pn, &mut t)?;
            let ty = self.parse_type(system, nodes, pn.next)?;
            let info = self.info(system, ty)?;
            let mut slot = Key::new();
            if !self.scope.bind(&t[..l], ty, &mut slot) {
                self.slots_full = true;
            }
            self.check.typed.bind_typed(&t[..l], ty);
            self.slot_line(system, out, b"slot", &slot, info.size, info.align, b"")?;
            let mut hidden = Key::new();
            hidden.put(&copies[c].1[..copies[c].2]);
            let src = match self.load(system, out, &hidden, reference)? {
                Value::Reg(r) => r,
                _ => 0,
            };
            let dst = self.slot_address_raw(system, out, slot.get())?;
            self.copy(system, out, dst, src, info.size, info.align)?;
            c += 1;
        }
        self.scope.mark_params_end();
        let body = nodes.get(system, result_index)?.next;
        self.const_bool_count = 0;
        self.scan_const_bools_params(system, nodes, params)?;
        self.scan_const_bools_seq(system, nodes, body, 0)?;
        if self.check.realisation.hardware() && self.check.types.purecap {
            self.bounds_elision
                .scan_function(system, nodes, params, body)?;
        } else {
            self.bounds_elision.clear();
        }
        let prev_providers = self.check.push_providers_from_attrs(system, nodes, attrs, None)?;
        let value = self.body(system, nodes, out, body, result, report)?;
        self.check.provided_count = prev_providers;
        if value != Value::Never {
            let mut value = value;
            if self.scope_owns(system, 0)? {
                value = self.kept(system, out, value, result)?;
                self.release_scope(system, out, 0)?;
            }
            self.mismatch(system, nodes, report, body, value)?;
            self.ret(system, out, value)?;
        }
        self.trap_blocks(system, out)?;
        self.line(system, out, &[b"end-function", linker(&fname[..fl])])?;
        self.literal_globals(system, nodes, out, report)?;
        self.report_destructor(system, nodes, report, name)?;
        if self.slots_full {
            report.error(
                system,
                nodes,
                b"R010",
                name,
                b"a function has at most 2048 stack slots (locals and temporaries) and 1024 locals in scope",
            );
        }
        self.check.typed.leave(mark);
        Ok(())
    }

    pub(super) fn halves(&self, value: i128) -> (i128, i128) {
        let xbits = (self.xlen * 8) as u32;
        let mask = (1i128 << xbits) - 1;
        (
            signed(value & mask, xbits),
            signed((value >> xbits) & mask, xbits),
        )
    }

    fn has_cap_ref_let(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u8,
    ) -> Result<bool, Error> {
        if index == NO_NODE || depth > 8 {
            return Ok(false);
        }
        let n = nodes.get(system, index)?;
        if n.kind != Kind::List || n.first == NO_NODE {
            return Ok(false);
        }
        let h = nodes.get(system, n.first)?;
        let mut t = [0u8; NAME_BYTES];
        let l = text(system, nodes, &h, &mut t)?;
        let hs = &t[..l];
        if hs == b"let" && h.next != NO_NODE {
            let binds = nodes.get(system, h.next)?;
            let mut scan = binds.first;
            while scan != NO_NODE {
                let (name_at, _, is_ghost) =
                    crate::shape::shape::binding_name_any(system, nodes, scan)?;
                if !is_ghost {
                    let nn = nodes.get(system, name_at)?;
                    let nl = text(system, nodes, &nn, &mut t)?;
                    if nl >= 9 && &t[..9] == b"__cap_ref" {
                        return Ok(true);
                    }
                }
                scan = crate::shape::shape::next_pair(system, nodes, scan)?;
            }
            return Ok(false);
        }
        if hs == b"unsafe" || hs == b"meta" {
            let mut ch = h.next;
            if ch != NO_NODE {
                let cn = nodes.get(system, ch)?;
                if cn.kind == Kind::List && cn.bracket == Bracket::Curly {
                    ch = cn.next;
                }
            }
            while ch != NO_NODE {
                if self.has_cap_ref_let(system, nodes, ch, depth + 1)? {
                    return Ok(true);
                }
                ch = nodes.get(system, ch)?.next;
            }
            return Ok(false);
        }
        if hs == b"begin" {
            let mut ch = h.next;
            while ch != NO_NODE {
                if self.has_cap_ref_let(system, nodes, ch, depth + 1)? {
                    return Ok(true);
                }
                ch = nodes.get(system, ch)?.next;
            }
        }
        Ok(false)
    }

    pub(super) fn has_noop_destructor(
        &mut self,
        system: &mut System,
        ty: Ty,
    ) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == UNIT || ty == NEVER {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        if info.shape != Shape::Record {
            return Ok(false);
        }
        let mut d = [0u8; NAME_BYTES];
        let n = self.check.types.destructor(system, ty, &mut d)?;
        if n == 0 {
            return Ok(false);
        }
        self.check_destructor(system, ty, &d[..n])?;
        match self.inline_root(system, &d[..n])? {
            Some((_, flags)) => Ok(flags & 2 != 0),
            None => Ok(false),
        }
    }

    pub(crate) fn internal_registers(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        ty: Ty,
        operands: &[u32],
    ) -> Result<Value, Error> {
        let mut b = [Binding::new(); 2];
        let mut i = 0;
        while i < operands.len() && i < 2 {
            b[i].reg = operands[i];
            i += 1;
        }
        self.internal(system, out, op, ty, &b[..operands.len().min(2)])
    }

    fn is_borrowed_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let mut cur = index;
        let mut depth = 0u32;
        while depth < 32 {
            let node = nodes.get(system, cur)?;
            if node.kind == Kind::Symbol {
                return Ok(true);
            }
            if node.kind != Kind::List || node.first == NO_NODE {
                return Ok(false);
            }
            let head = nodes.get(system, node.first)?;
            let mut h = [0u8; NAME_BYTES];
            let hl = text(system, nodes, &head, &mut h)?;
            let name = &h[..hl];
            if name == b"deref" || name == b"field" || name == b"index" {
                return Ok(true);
            }
            if name == b"unsafe" || name == b"begin" {
                let mut scan = head.next;
                let mut last = NO_NODE;
                while scan != NO_NODE {
                    last = scan;
                    scan = nodes.get(system, scan)?.next;
                }
                if last == NO_NODE {
                    return Ok(false);
                }
                cur = last;
                depth += 1;
                continue;
            }
            if name == b"let" {
                let mut scan = head.next;
                if scan != NO_NODE {
                    scan = nodes.get(system, scan)?.next;
                }
                let mut last = NO_NODE;
                while scan != NO_NODE {
                    last = scan;
                    scan = nodes.get(system, scan)?.next;
                }
                if last == NO_NODE {
                    return Ok(false);
                }
                cur = last;
                depth += 1;
                continue;
            }
            if name == b"the" {
                let ty_at = head.next;
                if ty_at == NO_NODE {
                    return Ok(false);
                }
                let val_at = nodes.get(system, ty_at)?.next;
                if val_at == NO_NODE {
                    return Ok(false);
                }
                cur = val_at;
                depth += 1;
                continue;
            }
            return Ok(false);
        }
        Ok(false)
    }

    pub(crate) fn jump(
        &mut self,
        system: &mut System,
        out: &mut Output,
        n: u32,
    ) -> Result<(), Error> {
        let mut k = Key::new();
        self.label_text(n, &mut k);
        self.line(system, out, &[b"jal", b"zero", k.get()])
    }

    pub(super) fn kept(
        &mut self,
        system: &mut System,
        out: &mut Output,
        v: Value,
        ty: Ty,
    ) -> Result<Value, Error> {
        if let Value::Addr(src) = v
            && ty != UNKNOWN
            && ty != UNIT
            && ty != NEVER
        {
            let info = self.info(system, ty)?;
            let dst = self.temporary(system, out, info.size, info.align)?;
            self.copy(system, out, dst, src, info.size, info.align)?;
            return Ok(Value::Addr(dst));
        }
        Ok(v)
    }

    pub(crate) fn label(&mut self) -> u32 {
        self.labels += 1;
        self.labels
    }

    pub(crate) fn label_text(&self, n: u32, out: &mut Key) {
        out.put(b".L")
            .put(linker(&self.name[..self.name_length]))
            .put(b".")
            .number(n as u128, false);
    }

    pub(crate) fn li(
        &mut self,
        system: &mut System,
        out: &mut Output,
        value: i128,
    ) -> Result<u32, Error> {
        let r = self.vreg();
        let mut k = Key::new();
        rd(r, &mut k);
        let mut n = Key::new();
        n.number(value.unsigned_abs(), value < 0);
        self.line(system, out, &[b"li", k.get(), n.get()])?;
        Ok(r)
    }

    pub(super) fn li_into(
        &mut self,
        system: &mut System,
        out: &mut Output,
        r: u32,
        value: i128,
    ) -> Result<(), Error> {
        let mut k = Key::new();
        rd(r, &mut k);
        let mut n = Key::new();
        n.number(value.unsigned_abs(), value < 0);
        self.line(system, out, &[b"li", k.get(), n.get()])
    }

    pub(crate) fn line(
        &mut self,
        system: &mut System,
        out: &mut Output,
        parts: &[&[u8]],
    ) -> Result<(), Error> {
        self.emitter.open(system, out)?;
        let mut i = 0;
        while i < parts.len() {
            self.emitter.atom(system, out, parts[i])?;
            i += 1;
        }
        self.emitter.close(system, out)
    }

    pub(super) fn literal(
        &mut self,
        system: &mut System,
        out: &mut Output,
        value: i128,
        ty: Ty,
    ) -> Result<Value, Error> {
        if self.quad(system, ty)? {
            let mut w = [0u32; 4];
            let mut i = 0;
            while i < 4 {
                w[i] = self.li(system, out, signed((value >> (32 * i)) & 0xFFFF_FFFF, 32))?;
                i += 1;
            }
            return self.quad_words(system, out, w);
        }
        if ty != UNKNOWN && ty != LITERAL && self.class(system, ty)? == b"pair" {
            let (lo, hi) = self.halves(value);
            let l = self.li(system, out, lo)?;
            let h = self.li(system, out, hi)?;
            return Ok(Value::Pair(l, h));
        }
        if ty != UNKNOWN && ty != LITERAL && self.class(system, ty)? == b"cap" {
            if value == 0 {
                return self.null(system, out, ty);
            }
            let a = self.li(system, out, value)?;
            return self.with_address(system, out, 0, a);
        }
        let r = self.li(system, out, value)?;
        Ok(Value::Reg(r))
    }

    pub(super) fn mismatch(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
        index: u32,
        value: Value,
    ) -> Result<(), Error> {
        let result = self.result;
        if result == UNIT || result == NEVER || result == UNKNOWN {
            return Ok(());
        }
        if let Value::Reg(_) = value
            && self.passing(system, result)? == b"pair"
        {
            return self.unsupported(
                system,
                nodes,
                report,
                index,
                b"a value in one register where its type takes two",
            );
        }
        Ok(())
    }

    pub(super) fn move_out(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let ty = self.type_of(system, nodes, index, want, report)?;
        let node = nodes.get(system, index)?;
        let mut place_form = node.kind == Kind::Symbol;
        if node.kind == Kind::List && node.first != NO_NODE {
            let head = nodes.get(system, node.first)?;
            place_form = nodes.is(system, &head, b"field")? || nodes.is(system, &head, b"index")?;
        }
        if !place_form || !self.check.types.holds_owner(system, ty)? {
            return self.expression(system, nodes, out, index, want, report);
        }
        let p = match self.place_raw(system, nodes, out, index, report)? {
            Some(p) => p,
            None => return self.expression(system, nodes, out, index, want, report),
        };
        let v = self.load_place(system, out, p)?;
        let v = self.kept(system, out, v, ty)?;
        if self.check.types.holds_value_owner(system, ty)? {
            let mut name = [0u8; NAME_BYTES];
            let mut flag = Key::new();
            let found = node.kind == Kind::Symbol && {
                let n = nodes.text(system, &node, &mut name)?;
                self.scope.find_flag(&name[..n], &mut flag)
            };
            if !found {
                report.error(
                    system,
                    nodes,
                    b"E005",
                    index,
                    b"a value with a destructor moves only out of a local",
                );
                return Ok(v);
            }
            let mut m = Key::new();
            m.put(b"(slot ").put(flag.get()).put(b" 0)");
            self.line(system, out, &[b"sb", b"zero", m.get()])?;
        }
        self.owners(system, out, p.base, p.offset, ty, false)?;
        Ok(v)
    }

    pub(crate) fn multiply(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        b: u32,
    ) -> Result<u32, Error> {
        let mut x = Binding::new();
        x.reg = a;
        let mut y = Binding::new();
        y.reg = b;
        match self.internal(system, out, b"mul.trap", USIZE, &[x, y])? {
            Value::Reg(r) => Ok(r),
            _ => Err(Error::BadToken),
        }
    }

    pub(super) fn null(
        &mut self,
        system: &mut System,
        out: &mut Output,
        ty: Ty,
    ) -> Result<Value, Error> {
        if self.class(system, ty)? == b"cap" {
            let r = self.cap_vreg();
            let op: &[u8] = if self.check.realisation == crate::emit::realisation::Realisation::Rvy
            {
                b"ymv"
            } else {
                b"cmove"
            };
            let mut dk = Key::new();
            rd(r, &mut dk);
            self.line(system, out, &[op, dk.get(), b"zero"])?;
            return Ok(Value::Reg(r));
        }
        self.literal(system, out, 0, ty)
    }

    pub(super) fn owners(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        offset: u64,
        ty: Ty,
        release: bool,
    ) -> Result<(), Error> {
        let mode = if release { RELEASE } else { EMPTY };
        self.each_capability(system, out, base, offset, ty, mode, 0)
    }

    pub(crate) fn parse_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Ty, Error> {
        match self.check.types.parse(system, nodes, index)? {
            Parsed::Type(t) => Ok(t),
            Parsed::Bad(_) => Ok(UNKNOWN),
        }
    }

    pub(crate) fn put_label(
        &mut self,
        system: &mut System,
        out: &mut Output,
        n: u32,
    ) -> Result<(), Error> {
        let mut k = Key::new();
        self.label_text(n, &mut k);
        self.line(system, out, &[b"label", k.get()])
    }

    pub(super) fn release_scope(
        &mut self,
        system: &mut System,
        out: &mut Output,
        from: usize,
    ) -> Result<(), Error> {
        let mut i = self.scope.mark();
        while i > from {
            i -= 1;
            let mut slot = Key::new();
            if let Some(ty) = self.scope.entry(i, &mut slot)
                && self.check.types.holds_owner(system, ty)?
                && !self.has_noop_destructor(system, ty)?
            {
                let mut flag = Key::new();
                let skip = if self.scope.flag(i, &mut flag) {
                    let f = self.vreg();
                    let mut rk = Key::new();
                    rd(f, &mut rk);
                    let mut m = Key::new();
                    m.put(b"(slot ").put(flag.get()).put(b" 0)");
                    self.line(system, out, &[b"lbu", rk.get(), m.get()])?;
                    let skip = self.label();
                    self.branch_zero(system, out, f, skip)?;
                    Some(skip)
                } else {
                    None
                };
                let a = self.slot_address(system, out, slot.get())?;
                self.owners(system, out, a, 0, ty, true)?;
                if let Some(skip) = skip {
                    self.put_label(system, out, skip)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn ret(
        &mut self,
        system: &mut System,
        out: &mut Output,
        value: Value,
    ) -> Result<(), Error> {
        if let (Choice::Flat(flat), Value::Addr(src)) = (self.result_choice, value) {
            let fields = self.flat_values(system, out, &flat, src)?;
            let mut k = Key::new();
            let mut i = 0;
            while i < flat.count {
                value_text(fields[i], &mut k);
                i += 1;
            }
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b"return")?;
            self.emitter.wrap(system, out, &k.get()[1..])?;
            return self.emitter.close(system, out);
        }
        let value = match value {
            Value::Addr(src) => {
                let result = self.result;
                let info = self.info(system, result)?;
                let p = self.passing(system, result)?;
                if p == b"int" || p == b"pair" {
                    self.pack(system, out, src, 0, info.size, info.align)?
                } else if p == b"ref" {
                    let mut hidden = Key::new();
                    hidden.put(&self.result_slot[..self.result_slot_length]);
                    let reference = self.reference_type(system)?;
                    if let Value::Reg(dst) = self.load(system, out, &hidden, reference)? {
                        self.copy(system, out, dst, src, info.size, info.align)?;
                    }
                    Value::Unit
                } else {
                    Value::Unit
                }
            }
            v => v,
        };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"return")?;
        let mut k = Key::new();
        if value_text(value, &mut k) {
            self.emitter.wrap(system, out, &k.get()[1..])?;
        }
        self.emitter.close(system, out)
    }

    pub(crate) fn return_with(
        &mut self,
        system: &mut System,
        out: &mut Output,
        v: Value,
    ) -> Result<(), Error> {
        let mut v = v;
        if self.scope_owns(system, 0)? {
            if let (Choice::Flat(flat), Value::Addr(src)) = (self.result_choice, v) {
                let fields = self.flat_values(system, out, &flat, src)?;
                self.release_scope(system, out, 0)?;
                let mut k = Key::new();
                let mut i = 0;
                while i < flat.count {
                    value_text(fields[i], &mut k);
                    i += 1;
                }
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b"return")?;
                self.emitter.wrap(system, out, &k.get()[1..])?;
                return self.emitter.close(system, out);
            }
            let result = self.result;
            v = self.kept(system, out, v, result)?;
            self.release_scope(system, out, 0)?;
        }
        self.ret(system, out, v)
    }

    pub(super) fn scope_owns(&mut self, system: &mut System, from: usize) -> Result<bool, Error> {
        let mut i = self.scope.mark();
        while i > from {
            i -= 1;
            let mut slot = Key::new();
            if let Some(ty) = self.scope.entry(i, &mut slot)
                && self.check.types.holds_owner(system, ty)?
                && !self.has_noop_destructor(system, ty)?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn strip_soft_tags(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        ty: Ty,
    ) -> Result<(), Error> {
        self.each_capability(system, out, base, 0, ty, STRIP_TAGS, 0)
    }

    pub(super) fn trap_blocks(
        &mut self,
        system: &mut System,
        out: &mut Output,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < TRAPS.len() {
            if self.traps & (1 << (TRAPS[i].number() - 1)) != 0 {
                let mut l = Key::new();
                self.trap_label(TRAPS[i], &mut l);
                self.line(system, out, &[b"label", l.get()])?;
                let mut binding = Binding::new();
                binding.immediate = true;
                binding.value = TRAPS[i].number() as i128;
                self.internal(system, out, b"trap", UNKNOWN, &[binding])?;
            }
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn trap_label(&self, trap: Trap, out: &mut Key) {
        out.put(b".L")
            .put(linker(&self.name[..self.name_length]))
            .put(b".")
            .put(trap.code());
    }

    pub(crate) fn type_of(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        want: Ty,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        self.check.whole_place = index;
        let prev = self.check.lowering;
        self.check.lowering = true;
        let t = self.check.type_of(system, nodes, index, report)?;
        self.check.lowering = prev;
        if t == LITERAL || t == DECIMAL || t == UNKNOWN {
            return Ok(want);
        }
        Ok(t)
    }

    pub(crate) fn value_in_temporary(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        want: Ty,
        report: &mut Report,
    ) -> Result<Option<(u32, Ty)>, Error> {
        let mut ty = self.type_of(system, nodes, index, want, report)?;
        if ty == UNKNOWN {
            return Ok(None);
        }
        if (ty == crate::types::info::INTEGER || ty == crate::types::info::DECIMAL)
            && want != UNKNOWN
        {
            ty = want;
        }
        let info = self.info(system, ty)?;
        if !info.sized {
            return Ok(None);
        }
        let alloc_size = if info.size == 0 { 1 } else { info.size };
        let alloc_align = if info.align == 0 { 1 } else { info.align };
        let mut slot = Key::new();
        if !self.scope.fresh(b"tmp", &mut slot) {
            self.slots_full = true;
            slot.put(b"tmp");
        }
        self.slot_line(system, out, b"slot", &slot, alloc_size, alloc_align, b"")?;
        if info.size > 0 {
            let v = self.expression(system, nodes, out, index, ty, report)?;
            self.store(system, out, &slot, ty, v)?;
        }
        let a = self.slot_address(system, out, slot.get())?;
        Ok(Some((a, ty)))
    }

    pub(crate) fn vreg(&mut self) -> u32 {
        self.vregs += 1;
        self.vregs
    }

    pub(crate) fn whole_place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Option<(u32, u64, u32, Ty)>, Error> {
        match self.place(system, nodes, out, index, report)? {
            Some(p) if p.width == 0 => Ok(Some((p.base, p.offset, p.descriptor, p.ty))),
            Some(_) => {
                self.unsupported(system, nodes, report, index, b"a lease on a bit-field")?;
                Ok(None)
            }
            None => Ok(None),
        }
    }
}
