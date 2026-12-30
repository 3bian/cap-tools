// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::Ty;
use crate::types::key::Key;
use crate::types::types::USIZE;

use super::emit::{Binding, CAP_BASE, Lower, NO_DESCRIPTOR, Place, VEC_BASE, Value, rd};
use super::rules::{INTEGER, LIST, Record};
use super::trap::Trap;

const OPERANDS: [&[u8]; 3] = [b"?a", b"?b", b"?c"];

struct Frame {
    dest: u32,
    dest_desc: u32,
    operands: [u32; 3],
    operand_descs: [u32; 3],
    count: usize,
    index: u32,
    n: u32,
    element: Ty,
    size: u64,
}

impl Lower {
    fn body_step(
        &mut self,
        system: &mut System,
        out: &mut Output,
        at: u64,
        f: &mut Frame,
    ) -> Result<(), Error> {
        let r = self.rules.record(system, at)?;
        if self.is_head(system, &r, at, b"store")? {
            let target = self.child(system, at, 1)?;
            let tr = self.rules.record(system, target)?;
            let (base, desc) = self.vector_of(system, &tr, f)?;
            let value_at = self.child(system, at, 3)?;
            let v = self.body_value(system, out, value_at, f)?;
            let a = self.element_address(system, out, base, f)?;
            let p = if desc != 0 {
                Place::with_descriptor(a, 0, f.element, desc)
            } else {
                Place::new(a, 0, f.element)
            };
            return self.store_place(system, out, p, v);
        }
        if self.is_head(system, &r, at, b"when")? {
            let c = self.child(system, at, 1)?;
            let v = match self.body_value(system, out, c, f)? {
                Value::Reg(r) => r,
                _ => return Err(Error::BadToken),
            };
            let skip = self.label();
            let mut sk = Key::new();
            self.label_text(skip, &mut sk);
            self.line(system, out, &[b"beq", reg(v).get(), b"zero", sk.get()])?;
            let s = self.child(system, at, 2)?;
            self.body_step(system, out, s, f)?;
            return self.put_label(system, out, skip);
        }
        Err(Error::BadToken)
    }

    fn body_value(
        &mut self,
        system: &mut System,
        out: &mut Output,
        at: u64,
        f: &mut Frame,
    ) -> Result<Value, Error> {
        let r = self.rules.record(system, at)?;
        if r.kind == INTEGER {
            let v = if r.negative {
                (r.value as i128).wrapping_neg()
            } else {
                r.value as i128
            };
            return Ok(Value::Reg(self.li(system, out, v)?));
        }
        if r.kind != LIST || r.children == 0 {
            return Err(Error::BadToken);
        }
        if self.is_head(system, &r, at, b"load")? {
            let source = self.child(system, at, 1)?;
            let sr = self.rules.record(system, source)?;
            let (base, desc) = self.vector_of(system, &sr, f)?;
            let a = self.element_address(system, out, base, f)?;
            let p = if desc != 0 {
                Place::with_descriptor(a, 0, f.element, desc)
            } else {
                Place::new(a, 0, f.element)
            };
            return self.load_place(system, out, p);
        }
        if self.is_head(system, &r, at, b"select")? && r.children == 4 {
            let cond_at = self.child(system, at, 1)?;
            let then_at = self.child(system, at, 2)?;
            let else_at = self.child(system, at, 3)?;
            let cond = match self.body_value(system, out, cond_at, f)? {
                Value::Reg(r) => r,
                _ => return Err(Error::BadToken),
            };
            let tv = self.body_value(system, out, then_at, f)?;
            let ev = self.body_value(system, out, else_at, f)?;
            let else_lbl = self.label();
            let end_lbl = self.label();
            let mut ek = Key::new();
            self.label_text(else_lbl, &mut ek);
            match (tv, ev) {
                (Value::Reg(a), Value::Reg(b)) => {
                    let d = self.vreg();
                    self.line(system, out, &[b"beq", reg(cond).get(), b"zero", ek.get()])?;
                    self.line(system, out, &[b"addi", reg(d).get(), reg(a).get(), b"0"])?;
                    self.jump(system, out, end_lbl)?;
                    self.put_label(system, out, else_lbl)?;
                    self.line(system, out, &[b"addi", reg(d).get(), reg(b).get(), b"0"])?;
                    self.put_label(system, out, end_lbl)?;
                    return Ok(Value::Reg(d));
                }
                (Value::Pair(al, ah), Value::Pair(bl, bh)) => {
                    let dl = self.vreg();
                    let dh = self.vreg();
                    self.line(system, out, &[b"beq", reg(cond).get(), b"zero", ek.get()])?;
                    self.line(system, out, &[b"addi", reg(dl).get(), reg(al).get(), b"0"])?;
                    self.line(system, out, &[b"addi", reg(dh).get(), reg(ah).get(), b"0"])?;
                    self.jump(system, out, end_lbl)?;
                    self.put_label(system, out, else_lbl)?;
                    self.line(system, out, &[b"addi", reg(dl).get(), reg(bl).get(), b"0"])?;
                    self.line(system, out, &[b"addi", reg(dh).get(), reg(bh).get(), b"0"])?;
                    self.put_label(system, out, end_lbl)?;
                    return Ok(Value::Pair(dl, dh));
                }
                _ => return Err(Error::BadToken),
            }
        }
        let h = self.rules.record(system, at + 1)?;
        let mut op = [0u8; NAME_BYTES];
        let ol = self.rules.text(system, &h, &mut op)?;
        let mut bindings = [Binding::new(); 3];
        let mut k = 1;
        while k < r.children && k <= 3 {
            let c = self.child(system, at, k)?;
            match self.body_value(system, out, c, f)? {
                Value::Reg(v) => bindings[k as usize - 1].reg = v,
                Value::Pair(lo, hi) => {
                    bindings[k as usize - 1].reg = lo;
                    bindings[k as usize - 1].reg_hi = hi;
                }
                _ => return Err(Error::BadToken),
            }
            k += 1;
        }
        let used = (r.children - 1).min(3) as usize;
        self.internal(system, out, &op[..ol], f.element, &bindings[..used])
    }

    fn child(&mut self, system: &mut System, at: u64, k: u32) -> Result<u64, Error> {
        let mut c = at + 1;
        let mut i = 0;
        while i < k {
            c += self.rules.record(system, c)?.size as u64;
            i += 1;
        }
        Ok(c)
    }

    fn element_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        f: &Frame,
    ) -> Result<u32, Error> {
        let scaled = if f.size == 1 {
            f.index
        } else if f.size.is_power_of_two() {
            self.emit_imm(
                system,
                out,
                b"slli",
                f.index,
                f.size.trailing_zeros() as i128,
            )?
        } else {
            let s = self.li(system, out, f.size as i128)?;
            match self.internal_registers(
                system,
                out,
                b"mul.wrap",
                crate::types::types::USIZE,
                &[f.index, s],
            )? {
                Value::Reg(r) => r,
                _ => return Err(Error::BadToken),
            }
        };
        if base >= CAP_BASE {
            return self.cap_step(system, out, base, scaled);
        }
        self.register_op(system, out, b"add", base, scaled)
    }

    fn is_head(
        &mut self,
        system: &mut System,
        r: &Record,
        at: u64,
        word: &[u8],
    ) -> Result<bool, Error> {
        if r.kind != LIST || r.children == 0 {
            return Ok(false);
        }
        let h = self.rules.record(system, at + 1)?;
        let mut t = [0u8; NAME_BYTES];
        let n = self.rules.text(system, &h, &mut t)?;
        Ok(&t[..n] == word)
    }

    pub(crate) fn scalable(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        op: &[u8],
        ty: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let slice = self.info(system, ty)?;
        let element = self.info(system, slice.element)?.element;
        let family = match family_of(op) {
            Some(n) => &op[..n],
            None => {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"a vector operation other than .wrap",
                )?;
                return Ok(Value::Unit);
            }
        };
        let mut et = [0u8; 512];
        let el = self.check.types.text(system, element, &mut et)?;
        let mut key = Key::new();
        key.put(family)
            .put(b"/")
            .put(&et[..el])
            .put(b"/scalable/unmasked");
        let r = self.rules.first(system, key.get())?;
        if r == u32::MAX {
            let mut m = Key::new();
            m.put(b"no vector row for `")
                .put(family)
                .put(b"` on ")
                .put(&et[..el]);
            self.unsupported(system, nodes, report, index, m.get())?;
            return Ok(Value::Unit);
        }
        let rule = self.rules.rule(system, r)?;
        let elem_class = self.class(system, element)?;
        if elem_class != b"int" && elem_class != b"pair" {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"a vector of elements wider than two registers",
            )?;
            return Ok(Value::Unit);
        }
        let esize = self.info(system, element)?.size;
        let pointer_type = self.check.types.capability_to(system, element)?;
        let half = slice.size / 2;
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let mut result = Value::Unit;
        let mut pointers = [0u32; 4];
        let mut descriptors = [NO_DESCRIPTOR; 4];
        let mut lengths = [0u32; 4];
        let mut count = 0;
        let mut at = head.next;
        while at != NO_NODE && count < 4 {
            let v = self.expression(system, nodes, out, at, ty, report)?;
            let base = match v {
                Value::Never => return Ok(Value::Never),
                Value::Unit => return Ok(Value::Unit),
                Value::Addr(a) => a,
                other => {
                    let t = self.temporary(system, out, slice.size, slice.align)?;
                    self.store_place(system, out, Place::new(t, 0, ty), other)?;
                    t
                }
            };
            if count == 0 {
                result = v;
            }
            match self.load_place(system, out, Place::new(base, 0, pointer_type))? {
                Value::Reg(p) => pointers[count] = p,
                Value::Pair(a, d) => {
                    pointers[count] = a;
                    descriptors[count] = d;
                }
                _ => return Err(Error::BadToken),
            }
            let l = self.add_offset(system, out, base, half)?;
            lengths[count] = match self.load_place(system, out, Place::new(l, 0, USIZE))? {
                Value::Reg(r) => r,
                _ => return Err(Error::BadToken),
            };
            count += 1;
            at = nodes.get(system, at)?.next;
        }
        if count < 2 {
            return Ok(Value::Unit);
        }
        let n = lengths[0];
        let mut k = 1;
        while k < count {
            self.trap_branch(system, out, b"bne", lengths[k], n, Trap::T01)?;
            k += 1;
        }
        if descriptors[0] != NO_DESCRIPTOR {
            let skip = self.label();
            let mut sk = Key::new();
            self.label_text(skip, &mut sk);
            self.line(system, out, &[b"beq", reg(n).get(), b"zero", sk.get()])?;
            let shift = esize.trailing_zeros() as i128;
            let bytes = if shift == 0 {
                n
            } else {
                let b = self.emit_imm(system, out, b"slli", n, shift)?;
                let back = self.emit_imm(system, out, b"srli", b, shift)?;
                self.trap_branch(system, out, b"bne", back, n, Trap::T05)?;
                b
            };
            let mut k = 0;
            while k < count {
                let name: &[u8] = if k == 0 { b"store" } else { b"load" };
                let perms = self
                    .check
                    .capabilities
                    .field(self.check.realisation, &[name])
                    .unwrap_or(0);
                self.soft_check_length(system, out, pointers[k], descriptors[k], bytes, perms)?;
                k += 1;
            }
            self.put_label(system, out, skip)?;
        }
        let mut f = Frame {
            dest: pointers[0],
            dest_desc: 0,
            operands: [pointers[1], pointers[2], pointers[3]],
            operand_descs: [0; 3],
            count: count - 1,
            index: 0,
            n,
            element,
            size: esize,
        };
        let first = self.rules.record(system, rule.steps)?;
        if self.is_head(system, &first, rule.steps, b"scalar-loop")? {
            self.scalar_loop(system, out, rule.steps, &mut f)?;
        } else {
            if self.check.realisation.hardware() {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"vector instructions on a CHERI target",
                )?;
                return Ok(Value::Unit);
            }
            self.strip_mined(system, out, &rule, &mut f)?;
        }
        Ok(result)
    }

    fn scalar_loop(
        &mut self,
        system: &mut System,
        out: &mut Output,
        at: u64,
        f: &mut Frame,
    ) -> Result<(), Error> {
        let i = self.li(system, out, 0)?;
        f.index = i;
        let top = self.label();
        let end = self.label();
        self.put_label(system, out, top)?;
        let mut ek = Key::new();
        self.label_text(end, &mut ek);
        self.line(
            system,
            out,
            &[b"bgeu", reg(i).get(), reg(f.n).get(), ek.get()],
        )?;
        let body = self.child(system, at, 3)?;
        self.body_step(system, out, body, f)?;
        self.line(system, out, &[b"addi", reg(i).get(), reg(i).get(), b"1"])?;
        self.jump(system, out, top)?;
        self.put_label(system, out, end)
    }

    fn strip_mined(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rule: &super::rules::Rule,
        f: &mut Frame,
    ) -> Result<(), Error> {
        let mut sew = f.size * 8;
        let mut lmul = [0u8; 8];
        lmul[..2].copy_from_slice(b"m1");
        let mut lmul_length = 2;
        if rule.pattern != 0 {
            let vt = self.rules.record(system, rule.pattern)?;
            let mut k = 1;
            while k < vt.children {
                let c = self.child(system, rule.pattern, k)?;
                let cr = self.rules.record(system, c)?;
                if cr.kind == LIST && cr.children == 2 {
                    let key = self.rules.record(system, c + 1)?;
                    let value = self.rules.record(system, c + 2)?;
                    let mut kt = [0u8; NAME_BYTES];
                    let kn = self.rules.text(system, &key, &mut kt)?;
                    if &kt[..kn] == b":sew" {
                        sew = value.value;
                    } else if &kt[..kn] == b":lmul" {
                        let mut vt = [0u8; NAME_BYTES];
                        let vn = self.rules.text(system, &value, &mut vt)?.min(8);
                        lmul[..vn].copy_from_slice(&vt[..vn]);
                        lmul_length = vn;
                    }
                }
                k += 1;
            }
        }
        let mut moving = [0u32; 3];
        let mut k = 0;
        while k < f.count {
            moving[k] = self.pointer_copy(system, out, f.operands[k])?;
            k += 1;
        }
        let d = self.pointer_copy(system, out, f.dest)?;
        let left = self.emit_imm(system, out, b"addi", f.n, 0)?;
        let top = self.label();
        let end = self.label();
        self.put_label(system, out, top)?;
        let mut ek = Key::new();
        self.label_text(end, &mut ek);
        self.line(system, out, &[b"beq", reg(left).get(), b"zero", ek.get()])?;
        let vl = self.vreg();
        let mut e = Key::new();
        e.put(b"e").number(sew as u128, false);
        self.line(
            system,
            out,
            &[
                b"vsetvli",
                reg(vl).get(),
                reg(left).get(),
                e.get(),
                &lmul[..lmul_length],
                b"ta",
                b"ma",
            ],
        )?;
        let mut load = Key::new();
        load.put(b"vle").number(sew as u128, false).put(b".v");
        let mut store = Key::new();
        store.put(b"vse").number(sew as u128, false).put(b".v");
        let mut vregs = [0u32; 3];
        let mut k = 0;
        while k < f.count {
            vregs[k] = self.vector_vreg();
            self.line(
                system,
                out,
                &[load.get(), reg(vregs[k]).get(), mem(moving[k]).get()],
            )?;
            k += 1;
        }
        let vd = self.vector_vreg();
        let mut s = 0;
        let mut at = rule.steps;
        while s < rule.step_count {
            let r = self.rules.record(system, at)?;
            let mut words: [Key; 8] = [
                Key::new(),
                Key::new(),
                Key::new(),
                Key::new(),
                Key::new(),
                Key::new(),
                Key::new(),
                Key::new(),
            ];
            let mut w = 0;
            let mut c = 0;
            while c < r.children && w < 8 {
                let ca = self.child(system, at, c)?;
                let cr = self.rules.record(system, ca)?;
                let mut t = [0u8; NAME_BYTES];
                let n = self.rules.text(system, &cr, &mut t)?;
                let word = &t[..n];
                if word == b"?d" {
                    rd(vd, &mut words[w]);
                } else {
                    let mut found = false;
                    let mut k = 0;
                    while k < f.count {
                        if word == OPERANDS[k] {
                            rd(vregs[k], &mut words[w]);
                            found = true;
                        }
                        k += 1;
                    }
                    if !found {
                        words[w].put(word);
                    }
                }
                w += 1;
                c += 1;
            }
            let mut parts: [&[u8]; 8] = [b""; 8];
            let mut p = 0;
            while p < w {
                parts[p] = words[p].get();
                p += 1;
            }
            self.line(system, out, &parts[..w])?;
            at += r.size as u64;
            s += 1;
        }
        self.line(system, out, &[store.get(), reg(vd).get(), mem(d).get()])?;
        let bytes = if f.size == 1 {
            vl
        } else {
            self.emit_imm(system, out, b"slli", vl, f.size.trailing_zeros() as i128)?
        };
        let mut k = 0;
        while k < f.count {
            let add_op = self.pointer_add(moving[k]);
            self.line(
                system,
                out,
                &[
                    add_op,
                    reg(moving[k]).get(),
                    reg(moving[k]).get(),
                    reg(bytes).get(),
                ],
            )?;
            k += 1;
        }
        let add_d = self.pointer_add(d);
        self.line(
            system,
            out,
            &[
                add_d,
                reg(d).get(),
                reg(d).get(),
                reg(bytes).get(),
            ],
        )?;
        self.line(
            system,
            out,
            &[b"sub", reg(left).get(), reg(left).get(), reg(vl).get()],
        )?;
        self.jump(system, out, top)?;
        self.put_label(system, out, end)
    }

    pub(crate) fn vector(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        op: &[u8],
        ty: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let info = self.info(system, ty)?;
        if !info.sized {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"a value of a scalable vector type",
            )?;
            return Ok(Value::Unit);
        }
        let family = match family_of(op) {
            Some(n) => &op[..n],
            None => {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"a vector operation other than .wrap",
                )?;
                return Ok(Value::Unit);
            }
        };
        let mut et = [0u8; 512];
        let el = self.check.types.text(system, info.element, &mut et)?;
        let mut key = Key::new();
        key.put(family).put(b"/").put(&et[..el]).put(b"/");
        key.number(info.count as u128, false).put(b"/unmasked");
        let mut r = self.rules.first(system, key.get())?;
        if r == u32::MAX {
            let mut key = Key::new();
            key.put(family)
                .put(b"/")
                .put(&et[..el])
                .put(b"/scalable/unmasked");
            r = self.rules.first(system, key.get())?;
        }
        if r == u32::MAX {
            let mut m = Key::new();
            m.put(b"no vector row for `")
                .put(family)
                .put(b"` on ")
                .put(&et[..el]);
            self.unsupported(system, nodes, report, index, m.get())?;
            return Ok(Value::Unit);
        }
        let rule = self.rules.rule(system, r)?;
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let mut operands = [0u32; 3];
        let mut count = 0;
        let mut at = head.next;
        while at != NO_NODE && count < 3 {
            match self.expression(system, nodes, out, at, ty, report)? {
                Value::Addr(a) => operands[count] = a,
                Value::Never => return Ok(Value::Never),
                _ => return Ok(Value::Unit),
            }
            count += 1;
            at = nodes.get(system, at)?.next;
        }
        let esize = self.info(system, info.element)?.size;
        let elem_class = self.class(system, info.element)?;
        if elem_class != b"int" && elem_class != b"pair" {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"a vector of elements wider than two registers",
            )?;
            return Ok(Value::Unit);
        }
        let dest = self.temporary(system, out, info.size, info.align)?;
        let n = self.li(system, out, info.count as i128)?;
        let mut f = Frame {
            dest,
            dest_desc: NO_DESCRIPTOR,
            operands,
            operand_descs: [NO_DESCRIPTOR; 3],
            count,
            index: 0,
            n,
            element: info.element,
            size: esize,
        };
        let first = self.rules.record(system, rule.steps)?;
        if self.is_head(system, &first, rule.steps, b"scalar-loop")? {
            self.scalar_loop(system, out, rule.steps, &mut f)?;
        } else {
            if self.check.realisation.hardware() {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"vector instructions on a CHERI target",
                )?;
                return Ok(Value::Unit);
            }
            self.strip_mined(system, out, &rule, &mut f)?;
        }
        Ok(Value::Addr(dest))
    }

    fn vector_of(
        &mut self,
        system: &mut System,
        r: &Record,
        f: &Frame,
    ) -> Result<(u32, u32), Error> {
        let mut t = [0u8; NAME_BYTES];
        let n = self.rules.text(system, r, &mut t)?;
        if &t[..n] == b"?d" {
            return Ok((f.dest, f.dest_desc));
        }
        let mut k = 0;
        while k < f.count {
            if &t[..n] == OPERANDS[k] {
                return Ok((f.operands[k], f.operand_descs[k]));
            }
            k += 1;
        }
        Err(Error::BadToken)
    }

    fn vector_vreg(&mut self) -> u32 {
        self.vec_vregs += 1;
        VEC_BASE + self.vec_vregs
    }
}

fn family_of(op: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < op.len() {
        if op[i] == b'.' {
            return if &op[i..] == b".wrap" { Some(i) } else { None };
        }
        i += 1;
    }
    Some(op.len())
}

fn mem(n: u32) -> Key {
    let mut k = Key::new();
    k.put(b"(mem ");
    rd(n, &mut k);
    k.put(b" 0)");
    k
}

fn reg(n: u32) -> Key {
    let mut k = Key::new();
    rd(n, &mut k);
    k
}
