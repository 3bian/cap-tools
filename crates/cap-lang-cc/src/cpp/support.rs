// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::lisp::{Lisp, NIL, Shape};
use super::state::{BY_LEASE, BY_POINTER, BY_VALUE, NO_PARAM, NONE, PARAMS, Reach, WARNINGS};
use crate::error::Error;
use crate::lex::token::Token;
use crate::parse::parser::Parser;
use cap_common::system::system::System;

pub const LINE: usize = 4096;

pub struct Line {
    pub bytes: [u8; LINE],
    pub length: usize,
    pub overflow: bool,
}

impl Line {
    pub fn new() -> Line {
        Line {
            bytes: [0; LINE],
            length: 0,
            overflow: false,
        }
    }

    pub fn put(&mut self, b: &[u8]) {
        if self.length + b.len() > LINE {
            self.overflow = true;
            return;
        }
        self.bytes[self.length..self.length + b.len()].copy_from_slice(b);
        self.length += b.len();
    }

    pub fn number(&mut self, v: u64) {
        let mut d = [0u8; 20];
        let n = cap_common::text::number::decimal(v, &mut d);
        self.put(&d[..n]);
    }

    pub fn get(&self) -> &[u8] {
        &self.bytes[..self.length]
    }

    pub fn clear(&mut self) {
        self.length = 0;
        self.overflow = false;
    }
}

impl Parser {
    pub(crate) fn cpp_long(&self) -> Error {
        Error::at(
            b"R010",
            &self.t,
            &[b"a C++ declaration or call is too long"],
        )
    }

    pub(crate) fn cpp_warn(&mut self, code: &'static [u8], at: &Token, parts: &[&[u8]]) {
        if self.cpp.warning_count == WARNINGS {
            self.cpp.warnings_dropped += 1;
            if self.cpp.instance != super::state::NONE {
                let slot = WARNINGS - 1 - ((self.cpp.warnings_dropped - 1) % 32);
                self.cpp.warnings[slot] = Error::at(code, at, parts);
            }
            return;
        }
        self.cpp.warnings[self.cpp.warning_count] = Error::at(code, at, parts);
        self.cpp.warning_count += 1;
    }

    pub(crate) fn cpp_copy(
        &mut self,
        system: &mut System,
        from: u64,
        to: u64,
        line: &mut Line,
    ) -> Result<(), Error> {
        let n = (to - from) as usize;
        if line.length + n > LINE {
            return Err(self.cpp_long());
        }
        let start = line.length;
        let mut done = 0;
        while done < n {
            let k = self.out.copy(
                system,
                from + done as u64,
                &mut line.bytes[start + done..start + n],
            )?;
            if k == 0 {
                break;
            }
            done += k;
        }
        line.length += n;
        Ok(())
    }

    pub(crate) fn cpp_keep(&mut self, system: &mut System, from: u64) -> Result<(u64, u64), Error> {
        let mut line = Line::new();
        let end = self.mark();
        self.cpp_copy(system, from, end, &mut line)?;
        self.out.truncate(from);
        self.cpp_put(system, line.get())
    }

    pub(crate) fn cpp_put(
        &mut self,
        system: &mut System,
        bytes: &[u8],
    ) -> Result<(u64, u64), Error> {
        let text = self.cpp.text()?;
        let start = text.length();
        text.add(system, bytes)?;
        Ok((start, text.length()))
    }

    pub(crate) fn cpp_get(
        &mut self,
        system: &mut System,
        range: (u64, u64),
        line: &mut Line,
    ) -> Result<(), Error> {
        let n = (range.1 - range.0) as usize;
        if line.length + n > LINE {
            return Err(self.cpp_long());
        }
        let start = line.length;
        let text = self.cpp.text()?;
        let mut done = 0;
        while done < n {
            let k = text.copy(
                system,
                range.0 + done as u64,
                &mut line.bytes[start + done..start + n],
            )?;
            if k == 0 {
                break;
            }
            done += k;
        }
        line.length += n;
        Ok(())
    }

    pub(crate) fn cpp_reach(&self, l: &Lisp, n: usize) -> (usize, Reach) {
        self.cpp_reach_depth(l, n, 0)
    }

    fn cpp_reach_depth(&self, l: &Lisp, n: usize, depth: usize) -> (usize, Reach) {
        if n == NIL || depth >= 8 {
            return (NONE, Reach::Plain);
        }
        if l.is(n, b"const") || l.is(n, b"volatile") {
            return self.cpp_reach_depth(l, l.nth(n, 1), depth);
        }
        if l.is(n, b"attributes") {
            return self.cpp_reach_depth(l, l.nth(n, 2), depth);
        }
        if l.is(n, b"struct") || l.is(n, b"union") {
            return self.cpp_reach_depth(l, l.nth(n, 1), depth);
        }
        if l.is(n, b"array") {
            let mut e = l.nth(n, 1);
            while l.is(e, b"const") || l.is(e, b"volatile") {
                e = l.nth(e, 1);
            }
            if e != NIL && l.shape(e) == Shape::Atom {
                let c = self.cpp_resolve_class_atom(l.bytes(e), depth);
                if c != NONE {
                    return (c, Reach::Array);
                }
            }
            return (NONE, Reach::Plain);
        }
        if l.shape(n) == Shape::Atom {
            let name = l.bytes(n);
            let c = self.cpp.class(name);
            if c != NONE {
                return (c, Reach::Value);
            }
            let td = self.cpp.typedef_by_full_name(name);
            if td != NONE {
                let mut tbuf = [0u8; super::state::TYPE];
                let tn = self.cpp.typedef_type(td, &mut tbuf);
                let mut t2 = Lisp::new();
                if let Some(root) = t2.read(&tbuf[..tn]) {
                    return self.cpp_reach_depth(&t2, root, depth + 1);
                }
            }
            return (NONE, Reach::Plain);
        }
        let (reach, mut inner) = if l.is(n, b"ptr") {
            (Reach::Pointer, l.nth(n, 1))
        } else if l.is(n, b"lease") {
            (Reach::Reference, l.nth(n, 2))
        } else if l.is(n, b"rref") {
            (Reach::Reference, l.nth(n, 1))
        } else if l.is(n, b"own") {
            (Reach::Own, l.nth(n, 1))
        } else {
            return (NONE, Reach::Plain);
        };
        loop {
            if l.is(inner, b"const") || l.is(inner, b"volatile") || l.is(inner, b"rref") {
                inner = l.nth(inner, 1);
            } else if l.is(inner, b"lease") {
                inner = l.nth(inner, 2);
            } else {
                break;
            }
        }
        let plain = if reach == Reach::Reference {
            Reach::Reference
        } else {
            Reach::Plain
        };
        if inner == NIL || l.shape(inner) != Shape::Atom {
            return (NONE, plain);
        }
        let c = self.cpp_resolve_class_atom(l.bytes(inner), depth);
        if c == NONE { (NONE, plain) } else { (c, reach) }
    }

    fn cpp_resolve_class_atom(&self, name: &[u8], depth: usize) -> usize {
        let c = self.cpp.class(name);
        if c != NONE || depth >= 8 {
            return c;
        }
        let td = self.cpp.typedef_by_full_name(name);
        if td == NONE {
            return NONE;
        }
        let mut tbuf = [0u8; super::state::TYPE];
        let tn = self.cpp.typedef_type(td, &mut tbuf);
        let mut t2 = Lisp::new();
        if let Some(mut x) = t2.read(&tbuf[..tn]) {
            while t2.is(x, b"const") || t2.is(x, b"volatile") {
                x = t2.nth(x, 1);
            }
            if x != NIL && t2.shape(x) == Shape::Atom {
                return self.cpp_resolve_class_atom(t2.bytes(x), depth + 1);
            }
        }
        NONE
    }

    pub(crate) fn cpp_word(&self) -> ([u8; 64], usize) {
        let mut w = [0u8; 64];
        let n = if self.t.length <= 64 {
            self.t.length
        } else {
            0
        };
        w[..n].copy_from_slice(&self.pp.text[..n]);
        (w, n)
    }

    pub(crate) fn cpp_is(&self, word: &[u8]) -> bool {
        self.t.kind == crate::lex::kind::Kind::Identifier && self.text() == word
    }

    pub(crate) fn cpp_noexcept(&mut self, system: &mut System) -> Result<bool, Error> {
        if !self.cpp_is(b"noexcept") {
            return Ok(false);
        }
        self.advance(system)?;
        let mut is_noexcept = true;
        if self.is(b"(") {
            self.advance(system)?;
            if self.cpp_is(b"false") {
                is_noexcept = false;
            }
            self.cpp_skip_until(system, b")", b")")?;
            self.expect(system, b")")?;
        }
        if is_noexcept && self.scope.depth == 0 {
            self.cpp.fn_noexcept = true;
        }
        Ok(true)
    }

    pub(crate) fn cpp_colons(&self) -> bool {
        self.is(b":") && !self.t.space && self.cpp.after_colon
    }

    pub(crate) fn cpp_not_covered(&self, what: &[u8]) -> Error {
        Error::at(
            b"X005",
            &self.t,
            &[
                what,
                b" are not in the covered C++ subset (specification section 11.4)",
            ],
        )
    }

    pub(crate) fn cpp_temporary(&mut self, prefix: &[u8], line: &mut Line) {
        self.cpp.temporaries += 1;
        line.put(prefix);
        line.number(self.cpp.temporaries);
    }
}

pub fn references(l: &Lisp, params: usize) -> (u32, u32) {
    let mut refs = 0u32;
    let mut reads = 0u32;
    if params == NIL || l.shape(params) != Shape::Vector {
        return (0, 0);
    }
    let mut p = l.first(params);
    let mut i = 0;
    while p != NIL && i < 32 {
        let (ty, next) = super::lisp::parameter(l, p);
        if ty != NIL && l.is(ty, b"lease") {
            refs |= 1 << i;
            if l.bytes(l.nth(ty, 1)) == b"read" {
                reads |= 1 << i;
            }
        }
        p = next;
        i += 1;
    }
    (refs, reads)
}

pub fn references_with_rref(l: &Lisp, params: usize) -> (u32, u32) {
    let mut refs = 0u32;
    let mut reads = 0u32;
    if params == NIL || l.shape(params) != Shape::Vector {
        return (0, 0);
    }
    let mut p = l.first(params);
    let mut i = 0;
    while p != NIL && i < 32 {
        let (ty, next) = super::lisp::parameter(l, p);
        if ty != NIL && l.is(ty, b"lease") {
            refs |= 1 << i;
            if l.bytes(l.nth(ty, 1)) == b"read" {
                reads |= 1 << i;
            }
        } else if ty != NIL && l.is(ty, b"rref") {
            refs |= 1 << i;
        }
        p = next;
        i += 1;
    }
    (refs, reads)
}

impl Parser {
    fn parameter_class(&self, l: &Lisp, ty: usize) -> u32 {
        let (kind, mut inner) = if ty == NIL {
            return NO_PARAM;
        } else if l.is(ty, b"ptr") {
            (BY_POINTER, l.nth(ty, 1))
        } else if l.is(ty, b"lease") {
            (BY_LEASE, l.nth(ty, 2))
        } else if l.is(ty, b"rref") {
            (BY_LEASE, l.nth(ty, 1))
        } else {
            (BY_VALUE, ty)
        };
        while l.is(inner, b"const") || l.is(inner, b"volatile") {
            inner = l.nth(inner, 1);
        }
        if inner == NIL || l.shape(inner) != Shape::Atom {
            return NO_PARAM;
        }
        let c = self.class_through(l.bytes(inner));
        if c == NONE {
            return NO_PARAM;
        }
        c as u32 | (kind << 24)
    }

    pub(crate) fn parameter_classes(&self, l: &Lisp, params: usize) -> [u32; PARAMS] {
        let mut out = [NO_PARAM; PARAMS];
        if params == NIL || l.shape(params) != Shape::Vector {
            return out;
        }
        let mut p = l.first(params);
        let mut i = 0;
        while p != NIL && i < PARAMS {
            let (ty, next) = super::lisp::parameter(l, p);
            out[i] = self.parameter_class(l, ty);
            p = next;
            i += 1;
        }
        out
    }

    pub(crate) fn base_steps(&self, from: usize, to: usize) -> usize {
        let mut c = from;
        let mut k = 0;
        while c != NONE && c != to {
            c = self.cpp.class_at(c).base;
            k += 1;
        }
        if c == NONE { 0 } else { k }
    }

    pub(crate) fn base_path(
        &self,
        from: usize,
        to: usize,
        path: &mut [u8; 16],
        depth: usize,
    ) -> usize {
        if from == NONE || from == to || depth >= 16 {
            return 0;
        }
        let cl = self.cpp.class_at(from);
        let count = if cl.base_count > 0 {
            cl.base_count
        } else if cl.base != NONE {
            1
        } else {
            0
        };
        let mut i = 0;
        while i < count {
            let b = if cl.base_count > 0 {
                cl.bases[i]
            } else {
                cl.base
            };
            if b == to {
                path[depth] = i as u8;
                return depth + 1;
            }
            if b != NONE {
                path[depth] = i as u8;
                let found = self.base_path(b, to, path, depth + 1);
                if found > 0 {
                    return found;
                }
            }
            i += 1;
        }
        0
    }

    pub(crate) fn upcast(
        &mut self,
        system: &mut System,
        start: u64,
        target: u32,
    ) -> Result<(), Error> {
        let o = self.cpp.operand;
        if target == NO_PARAM || o.at != start || o.end != self.mark() || o.class == NONE {
            return Ok(());
        }
        let to = (target & 0x00ff_ffff) as usize;
        let kind = target >> 24;
        let mut path = [0u8; 16];
        let steps = self.base_path(o.class, to, &mut path, 0);
        if steps == 0 {
            return Ok(());
        }
        let pointer = kind == BY_POINTER && o.reach == Reach::Pointer;
        let object = kind != BY_POINTER && (o.reach == Reach::Value || o.reach == Reach::Reference);
        if !pointer && !object {
            return Ok(());
        }
        if pointer {
            let mut text = Line::new();
            let end = self.mark();
            self.cpp_copy(system, start, end, &mut text)?;
            let t = text.get();
            if !text.overflow && t.len() > 10 && &t[..9] == b"(addr-of " {
                let mut line = Line::new();
                line.put(b"(addr-of ");
                let mut k = 0;
                while k < steps {
                    line.put(b"(field ");
                    k += 1;
                }
                line.put(&t[9..t.len() - 1]);
                let mut cur = o.class;
                k = 0;
                while k < steps {
                    let bidx = path[k] as usize;
                    let cl = self.cpp.class_at(cur);
                    line.put(b" ");
                    put_base_field_name(&cl, bidx, &mut line);
                    line.put(b")");
                    cur = if cl.base_count > 0 {
                        cl.bases[bidx]
                    } else {
                        cl.base
                    };
                    k += 1;
                }
                line.put(b")");
                if line.overflow {
                    return Err(self.cpp_long());
                }
                self.out.truncate(start);
                self.write(system, line.get())?;
                self.cpp.operand = super::state::Operand {
                    at: start,
                    end: self.mark(),
                    class: to,
                    reach: o.reach,
                };
                return Ok(());
            }
        }
        let mut front = Line::new();
        let mut back = Line::new();
        if pointer {
            front.put(b"(addr-of ");
        }
        let mut cur = o.class;
        let mut k = 0;
        while k < steps {
            front.put(b"(field ");
            let bidx = path[k] as usize;
            let cl = self.cpp.class_at(cur);
            back.put(b" ");
            put_base_field_name(&cl, bidx, &mut back);
            back.put(b")");
            cur = if cl.base_count > 0 {
                cl.bases[bidx]
            } else {
                cl.base
            };
            k += 1;
        }
        if pointer {
            front.put(b"(deref ");
            let mut b = Line::new();
            b.put(b")");
            b.put(back.get());
            b.put(b")");
            back = b;
        }
        self.wrap(system, start, front.get())?;
        self.write(system, back.get())?;
        self.cpp.operand = super::state::Operand {
            at: start,
            end: self.mark(),
            class: to,
            reach: o.reach,
        };
        Ok(())
    }
}

pub(crate) fn put_base_field_name(cl: &super::state::Class, bidx: usize, out: &mut Line) {
    if bidx < super::state::BASES && cl.virtual_bases & (1u16 << bidx) != 0 {
        out.put(b"__vbase_");
        out.number(bidx as u64);
    } else if bidx == 0 {
        out.put(b"__base");
    } else {
        out.put(b"__base_");
        out.number(bidx as u64);
    }
}

pub(crate) struct Snapshot {
    depth: usize,
    undo_mark: u64,
    numbers: [usize; 16],
    flags: [bool; 5],
    direct_arguments: (u64, u64),
    record_depth: u32,
    tables: [usize; 16],
    completed_count: usize,
    written_log_count: usize,
    forwards: usize,
}

impl Parser {
    pub(crate) fn cpp_snapshot(&self) -> Snapshot {
        let c = &self.cpp;
        Snapshot {
            depth: self.scope.depth,
            undo_mark: self.scope.mark(),
            numbers: [
                c.block_count,
                c.namespace,
                c.arguments_of,
                c.method,
                c.class,
                c.instance,
                c.making,
                c.generic_owner,
                c.function_depth,
                c.member_typedef,
                c.scoped_enum,
                c.enum_owner,
                c.declaring_count,
                c.pattern_count,
                c.full_count,
                c.temp_count,
            ],
            flags: [
                c.recording,
                c.generic,
                c.dependent,
                c.member_of_type,
                c.direct,
            ],
            direct_arguments: c.arguments,
            record_depth: c.record_depth,
            tables: [
                c.class_enumerator_count,
                c.class_count,
                c.member_count,
                c.function_count,
                c.template_count,
                c.instance_count,
                c.variable_count,
                c.namespace_count,
                c.open_count,
                c.using_count,
                c.c_count,
                c.typedef_count,
                c.global_count,
                c.tag_count,
                c.left_out_count,
                c.poisoned_count,
            ],
            completed_count: c.completed_count,
            written_log_count: c.written_log_count,
            forwards: c.forwards,
        }
    }

    pub(crate) fn cpp_restore(&mut self, system: &mut System, s: &Snapshot) -> Result<(), Error> {
        while self.scope.depth > s.depth {
            self.scope.leave(system)?;
        }
        self.scope.rewind(system, s.undo_mark)?;
        let c = &mut self.cpp;
        [
            c.block_count,
            c.namespace,
            c.arguments_of,
            c.method,
            c.class,
            c.instance,
            c.making,
            c.generic_owner,
            c.function_depth,
            c.member_typedef,
            c.scoped_enum,
            c.enum_owner,
            c.declaring_count,
            c.pattern_count,
            c.full_count,
            c.temp_count,
        ] = s.numbers;
        [
            c.recording,
            c.generic,
            c.dependent,
            c.member_of_type,
            c.direct,
        ] = s.flags;
        c.arguments = s.direct_arguments;
        c.record_depth = s.record_depth;
        let prev_completed = s.completed_count;
        let cur_completed = c.completed_count;
        let old_classes = s.tables[1];
        let mut j = cur_completed;
        while j > prev_completed {
            j -= 1;
            let ci = c.completed_classes[j] as usize;
            if ci < old_classes {
                let mut cl = c.class_at(ci);
                cl.complete = false;
                cl.forward = c.completed_forward[j];
                cl.constructor = super::state::NONE;
                cl.destructor = false;
                cl.user_destructor = false;
                cl.base = super::state::NONE;
                cl.base_count = 0;
                cl.slots = 0;
                cl.vptr = false;
                cl.polymorphic = false;
                cl.copyable = false;
                cl.construct = false;
                cl.friends = (0, 0);
                c.set_class(ci, &cl);
            }
        }
        c.completed_count = prev_completed;
        let prev_written = s.written_log_count;
        let cur_written = c.written_log_count;
        let old_members = s.tables[2];
        let mut wj = cur_written;
        while wj > prev_written {
            wj -= 1;
            let mi = c.written_members[wj] as usize;
            if mi < old_members {
                let mut m = c.member_at(mi);
                m.written = false;
                c.set_member(mi, &m);
            }
        }
        c.written_log_count = prev_written;
        c.forwards = s.forwards;
        [
            c.class_enumerator_count,
            c.class_count,
            c.member_count,
            c.function_count,
            c.template_count,
            c.instance_count,
            c.variable_count,
            c.namespace_count,
            c.open_count,
            c.using_count,
            c.c_count,
            c.typedef_count,
            c.global_count,
            c.tag_count,
            c.left_out_count,
            c.poisoned_count,
        ] = s.tables;
        Ok(())
    }
}
