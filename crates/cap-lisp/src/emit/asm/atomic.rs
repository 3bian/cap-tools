// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use crate::emit::asm::allocator::{Virtual, virtual_register};
use crate::emit::asm::line::Line;
use crate::emit::asm::register::Register;
use crate::report::Report;
use crate::types::key::Key;

use super::Emit;

pub(crate) const ESCAPED: usize = 5 * TEXT + 2;
const HEX: &[u8; 16] = b"0123456789abcdef";
pub(crate) const TEXT: usize = 12288;

impl Emit {
    pub(super) fn asm_operands(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
    ) -> Result<(), Error> {
        const INT_POOL: [&[u8]; 24] = [
            b"a0", b"a1", b"a2", b"a3", b"a4", b"a5", b"t0", b"t2", b"a6", b"a7", b"t3", b"t4",
            b"t5", b"t6", b"s2", b"s3", b"s4", b"s5", b"s6", b"s7", b"s8", b"s9", b"s10", b"s11",
        ];
        const FLT_POOL: [&[u8]; 16] = [
            b"fa0", b"fa1", b"fa2", b"fa3", b"fa4", b"fa5", b"fa6", b"fa7", b"ft0", b"ft1", b"ft2",
            b"ft3", b"ft4", b"ft5", b"ft6", b"ft7",
        ];
        const VEC_POOL: [&[u8]; 16] = [
            b"v1", b"v2", b"v3", b"v4", b"v5", b"v6", b"v7", b"v8", b"v9", b"v10", b"v11", b"v12",
            b"v13", b"v14", b"v15", b"v16",
        ];
        const MAX_OPS: usize = crate::emit::emit::atomic::ASM_OPERANDS;
        let int_limit = if self.arguments == 6 {
            8
        } else {
            INT_POOL.len()
        };
        let list = line.child(0, 1);
        let mut bound: [&[u8]; MAX_OPS] = [b"zero"; MAX_OPS];
        let mut bound_kind = [0u8; MAX_OPS];
        let mut count = 0;
        let mut next_int = 0;
        let mut next_flt = 0;
        let mut next_vec = 0;
        let mut k = 0;
        while k < line.children(list) {
            let op = line.child(list, k);
            k += 1;
            let kind = line.text(line.child(op, 0));
            if kind == b"clobber" {
                continue;
            }
            if count == MAX_OPS {
                report.bare(system, b"F004", b"not emitted: more than 32 asm operands");
                return Ok(());
            }
            let constraint = line.text(line.child(op, 1));
            let letter = crate::emit::emit::atomic::asm_letter(constraint);
            if kind == b"imm" {
                count += 1;
                continue;
            }
            let register: &[u8] = if letter.is_ascii_digit() {
                let tied = (letter - b'0') as usize;
                if tied >= count {
                    report.bare(system, b"F004", b"not emitted: an asm input tied to an operand that is not an earlier output");
                    return Ok(());
                }
                bound[tied]
            } else if letter == b'f' {
                let mut r: Option<&[u8]> = None;
                while next_flt < FLT_POOL.len() && r.is_none() {
                    let candidate = FLT_POOL[next_flt];
                    next_flt += 1;
                    if !clobbered(line, list, candidate) {
                        r = Some(candidate);
                    }
                }
                match r {
                    Some(r) => r,
                    None => {
                        report.bare(
                            system,
                            b"F004",
                            b"not emitted: asm float operands and clobbers leave no register",
                        );
                        return Ok(());
                    }
                }
            } else if letter == b'v' {
                let mut r: Option<&[u8]> = None;
                while next_vec < VEC_POOL.len() && r.is_none() {
                    let candidate = VEC_POOL[next_vec];
                    next_vec += 1;
                    if !clobbered(line, list, candidate) {
                        r = Some(candidate);
                    }
                }
                match r {
                    Some(r) => r,
                    None => {
                        report.bare(
                            system,
                            b"F004",
                            b"not emitted: asm vector operands and clobbers leave no register",
                        );
                        return Ok(());
                    }
                }
            } else {
                let mut r: Option<&[u8]> = None;
                while next_int < int_limit && r.is_none() {
                    let candidate = INT_POOL[next_int];
                    next_int += 1;
                    if !clobbered(line, list, candidate) {
                        r = Some(candidate);
                    }
                }
                match r {
                    Some(r) => r,
                    None => {
                        report.bare(
                            system,
                            b"F004",
                            b"not emitted: asm operands and clobbers leave no register",
                        );
                        return Ok(());
                    }
                }
            };
            bound[count] = register;
            let v = match virtual_register(line.text(line.child(op, 3))) {
                Some(v) => v,
                None => {
                    report.bare(
                        system,
                        b"F004",
                        b"not emitted: an asm operand that is not a virtual register",
                    );
                    return Ok(());
                }
            };
            bound_kind[count] = if letter.is_ascii_digit() {
                let tied = (letter - b'0') as usize;
                bound_kind[tied]
            } else if letter == b'f' {
                2
            } else if letter == b'v' {
                3
            } else if letter == b'r' {
                if constraint.contains(&b'C') {
                    match v {
                        Virtual::Capability(_) => 1,
                        _ => 0,
                    }
                } else {
                    0
                }
            } else {
                match v {
                    Virtual::Capability(_) => 1,
                    Virtual::Vector(_) => 3,
                    Virtual::Integer(_) => 0,
                }
            };
            if letter == b'C' && bound_kind[count] != 1 {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: an asm \"C\" operand that is not a capability",
                );
                return Ok(());
            }
            if kind != b"out" {
                let base = self.frame_base();
                match v {
                    Virtual::Integer(n) if bound_kind[count] == 2 => {
                        let at = self.integer_slot(n);
                        let load = Emit::float_load(self.xlen);
                        self.frame_access(system, out, load, register, base, at, Register::SPARE)?;
                    }
                    Virtual::Integer(n) => {
                        let at = self.integer_slot(n);
                        let load = self.load_word();
                        self.frame_access(system, out, load, register, base, at, Register::SPARE)?;
                    }
                    Virtual::Capability(n) => {
                        let at = self.capability_slot(n);
                        let load = self.cap_load();
                        self.frame_access(system, out, load, register, base, at, Register::SPARE)?;
                    }
                    Virtual::Vector(_) => {}
                }
            }
            count += 1;
        }
        let text = line.text(line.next(list));
        let mut t = [0u8; TEXT];
        let mut n = 0;
        let mut i = 0;
        let mut full = false;
        while i < text.len() && !full {
            let b = text[i];
            if b != b'%' || i + 1 == text.len() {
                full = !put(&mut t, &mut n, &text[i..i + 1]);
                i += 1;
                continue;
            }
            let mut j = i + 1;
            if text[j] == b'%' {
                full = !put(&mut t, &mut n, b"%");
                i = j + 1;
                continue;
            }
            let mut z_mod = false;
            if (text[j] == b'c' || text[j] == b'z')
                && j + 1 < text.len()
                && (text[j + 1].is_ascii_digit() || text[j + 1] == b'[')
            {
                z_mod = text[j] == b'z';
                j += 1;
            }
            let operand = if text[j] == b'[' {
                let mut e = j + 1;
                while e < text.len() && text[e] != b']' {
                    e += 1;
                }
                let found = named(line, list, &text[j + 1..e]);
                j = e + 1;
                found
            } else if text[j].is_ascii_digit() {
                let mut v = 0usize;
                while j < text.len() && text[j].is_ascii_digit() {
                    v = v * 10 + (text[j] - b'0') as usize;
                    j += 1;
                }
                Some(v)
            } else {
                full = !put(&mut t, &mut n, b"%");
                i += 1;
                continue;
            };
            let o = match operand {
                Some(o) if o < count => o,
                _ => {
                    report.bare(
                        system,
                        b"F004",
                        b"not emitted: an asm operand number or name with no operand",
                    );
                    return Ok(());
                }
            };
            let op = operand_line(line, list, o);
            let kind = line.text(line.child(op, 0));
            if kind == b"imm" {
                let iv = line.text(line.child(op, 3));
                if z_mod && iv == b"0" {
                    full = !put(&mut t, &mut n, b"zero");
                } else {
                    full = !put(&mut t, &mut n, iv);
                }
            } else if kind == b"mem" {
                full = !put(&mut t, &mut n, line.text(line.child(op, 4)))
                    || !put(&mut t, &mut n, b"(")
                    || (bound_kind[o] == 1 && !put(&mut t, &mut n, b"c"))
                    || !put(&mut t, &mut n, bound[o])
                    || !put(&mut t, &mut n, b")");
            } else {
                full = (bound_kind[o] == 1 && !put(&mut t, &mut n, b"c"))
                    || !put(&mut t, &mut n, bound[o]);
            }
            i = j;
        }
        if full {
            report.bare(
                system,
                b"F004",
                b"not emitted: asm text past 4096 bytes once its operands are written",
            );
            return Ok(());
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"asm-text")?;
        self.emitter.open_map(system, out)?;
        self.emitter.close(system, out)?;
        let mut e = [0u8; ESCAPED];
        let en = escaped(&t[..n], &mut e);
        self.emitter.atom(system, out, &e[..en])?;
        self.emitter.close(system, out)?;
        let mut o = 0;
        while o < count {
            let op = operand_line(line, list, o);
            let kind = line.text(line.child(op, 0));
            if kind == b"out" || kind == b"inout" {
                let base = self.frame_base();
                match virtual_register(line.text(line.child(op, 3))) {
                    Some(Virtual::Integer(v)) if bound_kind[o] == 2 => {
                        let at = self.integer_slot(v);
                        let store = Emit::float_store(self.xlen);
                        self.frame_access(system, out, store, bound[o], base, at, Register::SPARE)?;
                    }
                    Some(Virtual::Integer(v)) => {
                        let at = self.integer_slot(v);
                        let store = self.store_word();
                        self.frame_access(system, out, store, bound[o], base, at, Register::SPARE)?;
                    }
                    Some(Virtual::Capability(v)) => {
                        let at = self.capability_slot(v);
                        let store = self.cap_store();
                        self.frame_access(system, out, store, bound[o], base, at, Register::SPARE)?;
                    }
                    _ => {}
                }
            }
            o += 1;
        }
        Ok(())
    }

    pub(super) fn asm_text(
        &mut self,
        system: &mut System,
        out: &mut Output,
        line: &Line,
    ) -> Result<(), Error> {
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"asm-text")?;
        self.emitter.open_map(system, out)?;
        self.emitter.close(system, out)?;
        let mut c = line.next(line.child(0, 1));
        while !line.is_end(c) {
            if line.is_text(c) {
                let mut e = [0u8; ESCAPED];
                let n = escaped(line.text(c), &mut e);
                self.emitter.atom(system, out, &e[..n])?;
            }
            c = line.next(c);
        }
        self.emitter.close(system, out)
    }

    pub(super) fn compare_exchange(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        line: &Line,
    ) -> Result<(), Error> {
        let masked = line.head() == b"cmpxchg.m";
        let wide = line.head() == b"cmpxchg.d";
        let cheriot = line.head() == b"cmpxchg.c";
        let capability = cheriot || line.head() == b"cmpxchg.y";
        let dest = match virtual_register(line.text(line.child(0, 1))) {
            Some(Virtual::Integer(n)) if !capability => n,
            Some(Virtual::Capability(n)) if capability => n,
            _ => {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: cmpxchg into a register not %N",
                );
                return Ok(());
            }
        };
        let mut address = Key::new();
        self.operand_list(system, out, report, line, line.child(0, 2), &mut address)?;
        let mut regs = [Register::Zero; 2];
        let mut k = 0;
        while k < 2 {
            regs[k] = match virtual_register(line.text(line.child(0, 3 + k))) {
                Some(Virtual::Integer(n)) if !capability => self.source(system, out, report, n)?,
                Some(Virtual::Capability(n)) if capability => {
                    self.source_capability(system, out, report, n)?
                }
                _ => {
                    report.bare(
                        system,
                        b"F004",
                        b"not emitted: cmpxchg of a register not %N",
                    );
                    return Ok(());
                }
            };
            k += 1;
        }
        if masked {
            match virtual_register(line.text(line.child(0, 5))) {
                Some(Virtual::Integer(n)) => self.load_integer(system, out, Register::T0, n)?,
                _ => {
                    report.bare(system, b"F004", b"not emitted: cmpxchg.m of a mask not %N");
                    return Ok(());
                }
            }
        }
        let (lr, sc): (&[u8], &[u8]) = if cheriot {
            (b"clr.c", b"csc.c")
        } else if capability {
            (b"lr.y", b"sc.y")
        } else if wide {
            (b"lr.d", b"sc.d")
        } else {
            (b"lr.w", b"sc.w")
        };
        self.labels += 1;
        let mut top = Key::new();
        top.put(b".L.cas.").number(self.labels as u128, false);
        let mut end = Key::new();
        end.put(top.get()).put(b".end");
        let result = Register::RESULT.name();
        let status = Register::FAR.name();
        let mut lr_aq: &[u8] = b"1";
        let mut lr_rl: &[u8] = b"1";
        let mut sc_aq: &[u8] = if cheriot { b"1" } else { b"0" };
        let mut sc_rl: &[u8] = b"1";
        let ord_start = if masked { 6 } else { 5 };
        if line.children(0) > ord_start + 1 {
            let aq = line.text(line.child(0, ord_start));
            let rl = line.text(line.child(0, ord_start + 1));
            lr_aq = if aq == b"0" { b"0" } else { b"1" };
            lr_rl = if rl == b"0" { b"0" } else { b"1" };
            sc_aq = if cheriot { lr_aq } else { b"0" };
            sc_rl = lr_rl;
        }
        self.label(system, out, top.get())?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, lr)?;
        self.emitter.atom(system, out, result)?;
        self.emitter.wrap(system, out, address.get())?;
        self.emitter.atom(system, out, lr_aq)?;
        self.emitter.atom(system, out, lr_rl)?;
        self.emitter.close(system, out)?;
        let mut stored = regs[1].name();
        if masked {
            let (mask, field) = (Register::T0.name(), Register::A2.name());
            self.instruction(system, out, &[b"and", field, result, mask])?;
            self.instruction(system, out, &[b"bne", field, regs[0].name(), end.get()])?;
            self.instruction(system, out, &[b"xor", field, result, regs[1].name()])?;
            self.instruction(system, out, &[b"and", field, field, mask])?;
            self.instruction(system, out, &[b"xor", field, result, field])?;
            stored = field;
        } else if capability && !cheriot {
            self.instruction(system, out, &[b"yeq", status, result, regs[0].name()])?;
            self.instruction(system, out, &[b"beq", status, b"zero", end.get()])?;
        } else {
            self.instruction(system, out, &[b"bne", result, regs[0].name(), end.get()])?;
        }
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, sc)?;
        self.emitter.atom(system, out, status)?;
        self.emitter.atom(system, out, stored)?;
        self.emitter.wrap(system, out, address.get())?;
        self.emitter.atom(system, out, sc_aq)?;
        self.emitter.atom(system, out, sc_rl)?;
        self.emitter.close(system, out)?;
        self.instruction(system, out, &[b"bne", status, b"zero", top.get()])?;
        self.label(system, out, end.get())?;
        if capability {
            return self.store_capability(system, out, Register::RESULT, dest, Register::SPARE);
        }
        self.store_integer(system, out, Register::RESULT, dest, Register::SPARE)
    }
}

fn clobbered(line: &Line, list: usize, register: &[u8]) -> bool {
    let mut k = 0;
    while k < line.children(list) {
        let op = line.child(list, k);
        if line.text(line.child(op, 0)) == b"clobber" {
            let c = line.text(line.child(op, 1));
            if c == register
                || (c.len() == register.len() + 1 && c[0] == b'c' && &c[1..] == register)
            {
                return true;
            }
        }
        k += 1;
    }
    false
}

pub(crate) fn escaped(text: &[u8], out: &mut [u8; ESCAPED]) -> usize {
    let mut n = 0;
    out[n] = b'"';
    n += 1;
    let mut i = 0;
    while i < text.len() && i < TEXT {
        let b = text[i];
        let e: &[u8] = match b {
            b'"' => b"\\\"",
            b'\\' => b"\\\\",
            7 => b"\\a",
            8 => b"\\b",
            9 => b"\\t",
            10 => b"\\n",
            13 => b"\\r",
            _ => b"",
        };
        if !e.is_empty() {
            out[n..n + e.len()].copy_from_slice(e);
            n += e.len();
        } else if b < 32 || b == 127 {
            out[n] = b'\\';
            out[n + 1] = b'x';
            out[n + 2] = HEX[(b >> 4) as usize];
            out[n + 3] = HEX[(b & 15) as usize];
            out[n + 4] = b';';
            n += 5;
        } else {
            out[n] = b;
            n += 1;
        }
        i += 1;
    }
    out[n] = b'"';
    n + 1
}

fn named(line: &Line, list: usize, name: &[u8]) -> Option<usize> {
    let mut seen = 0;
    let mut k = 0;
    while k < line.children(list) {
        let op = line.child(list, k);
        if line.text(line.child(op, 0)) != b"clobber" {
            if line.text(line.child(op, 2)) == name {
                return Some(seen);
            }
            seen += 1;
        }
        k += 1;
    }
    None
}

fn operand_line(line: &Line, list: usize, o: usize) -> usize {
    let mut seen = 0;
    let mut k = 0;
    while k < line.children(list) {
        let op = line.child(list, k);
        if line.text(line.child(op, 0)) != b"clobber" {
            if seen == o {
                return op;
            }
            seen += 1;
        }
        k += 1;
    }
    line.tokens()
}

fn put(t: &mut [u8; TEXT], n: &mut usize, bytes: &[u8]) -> bool {
    if *n + bytes.len() > TEXT {
        return false;
    }
    t[*n..*n + bytes.len()].copy_from_slice(bytes);
    *n += bytes.len();
    true
}
