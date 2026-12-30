// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::realisation::Realisation;
use crate::emit::rules::{IMMEDIATE, INTEGER, LIST, SHIFT, SYMBOL, Tokens};
use crate::emit::trap::Trap;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::Word;
use crate::types::info::{DECIMAL, INTEGER as LITERAL, Shape, Ty, UNKNOWN};
use crate::types::key::Key;
use crate::types::types::{BOOL, ISIZE, NEVER, UNIT, text};

use super::{
    BINDINGS, Binding, CAP_BASE, Expansion, Lower, NUMBERED, Place, Value, arg_text, is_cast, rd,
};

impl Lower {
    fn add_const_offset(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        off: u64,
    ) -> Result<u32, Error> {
        if base >= CAP_BASE {
            return self.cap_offset(system, out, base, off as i128);
        }
        if off == 0 {
            let d = self.vreg();
            self.copy_reg(system, out, d, base)?;
            Ok(d)
        } else if off <= 2047 {
            self.immediate(system, out, b"addi", base, off as i128)
        } else {
            let k = self.li(system, out, off as i128)?;
            let d = self.vreg();
            let mut dk = Key::new();
            rd(d, &mut dk);
            let mut bk = Key::new();
            rd(base, &mut bk);
            let mut kk = Key::new();
            rd(k, &mut kk);
            self.line(system, out, &[b"add", dk.get(), bk.get(), kk.get()])?;
            Ok(d)
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn aggregate_eq(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        negate: bool,
        ty: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let a_node = head.next;
        if a_node == NO_NODE {
            return Ok(Value::Unit);
        }
        let b_node = nodes.get(system, a_node)?.next;
        if b_node == NO_NODE {
            return Ok(Value::Unit);
        }
        let pa = match self.value_in_memory(system, nodes, out, a_node, ty, report)? {
            Some(p) => p,
            None => return Ok(Value::Never),
        };
        let pb = match self.value_in_memory(system, nodes, out, b_node, ty, report)? {
            Some(p) => p,
            None => return Ok(Value::Never),
        };
        let not_eq = self.label();
        let done = self.label();
        let res = self.vreg();
        self.compare_places(
            system, out, pa.base, pa.offset, pb.base, pb.offset, ty, not_eq,
        )?;
        let eq_val = self.li(system, out, if negate { 0 } else { 1 })?;
        self.copy_reg(system, out, res, eq_val)?;
        self.jump(system, out, done)?;
        self.put_label(system, out, not_eq)?;
        let ne_val = self.li(system, out, if negate { 1 } else { 0 })?;
        self.copy_reg(system, out, res, ne_val)?;
        self.put_label(system, out, done)?;
        Ok(Value::Reg(res))
    }

    pub(super) fn applies(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: &mut Expansion,
        index: u32,
    ) -> Result<bool, Error> {
        let operand_class = self.class(system, e.operand)?;
        let result_class = if e.result == UNKNOWN {
            b"int" as &[u8]
        } else {
            self.class(system, e.result)?
        };
        if operand_class == b"memory" || result_class == b"memory" {
            return Ok(false);
        }
        let r = &e.rule;
        if e.operand != UNKNOWN
            && self.info(system, e.operand)?.shape == Shape::Float
            && !r.types.has(b"float")
            && !r.any.has(b"float")
        {
            let op = r.op.get();
            if op != b"load" && op != b"store" && op != b"cast.bits" {
                return Ok(false);
            }
        }
        let r = &e.rule;
        if e.result != UNKNOWN
            && is_cast(r.op.get())
            && r.op.get() != b"cast.bits"
            && self.info(system, e.result)?.shape == Shape::Float
            && !r.results.has(b"float")
        {
            return Ok(false);
        }
        let r = &e.rule;
        let any_width =
            r.types.has(b"any-width") || r.any.has(b"any-width") || r.results.has(b"any-width");
        let names_wide = r.types.has(b"wide") || r.any.has(b"wide") || r.results.has(b"wide");
        if !any_width && names_wide != (operand_class == b"pair" || result_class == b"pair") {
            return Ok(false);
        }
        if !self.tokens_hold(system, &e.rule.types, true, e.operand, e.operand)? {
            return Ok(false);
        }
        if e.rule.any.count > 0
            && !self.tokens_hold(system, &e.rule.any, false, e.operand, e.operand)?
        {
            return Ok(false);
        }
        if !self.tokens_hold(system, &e.rule.results, true, e.result, e.operand)? {
            return Ok(false);
        }
        let pattern = e.rule.pattern;
        if !self.matches(system, nodes, e, pattern, index)? {
            return Ok(false);
        }
        let mut c = 0;
        while c < e.rule.constraint_count {
            let constraint = e.rule.constraints[c];
            let mut found = false;
            let mut i = 0;
            while i < e.count {
                if e.bindings[i].name == constraint.variable {
                    found = true;
                    let node = nodes.get(system, e.bindings[i].node)?;
                    let operand = e.operand;
                    let (v, nonneg, raw) = if node.kind == Kind::Integer {
                        let cv = self.canonical(system, &node, operand)?;
                        (cv, !node.negative, node.value as i128)
                    } else if let Some(cv) =
                        self.const_operand_val(system, nodes, e.bindings[i].node)?
                    {
                        cv
                    } else {
                        return Ok(false);
                    };
                    let ok = if constraint.kind == IMMEDIATE {
                        let half = 1i128 << (constraint.bits - 1);
                        v >= -half && v < half
                    } else if constraint.kind == SHIFT {
                        let bits = self.info(system, operand)?.bits as i128;
                        nonneg && raw >= 0 && raw < bits
                    } else {
                        false
                    };
                    if !ok {
                        return Ok(false);
                    }
                    e.bindings[i].immediate = true;
                    e.bindings[i].value = if constraint.kind == SHIFT { raw } else { v };
                }
                i += 1;
            }
            if !found {
                return Ok(false);
            }
            c += 1;
        }
        Ok(true)
    }

    fn branch_ne(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        b: u32,
        label: u32,
    ) -> Result<(), Error> {
        let mut ak = Key::new();
        rd(a, &mut ak);
        let mut bk = Key::new();
        rd(b, &mut bk);
        let mut lk = Key::new();
        self.label_text(label, &mut lk);
        self.line(system, out, &[b"bne", ak.get(), bk.get(), lk.get()])
    }

    #[allow(clippy::too_many_arguments)]
    fn compare_places(
        &mut self,
        system: &mut System,
        out: &mut Output,
        ba: u32,
        oa: u64,
        bb: u32,
        ob: u64,
        ty: Ty,
        not_eq: u32,
    ) -> Result<(), Error> {
        let info = self.info(system, ty)?;
        if info.size == 0 {
            return Ok(());
        }
        match info.shape {
            Shape::Option => {
                let elem = info.element;
                let einfo = self.info(system, elem)?;
                if info.size == einfo.size {
                    return self.compare_places(system, out, ba, oa, bb, ob, elem, not_eq);
                }
                let ta = self.raw_load(system, out, 1, ba, oa)?;
                let tb = self.raw_load(system, out, 1, bb, ob)?;
                self.branch_ne(system, out, ta, tb, not_eq)?;
                let both_none = self.label();
                self.branch_zero(system, out, ta, both_none)?;
                let poff = if einfo.align < 1 { 1 } else { einfo.align };
                self.compare_places(system, out, ba, oa + poff, bb, ob + poff, elem, not_eq)?;
                self.put_label(system, out, both_none)?;
                Ok(())
            }
            Shape::Record => {
                let mut i = 0u64;
                while i < info.fields as u64 {
                    let f = self.check.types.field(system, info.first + i)?;
                    let foff = f.offset / 8;
                    self.compare_places(system, out, ba, oa + foff, bb, ob + foff, f.ty, not_eq)?;
                    i += 1;
                }
                Ok(())
            }
            Shape::Tuple => {
                let mut i = 0u64;
                while i < info.fields as u64 {
                    let f = self.check.types.part(system, info.first + i)?;
                    let foff = f.offset / 8;
                    self.compare_places(system, out, ba, oa + foff, bb, ob + foff, f.ty, not_eq)?;
                    i += 1;
                }
                Ok(())
            }
            Shape::Array => {
                let elem = info.element;
                let esize = self.info(system, elem)?.size;
                if esize == 0 || info.count == 0 {
                    return Ok(());
                }
                if info.count <= 8 {
                    let mut i = 0u64;
                    while i < info.count {
                        self.compare_places(
                            system,
                            out,
                            ba,
                            oa + i * esize,
                            bb,
                            ob + i * esize,
                            elem,
                            not_eq,
                        )?;
                        i += 1;
                    }
                    return Ok(());
                }
                let pa = self.add_const_offset(system, out, ba, oa)?;
                let pb = self.add_const_offset(system, out, bb, ob)?;
                let cnt = self.li(system, out, info.count as i128)?;
                let loop_l = self.label();
                let end_l = self.label();
                self.put_label(system, out, loop_l)?;
                self.branch_zero(system, out, cnt, end_l)?;
                self.compare_places(system, out, pa, 0, pb, 0, elem, not_eq)?;
                let pa2 = self.add_const_offset(system, out, pa, esize)?;
                self.copy_reg(system, out, pa, pa2)?;
                let pb2 = self.add_const_offset(system, out, pb, esize)?;
                self.copy_reg(system, out, pb, pb2)?;
                let cnt2 = self.immediate(system, out, b"addi", cnt, -1)?;
                self.copy_reg(system, out, cnt, cnt2)?;
                self.jump(system, out, loop_l)?;
                self.put_label(system, out, end_l)?;
                Ok(())
            }
            Shape::Slice => {
                let ptr_w = self.address_width();
                let la = self.raw_load(system, out, self.xlen, ba, oa + ptr_w)?;
                let lb = self.raw_load(system, out, self.xlen, bb, ob + ptr_w)?;
                self.branch_ne(system, out, la, lb, not_eq)?;
                let elem = info.element;
                let esize = self.info(system, elem)?.size;
                if esize == 0 {
                    return Ok(());
                }
                let cap_ptr = self.check.realisation.hardware() && self.check.types.capabilities;
                let pa = self.unit_load(system, out, cap_ptr, self.xlen, ba, oa)?;
                let pb = self.unit_load(system, out, cap_ptr, self.xlen, bb, ob)?;
                let cnt = self.vreg();
                self.copy_reg(system, out, cnt, la)?;
                let loop_l = self.label();
                let end_l = self.label();
                self.put_label(system, out, loop_l)?;
                self.branch_zero(system, out, cnt, end_l)?;
                self.compare_places(system, out, pa, 0, pb, 0, elem, not_eq)?;
                let pa2 = self.add_const_offset(system, out, pa, esize)?;
                self.copy_reg(system, out, pa, pa2)?;
                let pb2 = self.add_const_offset(system, out, pb, esize)?;
                self.copy_reg(system, out, pb, pb2)?;
                let cnt2 = self.immediate(system, out, b"addi", cnt, -1)?;
                self.copy_reg(system, out, cnt, cnt2)?;
                self.jump(system, out, loop_l)?;
                self.put_label(system, out, end_l)?;
                Ok(())
            }
            Shape::Variant => {
                let tag_size = crate::types::types::tag_bytes(info.count);
                let ta = self.raw_load(system, out, tag_size, ba, oa)?;
                let tb = self.raw_load(system, out, tag_size, bb, ob)?;
                self.branch_ne(system, out, ta, tb, not_eq)?;
                let end_v = self.label();
                let mut at = 0u64;
                let mut number = 0u64;
                while number < info.count {
                    let header = self.check.types.case(system, info.first + at)?;
                    let width = header.width as u64;
                    if width > 0 {
                        let next_case = self.label();
                        let cv = self.li(system, out, number as i128)?;
                        self.branch_ne(system, out, ta, cv, next_case)?;
                        let mut f_idx = 0u64;
                        while f_idx < width {
                            let f = self.check.types.case(system, info.first + at + 1 + f_idx)?;
                            let foff = f.offset / 8;
                            self.compare_places(
                                system,
                                out,
                                ba,
                                oa + foff,
                                bb,
                                ob + foff,
                                f.ty,
                                not_eq,
                            )?;
                            f_idx += 1;
                        }
                        self.jump(system, out, end_v)?;
                        self.put_label(system, out, next_case)?;
                    }
                    at += 1 + width;
                    number += 1;
                }
                self.put_label(system, out, end_v)?;
                Ok(())
            }
            _ => {
                let mut off = 0u64;
                while off < info.size {
                    let left = info.size - off;
                    let unit = if left >= 8 && self.xlen == 8 {
                        8
                    } else if left >= 4 {
                        4
                    } else if left >= 2 {
                        2
                    } else {
                        1
                    };
                    let va = self.raw_load(system, out, unit, ba, oa + off)?;
                    let vb = self.raw_load(system, out, unit, bb, ob + off)?;
                    self.branch_ne(system, out, va, vb, not_eq)?;
                    off += unit;
                }
                Ok(())
            }
        }
    }

    fn const_operand_val(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<Option<(i128, bool, i128)>, Error> {
        let mut cur = index;
        loop {
            let node = nodes.get(system, cur)?;
            if node.kind == Kind::Integer {
                let signed = if node.negative {
                    (node.value as i128).wrapping_neg()
                } else {
                    node.value as i128
                };
                return Ok(Some((signed, !node.negative, node.value as i128)));
            }
            if node.kind == Kind::List
                && node.bracket == cap_common::lisp::node::Bracket::Round
                && node.first != NO_NODE
            {
                let hd = nodes.get(system, node.first)?;
                if hd.kind == Kind::Symbol {
                    let mut hb = [0u8; NAME_BYTES];
                    let hl = text(system, nodes, &hd, &mut hb)?;
                    let h = &hb[..hl];
                    if (h == b"the" || h == b"cast") && node.children == 3 {
                        cur = node.last;
                        continue;
                    }
                    if node.children == 1
                        && let Some((r, _)) = self.inline_root(system, h)?
                        && r != NO_NODE
                    {
                        let cval = if self.inline_depth > 0 {
                            self.inline_const_nullary_in(system, nodes, r, 0)?
                        } else {
                            self.inline_const_nullary(system, r)?
                        };
                        if let Some(v) = cval {
                            return Ok(Some((v, v >= 0, v)));
                        }
                    }
                }
            }
            return Ok(None);
        }
    }

    fn copy_reg(
        &mut self,
        system: &mut System,
        out: &mut Output,
        dst: u32,
        src: u32,
    ) -> Result<(), Error> {
        let mut dk = Key::new();
        rd(dst, &mut dk);
        let mut sk = Key::new();
        rd(src, &mut sk);
        if dst >= CAP_BASE && src >= CAP_BASE {
            let op: &[u8] = if self.check.realisation == Realisation::Rvy {
                b"ymv"
            } else {
                b"cmove"
            };
            return self.line(system, out, &[op, dk.get(), sk.get()]);
        }
        self.line(system, out, &[b"addi", dk.get(), sk.get(), b"0"])
    }

    pub(super) fn dest(&mut self, e: &mut Expansion) -> u32 {
        if e.dest == 0 {
            e.dest = self.vreg();
        }
        e.dest
    }

    pub(super) fn dest_of(&mut self, system: &mut System, e: &mut Expansion) -> Result<u32, Error> {
        if e.dest == 0
            && e.result != UNKNOWN
            && e.result != UNIT
            && self.class(system, e.result)? == b"cap"
        {
            e.dest = self.cap_vreg();
        }
        Ok(self.dest(e))
    }

    pub(super) fn dest_pair(&mut self, e: &mut Expansion) -> (u32, u32) {
        self.dest(e);
        if e.dest_hi == 0 {
            e.dest_hi = self.vreg();
        }
        (e.dest, e.dest_hi)
    }

    pub(super) fn expand(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        e: &mut Expansion,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let mut order = [0usize; BINDINGS];
        let mut i = 0;
        while i < e.count {
            order[i] = i;
            i += 1;
        }
        let mut a = 1;
        while a < e.count {
            let mut b = a;
            while b > 0 && e.bindings[order[b - 1]].node > e.bindings[order[b]].node {
                order.swap(b - 1, b);
                b -= 1;
            }
            a += 1;
        }
        let mut k = 0;
        while k < e.count {
            let i = order[k];
            if !e.bindings[i].immediate {
                let operand = e.operand;
                let want = {
                    let t = self
                        .check
                        .type_of(system, nodes, e.bindings[i].node, report)?;
                    if t == LITERAL || t == DECIMAL || t == UNKNOWN {
                        operand
                    } else {
                        t
                    }
                };
                let unproven_literal =
                    e.addresses && self.is_unproven_literal(system, nodes, e.bindings[i].node)?;
                let mut v =
                    self.expression(system, nodes, out, e.bindings[i].node, want, report)?;
                if e.bindings[i].node == e.amount && v != Value::Never && v != Value::Unit {
                    let to_pair = self.class(system, e.operand)? == b"pair";
                    v = self.shift_amount(system, out, v, want, to_pair, e.amount_trap)?;
                }
                match v {
                    Value::Reg(r) if e.addresses && r >= CAP_BASE => {
                        if e.authority == 0 && !unproven_literal {
                            e.authority = r;
                        }
                        e.bindings[i].reg = self.cap_address(system, out, r)?;
                    }
                    Value::Reg(r) => e.bindings[i].reg = r,
                    Value::Pair(l, h) if e.soft => {
                        if e.authority == 0 && !unproven_literal {
                            e.authority = h;
                        }
                        e.bindings[i].reg = l;
                    }
                    Value::Pair(l, h) => {
                        e.bindings[i].reg = l;
                        e.bindings[i].reg_hi = h;
                    }
                    Value::Addr(_) => return Ok(Value::Unit),
                    Value::Never => return Ok(Value::Never),
                    Value::Unit => {}
                }
            }
            k += 1;
        }
        self.steps(system, out, e)
    }

    pub(super) fn extend(
        &mut self,
        system: &mut System,
        out: &mut Output,
        step: &[u8],
        ty: Ty,
        d: &Key,
        s: &Key,
    ) -> Result<(), Error> {
        let mut info = self.info(system, ty)?;
        if info.shape == Shape::Enum {
            info = self.info(system, info.element)?;
        }
        let xbits = self.xlen * 8;
        let bits = if info.shape == Shape::Bool {
            8
        } else {
            info.bits as u64
        };
        let signed = info.shape == Shape::Signed;
        let mut shift = Key::new();
        shift.number(
            (xbits - if bits > xbits { xbits } else { bits }) as u128,
            false,
        );
        let zero_extend = match step {
            b"value-source" => !signed && bits == 32 && xbits == 64,
            _ => !signed && bits < 32,
        };
        let sign_extend = match step {
            b"value-source" => false,
            _ => (signed && bits < 32) || (bits == 32 && xbits == 64),
        };
        if zero_extend {
            if bits == 8 {
                return self.line(system, out, &[b"andi", d.get(), s.get(), b"255"]);
            }
            self.line(system, out, &[b"slli", d.get(), s.get(), shift.get()])?;
            return self.line(system, out, &[b"srli", d.get(), d.get(), shift.get()]);
        }
        if sign_extend {
            if bits == 32 {
                return self.line(system, out, &[b"addiw", d.get(), s.get(), b"0"]);
            }
            self.line(system, out, &[b"slli", d.get(), s.get(), shift.get()])?;
            return self.line(system, out, &[b"srai", d.get(), d.get(), shift.get()]);
        }
        if d.get() != s.get() {
            return self.line(system, out, &[b"addi", d.get(), s.get(), b"0"]);
        }
        Ok(())
    }

    pub(super) fn float_bits(magnitude: u128, negative: bool, bits: u32) -> u128 {
        let (fraction, bias, width) = if bits == 128 {
            (112u32, 16383u128, 128u32)
        } else if bits == 64 {
            (52u32, 1023u128, 64u32)
        } else {
            (23u32, 127u128, 32u32)
        };
        let sign = if negative { 1u128 << (width - 1) } else { 0 };
        if magnitude == 0 {
            return sign;
        }
        let mut top = 127u32;
        while magnitude >> top == 0 {
            top -= 1;
        }
        let exponent = top as u128 + bias;
        let mantissa = (if top <= fraction {
            magnitude << (fraction - top)
        } else {
            magnitude >> (top - fraction)
        }) & ((1u128 << fraction) - 1);
        sign | (exponent << fraction) | mantissa
    }

    pub(crate) fn internal(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        ty: Ty,
        operands: &[Binding],
    ) -> Result<Value, Error> {
        let mut r = self.rules.first(system, op)?;
        while r != u32::MAX {
            let rule = self.rules.rule(system, r)?;
            let mut immediates = true;
            let mut o = 0;
            while o < operands.len() {
                immediates = immediates && operands[o].immediate;
                o += 1;
            }
            let mut plain = rule.constraint_count == 0 || immediates;
            if plain {
                let pattern = self.rules.record(system, rule.pattern)?;
                let mut child = rule.pattern + 2;
                let mut k = 1;
                while k < pattern.children {
                    let cr = self.rules.record(system, child)?;
                    if cr.kind != SYMBOL {
                        plain = false;
                    }
                    child += cr.size as u64;
                    k += 1;
                }
            }
            let float_ok = ty == UNKNOWN
                || op == b"load"
                || op == b"store"
                || op == b"cast.bits"
                || self.info(system, ty)?.shape != Shape::Float
                || rule.types.has(b"float")
                || rule.any.has(b"float");
            if plain
                && float_ok
                && self.tokens_hold(system, &rule.types, true, ty, ty)?
                && (rule.any.count == 0 || self.tokens_hold(system, &rule.any, false, ty, ty)?)
                && self.tokens_hold(system, &rule.results, true, ty, ty)?
            {
                let mut e = Expansion {
                    rule,
                    bindings: [Binding::new(); BINDINGS],
                    count: 0,
                    dest: 0,
                    dest_hi: 0,
                    temps: [0; NUMBERED],
                    temps_hi: [0; NUMBERED],
                    labels: [0; NUMBERED],
                    operand: ty,
                    result: ty,
                    amount: NO_NODE,
                    amount_trap: false,
                    addresses: false,
                    authority: 0,
                    soft: false,
                };
                let pattern = self.rules.record(system, rule.pattern)?;
                let mut child = rule.pattern + 2;
                let mut k = 1;
                while k < pattern.children && (k as usize - 1) < operands.len() {
                    let cr = self.rules.record(system, child)?;
                    let mut t = [0u8; NAME_BYTES];
                    let n = self.rules.text(system, &cr, &mut t)?;
                    let mut b = operands[k as usize - 1];
                    b.name = match Word::new(&t[..n]) {
                        Some(w) => w,
                        None => Word::empty(),
                    };
                    e.bindings[e.count] = b;
                    e.count += 1;
                    child += cr.size as u64;
                    k += 1;
                }
                return self.steps(system, out, &mut e);
            }
            r = rule.next;
        }
        Err(Error::BadToken)
    }

    fn is_literal_one(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        if n.kind == Kind::Integer {
            return Ok(!n.negative && n.value == 1);
        }
        if n.kind == Kind::List
            && n.bracket == cap_common::lisp::node::Bracket::Round
            && n.children == 3
        {
            let h = nodes.get(system, n.first)?;
            if nodes.is(system, &h, b"the")? {
                let ty_node = h.next;
                let val_node = nodes.get(system, ty_node)?.next;
                let v = nodes.get(system, val_node)?;
                return Ok(v.kind == Kind::Integer && !v.negative && v.value == 1);
            }
        }
        Ok(false)
    }

    fn is_masked_shift_amount(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        bits: u32,
    ) -> Result<bool, Error> {
        let mut cur = index;
        loop {
            let n = nodes.get(system, cur)?;
            if n.kind != Kind::List
                || n.bracket != cap_common::lisp::node::Bracket::Round
                || n.first == NO_NODE
            {
                return Ok(false);
            }
            let h = nodes.get(system, n.first)?;
            if (nodes.is(system, &h, b"the")? || nodes.is(system, &h, b"cast")?) && n.children == 3
            {
                cur = n.last;
                continue;
            }
            if (nodes.is(system, &h, b"and")? || nodes.is(system, &h, b"bit-and")?)
                && n.children == 3
            {
                let a = h.next;
                let b = n.last;
                if let Some((v, nonneg, _)) = self.const_operand_val(system, nodes, a)?
                    && nonneg
                    && v >= 0
                    && v < bits as i128
                {
                    return Ok(true);
                }
                if let Some((v, nonneg, _)) = self.const_operand_val(system, nodes, b)?
                    && nonneg
                    && v >= 0
                    && v < bits as i128
                {
                    return Ok(true);
                }
            }
            return Ok(false);
        }
    }

    fn is_one_masked_shift_lhs(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        lhs: u32,
        amount: u32,
    ) -> Result<bool, Error> {
        let an = nodes.get(system, amount)?;
        if an.kind != Kind::Symbol {
            return Ok(false);
        }
        let mut abuf = [0u8; NAME_BYTES];
        let alen = text(system, nodes, &an, &mut abuf)?;
        let ln = nodes.get(system, lhs)?;
        if ln.kind != Kind::List
            || ln.bracket != cap_common::lisp::node::Bracket::Round
            || ln.children != 3
            || ln.first == NO_NODE
        {
            return Ok(false);
        }
        let lh = nodes.get(system, ln.first)?;
        if !nodes.is(system, &lh, b"and")? && !nodes.is(system, &lh, b"bit-and")? {
            return Ok(false);
        }
        let op1 = lh.next;
        let op2 = ln.last;
        if !self.is_literal_one(system, nodes, op1)? {
            return Ok(false);
        }
        let rn = nodes.get(system, op2)?;
        if rn.kind != Kind::List
            || rn.bracket != cap_common::lisp::node::Bracket::Round
            || rn.children != 3
            || rn.first == NO_NODE
        {
            return Ok(false);
        }
        let rh = nodes.get(system, rn.first)?;
        if !nodes.is(system, &rh, b"shr.trap")? && !nodes.is(system, &rh, b"shr.wrap")? {
            return Ok(false);
        }
        let not_node = rh.next;
        let s2 = rn.last;
        let s2n = nodes.get(system, s2)?;
        if s2n.kind != Kind::Symbol {
            return Ok(false);
        }
        let mut s2buf = [0u8; NAME_BYTES];
        let s2len = text(system, nodes, &s2n, &mut s2buf)?;
        if s2buf[..s2len] != abuf[..alen] {
            return Ok(false);
        }
        let nn = nodes.get(system, not_node)?;
        if nn.kind != Kind::List
            || nn.bracket != cap_common::lisp::node::Bracket::Round
            || nn.children != 2
            || nn.first == NO_NODE
        {
            return Ok(false);
        }
        let nh = nodes.get(system, nn.first)?;
        if !nodes.is(system, &nh, b"not")? && !nodes.is(system, &nh, b"bit-not")? {
            return Ok(false);
        }
        if let Some((v, _, _)) = self.const_operand_val(system, nodes, nh.next)? {
            return Ok(v == 0);
        }
        Ok(false)
    }

    fn is_unproven_literal(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        mut index: u32,
    ) -> Result<bool, Error> {
        let mut depth = 0u32;
        while depth < 12 && index != NO_NODE {
            depth += 1;
            let n = nodes.get(system, index)?;
            match n.kind {
                Kind::Integer | Kind::Boolean | Kind::Character => return Ok(true),
                Kind::Symbol if nodes.is(system, &n, b"nil")? => return Ok(true),
                Kind::List if n.first != NO_NODE => {
                    let h = nodes.get(system, n.first)?;
                    if (nodes.is(system, &h, b"the")?
                        || nodes.is(system, &h, b"cast")?
                        || nodes.is(system, &h, b"unsafe")?)
                        && n.last != NO_NODE
                    {
                        index = n.last;
                        continue;
                    }
                    if nodes.is(system, &h, b"cap-with-address")? && h.next != NO_NODE {
                        index = h.next;
                        continue;
                    }
                    if nodes.is(system, &h, b"null")? {
                        return Ok(true);
                    }
                    return Ok(false);
                }
                _ => return Ok(false),
            }
        }
        Ok(false)
    }

    pub(super) fn mantissa(bits: u64) -> u32 {
        if bits == 32 {
            24
        } else if bits == 128 {
            113
        } else {
            53
        }
    }

    pub(super) fn matches(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        e: &mut Expansion,
        at: u64,
        index: u32,
    ) -> Result<bool, Error> {
        let r = self.rules.record(system, at)?;
        let node = nodes.get(system, index)?;
        if r.kind == INTEGER {
            return Ok(node.kind == Kind::Integer
                && node.value as u64 == r.value
                && node.negative == r.negative);
        }
        let mut t = [0u8; NAME_BYTES];
        if r.kind != LIST {
            let n = self.rules.text(system, &r, &mut t)?;
            if n > 0 && t[0] == b'?' {
                if e.count == BINDINGS {
                    return Ok(false);
                }
                let mut b = Binding::new();
                b.name = match Word::new(&t[..n]) {
                    Some(w) => w,
                    None => return Ok(false),
                };
                b.node = index;
                e.bindings[e.count] = b;
                e.count += 1;
                return Ok(true);
            }
            if node.kind != Kind::Symbol {
                return Ok(false);
            }
            return nodes.is(system, &node, &t[..n]);
        }
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(false);
        }
        let head_record = self.rules.record(system, at + 1)?;
        let hn = self.rules.text(system, &head_record, &mut t)?;
        let head = nodes.get(system, node.first)?;
        let mut ht = [0u8; NAME_BYTES];
        let hl = text(system, nodes, &head, &mut ht)?;
        if ht[..hl] != t[..hn] {
            return Ok(false);
        }
        let mut arg = head.next;
        if is_cast(&ht[..hl]) && arg != NO_NODE {
            arg = nodes.get(system, arg)?.next;
        }
        let mut child = at + 2;
        let mut k = 1;
        while k < r.children {
            if arg == NO_NODE {
                return Ok(false);
            }
            if !self.matches(system, nodes, e, child, arg)? {
                return Ok(false);
            }
            let cr = self.rules.record(system, child)?;
            child += cr.size as u64;
            arg = nodes.get(system, arg)?.next;
            k += 1;
        }
        Ok(arg == NO_NODE)
    }

    pub(super) fn number_value(
        &mut self,
        system: &mut System,
        e: &Expansion,
        word: &[u8],
    ) -> Result<Option<i128>, Error> {
        let operand = self.info(system, e.operand)?;
        let result = if e.result == UNKNOWN || e.result == UNIT {
            operand
        } else {
            self.info(system, e.result)?
        };
        let xbits = (self.xlen * 8) as i128;
        let bits = if operand.shape == Shape::Bool {
            8
        } else {
            operand.bits as i128
        };
        let (min, max) = self.range(system, e.operand)?;
        let (rmin, rmax) = if e.result == UNKNOWN || e.result == UNIT {
            (min, max)
        } else {
            self.range(system, e.result)?
        };
        let value: i128 = match word {
            b"?bits" => bits,
            b"?bits-1" => bits - 1,
            b"?shift" => xbits - bits,
            b"?xlen-1" => xbits - 1,
            b"?-xlen" => -xbits,
            b"?xmax" => (1i128 << (xbits - 1)) - 1,
            b"?max" => self.fit(max, &operand),
            b"?min" => self.fit(min, &operand),
            b"?rmax" => rmax,
            b"?rmin" => rmin,
            b"?hi" | b"?lo" | b"?rmin-f" => {
                let rsigned = result.shape == Shape::Signed;
                let rbits = result.bits;
                let top = if rsigned { rbits - 1 } else { rbits };
                let b = match word {
                    b"?hi" => Lower::power_bits(top, false, operand.bits),
                    b"?rmin-f" => {
                        if rsigned {
                            Lower::power_bits(top, true, operand.bits)
                        } else {
                            0
                        }
                    }
                    _ => {
                        if !rsigned {
                            Lower::float_bits(1, true, operand.bits)
                        } else if rbits < Lower::mantissa(operand.bits as u64) {
                            Lower::float_bits((1u128 << top) + 1, true, operand.bits)
                        } else {
                            Lower::power_bits(top, true, operand.bits)
                        }
                    }
                };
                if operand.bits == 32 {
                    (b as u32 as i32) as i128
                } else if operand.bits == 64 {
                    (b as i64) as i128
                } else {
                    b as i128
                }
            }
            _ => return Ok(None),
        };
        Ok(Some(value))
    }

    pub(super) fn number_word(
        &mut self,
        system: &mut System,
        e: &Expansion,
        word: &[u8],
        out: &mut Key,
    ) -> Result<(), Error> {
        if let Some(value) = self.number_value(system, e, word)? {
            out.number(value.unsigned_abs(), value < 0);
            return Ok(());
        }
        let n = word.len();
        if n > 3
            && (&word[n - 3..] == b".lo" || &word[n - 3..] == b".hi")
            && let Some(value) = self.number_value(system, e, &word[..n - 3])?
        {
            let (lo, hi) = self.halves(value);
            let v = if &word[n - 3..] == b".lo" { lo } else { hi };
            out.number(v.unsigned_abs(), v < 0);
            return Ok(());
        }
        let operand = self.info(system, e.operand)?;
        let result = if e.result == UNKNOWN || e.result == UNIT {
            operand
        } else {
            self.info(system, e.result)?
        };
        let xbits = (self.xlen * 8) as i128;
        let bits = if operand.shape == Shape::Bool {
            8
        } else {
            operand.bits as i128
        };
        let signed = operand.shape == Shape::Signed;
        {
            {
                let suffix: &[u8] = if xbits == 64 { b"di3" } else { b"si3" };
                let wide: &[u8] = if xbits == 64 { b"ti3" } else { b"di3" };
                match word {
                    b"?wmul" => {
                        out.put(b"__mul").put(wide);
                    }
                    b"?wdiv" => {
                        out.put(b"__div").put(wide);
                    }
                    b"?wdivu" => {
                        out.put(b"__udiv").put(wide);
                    }
                    b"?wrem" => {
                        out.put(b"__mod").put(wide);
                    }
                    b"?wremu" => {
                        out.put(b"__umod").put(wide);
                    }
                    b"?wshl" => {
                        out.put(b"__ashl").put(wide);
                    }
                    b"?wshr" => {
                        out.put(b"__lshr").put(wide);
                    }
                    b"?wsar" => {
                        out.put(b"__ashr").put(wide);
                    }
                    b"?mul" => {
                        out.put(b"__mul").put(suffix);
                    }
                    b"?div" => {
                        out.put(b"__div").put(suffix);
                    }
                    b"?divu" => {
                        out.put(b"__udiv").put(suffix);
                    }
                    b"?rem" => {
                        out.put(b"__mod").put(suffix);
                    }
                    b"?remu" => {
                        out.put(b"__umod").put(suffix);
                    }
                    b"?fix" | b"?float" => {
                        let (int, float) = if word == b"?fix" {
                            (&result, &operand)
                        } else {
                            (&operand, &result)
                        };
                        let unsigned = int.shape != Shape::Signed;
                        let isize: &[u8] = if int.bits <= 32 {
                            b"si"
                        } else if int.bits <= 64 {
                            b"di"
                        } else {
                            b"ti"
                        };
                        let fsize: &[u8] = if float.bits == 32 {
                            b"sf"
                        } else if float.bits == 128 {
                            b"tf"
                        } else {
                            b"df"
                        };
                        if word == b"?fix" {
                            out.put(b"__fix")
                                .put(if unsigned { b"uns" } else { b"" })
                                .put(fsize)
                                .put(isize);
                        } else {
                            out.put(b"__float")
                                .put(if unsigned { b"un" } else { b"" })
                                .put(isize)
                                .put(fsize);
                        }
                    }
                    b"?mul-trap" | b"?mul-sat" => {
                        out.put(if word == b"?mul-trap" {
                            b"__cap_mul_trap_"
                        } else {
                            b"__cap_mul_sat_"
                        });
                        out.put(if signed { b"i" } else { b"u" })
                            .number(bits as u128, false);
                    }
                    _ => {
                        out.put(word);
                    }
                }
                let _ = result;
                Ok(())
            }
        }
    }

    pub(super) fn operand(
        &mut self,
        system: &mut System,
        e: &mut Expansion,
        at: u64,
        out: &mut Key,
    ) -> Result<bool, Error> {
        let r = self.rules.record(system, at)?;
        if r.kind == INTEGER {
            out.number(r.value as u128, r.negative);
            return Ok(false);
        }
        if r.kind == LIST {
            let head = self.rules.record(system, at + 1)?;
            let mut t = [0u8; NAME_BYTES];
            let hn = self.rules.text(system, &head, &mut t)?;
            if &t[..hn] == b"arg" && r.children == 2 {
                let v = self.rules.record(system, at + 2)?;
                let mut w = [0u8; NAME_BYTES];
                let wn = self.rules.text(system, &v, &mut w)?;
                let (lo, hi, pair) = self.registers(system, e, &w[..wn])?;
                let v = if pair {
                    Value::Pair(lo, hi)
                } else {
                    Value::Reg(lo)
                };
                let ty = if &w[..wn] == b"?d" && e.result != UNKNOWN && e.result != UNIT {
                    e.result
                } else {
                    e.operand
                };
                if ty != UNKNOWN && ty != UNIT && self.abi_float(system, ty)? {
                    let size = self.info(system, ty)?.size;
                    Lower::float_text(v, size, out);
                } else {
                    arg_text(v, out);
                }
                return Ok(&w[..wn] == b"?d");
            }
            if &t[..hn] == b"trap" && r.children == 2 {
                let code = self.rules.record(system, at + 2)?;
                let mut c = [0u8; NAME_BYTES];
                let cn = self.rules.text(system, &code, &mut c)?;
                if let Some(trap) = Trap::parse(&c[..cn]) {
                    self.traps |= 1 << (trap.number() - 1);
                    self.trap_label(trap, out);
                    return Ok(false);
                }
            }
            let vector = r.children == 0 || head.kind == LIST;
            out.put(if vector { b"[" } else { b"(" });
            let mut named = false;
            let mut child = at + 1;
            let mut k = 0;
            while k < r.children {
                if k > 0 {
                    out.put(b" ");
                }
                let cr = self.rules.record(system, child)?;
                named = self.operand(system, e, child, out)? || named;
                child += cr.size as u64;
                k += 1;
            }
            out.put(if vector { b"]" } else { b")" });
            return Ok(named);
        }
        let mut t = [0u8; NAME_BYTES];
        let n = self.rules.text(system, &r, &mut t)?;
        let word = &t[..n];
        if n == 0 || word[0] != b'?' {
            let mut i = 0;
            while i < n {
                if i + 1 < n && word[i] == b'?' && word[i + 1] == b'f' {
                    let info = self.info(system, e.operand)?;
                    out.put(if info.bits == 32 {
                        b"sf"
                    } else if info.bits == 128 {
                        b"tf"
                    } else {
                        b"df"
                    });
                    i += 2;
                } else {
                    out.put(&word[i..i + 1]);
                    i += 1;
                }
            }
            return Ok(false);
        }
        if word == b"?d" {
            let d = self.dest_of(system, e)?;
            rd(d, out);
            return Ok(true);
        }
        if n > 3 && (&word[n - 3..] == b".lo" || &word[n - 3..] == b".hi") {
            let base = &word[..n - 3];
            let is_variable = base == b"?d" || (base.len() == 3 && base[1] == b't') || {
                let mut found = false;
                let mut i = 0;
                while i < e.count {
                    found = found || e.bindings[i].name.get() == base;
                    i += 1;
                }
                found
            };
            if is_variable {
                let mut b = [0u8; NAME_BYTES];
                b[..n - 3].copy_from_slice(base);
                let (lo, hi, _) = self.registers(system, e, &b[..n - 3])?;
                rd(if &word[n - 3..] == b".lo" { lo } else { hi }, out);
                return Ok(&b[..n - 3] == b"?d");
            }
        }
        let mut i = 0;
        while i < e.count {
            if e.bindings[i].name.get() == word {
                let b = e.bindings[i];
                if b.immediate {
                    out.number(b.value.unsigned_abs(), b.value < 0);
                } else if b.text_length > 0 {
                    out.put(&b.text[..b.text_length]);
                } else {
                    rd(b.reg, out);
                }
                return Ok(false);
            }
            i += 1;
        }
        if n >= 3
            && (word[1] == b't' || word[1] == b'l')
            && word[2] >= b'1'
            && word[2] <= b'9'
            && n == 3
        {
            let k = (word[2] - b'0') as usize;
            if word[1] == b't' {
                if e.temps[k] == 0 {
                    e.temps[k] = self.vreg();
                }
                rd(e.temps[k], out);
            } else {
                if e.labels[k] == 0 {
                    e.labels[k] = self.label();
                }
                self.label_text(e.labels[k], out);
            }
            return Ok(false);
        }
        self.number_word(system, e, word, out)?;
        Ok(false)
    }

    pub(super) fn operand_type(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        op: &[u8],
        want: Ty,
        report: &mut Report,
    ) -> Result<Ty, Error> {
        let head = nodes.get(system, node.first)?;
        let mut at = head.next;
        if is_cast(op) {
            at = if at == NO_NODE {
                NO_NODE
            } else {
                nodes.get(system, at)?.next
            };
        }
        let shift =
            op.len() > 3 && (&op[..3] == b"shl" || &op[..3] == b"shr" || &op[..3] == b"sar");
        while at != NO_NODE {
            let t = self.check.type_of(system, nodes, at, report)?;
            if t != LITERAL && t != DECIMAL && t != UNKNOWN {
                return Ok(t);
            }
            if shift {
                break;
            }
            at = nodes.get(system, at)?.next;
        }
        let _ = want;
        Ok(UNKNOWN)
    }

    pub(super) fn operation(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        op: &[u8],
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let mut result = self.type_of(system, nodes, index, want, report)?;
        let mut operand = self.operand_type(system, nodes, &node, op, want, report)?;
        if is_cast(op) {
            let head = nodes.get(system, node.first)?;
            result = self.parse_type(system, nodes, head.next)?;
            if operand == UNKNOWN {
                operand = result;
            }
        }
        if operand == UNKNOWN {
            let compare =
                result == BOOL && !(op == b"and" || op == b"or" || op == b"xor" || op == b"not");
            if compare {
                operand = ISIZE;
            } else if want != UNKNOWN && want != UNIT && want != NEVER {
                operand = want;
            } else {
                let mut m = crate::shape::message::Message::new();
                m.put(b"the operands' type cannot be known: write (the TYPE n) for one of them");
                report.error(system, nodes, b"E004", index, m.get());
                return Ok(Value::Unit);
            }
        }
        if op == b"cast" && operand != UNKNOWN && result != UNKNOWN {
            let oi = self.info(system, operand)?;
            let ri = self.info(system, result)?;
            if (oi.shape == Shape::Lease || oi.shape == Shape::Ptr) && ri.shape == Shape::Slice {
                let ei = self.info(system, oi.element)?;
                if ei.shape == Shape::Array {
                    let head = nodes.get(system, node.first)?;
                    let e = nodes.get(system, head.next)?.next;
                    return match self.expression(system, nodes, out, e, operand, report)? {
                        Value::Reg(ptr) => {
                            let len = self.li(system, out, ei.count as i128)?;
                            let x = self.xlen;
                            let t = self.temporary(system, out, 2 * x, x)?;
                            self.raw_store(system, out, x, ptr, t, 0)?;
                            self.raw_store(system, out, x, len, t, x)?;
                            Ok(Value::Addr(t))
                        }
                        Value::Never => Ok(Value::Never),
                        _ => Ok(Value::Unit),
                    };
                }
            }
        }
        if (op == b"eq" || op == b"ne") && operand != UNKNOWN {
            let shape = self.info(system, operand)?.shape;
            if shape == Shape::Option
                || shape == Shape::Record
                || shape == Shape::Tuple
                || shape == Shape::Array
                || shape == Shape::Variant
                || shape == Shape::Slice
            {
                return self.aggregate_eq(system, nodes, out, index, op == b"ne", operand, report);
            }
        }
        if (op == b"lt" || op == b"le" || op == b"gt" || op == b"ge") && operand != UNKNOWN {
            let shape = self.info(system, operand)?.shape;
            if shape == Shape::Ptr || shape == Shape::Lease {
                return self.pointer_order(system, nodes, out, index, op, operand, report);
            }
        }
        if self.check.scalable_slice(system, operand)? {
            return self.scalable(system, nodes, out, index, op, operand, report);
        }
        if operand != UNKNOWN && self.info(system, operand)?.shape == Shape::Vector {
            return self.vector(system, nodes, out, index, op, operand, report);
        }
        if self.quad(system, operand)? || self.quad(system, result)? {
            let before = report.errors;
            let v = self.quad_operation(system, nodes, out, index, op, operand, result, report)?;
            if v == Value::Unit && report.errors == before {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"this operation on a value four registers wide",
                )?;
            }
            return Ok(v);
        }
        let cap_operand = self.capability_class(system, operand)?;
        let cap_result = result != UNIT
            && result != NEVER
            && result != UNKNOWN
            && self.capability_class(system, result)?;
        let soft = self.check.realisation.soft();
        if cap_operand && cap_result && is_cast(op) {
            let head = nodes.get(system, node.first)?;
            let e = nodes.get(system, head.next)?.next;
            return self.expression(system, nodes, out, e, operand, report);
        }
        let by_address = cap_operand || cap_result;
        if cap_operand {
            operand = crate::types::types::PTRADDR;
        }
        if cap_result {
            result = crate::types::types::PTRADDR;
        }
        if (op == b"div.trap" || op == b"div.wrap" || op == b"div.sat")
            && operand != UNKNOWN
            && !by_address
        {
            let info = self.info(system, operand)?;
            if info.shape == Shape::Signed || info.shape == Shape::Unsigned {
                let first = nodes.get(system, node.first)?.next;
                let second = if first != NO_NODE {
                    nodes.get(system, first)?.next
                } else {
                    NO_NODE
                };
                if second != NO_NODE && self.is_literal_one(system, nodes, second)? {
                    return self.expression(system, nodes, out, first, operand, report);
                }
            }
        }
        let mut amount = NO_NODE;
        let mut effective_op = op;
        if op.len() > 3 && (&op[..3] == b"shl" || &op[..3] == b"shr" || &op[..3] == b"sar") {
            let first = nodes.get(system, node.first)?.next;
            if first != NO_NODE {
                amount = nodes.get(system, first)?.next;
            }
            if (op == b"shr.trap" || op == b"shr.mask" || op == b"sar.trap" || op == b"sar.mask")
                && operand != UNKNOWN
                && !by_address
                && first != NO_NODE
                && amount != NO_NODE
            {
                let info = self.info(system, operand)?;
                if (info.shape == Shape::Unsigned || info.shape == Shape::Signed)
                    && info.bits == (self.xlen * 8) as u32
                    && let Some((_, nonneg, raw)) =
                        self.const_operand_val(system, nodes, amount)?
                    && nonneg
                    && raw >= 0
                    && raw < info.bits as i128
                {
                    let lhs = self.expression(system, nodes, out, first, operand, report)?;
                    if let Value::Reg(xr) = lhs {
                        let dst = self.vreg();
                        let mut dk = Key::new();
                        rd(dst, &mut dk);
                        let mut xk = Key::new();
                        rd(xr, &mut xk);
                        let mut ik = Key::new();
                        ik.number(raw as u128, false);
                        let mnem: &[u8] = if &op[..3] == b"shr" { b"srli" } else { b"srai" };
                        self.line(system, out, &[mnem, dk.get(), xk.get(), ik.get()])?;
                        return Ok(Value::Reg(dst));
                    }
                    return Ok(lhs);
                }
            }
            if op == b"shl.trap"
                && operand != UNKNOWN
                && !by_address
                && first != NO_NODE
                && amount != NO_NODE
            {
                let info = self.info(system, operand)?;
                if info.shape == Shape::Unsigned && info.bits == (self.xlen * 8) as u32 {
                    if self.is_literal_one(system, nodes, first)?
                        && self.is_masked_shift_amount(system, nodes, amount, info.bits)?
                    {
                        effective_op = b"shl.wrap";
                    } else if self.is_one_masked_shift_lhs(system, nodes, first, amount)? {
                        let amt = self.expression(system, nodes, out, amount, operand, report)?;
                        if let Value::Reg(sr) = amt {
                            let lim = self.li(system, out, info.bits as i128)?;
                            let mut sk = Key::new();
                            rd(sr, &mut sk);
                            let mut lk = Key::new();
                            rd(lim, &mut lk);
                            let mut tl = Key::new();
                            self.trap_label(crate::emit::trap::Trap::T05, &mut tl);
                            self.traps |= 1 << (crate::emit::trap::Trap::T05.number() - 1);
                            self.line(system, out, &[b"bgeu", sk.get(), lk.get(), tl.get()])?;
                            let one = self.li(system, out, 1)?;
                            let dst = self.register_op(system, out, b"sll", one, sr)?;
                            return Ok(Value::Reg(dst));
                        }
                        return Ok(amt);
                    }
                }
            }
        }
        let mut r = self.rules.first(system, effective_op)?;
        while r != u32::MAX {
            let rule = self.rules.rule(system, r)?;
            let mut e = Expansion {
                rule,
                bindings: [Binding::new(); BINDINGS],
                count: 0,
                dest: 0,
                dest_hi: 0,
                temps: [0; NUMBERED],
                temps_hi: [0; NUMBERED],
                labels: [0; NUMBERED],
                operand,
                result,
                amount,
                amount_trap: effective_op.len() > 5
                    && &effective_op[effective_op.len() - 5..] == b".trap",
                addresses: by_address,
                authority: 0,
                soft: soft && cap_operand,
            };
            if self.applies(system, nodes, &mut e, index)? {
                let before = report.errors;
                let mut v = self.expand(system, nodes, out, &mut e, report)?;
                if cap_result && let Value::Reg(a) = v {
                    v = if soft {
                        let d = if e.soft && e.authority != 0 {
                            e.authority
                        } else {
                            self.li(system, out, 0)?
                        };
                        Value::Pair(a, d)
                    } else {
                        self.with_address(system, out, e.authority, a)?
                    };
                }
                if v == Value::Unit && report.errors == before && result != UNIT {
                    self.unsupported(system, nodes, report, index, b"an operand kept in memory")?;
                }
                return Ok(v);
            }
            r = rule.next;
        }
        let mut m = Key::new();
        m.put(b"no selection rule for `").put(op).put(b"` on ");
        let mut tt = [0u8; 512];
        let tl = self.check.types.text(system, operand, &mut tt)?;
        m.put(&tt[..tl]).put(b" for this target");
        let mut msg = [0u8; 512];
        let n = m.get().len();
        msg[..n].copy_from_slice(m.get());
        self.unsupported(system, nodes, report, index, &msg[..n])?;
        Ok(Value::Unit)
    }

    pub(super) fn power_bits(power: u32, negative: bool, bits: u32) -> u128 {
        let (fraction, bias, width, top) = if bits == 128 {
            (112u32, 16383u128, 128u32, 32767u128)
        } else if bits == 64 {
            (52u32, 1023u128, 64u32, 2047u128)
        } else {
            (23u32, 127u128, 32u32, 255u128)
        };
        let sign = if negative { 1u128 << (width - 1) } else { 0 };
        let exponent = power as u128 + bias;
        sign | (if exponent > top { top } else { exponent } << fraction)
    }

    pub(super) fn range(&mut self, system: &mut System, ty: Ty) -> Result<(i128, i128), Error> {
        let info = self.info(system, ty)?;
        let bits = if info.bits == 0 { 64 } else { info.bits };
        if bits >= 128 {
            if info.shape == Shape::Signed {
                return Ok((i128::MIN, i128::MAX));
            }
            return Ok((0, -1));
        }
        if info.shape == Shape::Signed {
            Ok((-(1i128 << (bits - 1)), (1i128 << (bits - 1)) - 1))
        } else {
            Ok((0, (1i128 << bits) - 1))
        }
    }

    pub(super) fn registers(
        &mut self,
        system: &mut System,
        e: &mut Expansion,
        word: &[u8],
    ) -> Result<(u32, u32, bool), Error> {
        if word == b"?d" {
            if e.result != UNKNOWN && e.result != UNIT && self.class(system, e.result)? == b"pair" {
                let (l, h) = self.dest_pair(e);
                return Ok((l, h, true));
            }
            let d = self.dest_of(system, e)?;
            return Ok((d, 0, false));
        }
        if word.len() == 3 && word[1] == b't' && word[2] >= b'1' && word[2] <= b'9' {
            let k = (word[2] - b'0') as usize;
            if e.temps[k] == 0 {
                e.temps[k] = self.vreg();
            }
            if self.class(system, e.operand)? == b"pair" {
                if e.temps_hi[k] == 0 {
                    e.temps_hi[k] = self.vreg();
                }
                return Ok((e.temps[k], e.temps_hi[k], true));
            }
            return Ok((e.temps[k], 0, false));
        }
        let mut i = 0;
        while i < e.count {
            if e.bindings[i].name.get() == word {
                let b = e.bindings[i];
                return Ok((b.reg, b.reg_hi, b.reg_hi != 0));
            }
            i += 1;
        }
        Ok((0, 0, false))
    }

    pub(super) fn step(
        &mut self,
        system: &mut System,
        out: &mut Output,
        e: &mut Expansion,
        at: u64,
    ) -> Result<bool, Error> {
        let r = self.rules.record(system, at)?;
        let head = self.rules.record(system, at + 1)?;
        let mut t = [0u8; NAME_BYTES];
        let hn = self.rules.text(system, &head, &mut t)?;
        let h = &t[..hn];
        match h {
            b"lit" | b"lit-r" => {
                let target = self.rules.record(system, at + 2)?;
                let mut w = [0u8; NAME_BYTES];
                let wn = self.rules.text(system, &target, &mut w)?;
                let (lo, hi, pair) = self.registers(system, e, &w[..wn])?;
                let source = self.rules.record(system, at + 2 + target.size as u64)?;
                let value = if source.kind == INTEGER {
                    if source.negative {
                        (source.value as i128).wrapping_neg()
                    } else {
                        source.value as i128
                    }
                } else {
                    let mut v = [0u8; NAME_BYTES];
                    let vn = self.rules.text(system, &source, &mut v)?;
                    match self.number_value(system, e, &v[..vn])? {
                        Some(x) => x,
                        None => return Err(Error::BadToken),
                    }
                };
                if pair {
                    let (l, h) = self.halves(value);
                    self.li_into(system, out, lo, l)?;
                    self.li_into(system, out, hi, h)?;
                } else {
                    self.li_into(system, out, lo, value)?;
                }
                return Ok(&w[..wn] == b"?d");
            }
            b"fload" | b"fstore" => {
                let first = self.rules.record(system, at + 2)?;
                let second = self.rules.record(system, at + 2 + first.size as u64)?;
                let (word_record, freg_record) = if h == b"fload" {
                    (second, first)
                } else {
                    (first, second)
                };
                let mut w = [0u8; NAME_BYTES];
                let wn = self.rules.text(system, &word_record, &mut w)?;
                let mut f = [0u8; NAME_BYTES];
                let fl = self
                    .rules
                    .text(system, &freg_record, &mut f)?
                    .min(NAME_BYTES);
                let ty = if &w[..wn] == b"?d" && e.result != UNKNOWN && e.result != UNIT {
                    e.result
                } else {
                    e.operand
                };
                let size = self.info(system, ty)?.size;
                let (lo, hi, pair) = self.registers(system, e, &w[..wn])?;
                let mut lk = Key::new();
                rd(lo, &mut lk);
                if pair {
                    let t = self.temporary(system, out, 8, 8)?;
                    let mut m0 = Key::new();
                    Lower::mem_text(t, 0, &mut m0);
                    let mut m4 = Key::new();
                    Lower::mem_text(t, 4, &mut m4);
                    let mut hk = Key::new();
                    rd(hi, &mut hk);
                    if h == b"fload" {
                        self.line(system, out, &[b"sw", lk.get(), m0.get()])?;
                        self.line(system, out, &[b"sw", hk.get(), m4.get()])?;
                        self.line(system, out, &[b"fld", &f[..fl], m0.get()])?;
                    } else {
                        self.line(system, out, &[b"fsd", &f[..fl], m0.get()])?;
                        self.line(system, out, &[b"lw", lk.get(), m0.get()])?;
                        self.line(system, out, &[b"lw", hk.get(), m4.get()])?;
                    }
                } else if h == b"fload" {
                    let op: &[u8] = if size == 8 { b"fmv.d.x" } else { b"fmv.w.x" };
                    self.line(system, out, &[op, &f[..fl], lk.get()])?;
                } else {
                    let op: &[u8] = if size == 8 { b"fmv.x.d" } else { b"fmv.x.w" };
                    self.line(system, out, &[op, lk.get(), &f[..fl]])?;
                }
                return Ok(&w[..wn] == b"?d");
            }
            b"normalize" | b"rnormalize" | b"value-source" => {
                let mut d = Key::new();
                let named = self.operand(system, e, at + 2, &mut d)?;
                let src_record = self.rules.record(system, at + 2)?;
                let mut s = Key::new();
                self.operand(system, e, at + 2 + src_record.size as u64, &mut s)?;
                let ty = if h == b"rnormalize" {
                    e.result
                } else {
                    e.operand
                };
                let mut word = [0u8; 16];
                word[..hn].copy_from_slice(h);
                self.extend(system, out, &word[..hn], ty, &d, &s)?;
                return Ok(named);
            }
            _ => {}
        }
        let mut named = false;
        self.emitter.open(system, out)?;
        let mut child = at + 1;
        let mut k = 0;
        while k < r.children {
            let cr = self.rules.record(system, child)?;
            let mut text = Key::new();
            named = self.operand(system, e, child, &mut text)? || named;
            self.emitter.wrap(system, out, text.get())?;
            child += cr.size as u64;
            k += 1;
        }
        self.emitter.close(system, out)?;
        Ok(named)
    }

    pub(super) fn steps(
        &mut self,
        system: &mut System,
        out: &mut Output,
        e: &mut Expansion,
    ) -> Result<Value, Error> {
        let mut at = e.rule.steps;
        let mut s = 0;
        let mut wrote_dest = false;
        while s < e.rule.step_count {
            let r = self.rules.record(system, at)?;
            wrote_dest = self.step(system, out, e, at)? || wrote_dest;
            at += r.size as u64;
            s += 1;
        }
        if e.result != UNKNOWN && e.result != UNIT && self.class(system, e.result)? == b"pair" {
            let (l, h) = self.dest_pair(e);
            return Ok(Value::Pair(l, h));
        }
        if wrote_dest || e.dest != 0 {
            return Ok(Value::Reg(e.dest));
        }
        Ok(Value::Unit)
    }

    pub(super) fn tokens_hold(
        &mut self,
        system: &mut System,
        tokens: &Tokens,
        all: bool,
        ty: Ty,
        source: Ty,
    ) -> Result<bool, Error> {
        if tokens.count == 0 {
            return Ok(true);
        }
        let mut i = 0;
        while i < tokens.count {
            let has = self.type_has(system, ty, source, tokens.words[i].get())?;
            if all && !has {
                return Ok(false);
            }
            if !all && has {
                return Ok(true);
            }
            i += 1;
        }
        Ok(all)
    }

    pub(super) fn type_has(
        &mut self,
        system: &mut System,
        ty: Ty,
        source: Ty,
        token: &[u8],
    ) -> Result<bool, Error> {
        if ty == UNKNOWN || ty == UNIT || ty == NEVER {
            return Ok(false);
        }
        let mut name = [0u8; 512];
        let nl = self.check.types.text(system, ty, &mut name)?;
        if &name[..nl] == token {
            return Ok(true);
        }
        let mut info = self.info(system, ty)?;
        if info.shape == Shape::Enum {
            info = self.info(system, info.element)?;
        }
        let bits = if info.shape == Shape::Bool {
            8
        } else {
            info.bits as u64
        };
        let xbits = self.xlen * 8;
        Ok(match token {
            b"bool" => info.shape == Shape::Bool,
            b"signed" => info.shape == Shape::Signed,
            b"unsigned" => {
                info.shape == Shape::Unsigned
                    || info.shape == Shape::Char
                    || info.shape == Shape::Bool
            }
            b"narrow" => info.integral() && bits < 32 || info.shape == Shape::Bool,
            b"word" => (info.integral() || info.shape == Shape::Float) && bits == 32 && xbits == 64,
            b"xlen" => {
                (info.integral() || info.shape == Shape::Float) && bits == xbits && !info.caps
            }
            b"wide" => bits > xbits || info.caps,
            b"capability" => {
                info.caps
                    && Lower::one_capability(&info, self.check.types.cap)
                    && self.check.realisation.hardware()
            }
            b"float" => info.shape == Shape::Float,
            b"any-width" => true,
            b"gt-bound" => {
                let source = self.info(system, source)?;
                info.shape == Shape::Unsigned || (bits as u32) < Lower::mantissa(source.bits as u64)
            }
            b"wider" => {
                let mut s = self.info(system, source)?;
                if s.shape == Shape::Enum {
                    s = self.info(system, s.element)?;
                }
                let source_bits = if s.shape == Shape::Bool {
                    8
                } else {
                    s.bits as u64
                };
                bits > source_bits
            }
            b"b8" => bits == 8,
            b"b16" => bits == 16,
            b"b32" => bits == 32,
            b"b64" => bits == 64,
            b"b128" => bits == 128,
            b"needs-lo" | b"needs-hi" => {
                let (rmin, rmax) = self.range(system, ty)?;
                let (smin, smax) = self.range(system, source)?;
                if token == b"needs-lo" {
                    smin < rmin
                } else {
                    smax > rmax
                }
            }
            _ => false,
        })
    }

    fn value_in_memory(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        e: u32,
        ty: Ty,
        report: &mut Report,
    ) -> Result<Option<Place>, Error> {
        if let Some(p) = self.place_raw(system, nodes, out, e, report)? {
            return Ok(Some(p));
        }
        let val = self.expression(system, nodes, out, e, ty, report)?;
        match val {
            Value::Addr(a) => Ok(Some(Place::new(a, 0, ty))),
            Value::Never => Ok(None),
            _ => {
                let info = self.info(system, ty)?;
                let size = if info.size == 0 { 1 } else { info.size };
                let align = if info.align == 0 { 1 } else { info.align };
                let slot = self.temporary(system, out, size, align)?;
                let p = Place::new(slot, 0, ty);
                self.store_place(system, out, p, val)?;
                Ok(Some(p))
            }
        }
    }
}
