// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::Bracket;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::asm::asm::atomic::{ESCAPED, TEXT, escaped};
use crate::emit::realisation::Realisation;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::info::{ATOM, DECIMAL, INTEGER, Shape, Ty, UNKNOWN, VOLATILE};
use crate::types::key::Key;
use crate::types::types::{BOOL, LABEL, text};

use super::{Binding, CAP_BASE, Lower, NO_DESCRIPTOR, Place, Value, rd};

const AMOS: [AmoRow; 5] = [
    amo_row(b"add.wrap", b"amoadd.w", b"amoadd.d", false),
    amo_row(b"sub.wrap", b"amoadd.w", b"amoadd.d", true),
    amo_row(b"and", b"amoand.w", b"amoand.d", false),
    amo_row(b"or", b"amoor.w", b"amoor.d", false),
    amo_row(b"xor", b"amoxor.w", b"amoxor.d", false),
];

const ASM_DEPTH: u32 = 32;

const ASM_IMMEDIATE: u8 = 5;

const ASM_IN: u8 = 2;

const ASM_IN_OUT: u8 = 3;

const ASM_MEMORY: u8 = 4;

pub(crate) const ASM_OPERANDS: usize = 32;

const ASM_OUT: u8 = 1;

const ASM_SYMBOL: u8 = 6;

const ASM_TEXT: usize = TEXT;

const GOTOS: usize = 32;

const GOTO_NAME: usize = 128;

const ORDER_ACQUIRE: u8 = 1;

const ORDER_ACQ_REL: u8 = 3;

const ORDER_RELAXED: u8 = 0;

const ORDER_RELEASE: u8 = 2;

const ORDER_SEQ_CST: u8 = 4;

const SWAP_ARGS: usize = 8;

#[derive(Clone, Copy)]
struct Amo {
    name: &'static [u8],
    negate: bool,
}

struct AmoRow {
    function: &'static [u8],
    word: &'static [u8],
    double: &'static [u8],
    negate: bool,
}

struct Gotos {
    names: [[u8; GOTO_NAME]; GOTOS],
    name_lengths: [usize; GOTOS],
    symbols: [[u8; GOTO_NAME]; GOTOS],
    symbol_lengths: [usize; GOTOS],
    count: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Target {
    pub(super) place: Place,
    pub(super) ty: Ty,
    pub(super) size: u64,
}

impl Gotos {
    fn add(&mut self, name: &[u8], symbol: &[u8]) {
        let n = name.len().min(GOTO_NAME);
        let s = symbol.len().min(GOTO_NAME);
        self.names[self.count][..n].copy_from_slice(&name[..n]);
        self.name_lengths[self.count] = n;
        self.symbols[self.count][..s].copy_from_slice(&symbol[..s]);
        self.symbol_lengths[self.count] = s;
        self.count += 1;
    }

    fn new() -> Gotos {
        Gotos {
            names: [[0; GOTO_NAME]; GOTOS],
            name_lengths: [0; GOTOS],
            symbols: [[0; GOTO_NAME]; GOTOS],
            symbol_lengths: [0; GOTOS],
            count: 0,
        }
    }

    fn substitute(&self, text: &[u8], operand_count: usize, out: &mut [u8]) -> Option<usize> {
        let mut o = 0;
        let mut i = 0;
        while i < text.len() {
            let c = text[i];
            if c == b'%' && i + 1 < text.len() && text[i + 1] == b'%' {
                if o + 2 > out.len() {
                    return None;
                }
                out[o] = b'%';
                out[o + 1] = b'%';
                o += 2;
                i += 2;
                continue;
            }
            if c == b'%' && i + 1 < text.len() && text[i + 1] == b'l' {
                let mut j = i + 2;
                let mut which = GOTOS;
                if j < text.len() && text[j] == b'[' {
                    let start = j + 1;
                    while j < text.len() && text[j] != b']' {
                        j += 1;
                    }
                    if j == text.len() {
                        return None;
                    }
                    let name = &text[start..j];
                    j += 1;
                    let mut k = 0;
                    while k < self.count {
                        if &self.names[k][..self.name_lengths[k]] == name {
                            which = k;
                        }
                        k += 1;
                    }
                } else {
                    let mut n = 0usize;
                    let start = j;
                    while j < text.len() && text[j].is_ascii_digit() && j - start < 3 {
                        n = n * 10 + (text[j] - b'0') as usize;
                        j += 1;
                    }
                    if j == start || n < operand_count {
                        return None;
                    }
                    which = n - operand_count;
                }
                if which >= self.count {
                    return None;
                }
                let s = &self.symbols[which][..self.symbol_lengths[which]];
                if o + s.len() > out.len() {
                    return None;
                }
                out[o..o + s.len()].copy_from_slice(s);
                o += s.len();
                i = j;
                continue;
            }
            if o == out.len() {
                return None;
            }
            out[o] = c;
            o += 1;
            i += 1;
        }
        Some(o)
    }
}

impl Lower {
    pub(super) fn addressed(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Option<Place>, Error> {
        self.check.atom_place = index;
        let saved = self.place_addressed;
        self.place_addressed = true;
        let res = self.place(system, nodes, out, index, report);
        self.place_addressed = saved;
        res
    }

    pub(super) fn apply(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        f: u32,
        ty: Ty,
        old: Value,
        xs: &[Value],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let fnode = nodes.get(system, f)?;
        let mut name = [0u8; NAME_BYTES];
        let n = text(system, nodes, &fnode, &mut name)?;
        let fname = &name[..n];
        let mut args = [Value::Unit; SWAP_ARGS + 1];
        args[0] = old;
        let mut i = 0;
        while i < xs.len() {
            args[i + 1] = xs[i];
            i += 1;
        }
        let mut regs = true;
        i = 0;
        while i <= xs.len() {
            regs = regs
                && match args[i] {
                    Value::Reg(r) => r < CAP_BASE,
                    _ => false,
                };
            i += 1;
        }
        let function = match self.check.declarations.value(system, fname) {
            Ok(Some(v)) if v.function => Some(v),
            Ok(_) => None,
            Err(e) => return Err(Error::Window(e)),
        };
        if let Some(v) = function {
            let mut plain = regs && self.inline_root(system, fname)?.is_none();
            i = 0;
            while plain && i < v.params as usize {
                let p = self.check.types.field(system, v.first + i as u64)?.ty;
                plain =
                    self.class(system, p)? == b"int" && self.info(system, p)?.shape != Shape::Float;
                i += 1;
            }
            if !plain {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    f,
                    b"a swap! function that is inline or takes other than integers",
                )?;
                return Ok(Value::Unit);
            }
            let d = self.vreg();
            self.helper_call(system, out, fname, &args[..xs.len() + 1], Value::Reg(d))?;
            return Ok(Value::Reg(d));
        }
        let mut operands = [Binding::new(), Binding::new(), Binding::new()];
        if !regs || xs.len() > 2 {
            self.unsupported(system, nodes, report, f, b"this swap! operator")?;
            return Ok(Value::Unit);
        }
        i = 0;
        while i <= xs.len() {
            if let Value::Reg(r) = args[i] {
                operands[i].reg = r;
            }
            i += 1;
        }
        let op = fname;
        if self.rules.first(system, op)? == u32::MAX {
            self.unsupported(system, nodes, report, f, b"this swap! operator")?;
            return Ok(Value::Unit);
        }
        self.internal(system, out, op, ty, &operands[..xs.len() + 1])
    }

    fn asm_fits(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        depth: u32,
    ) -> Result<bool, Error> {
        let n = nodes.get(system, index)?;
        if n.kind == Kind::List {
            if depth == ASM_DEPTH {
                return Ok(false);
            }
            let mut at = n.first;
            while at != NO_NODE {
                if !self.asm_fits(system, nodes, at, depth + 1)? {
                    return Ok(false);
                }
                at = nodes.get(system, at)?.next;
            }
            return Ok(true);
        }
        if n.kind == Kind::Integer {
            return Ok(true);
        }
        let mut t = [0u8; ASM_TEXT];
        Ok(nodes.text(system, &n, &mut t)? <= ASM_TEXT)
    }

    fn atom_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let a = nodes.get(system, node.first)?.next;
        self.check.atom_place = a;
        let at = self.type_of(system, nodes, a, UNKNOWN, report)?;
        if at == UNKNOWN {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"an access through this operand",
            )?;
            return Ok(Value::Unit);
        }
        let info = self.info(system, at)?;
        let (mode, ty) = if info.mode >= ATOM {
            (info.mode, info.element)
        } else {
            let e = self.info(system, info.element)?;
            (e.mode, e.element)
        };
        let size = self.info(system, ty)?.size;
        let class = self.class(system, ty)?;
        let swap = h == b"swap!" || h == b"swap-vals!" || h == b"vswap!";
        let capability = class == b"cap";
        let cheriot = self.check.realisation == Realisation::Cheriot;
        let word = size == 4 || size == self.xlen || capability;
        let library = mode == ATOM && self.library_atoms();
        let refused: &[u8] = if mode == VOLATILE {
            if class == b"int" || class == b"cap" {
                b""
            } else if class != b"pair" {
                b"a volatile access of a value that is not one or two registers"
            } else if h == b"vswap!" {
                b"a vswap! of a value wider than XLEN"
            } else {
                b""
            }
        } else if mode != ATOM {
            b"an atom form on this operand"
        } else if library {
            if class == b"cap" || ((class == b"int" || class == b"pair") && size <= 8) {
                b""
            } else {
                b"an atom of other than an integer of 1, 2, 4 or 8 bytes or a capability"
            }
        } else if capability && self.check.realisation != Realisation::Rvy && !cheriot {
            b"an atom of a capability here (capability-width LR/SC and AMO are RVY's and CHERIoT's)"
        } else if class != b"int" && !capability {
            b"an atom of other than an integer or a capability"
        } else if h == b"deref" || h == b"reset!" {
            b""
        } else if h == b"reset-vals!" && word && !self.has_extension(b"zaamo") {
            b"reset-vals! without the A extension (or Zaamo)"
        } else if !(h == b"reset-vals!" && word) && !self.has_extension(b"zalrsc") {
            b"this atom form without the A extension (or Zalrsc)"
        } else {
            b""
        };
        if !refused.is_empty() {
            self.unsupported(system, nodes, report, index, refused)?;
            return Ok(Value::Unit);
        }
        let mut target = match self.atom_target(system, nodes, out, a, at, ty, report)? {
            Some(t) => t,
            None => return Ok(Value::Unit),
        };
        target.size = size;
        let mut order = ORDER_SEQ_CST;
        if cap_common::lisp::shape::form_key_is(system, nodes, index, b":order", b":relaxed")? {
            order = ORDER_RELAXED;
        } else if cap_common::lisp::shape::form_key_is(
            system,
            nodes,
            index,
            b":order",
            b":acquire",
        )? {
            order = ORDER_ACQUIRE;
        } else if cap_common::lisp::shape::form_key_is(
            system,
            nodes,
            index,
            b":order",
            b":release",
        )? {
            order = ORDER_RELEASE;
        } else if cap_common::lisp::shape::form_key_is(
            system,
            nodes,
            index,
            b":order",
            b":acq-rel",
        )? || cap_common::lisp::shape::form_key_is(
            system,
            nodes,
            index,
            b":order",
            b":acq_rel",
        )? {
            order = ORDER_ACQ_REL;
        }
        let mut values = [Value::Unit; SWAP_ARGS + 1];
        let mut count = 0;
        let mut at_value = nodes.get(system, a)?.next;
        let f = at_value;
        if swap && at_value != NO_NODE {
            at_value = nodes.get(system, at_value)?.next;
        }
        while at_value != NO_NODE {
            let vn = nodes.get(system, at_value)?;
            if vn.kind == Kind::Symbol && nodes.is(system, &vn, b":order")? && vn.next != NO_NODE {
                let ord_node = nodes.get(system, vn.next)?;
                let mut ot = [0u8; NAME_BYTES];
                let ol = text(system, nodes, &ord_node, &mut ot)?;
                if let Some(parsed) = parse_order_keyword(&ot[..ol]) {
                    order = parsed;
                }
                at_value = ord_node.next;
                continue;
            }
            if count == SWAP_ARGS {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    at_value,
                    b"a swap! of more than 8 values",
                )?;
                return Ok(Value::Unit);
            }
            let want = if swap { UNKNOWN } else { ty };
            let vt = self.type_of(system, nodes, at_value, want, report)?;
            let v = self.expression(system, nodes, out, at_value, vt, report)?;
            if v == Value::Never {
                return Ok(Value::Never);
            }
            values[count] = v;
            count += 1;
            at_value = nodes.get(system, at_value)?.next;
        }
        if mode == VOLATILE {
            let place = target.place;
            return match h {
                b"deref" => self.load_place(system, out, place),
                b"vreset!" => {
                    self.store_place(system, out, place, values[0])?;
                    Ok(values[0])
                }
                _ => {
                    let old = self.load_place(system, out, place)?;
                    let new =
                        self.apply(system, nodes, out, f, ty, old, &values[..count], report)?;
                    if new == Value::Unit {
                        return Ok(Value::Unit);
                    }
                    self.store_place(system, out, place, new)?;
                    Ok(new)
                }
            };
        }
        if library {
            let t = target;
            let plain = cap_common::lisp::shape::form_key_is(
                system,
                nodes,
                index,
                b":atom/call",
                b":generic",
            )?;
            return self.library_atom(
                system,
                nodes,
                out,
                index,
                h,
                &t,
                f,
                &values[..count],
                plain,
                report,
            );
        }
        if h == b"deref" {
            if order == ORDER_SEQ_CST {
                self.fence(system, out, b"rw", b"rw")?;
            }
            let v = self.load_place(system, out, target.place)?;
            if order == ORDER_ACQUIRE || order == ORDER_ACQ_REL || order == ORDER_SEQ_CST {
                self.fence(system, out, b"r", b"rw")?;
            }
            return Ok(v);
        }
        if h == b"reset!" {
            if order == ORDER_RELEASE || order == ORDER_ACQ_REL || order == ORDER_SEQ_CST {
                self.fence(system, out, b"rw", b"w")?;
            }
            self.store_place(system, out, target.place, values[0])?;
            if order == ORDER_SEQ_CST {
                self.fence(system, out, b"rw", b"rw")?;
            }
            return Ok(values[0]);
        }
        if target.place.descriptor != NO_DESCRIPTOR {
            let p = target.place;
            self.soft_access(system, out, p.base, p.descriptor, p.offset, ty, false)?;
            self.soft_access(system, out, p.base, p.descriptor, p.offset, ty, true)?;
            target.place.descriptor = NO_DESCRIPTOR;
        }
        let base = self.add_offset(system, out, target.place.base, target.place.offset)?;
        target.place = Place::new(base, 0, ty);
        let mut regs = [0u32; SWAP_ARGS];
        let mut i = 0;
        while i < count {
            regs[i] = match values[i] {
                Value::Reg(r) => r,
                _ => {
                    self.unsupported(system, nodes, report, index, b"this atom operand")?;
                    return Ok(Value::Unit);
                }
            };
            i += 1;
        }
        if h == b"compare-and-set!" || h == b"compare-and-set-vals!" {
            let old = self.compare_and_set(system, out, &target, regs[0], regs[1], order)?;
            let r = if capability && self.check.realisation == Realisation::Rvy {
                self.register_op(system, out, b"yeq", old, regs[0])?
            } else {
                let (o, e) = (
                    self.atom_word(system, out, old)?,
                    self.atom_word(system, out, regs[0])?,
                );
                let x = self.register_op(system, out, b"xor", o, e)?;
                self.immediate(system, out, b"sltiu", x, 1)?
            };
            if h == b"compare-and-set!" {
                return Ok(Value::Reg(r));
            }
            return self.two_values(system, out, BOOL, Value::Reg(r), ty, Value::Reg(old));
        }
        if h == b"reset-vals!" && word {
            let suffix: &[u8] = if capability && cheriot {
                b"camoswap.c"
            } else if capability {
                b"amoswap.y"
            } else if size == 8 {
                b"amoswap.d"
            } else {
                b"amoswap.w"
            };
            let d = if capability {
                self.cap_vreg()
            } else {
                self.vreg()
            };
            let mut dk = Key::new();
            rd(d, &mut dk);
            let mut mk = Key::new();
            Lower::mem_text(base, 0, &mut mk);
            let mut vk = Key::new();
            rd(regs[0], &mut vk);
            let (aq, rl) = order_bits(order);
            self.line(system, out, &[suffix, dk.get(), vk.get(), mk.get(), aq, rl])?;
            return Ok(Value::Reg(d));
        }
        if (h == b"swap!" || h == b"swap-vals!") && count == 1 && word && class == b"int" {
            let fnode = nodes.get(system, f)?;
            let mut name = [0u8; NAME_BYTES];
            let n = text(system, nodes, &fnode, &mut name)?;
            if let Some(amo) = amo_of(&name[..n], size == 8) {
                return self.fetch_op(
                    system, out, nodes, h, f, ty, base, amo, regs[0], order, report,
                );
            }
        }
        let top = self.label();
        self.put_label(system, out, top)?;
        let old = match self.load_place(system, out, target.place)? {
            Value::Reg(r) => r,
            _ => return Ok(Value::Unit),
        };
        let new = if h == b"reset-vals!" {
            regs[0]
        } else {
            match self.apply(
                system,
                nodes,
                out,
                f,
                ty,
                Value::Reg(old),
                &values[..count],
                report,
            )? {
                Value::Reg(r) => r,
                _ => return Ok(Value::Unit),
            }
        };
        let seen = self.compare_and_set(system, out, &target, old, new, order)?;
        let seen_word = self.atom_word(system, out, seen)?;
        let old_word = self.atom_word(system, out, old)?;
        let mut sk = Key::new();
        rd(seen_word, &mut sk);
        let mut ok = Key::new();
        rd(old_word, &mut ok);
        let mut tk = Key::new();
        self.label_text(top, &mut tk);
        self.line(system, out, &[b"bne", sk.get(), ok.get(), tk.get()])?;
        match h {
            b"swap!" => Ok(Value::Reg(new)),
            b"reset-vals!" => Ok(Value::Reg(old)),
            _ => self.two_values(system, out, ty, Value::Reg(old), ty, Value::Reg(new)),
        }
    }

    fn atom_target(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        a: u32,
        at: Ty,
        ty: Ty,
        report: &mut Report,
    ) -> Result<Option<Target>, Error> {
        let mut place = if self.info(system, at)?.mode >= ATOM {
            self.check.atom_place = a;
            match self.place(system, nodes, out, a, report)? {
                Some(p) => p,
                None => {
                    self.unsupported(system, nodes, report, a, b"this atom or volatile place")?;
                    return Ok(None);
                }
            }
        } else {
            let pc = self.class(system, at)?;
            match self.expression(system, nodes, out, a, at, report)? {
                Value::Reg(r) => Place::new(r, 0, ty),
                Value::Pair(r, d) if pc == b"pair" => {
                    let mut p = Place::new(r, 0, ty);
                    p.descriptor = d;
                    p
                }
                _ => {
                    self.unsupported(system, nodes, report, a, b"an access through this pointer")?;
                    return Ok(None);
                }
            }
        };
        place.ty = ty;
        Ok(Some(Target { place, ty, size: 0 }))
    }

    fn atom_word(&mut self, system: &mut System, out: &mut Output, r: u32) -> Result<u32, Error> {
        if r >= CAP_BASE {
            return self.cap_address(system, out, r);
        }
        Ok(r)
    }

    fn compare_and_set(
        &mut self,
        system: &mut System,
        out: &mut Output,
        target: &Target,
        expected: u32,
        new: u32,
        order: u8,
    ) -> Result<u32, Error> {
        let base = target.place.base;
        let capability = self.class(system, target.ty)? == b"cap";
        let d = if capability {
            self.cap_vreg()
        } else {
            self.vreg()
        };
        let mut dk = Key::new();
        rd(d, &mut dk);
        let mut ek = Key::new();
        let mut nk = Key::new();
        let mut mk = Key::new();
        if capability || target.size == 4 || target.size == 8 {
            rd(expected, &mut ek);
            rd(new, &mut nk);
            Lower::mem_text(base, 0, &mut mk);
            let op: &[u8] = if capability && self.check.realisation == Realisation::Cheriot {
                b"cmpxchg.c"
            } else if capability {
                b"cmpxchg.y"
            } else if target.size == 8 {
                b"cmpxchg.d"
            } else {
                b"cmpxchg.w"
            };
            if order == ORDER_SEQ_CST {
                self.line(system, out, &[op, dk.get(), mk.get(), ek.get(), nk.get()])?;
            } else {
                let (aq, rl) = order_bits(order);
                self.line(
                    system,
                    out,
                    &[op, dk.get(), mk.get(), ek.get(), nk.get(), aq, rl],
                )?;
            }
            return Ok(d);
        }
        let address = if base >= CAP_BASE {
            self.cap_address(system, out, base)?
        } else {
            base
        };
        let low = self.immediate(system, out, b"andi", address, 3)?;
        let shift = self.immediate(system, out, b"slli", low, 3)?;
        let word = if base >= CAP_BASE {
            let back = self.vreg();
            let mut bk = Key::new();
            rd(back, &mut bk);
            let mut lk = Key::new();
            rd(low, &mut lk);
            self.line(system, out, &[b"sub", bk.get(), b"zero", lk.get()])?;
            self.cap_step(system, out, base, back)?
        } else {
            self.immediate(system, out, b"andi", address, -4)?
        };
        let ones = self.li(system, out, if target.size == 1 { 0xff } else { 0xffff })?;
        let mask = self.register_op(system, out, b"sll", ones, shift)?;
        let e0 = self.register_op(system, out, b"and", expected, ones)?;
        let e1 = self.register_op(system, out, b"sll", e0, shift)?;
        let n0 = self.register_op(system, out, b"and", new, ones)?;
        let n1 = self.register_op(system, out, b"sll", n0, shift)?;
        rd(e1, &mut ek);
        rd(n1, &mut nk);
        Lower::mem_text(word, 0, &mut mk);
        let mut sk = Key::new();
        rd(mask, &mut sk);
        self.line(
            system,
            out,
            &[
                b"cmpxchg.m",
                dk.get(),
                mk.get(),
                ek.get(),
                nk.get(),
                sk.get(),
            ],
        )?;
        let moved = self.register_op(system, out, b"srl", d, shift)?;
        self.narrow_canonical(system, out, moved, target.size, target.ty, Some(ones))
    }

    fn copy_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        depth: u32,
    ) -> Result<(), Error> {
        let n = nodes.get(system, index)?;
        match n.kind {
            Kind::List => {
                if depth == ASM_DEPTH {
                    return Err(Error::BadToken);
                }
                match n.bracket {
                    Bracket::Square => self.emitter.open_vector(system, out)?,
                    Bracket::Curly => self.emitter.open_map(system, out)?,
                    _ => self.emitter.open(system, out)?,
                }
                let mut at = n.first;
                while at != NO_NODE {
                    self.copy_form(system, nodes, out, at, depth + 1)?;
                    at = nodes.get(system, at)?.next;
                }
                self.emitter.close(system, out)
            }
            Kind::Integer => {
                let v = n.value as i128;
                self.emitter
                    .number(system, out, if n.negative { -v } else { v })
            }
            Kind::Text => {
                let mut t = [0u8; ASM_TEXT];
                let l = nodes.text(system, &n, &mut t)?.min(ASM_TEXT);
                let mut e = [0u8; ESCAPED];
                let k = escaped(&t[..l], &mut e);
                self.emitter.atom(system, out, &e[..k])
            }
            _ => {
                let mut t = [0u8; ASM_TEXT];
                let l = nodes.text(system, &n, &mut t)?.min(ASM_TEXT);
                self.emitter.atom(system, out, &t[..l])
            }
        }
    }

    fn extended_asm(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        operands: u32,
        gotos: &Gotos,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let mut places = [None; ASM_OPERANDS];
        let mut registers = [0u32; ASM_OPERANDS];
        let mut kinds = [0u8; ASM_OPERANDS];
        let mut constraints = [[0u8; 16]; ASM_OPERANDS];
        let mut constraint_lengths = [0usize; ASM_OPERANDS];
        let mut names = [[0u8; 32]; ASM_OPERANDS];
        let mut name_lengths = [0usize; ASM_OPERANDS];
        let mut immediates = [0i128; ASM_OPERANDS];
        let mut sym_names = [[0u8; 64]; ASM_OPERANDS];
        let mut sym_lengths = [0usize; ASM_OPERANDS];
        let mut clobbers = [[0u8; 16]; ASM_OPERANDS];
        let mut clobber_lengths = [0usize; ASM_OPERANDS];
        let mut clobber_count = 0;
        let mut count = 0;
        let mut round = 0;
        while round < 2 {
            let mut o = nodes.get(system, operands)?.first;
            while o != NO_NODE {
                let on = nodes.get(system, o)?;
                let next_operand = on.next;
                if on.kind != Kind::List || on.first == NO_NODE {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        o,
                        b"an asm operand that is not a list",
                    )?;
                    return Ok(Value::Unit);
                }
                let h = nodes.get(system, on.first)?;
                let mut ht = [0u8; NAME_BYTES];
                let hl = text(system, nodes, &h, &mut ht)?;
                let head = &ht[..hl];
                if head == b"clobber" {
                    if round == 0 && h.next != NO_NODE {
                        let c = nodes.get(system, h.next)?;
                        let mut ct = [0u8; NAME_BYTES];
                        let cl = nodes.text(system, &c, &mut ct)?.min(16);
                        if clobber_count < ASM_OPERANDS {
                            clobbers[clobber_count][..cl].copy_from_slice(&ct[..cl]);
                            clobber_lengths[clobber_count] = cl;
                            clobber_count += 1;
                        }
                    }
                    o = next_operand;
                    continue;
                }
                let is_out = head == b"out";
                if (round == 0) != is_out {
                    o = next_operand;
                    continue;
                }
                if count == ASM_OPERANDS {
                    self.unsupported(system, nodes, report, o, b"more than 32 asm operands")?;
                    return Ok(Value::Unit);
                }
                let mut at = h.next;
                let mut n = nodes.get(system, at)?;
                if n.kind == Kind::Symbol {
                    let mut nt = [0u8; NAME_BYTES];
                    let nl = text(system, nodes, &n, &mut nt)?.min(32);
                    names[count][..nl].copy_from_slice(&nt[..nl]);
                    name_lengths[count] = nl;
                    at = n.next;
                    n = nodes.get(system, at)?;
                }
                let mut ct = [0u8; NAME_BYTES];
                let cl = nodes.text(system, &n, &mut ct)?;
                if n.kind != Kind::Text || cl == 0 || cl > 16 {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        at,
                        b"an asm constraint that is not a short string",
                    )?;
                    return Ok(Value::Unit);
                }
                constraints[count][..cl].copy_from_slice(&ct[..cl]);
                constraint_lengths[count] = cl;
                let c = &ct[..cl];
                let e = n.next;
                let mut letter = asm_letter(c);
                if !is_out
                    && (letter == b'i'
                        || letter == b'n'
                        || letter == b'I'
                        || letter == b'K'
                        || letter == b'J')
                    && c.contains(&b'r')
                {
                    let en = nodes.get(system, e)?;
                    let use_imm = en.kind == Kind::Integer && (letter != b'J' || en.value == 0);
                    if !use_imm {
                        letter = b'r';
                    }
                }
                match letter {
                    b'i' | b'n' | b'I' | b'K' | b'J' if !is_out => {
                        let en = nodes.get(system, e)?;
                        if en.kind == Kind::Integer {
                            immediates[count] = if en.negative {
                                -(en.value as i128)
                            } else {
                                en.value as i128
                            };
                            kinds[count] = ASM_IMMEDIATE;
                        } else if en.kind == Kind::Text || en.kind == Kind::Symbol {
                            let mut sb = [0u8; NAME_BYTES];
                            let sl = if en.kind == Kind::Text {
                                nodes.text(system, &en, &mut sb)?
                            } else {
                                text(system, nodes, &en, &mut sb)?
                            };
                            if sl == 0 || sl > 64 {
                                self.unsupported(
                                    system,
                                    nodes,
                                    report,
                                    e,
                                    b"an asm \"i\" operand that is not a constant",
                                )?;
                                return Ok(Value::Unit);
                            }
                            sym_names[count][..sl].copy_from_slice(&sb[..sl]);
                            sym_lengths[count] = sl;
                            kinds[count] = ASM_SYMBOL;
                        } else {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                e,
                                b"an asm \"i\" operand that is not a constant",
                            )?;
                            return Ok(Value::Unit);
                        }
                    }
                    b'S' if !is_out => {
                        let en = nodes.get(system, e)?;
                        let mut sb = [0u8; NAME_BYTES];
                        let sl = if en.kind == Kind::Text {
                            nodes.text(system, &en, &mut sb)?
                        } else if en.kind == Kind::Symbol {
                            text(system, nodes, &en, &mut sb)?
                        } else {
                            0
                        };
                        if sl == 0 || sl > 64 {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                e,
                                b"an asm \"S\" operand that is not a symbol",
                            )?;
                            return Ok(Value::Unit);
                        }
                        sym_names[count][..sl].copy_from_slice(&sb[..sl]);
                        sym_lengths[count] = sl;
                        kinds[count] = ASM_SYMBOL;
                    }
                    b'm' | b'o' | b'V' | b'Q' | b'A' => {
                        self.check.atom_place = e;
                        let p = match self.place(system, nodes, out, e, report)? {
                            Some(p) => p,
                            None => {
                                self.unsupported(
                                    system,
                                    nodes,
                                    report,
                                    e,
                                    b"an asm \"m\" operand that is not a place",
                                )?;
                                return Ok(Value::Unit);
                            }
                        };
                        if letter == b'A' && p.offset != 0 {
                            registers[count] = self.add_offset(system, out, p.base, p.offset)?;
                            immediates[count] = 0;
                        } else {
                            registers[count] = p.base;
                            immediates[count] = p.offset as i128;
                        }
                        kinds[count] = ASM_MEMORY;
                    }
                    b'r' | b'C' | b'f' | b'v' | b'g' | b'p' | b'X' => {
                        if is_out {
                            let p = match self.place(system, nodes, out, e, report)? {
                                Some(p) => p,
                                None => {
                                    self.unsupported(
                                        system,
                                        nodes,
                                        report,
                                        e,
                                        b"an asm output that is not a place",
                                    )?;
                                    return Ok(Value::Unit);
                                }
                            };
                            let cap_place = self.class(system, p.ty)? == b"cap";
                            if letter == b'r' && cap_place && c.contains(&b'C') {
                                letter = b'C';
                            }
                            let in_out = c.contains(&b'+');
                            registers[count] = if in_out {
                                match self.load_place(system, out, p)? {
                                    Value::Reg(r) => r,
                                    _ => {
                                        self.unsupported(
                                            system,
                                            nodes,
                                            report,
                                            e,
                                            b"an asm \"+\" operand of this type",
                                        )?;
                                        return Ok(Value::Unit);
                                    }
                                }
                            } else if letter == b'C' {
                                self.cap_vreg()
                            } else if letter == b'v' {
                                self.vec_vregs += 1;
                                super::VEC_BASE + self.vec_vregs
                            } else {
                                self.vreg()
                            };
                            places[count] = Some(p);
                            kinds[count] = if in_out { ASM_IN_OUT } else { ASM_OUT };
                        } else {
                            let ty = self.type_of(system, nodes, e, UNKNOWN, report)?;
                            match self.expression(system, nodes, out, e, ty, report)? {
                                Value::Reg(r) => registers[count] = r,
                                Value::Never => return Ok(Value::Never),
                                _ => {
                                    self.unsupported(
                                        system,
                                        nodes,
                                        report,
                                        e,
                                        b"an asm input of this type (not one register)",
                                    )?;
                                    return Ok(Value::Unit);
                                }
                            }
                            kinds[count] = ASM_IN;
                        }
                    }
                    b'0'..=b'9' if !is_out => {
                        let ty = self.type_of(system, nodes, e, UNKNOWN, report)?;
                        match self.expression(system, nodes, out, e, ty, report)? {
                            Value::Reg(r) => registers[count] = r,
                            Value::Never => return Ok(Value::Never),
                            _ => {
                                self.unsupported(
                                    system,
                                    nodes,
                                    report,
                                    e,
                                    b"an asm input of this type (not one register)",
                                )?;
                                return Ok(Value::Unit);
                            }
                        }
                        kinds[count] = ASM_IN;
                    }
                    _ => {
                        self.unsupported(
                            system,
                            nodes,
                            report,
                            at,
                            b"an asm constraint other than r, C, f, v, i, n, m, a digit, with = + &",
                        )?;
                        return Ok(Value::Unit);
                    }
                }
                count += 1;
                o = next_operand;
            }
            round += 1;
        }
        let text_node = nodes.get(system, operands)?.next;
        let tn = if text_node == NO_NODE {
            None
        } else {
            Some(nodes.get(system, text_node)?)
        };
        let tn = match tn {
            Some(t) if t.kind == Kind::Text && t.next == NO_NODE => t,
            _ => {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    operands,
                    b"extended asm whose text is not one string",
                )?;
                return Ok(Value::Unit);
            }
        };
        let mut t = [0u8; ASM_TEXT];
        let l = nodes.text(system, &tn, &mut t)?.min(ASM_TEXT);
        let mut r = [0u8; ASM_TEXT];
        let rl = if gotos.count == 0 {
            r[..l].copy_from_slice(&t[..l]);
            l
        } else {
            match gotos.substitute(&t[..l], count, &mut r) {
                Some(n) => n,
                None => {
                    self.unsupported(
                        system,
                        nodes,
                        report,
                        text_node,
                        b"an asm %l operand naming no :goto label, or text past 4096 bytes",
                    )?;
                    return Ok(Value::Unit);
                }
            }
        };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"asm-operands")?;
        self.emitter.open_vector(system, out)?;
        let mut i = 0;
        while i < count {
            self.emitter.open(system, out)?;
            self.emitter.atom(
                system,
                out,
                match kinds[i] {
                    ASM_OUT => b"out".as_slice(),
                    ASM_IN_OUT => b"inout",
                    ASM_IN => b"in",
                    ASM_MEMORY => b"mem",
                    _ => b"imm",
                },
            )?;
            let mut e = [0u8; ESCAPED];
            let k = escaped(&constraints[i][..constraint_lengths[i]], &mut e);
            self.emitter.atom(system, out, &e[..k])?;
            self.emitter.atom(
                system,
                out,
                if name_lengths[i] == 0 {
                    b"_".as_slice()
                } else {
                    &names[i][..name_lengths[i]]
                },
            )?;
            if kinds[i] == ASM_IMMEDIATE {
                self.emitter.number(system, out, immediates[i])?;
            } else if kinds[i] == ASM_SYMBOL {
                self.emitter
                    .atom(system, out, &sym_names[i][..sym_lengths[i]])?;
            } else {
                let mut rk = Key::new();
                rd(registers[i], &mut rk);
                self.emitter.atom(system, out, rk.get())?;
                if kinds[i] == ASM_MEMORY {
                    self.emitter.number(system, out, immediates[i])?;
                }
            }
            self.emitter.close(system, out)?;
            i += 1;
        }
        let mut c = 0;
        while c < clobber_count {
            self.emitter.open(system, out)?;
            self.emitter.atom(system, out, b"clobber")?;
            let mut e = [0u8; ESCAPED];
            let k = escaped(&clobbers[c][..clobber_lengths[c]], &mut e);
            self.emitter.atom(system, out, &e[..k])?;
            self.emitter.close(system, out)?;
            c += 1;
        }
        self.emitter.close(system, out)?;
        let mut e = [0u8; ESCAPED];
        let k = escaped(&r[..rl], &mut e);
        self.emitter.atom(system, out, &e[..k])?;
        self.emitter.close(system, out)?;
        let mut i = 0;
        while i < count {
            if (kinds[i] == ASM_OUT || kinds[i] == ASM_IN_OUT)
                && let Some(p) = places[i]
            {
                self.store_place(system, out, p, Value::Reg(registers[i]))?;
            }
            i += 1;
        }
        Ok(Value::Unit)
    }

    fn fence(
        &mut self,
        system: &mut System,
        out: &mut Output,
        pred: &[u8],
        succ: &[u8],
    ) -> Result<(), Error> {
        self.line(system, out, &[b"fence", pred, succ])
    }

    #[allow(clippy::too_many_arguments)]
    fn fetch_op(
        &mut self,
        system: &mut System,
        out: &mut Output,
        nodes: &mut Nodes,
        h: &[u8],
        f: u32,
        ty: Ty,
        base: u32,
        amo: Amo,
        v: u32,
        order: u8,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let mut vk = Key::new();
        rd(v, &mut vk);
        if amo.negate {
            let negated = self.vreg();
            let mut nk = Key::new();
            rd(negated, &mut nk);
            self.line(system, out, &[b"sub", nk.get(), b"zero", vk.get()])?;
            vk = nk;
        }
        let old = self.vreg();
        let mut ok = Key::new();
        rd(old, &mut ok);
        let mut mk = Key::new();
        Lower::mem_text(base, 0, &mut mk);
        let (aq, rl) = order_bits(order);
        self.line(
            system,
            out,
            &[amo.name, ok.get(), vk.get(), mk.get(), aq, rl],
        )?;
        let new = self.apply(
            system,
            nodes,
            out,
            f,
            ty,
            Value::Reg(old),
            &[Value::Reg(v)],
            report,
        )?;
        if h == b"swap!" || new == Value::Unit {
            return Ok(new);
        }
        self.two_values(system, out, ty, Value::Reg(old), ty, new)
    }

    fn go_indirect(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let e = nodes.get(system, node.first)?.next;
        let r = match self.expression(system, nodes, out, e, LABEL, report)? {
            Value::Reg(r) => r,
            Value::Never => return Ok(Value::Never),
            _ => {
                self.unsupported(system, nodes, report, e, b"this go-indirect operand")?;
                return Ok(Value::Never);
            }
        };
        if self.tag_count == 0 {
            self.unsupported(
                system,
                nodes,
                report,
                index,
                b"go-indirect outside a tagbody",
            )?;
            return Ok(Value::Never);
        }
        let mark = self.tag_marks[self.tag_count - 1];
        let any = self.tags[self.tag_count - 1].1;
        self.release_scope(system, out, mark)?;
        let mut target = Key::new();
        if self.check.realisation.hardware() && self.check.types.purecap {
            let c = self.cap_vreg();
            let mut ck = Key::new();
            rd(c, &mut ck);
            let mut lk = Key::new();
            lk.put(b"(label ");
            self.label_text(any, &mut lk);
            lk.put(b")");
            self.line(system, out, &[b"addr", ck.get(), lk.get()])?;
            let a = self.cap_address(system, out, c)?;
            let d = self.register_op(system, out, b"sub", r, a)?;
            let j = self.cap_step(system, out, c, d)?;
            rd(j, &mut target);
        } else {
            rd(r, &mut target);
        }
        self.line(system, out, &[b"jalr", b"zero", target.get(), b"0"])?;
        Ok(Value::Never)
    }

    pub(super) fn has_extension(&self, part: &[u8]) -> bool {
        self.check.target.has(part)
    }

    fn inline_asm(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let (attrs, operands) = crate::shape::shape::asm_parts(system, nodes, node.first)?;
        let mut gotos = Gotos::new();
        if attrs != NO_NODE {
            let mut at = nodes.get(system, attrs)?.first;
            while at != NO_NODE {
                let k = nodes.get(system, at)?;
                if k.next == NO_NODE {
                    break;
                }
                let v = nodes.get(system, k.next)?;
                if nodes.is(system, &k, b":goto")? && v.kind == Kind::List {
                    let mut l = v.first;
                    while l != NO_NODE {
                        let ln = nodes.get(system, l)?;
                        let mut tt = [0u8; NAME_BYTES];
                        let tl = text(system, nodes, &ln, &mut tt)?;
                        let label = match self.tag_label(system, &tt[..tl])? {
                            Some(n) => n,
                            None => {
                                self.unsupported(
                                    system,
                                    nodes,
                                    report,
                                    l,
                                    b"an asm :goto label that is not a tag of an enclosing tagbody",
                                )?;
                                return Ok(Value::Unit);
                            }
                        };
                        if gotos.count == GOTOS {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                l,
                                b"more than 32 asm :goto labels",
                            )?;
                            return Ok(Value::Unit);
                        }
                        let mut lk = Key::new();
                        self.label_text(label, &mut lk);
                        gotos.add(&tt[..tl], lk.get());
                        l = ln.next;
                    }
                }
                at = v.next;
            }
        }
        if operands == NO_NODE {
            return Ok(Value::Unit);
        }
        if nodes.get(system, operands)?.first != NO_NODE {
            return self.extended_asm(system, nodes, out, operands, &gotos, report);
        }
        let mut at = nodes.get(system, operands)?.next;
        while at != NO_NODE {
            if !self.asm_fits(system, nodes, at, 0)? {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    at,
                    b"an asm form with a string past 4096 bytes or nested past 32 lists",
                )?;
                return Ok(Value::Unit);
            }
            at = nodes.get(system, at)?.next;
        }
        let mut at = nodes.get(system, operands)?.next;
        while at != NO_NODE {
            let f = nodes.get(system, at)?;
            if f.kind == Kind::Text {
                self.emitter.open(system, out)?;
                self.emitter.atom(system, out, b"asm-text")?;
                self.emitter.open_map(system, out)?;
                self.emitter.close(system, out)?;
                if gotos.count == 0 {
                    self.copy_form(system, nodes, out, at, 0)?;
                } else {
                    let mut t = [0u8; ASM_TEXT];
                    let l = nodes.text(system, &f, &mut t)?.min(ASM_TEXT);
                    let mut r = [0u8; ASM_TEXT];
                    let rl = match gotos.substitute(&t[..l], 0, &mut r) {
                        Some(n) => n,
                        None => {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                at,
                                b"an asm %l operand naming no :goto label, or text past 4096 bytes",
                            )?;
                            return Ok(Value::Unit);
                        }
                    };
                    let mut e = [0u8; ESCAPED];
                    let k = escaped(&r[..rl], &mut e);
                    self.emitter.atom(system, out, &e[..k])?;
                }
                self.emitter.close(system, out)?;
            } else {
                self.copy_form(system, nodes, out, at, 0)?;
            }
            at = f.next;
        }
        Ok(Value::Unit)
    }

    fn label_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let t = nodes.get(system, node.first)?.next;
        let tag = nodes.get(system, t)?;
        let mut tt = [0u8; NAME_BYTES];
        let tl = text(system, nodes, &tag, &mut tt)?;
        let id = self.check.spelled_as(system, &tt[..tl])?;
        let mut i = if id.is_some() { self.tag_count } else { 0 };
        while i > 0 {
            i -= 1;
            if Some(self.tags[i].0) == id {
                let mut lk = Key::new();
                lk.put(b"(label ");
                self.label_text(self.tags[i].1, &mut lk);
                lk.put(b")");
                let r = self.vreg();
                let mut rk = Key::new();
                rd(r, &mut rk);
                self.line(system, out, &[b"addr", rk.get(), lk.get()])?;
                return Ok(Value::Reg(r));
            }
        }
        self.unsupported(
            system,
            nodes,
            report,
            index,
            b"label-address of a tag not in an enclosing tagbody",
        )?;
        Ok(Value::Unit)
    }

    pub(super) fn layout_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        h: &[u8],
    ) -> Result<Option<u64>, Error> {
        let node = nodes.get(system, index)?;
        let t = nodes.get(system, node.first)?.next;
        let ty = self.parse_type(system, nodes, t)?;
        if h == b"offsetof" {
            let f = nodes.get(system, t)?.next;
            if f == NO_NODE {
                return Ok(None);
            }
            let fnode = nodes.get(system, f)?;
            let mut ft = [0u8; NAME_BYTES];
            let fl = text(system, nodes, &fnode, &mut ft)?;
            return Ok(match self.check.types.select(system, ty, &ft[..fl])? {
                Some((_, field)) if !field.bitfield => Some(field.offset / 8),
                _ => None,
            });
        }
        let info = self.info(system, ty)?;
        Ok(Some(if h == b"sizeof" {
            if self.is_cpp
                && info.size == 0
                && (info.shape == Shape::Record || info.shape == Shape::Union)
            {
                1
            } else {
                info.size
            }
        } else {
            info.align
        }))
    }

    pub(super) fn memory_expression(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        match h {
            b"go-indirect" => self.go_indirect(system, nodes, out, index, report),
            b"label-address" => self.label_address(system, nodes, out, index, report),
            b"offsetof" => self.offsetof(system, nodes, out, index, report),
            b"asm" | b"asm-block" => self.inline_asm(system, nodes, out, index, report),
            _ => self.atom_form(system, nodes, out, index, h, report),
        }
    }

    fn offsetof(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        match self.layout_value(system, nodes, index, b"offsetof")? {
            Some(v) => {
                let r = self.li(system, out, v as i128)?;
                Ok(Value::Reg(r))
            }
            None => {
                let first = nodes.get(system, index)?.first;
                let t = nodes.get(system, first)?.next;
                let f = nodes.get(system, t)?.next;
                self.unsupported(system, nodes, report, f, b"offsetof of this field")?;
                Ok(Value::Unit)
            }
        }
    }

    fn tag_label(&mut self, system: &mut System, name: &[u8]) -> Result<Option<u32>, Error> {
        let id = self.check.spelled_as(system, name)?;
        let mut i = if id.is_some() { self.tag_count } else { 0 };
        while i > 0 {
            i -= 1;
            if Some(self.tags[i].0) == id {
                return Ok(Some(self.tags[i].1));
            }
        }
        Ok(None)
    }

    pub(super) fn two_values(
        &mut self,
        system: &mut System,
        out: &mut Output,
        at: Ty,
        a: Value,
        bt: Ty,
        b: Value,
    ) -> Result<Value, Error> {
        let pair = self.check.types.tuple_of(system, at, bt)?;
        let pi = self.info(system, pair)?;
        let t = self.temporary(system, out, pi.size, pi.align)?;
        let second = self.check.types.part(system, pi.first + 1)?.offset / 8;
        self.store_place(system, out, Place::new(t, 0, at), a)?;
        self.store_place(system, out, Place::new(t, second, bt), b)?;
        Ok(Value::Addr(t))
    }

    pub(super) fn wraps(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        report: &mut Report,
    ) -> Result<bool, Error> {
        self.check.atom_place = index;
        let ty = self.type_of(system, nodes, index, UNKNOWN, report)?;
        if ty == UNKNOWN || ty == INTEGER || ty == DECIMAL {
            return Ok(false);
        }
        Ok(self.info(system, ty)?.mode >= ATOM)
    }
}

fn amo_of(name: &[u8], wide: bool) -> Option<Amo> {
    let mut i = 0;
    while i < AMOS.len() {
        let row = &AMOS[i];
        if row.function == name {
            let name = if wide { row.double } else { row.word };
            return Some(Amo {
                name,
                negate: row.negate,
            });
        }
        i += 1;
    }
    None
}

const fn amo_row(
    function: &'static [u8],
    word: &'static [u8],
    double: &'static [u8],
    negate: bool,
) -> AmoRow {
    AmoRow {
        function,
        word,
        double,
        negate,
    }
}

pub(crate) fn asm_letter(c: &[u8]) -> u8 {
    let mut i = 0;
    while i < c.len()
        && (c[i] == b'='
            || c[i] == b'+'
            || c[i] == b'&'
            || c[i] == b'%'
            || c[i] == b'*'
            || c[i] == b'!')
    {
        i += 1;
    }
    if i < c.len() { c[i] } else { 0 }
}

fn order_bits(order: u8) -> (&'static [u8], &'static [u8]) {
    match order {
        ORDER_RELAXED => (b"0", b"0"),
        ORDER_ACQUIRE => (b"1", b"0"),
        ORDER_RELEASE => (b"0", b"1"),
        _ => (b"1", b"1"),
    }
}

fn parse_order_keyword(word: &[u8]) -> Option<u8> {
    match word {
        b":relaxed" | b"relaxed" => Some(ORDER_RELAXED),
        b":acquire" | b"acquire" | b":consume" | b"consume" => Some(ORDER_ACQUIRE),
        b":release" | b"release" => Some(ORDER_RELEASE),
        b":acq-rel" | b":acq_rel" | b"acq-rel" | b"acq_rel" => Some(ORDER_ACQ_REL),
        b":seq-cst" | b":seq_cst" | b"seq-cst" | b"seq_cst" => Some(ORDER_SEQ_CST),
        _ => None,
    }
}
