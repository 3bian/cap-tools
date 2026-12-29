// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::parse::name::Name;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::lisp::{Lisp, NIL, Shape};
use super::mangle::Mangler;
use super::state::{
    BY_LEASE, BY_POINTER, BY_VALUE, FUNCTIONS, Found, Function, NAME, NONE, Reach, Role, TAGS,
    TYPE, USING_STEPS, VARIABLES, Variable, keep,
};
use super::support::Line;

pub const FORWARD: &[u8] = b"__auto_forward";

impl Parser {
    pub fn reference(&mut self, system: &mut System, c: u64) -> Result<(u64, u64), Error> {
        if self.is(b"&&") {
            let mut word = [0u8; 12];
            let n = self.out.copy(system, c, &mut word)?;
            let end = self.mark();
            let is_auto = n == 11 && end == c + 11 && &word[..11] == b"__auto_type";
            if !is_auto {
                self.advance(system)?;
                self.wrap(system, c, b"(rref ")?;
                self.write(system, b")")?;
                return Ok((6, self.mark() - c));
            }
            if self.cpp.lambda_parameters {
                self.out.truncate(c);
                self.write(system, FORWARD)?;
            }
            self.advance(system)?;
        } else {
            self.expect(system, b"&")?;
        }
        let mut head = [0u8; 7];
        let n = self.out.copy(system, c, &mut head)?;
        let prefix = if n == 7 && &head == b"(const " {
            let end = self.mark();
            self.out.remove(system, end - 1, end)?;
            self.out.remove(system, c, c + 7)?;
            self.wrap(system, c, b"(lease read ")?;
            self.cpp.ref_shrink += 8;
            12
        } else {
            self.wrap(system, c, b"(lease write ")?;
            13
        };
        self.write(system, b")")?;
        Ok((prefix, self.mark() - c))
    }

    pub fn standard_type(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        if !self.is_name() {
            return Err(self.expected(b"a name in `std`"));
        }
        let (w, n) = self.cpp_word();
        if &w[..n] == b"coroutine_handle" {
            self.advance(system)?;
            self.expect(system, b"<")?;
            if self.is(b">") || self.is(b">>") {
                self.close_angle(system)?;
                return self.write(system, b"(ptr void)");
            }
            self.write(system, b"(ptr ")?;
            self.type_name(system)?;
            self.close_angle(system)?;
            return self.write(system, b")");
        }
        let head: &[u8] = match &w[..n] {
            b"unique_ptr" => b"(own ",
            b"shared_ptr" => b"(shared ",
            b"weak_ptr" => b"(weak ",
            _ => {
                return Err(Error::at(
                    b"X005",
                    &self.t,
                    &[
                        b"`std::",
                        &w[..n],
                        b"` is not in the covered C++ subset (specification section 11.4)",
                    ],
                ));
            }
        };
        self.advance(system)?;
        self.expect(system, b"<")?;
        self.write(system, head)?;
        self.type_name(system)?;
        self.close_angle(system)?;
        self.write(system, b")")
    }

    pub(crate) fn class_nested(&self, c: usize, line: &mut Line) {
        let t = self.cpp.typedefs();
        let mut m = Mangler::new();
        m.out.put(b"cxx/_ZN");
        let cls = self.cpp.class_at(c);
        let lisp = cls.lisp();
        m.class_of(lisp, &t);
        if m.unknown || m.out.overflow {
            let mut h: u64 = 0xcbf2_9ce4_8422_2325;
            let mut i = 0usize;
            while i < lisp.len() {
                h ^= lisp[i] as u64;
                h = h.wrapping_mul(0x0000_0100_0000_01b3);
                i += 1;
            }
            const HEX: &[u8; 16] = b"0123456789abcdef";
            let mut tag = [0u8; 20];
            tag[0] = b'c';
            tag[1] = b'l';
            tag[2] = b's';
            tag[3] = b'_';
            let mut k = 0usize;
            while k < 16 {
                tag[4 + k] = HEX[((h >> (60 - k * 4)) & 0xf) as usize];
                k += 1;
            }
            line.put(b"cxx/_ZN20");
            line.put(&tag);
            return;
        }
        line.put(m.out.get());
    }

    pub(crate) fn close_angle(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b">>") {
            self.t.length = 1;
            self.t.column += 1;
            self.pp.text[0] = b'>';
            return Ok(());
        }
        if self.is(b">>=") {
            self.t.length = 2;
            self.t.column += 1;
            self.pp.text[0] = b'>';
            self.pp.text[1] = b'=';
            return Ok(());
        }
        self.expect(system, b">")
    }

    pub(crate) fn constructor_name(
        &mut self,
        system: &mut System,
        c: usize,
        line: &mut Line,
    ) -> Result<(), Error> {
        let _ = system;
        let k = self.cpp_constructor(c);
        if k != NONE {
            self.cpp.mark_member_used(k);
            self.cpp_member_callee(system, k, line)?;
            return Ok(());
        }
        if !self.generic_special(c, b"", line) {
            self.class_nested(c, line);
            line.put(b"C1Ev");
        }
        Ok(())
    }

    fn cpp_anonymous_tag(&self, tag: &[u8]) -> bool {
        tag.starts_with(b"anonymous-")
    }

    pub(crate) fn cpp_body(&mut self, system: &mut System, c: u64) -> Result<(), Error> {
        let mut line = Line::new();
        let end = self.mark();
        self.cpp_copy(system, c, end, &mut line)?;
        self.cpp.minimum_stack = 0;
        let ms_tag: &[u8] = b":cheriot_minimum_stack ";
        if let Some(pos) = find(line.get(), ms_tag) {
            let b = line.get();
            let mut k = pos + ms_tag.len();
            while k < b.len() && b[k] == b' ' {
                k += 1;
            }
            if k < b.len() && (b[k].is_ascii_alphabetic() || b[k] == b'_') {
                let start = k;
                while k < b.len()
                    && (b[k].is_ascii_alphanumeric()
                        || b[k] == b'_'
                        || b[k] == b'/'
                        || b[k] == b'.')
                {
                    k += 1;
                }
                let cname = &b[start..k];
                if let Ok(cid) = self.pp.intern(system, cname) {
                    let mut ci = self.cpp.evaluation.constant_count;
                    while ci > 0 {
                        ci -= 1;
                        if self.cpp.evaluation.constants[ci].name == cid {
                            self.cpp.minimum_stack =
                                self.cpp.evaluation.constants[ci].value.v as u64;
                            break;
                        }
                    }
                }
            } else {
                while k < b.len() && !b[k].is_ascii_digit() && b[k] != b',' && b[k] != b'}' {
                    k += 1;
                }
                let mut val = 0u64;
                while k < b.len() && b[k].is_ascii_digit() {
                    val = val.wrapping_mul(10).wrapping_add((b[k] - b'0') as u64);
                    k += 1;
                }
                self.cpp.minimum_stack = val;
            }
        }
        line.put(b")");
        let mut l = Lisp::new();
        let form = match l.read(line.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = parameters_of(&l, form);
        let result = if params == NIL { NIL } else { l.next(params) };
        self.cpp_parameters(system, &l, params, result)?;
        self.cpp_constexpr_function(system, &l, form, params, result)
    }

    fn cpp_body_assigns_this(
        &mut self,
        system: &mut System,
        c: usize,
        body: (u64, u64),
        fields: &[usize],
        depth: usize,
    ) -> Result<bool, Error> {
        if depth > 2 || body.1 <= body.0 {
            return Ok(false);
        }
        let fdepth = self.cpp_replay(system, body.0, body.1, NONE)?;
        let mut mask = 0u32;
        let mut saw_this_assign = false;
        let mut delegate_body = (0u64, 0u64);
        let mut prev_was_arrow = false;
        let mut prev_was_eq = false;
        while self.cpp.frame_count > fdepth && self.t.kind != Kind::End {
            if self.is(b"->") {
                prev_was_arrow = true;
                prev_was_eq = false;
            } else if self.is(b"=") {
                prev_was_eq = true;
                prev_was_arrow = false;
            } else if self.t.kind == Kind::Identifier {
                let w = self.text();
                if w == b"this" {
                    if prev_was_eq {
                        saw_this_assign = true;
                    }
                } else if prev_was_arrow && delegate_body.1 == 0 {
                    let (m, _) = self.cpp.member(c, w);
                    if m != NONE {
                        let mm = self.cpp.member_at(m);
                        if mm.role == Role::Method && mm.body.1 > mm.body.0 {
                            delegate_body = mm.body;
                        }
                    }
                } else {
                    let mut fi = 0usize;
                    while fi < fields.len() {
                        if self.cpp.member_at(fields[fi]).name() == w {
                            mask |= 1u32 << fi;
                        }
                        fi += 1;
                    }
                }
                prev_was_arrow = false;
                prev_was_eq = false;
            } else {
                prev_was_arrow = false;
                prev_was_eq = false;
            }
            self.advance(system)?;
        }
        self.cpp_abandon(system, fdepth)?;
        let all_mask = (1u32 << fields.len()) - 1;
        if saw_this_assign && mask == all_mask {
            return Ok(true);
        }
        if delegate_body.1 > delegate_body.0 {
            return self.cpp_body_assigns_this(system, c, delegate_body, fields, depth + 1);
        }
        Ok(false)
    }

    pub(crate) fn cpp_chosen_constructor(
        &mut self,
        system: &mut System,
        k: usize,
        direct: bool,
    ) -> Result<Option<usize>, Error> {
        if k == NONE || self.cpp.overloads(k).count < 2 {
            return Ok(None);
        }
        if !direct {
            self.cpp.argument_count = 0;
            self.cpp.argument_types.clear();
        }
        let chosen = self.cpp_chosen_overload(system, k)?;
        Ok(if chosen == NONE { None } else { Some(chosen) })
    }

    pub(crate) fn cpp_class_constant_write(
        &mut self,
        system: &mut System,
        c: usize,
        name: &[u8],
    ) -> Result<(), Error> {
        let m = self.mark();
        let i = self.cpp.class_constant(c, name);
        let mut line = Line::new();
        let mut ty_span = (0u64, 0u64);
        if i == NONE {
            let cl = self.cpp.class_at(c);
            line.put(cl.lisp());
            line.put(b".");
            line.put(name);
        } else {
            let e = self.cpp.class_enum_at(i);
            ty_span = e.ty;
            if e.symbol != (0, 0) {
                self.cpp_get(system, e.symbol, &mut line)?;
            } else {
                let ecl = self.cpp.class_at(e.class);
                line.put(ecl.lisp());
                line.put(b".");
                line.put(name);
            }
        }
        self.cpp_write_line(system, &line)?;
        if ty_span.1 > ty_span.0 {
            let mut ty = Line::new();
            self.cpp_get(system, ty_span, &mut ty)?;
            let mut tl = Lisp::new();
            if let Some(n) = tl.read(ty.get()) {
                let (vc, vr) = self.cpp_reach(&tl, n);
                if vc != NONE {
                    self.cpp_operand(m, vc, vr);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn cpp_class_enumerator(&self, c: usize, name: &[u8]) -> bool {
        self.cpp.class_constant(c, name) != NONE
    }

    fn cpp_class_scoped_ahead(&mut self, system: &mut System, c: usize) -> Result<usize, Error> {
        self.advance(system)?;
        if !self.is(b":") {
            return Ok(NONE);
        }
        self.advance(system)?;
        if !self.is(b":") {
            return Ok(NONE);
        }
        self.advance(system)?;
        if !self.is_name() {
            return Ok(NONE);
        }
        let found = self.cpp_class_tag(c);
        if found == NONE
            || self.cpp.tags[found].1 != b"enum."
            || !self.cpp_enumerator_name_ahead(system)?
        {
            return Ok(NONE);
        }
        Ok(found)
    }

    pub(crate) fn cpp_class_scoped_enumerator(
        &mut self,
        system: &mut System,
        c: usize,
    ) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let ahead = self.cpp_class_scoped_ahead(system, c);
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        let i = ahead?;
        if i == NONE {
            return Ok(false);
        }
        self.advance(system)?;
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        self.cpp_scoped_enumerator_use(system, Found::Tag(i))
    }

    pub(crate) fn cpp_class_tag(&self, c: usize) -> usize {
        let mut found = NONE;
        let mut i = 0;
        while i < self.cpp.tag_count {
            let (t, _, n) = self.cpp.tags[i];
            if self.cpp.tag_classes[i] == c && &t[..n] == self.text() {
                found = i;
            }
            i += 1;
        }
        found
    }

    pub(crate) fn cpp_constructed(
        &mut self,
        system: &mut System,
        name: &Name,
    ) -> Result<(), Error> {
        let direct = self.cpp.direct;
        self.cpp.direct = false;
        let direct_full = self.cpp.direct_full;
        self.cpp.direct_full = false;
        let copying = self.cpp.copying;
        self.cpp.copying = false;
        if self.scope.depth == 0 || !name.given || self.cpp.initialized {
            if direct_full && self.cpp.full_count > 0 {
                self.cpp.full_count -= 1;
                self.cpp.temp_count = self.cpp.fulls[self.cpp.full_count].first;
            }
            return Ok(());
        }
        let v = self.cpp.variable_count;
        if v == 0 {
            if direct_full && self.cpp.full_count > 0 {
                self.cpp.full_count -= 1;
                self.cpp.temp_count = self.cpp.fulls[self.cpp.full_count].first;
            }
            return Ok(());
        }
        let var = self.cpp.variables[v - 1];
        if var.reach != Reach::Value {
            if direct_full && self.cpp.full_count > 0 {
                self.cpp.full_count -= 1;
                self.cpp.temp_count = self.cpp.fulls[self.cpp.full_count].first;
            }
            return Ok(());
        }
        let class = self.cpp.class_at(var.class);
        if !class.construct && !direct {
            if direct_full && self.cpp.full_count > 0 {
                self.cpp.full_count -= 1;
                self.cpp.temp_count = self.cpp.fulls[self.cpp.full_count].first;
            }
            return Ok(());
        }
        let mut line = Line::new();
        let mut k = self.cpp_constructor(var.class);
        let mut instantiated_ctor = false;
        if direct
            && !copying
            && self.cpp.argument_count > 0
            && (k == NONE
                || self.cpp.member_at(k).deleted
                || self.cpp.member_at(k).template != NONE)
            && let Some(chosen_k2) =
                self.cpp_instantiate_constructor(system, var.class, &name.token, true)?
        {
            self.cpp.mark_member_used(chosen_k2);
            k = chosen_k2;
            instantiated_ctor = true;
        } else if !copying
            && (!direct || self.cpp.argument_count == 0)
            && (k == NONE || self.cpp.member_at(k).template != NONE)
            && self.cpp_chosen_constructor(system, k, false)?.is_none()
        {
            let saved_argc = self.cpp.argument_count;
            let mut saved_types = Line::new();
            saved_types.put(self.cpp.argument_types.get());
            self.cpp.argument_count = 0;
            self.cpp.argument_types.clear();
            let inst_res =
                self.cpp_instantiate_constructor(system, var.class, &name.token, false)?;
            self.cpp.argument_count = saved_argc;
            self.cpp.argument_types.clear();
            self.cpp.argument_types.put(saved_types.get());
            if let Some(chosen_k2) = inst_res {
                self.cpp.mark_member_used(chosen_k2);
                k = chosen_k2;
                instantiated_ctor = true;
            }
        }
        if direct
            && !copying
            && self.cpp.argument_count == 1
            && self.cpp.arguments.1 > self.cpp.arguments.0
        {
            let mut same_class = false;
            let mut at_l = Lisp::new();
            if let Some(mut at_n) = at_l.read(self.cpp.argument_types.get()) {
                loop {
                    if at_l.is(at_n, b"const") || at_l.is(at_n, b"volatile") {
                        at_n = at_l.nth(at_n, 1);
                    } else if at_l.is(at_n, b"lease") {
                        at_n = at_l.nth(at_n, 2);
                    } else {
                        break;
                    }
                }
                if at_n != NIL && at_l.bytes(at_n) == class.lisp() {
                    same_class = true;
                }
            }
            if !same_class {
                let mut text = Line::new();
                self.cpp_get(system, self.cpp.arguments, &mut text)?;
                if let Ok(vid) = self.pp.intern(system, text.get()) {
                    let vi = self.cpp.variable(vid, self.scope.depth);
                    if vi != NONE && self.cpp.variables[vi].class == var.class {
                        same_class = true;
                    }
                }
            }
            if same_class {
                let mut text = Line::new();
                self.cpp_get(system, self.cpp.arguments, &mut text)?;
                let mut target_sym = Line::new();
                if var.static_symbol.1 > var.static_symbol.0 {
                    self.cpp_get(system, var.static_symbol, &mut target_sym)?;
                } else {
                    target_sym.put(name.spelling());
                }
                if self.user_copy(var.class, false) != NONE || class.destructor {
                    line.put(b"\n(call ");
                    self.copy_name(system, var.class, false, &mut line)?;
                    line.put(b" (addr-of ");
                    line.put(target_sym.get());
                    line.put(b") (borrow ");
                    line.put(text.get());
                    line.put(b"))");
                } else {
                    line.put(b"\n(set! ");
                    line.put(target_sym.get());
                    line.put(b" ");
                    line.put(text.get());
                    line.put(b")");
                }
                if line.overflow {
                    return Err(self.cpp_long());
                }
                self.write(system, b"\n")?;
                if direct_full && self.cpp.full_count > 0 {
                    let fc = self.cpp.full_count - 1;
                    self.cpp.fulls[fc].at = self.mark();
                }
                self.write(system, &line.get()[1..])?;
                if direct_full {
                    self.cpp_full_close(system, false)?;
                }
                return Ok(());
            }
        }
        if direct
            && !copying
            && self.cpp.argument_count >= 2
            && self.cpp.arguments.1 > self.cpp.arguments.0
            && self.cpp_chosen_constructor(system, k, direct)?.is_none()
            && let Some((il_ctor, il_cls, elem_ty)) =
                self.find_initializer_list_ctor(system, var.class)?
        {
            let argc = self.cpp.argument_count;
            let mut text = Line::new();
            self.cpp_get(system, self.cpp.arguments, &mut text)?;
            let mut target_sym = Line::new();
            if var.static_symbol.1 > var.static_symbol.0 {
                self.cpp_get(system, var.static_symbol, &mut target_sym)?;
            } else {
                target_sym.put(name.spelling());
            }
            self.cpp.temporaries += 1;
            let arr_num = self.cpp.temporaries;
            let mut arr_name = Line::new();
            arr_name.put(b"__cap_il.");
            arr_name.number(arr_num);
            line.put(b"\n(local ");
            line.put(arr_name.get());
            line.put(b" (array ");
            line.put(elem_ty.get());
            line.put(b" ");
            line.number(argc as u64);
            line.put(b") [");
            line.put(text.get());
            line.put(b"])\n(call ");
            line.put(self.cpp.member_at(il_ctor).mangled());
            line.put(b" (addr-of ");
            line.put(target_sym.get());
            line.put(b") (make ");
            line.put(self.cpp.class_at(il_cls).lisp());
            line.put(b" {:__begin_ (addr-of (index ");
            line.put(arr_name.get());
            line.put(b" 0)), :__size_ (the size_t ");
            line.number(argc as u64);
            line.put(b")}))");
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.cpp.mark_member_used(il_ctor);
            self.write(system, b"\n")?;
            if direct_full && self.cpp.full_count > 0 {
                let fc = self.cpp.full_count - 1;
                self.cpp.fulls[fc].at = self.mark();
            }
            self.write(system, &line.get()[1..])?;
            if direct_full {
                self.cpp_full_close(system, false)?;
            }
            return Ok(());
        }
        let mut chosen_default = None;
        if !copying && !instantiated_ctor && (!direct || self.cpp.argument_count == 0) && k != NONE
        {
            chosen_default = self.cpp_chosen_constructor(system, k, false)?;
            let no_zero_arg = chosen_default.is_none()
                && (self.cpp.overloads(k).count >= 2
                    || self.cpp_is_copy_constructor(k)
                    || self.cpp_is_move_constructor(k));
            if no_zero_arg {
                if direct_full {
                    self.cpp_full_close(system, false)?;
                }
                return Ok(());
            }
        }
        line.put(b"\n(call ");
        if copying {
            self.copy_name(system, var.class, false, &mut line)?;
        } else if instantiated_ctor {
            line.put(self.cpp.member_at(k).mangled());
        } else if let Some(chosen) = chosen_default {
            k = chosen;
            self.cpp.mark_member_used(k);
            line.put(self.cpp.member_at(k).mangled());
        } else if direct && k != NONE && self.cpp_overloads_differ(system, k)? {
            k = self.cpp_choose_member(system, k)?;
            self.cpp.mark_member_used(k);
            line.put(self.cpp.member_at(k).mangled());
        } else if let Some(chosen) = self.cpp_chosen_constructor(system, k, direct)? {
            k = chosen;
            self.cpp.mark_member_used(k);
            line.put(self.cpp.member_at(k).mangled());
        } else {
            self.constructor_name(system, var.class, &mut line)?;
        }
        line.put(b" (addr-of ");
        if var.static_symbol.1 > var.static_symbol.0 {
            let mut ssym = Line::new();
            self.cpp_get(system, var.static_symbol, &mut ssym)?;
            line.put(ssym.get());
        } else {
            line.put(name.spelling());
        }
        line.put(b")");
        if direct && self.cpp.arguments.1 > self.cpp.arguments.0 {
            if class.constructor == NONE && !copying {
                return Err(Error::at(
                    b"X006",
                    &name.token,
                    &[b"no constructor of `", class.name(), b"` takes arguments"],
                ));
            }
            line.put(b" ");
            let a = self.cpp.arguments;
            let mut text = Line::new();
            self.cpp_get(system, a, &mut text)?;
            let (refs, reads) = if k != NONE && !copying {
                (
                    self.cpp.member_at(k).references,
                    self.cpp.member_at(k).reads,
                )
            } else {
                (0, 0)
            };
            super::choose::borrowed(
                text.get(),
                &self.cpp.argument_bounds,
                self.cpp.argument_count,
                refs,
                reads,
                &mut line,
            );
        }
        if k != NONE && !copying {
            let given = if direct { self.cpp.argument_count } else { 0 };
            let signature = self.cpp.member_at(k).signature;
            let defaults = self.cpp_defaults_into(system, signature, given, &mut line)?;
            if defaults > 0 {
                let mut marked = Line::new();
                marked.put(b"\n");
                super::choose::defaults_meta(defaults, &mut marked);
                marked.put(&line.get()[1..]);
                line = marked;
            }
        }
        line.put(b")");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, b"\n")?;
        if direct_full && self.cpp.full_count > 0 {
            let fc = self.cpp.full_count - 1;
            self.cpp.fulls[fc].at = self.mark();
        }
        self.write(system, &line.get()[1..])?;
        if direct_full {
            self.cpp_full_close(system, false)?;
        }
        Ok(())
    }

    pub(crate) fn cpp_constructor(&self, c: usize) -> usize {
        let k = self.cpp.class_at(c).constructor;
        if k == NONE || (!self.cpp_is_copy_constructor(k) && !self.cpp_is_move_constructor(k)) {
            return k;
        }
        let found = self.cpp.overloads(k);
        let mut i = 0;
        while i < found.count {
            if !self.cpp_is_copy_constructor(found.found[i])
                && !self.cpp_is_move_constructor(found.found[i])
            {
                return found.found[i];
            }
            i += 1;
        }
        k
    }

    pub(crate) fn cpp_declared(
        &mut self,
        system: &mut System,
        name: &Name,
        c: u64,
        end: u64,
        s: &Specifiers,
    ) -> Result<(), Error> {
        if self.cpp.qualified.found {
            let mut line = Line::new();
            self.cpp_copy(system, c, end, &mut line)?;
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.cpp.qualified.signature = self.cpp_put(system, line.get())?;
            return Ok(());
        }
        self.cpp_qualified(system, name)?;
        let mut line = Line::new();
        self.cpp_copy(system, c, end, &mut line)?;
        if s.typedef {
            return self.cpp_typedef(system, name.spelling(), &name.token, c, end);
        }
        if line.length >= 4 && &line.bytes[..4] == b"(fn " {
            return Ok(());
        }
        self.cpp_constexpr_variable(system, name.spelling(), line.get())?;
        if self.scope.depth == 0
            && self.cpp.namespace != super::state::GLOBAL
            && name.given
            && !self.cpp.c_linkage
        {
            self.cpp_global(&name.token, name.spelling(), false)?;
        }
        let mut l = Lisp::new();
        let (class, reach) = match l.read(line.get()) {
            Some(n) => self.cpp_reach(&l, n),
            None => (NONE, Reach::Plain),
        };
        self.cpp.declared_read = find(line.get(), b"(lease read ").is_some();
        self.cpp.initialized = self.is(b"=");
        if reach == Reach::Value
            && class != NONE
            && (self.cpp.class_at(class).construct || self.cpp.class_at(class).constructor != NONE)
            && self.is(b"{")
        {
            let take_ctor = if self.cpp.class_at(class).constructor != NONE {
                true
            } else {
                let save = self.cpp_record(system)?;
                self.advance(system)?;
                let empty = self.is(b"}");
                let r = self.cpp_range(save);
                self.cpp_replay(system, r.start, r.end, NONE)?;
                empty
            };
            if take_ctor {
                self.advance(system)?;
                let m = self.mark();
                if self.scope.depth > 0 {
                    self.cpp_full_open()?;
                    self.cpp.direct_full = true;
                }
                if !self.is(b"}") {
                    self.cpp_argument_list(system, b"}", false)?;
                }
                self.expect(system, b"}")?;
                self.cpp.arguments = self.cpp_keep(system, m)?;
                self.cpp.direct = true;
            }
        }
        let destroy = reach == Reach::Value && class != NONE && self.cpp.class_at(class).destructor;
        if destroy {
            let c16 = super::state::idx_u16(class);
            let mut di = 0;
            while di < self.cpp.member_count {
                if di < super::state::HASH_CAP && self.cpp.member_class[di] != c16 {
                    di += 1;
                    continue;
                }
                let dm = self.cpp.member_at(di);
                if dm.class == class && dm.role == super::state::Role::Destructor {
                    self.cpp.mark_member_used(di);
                    break;
                }
                di += 1;
            }
        }
        if !name.given {
            return Ok(());
        }
        let index = self.pp.intern(system, name.spelling())?;
        let depth = self.scope.depth;
        let ty = if !line.overflow {
            self.cpp_put(system, line.get())?
        } else {
            (0, 0)
        };
        self.cpp_variable(&name.token, index, class, reach, destroy, depth, ty)
    }

    pub(crate) fn cpp_direct(&mut self, system: &mut System) -> Result<bool, Error> {
        let mut is_decl = !self.cpp.static_definition && self.starts_declaration();
        if is_decl && self.scope.depth > 0 && self.cpp_namespace_here() != NONE {
            let save = self.cpp_record(system)?;
            let mut ns = self.cpp_namespace_here();
            self.advance(system)?;
            if self.is(b":") {
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    if let Ok(ns2) = self.nested_name_specifier(system, ns) {
                        ns = ns2;
                    }
                    if self.is_name() || self.t.kind == Kind::TypedefName {
                        let (w, n) = self.cpp_word();
                        let found = self.cpp.type_in(ns, &w[..n], self.scope.depth, USING_STEPS);
                        let is_type = match found {
                            Found::Nothing => {
                                self.cpp.class_template_in(ns, &w[..n]) != NONE
                                    || self.cpp.type_template_in(ns, &w[..n], true) != NONE
                            }
                            _ => true,
                        };
                        if !is_type {
                            is_decl = false;
                        }
                    }
                }
            }
            let r = self.cpp_range(save);
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        if self.is(b")")
            || self.is(b"...")
            || (self.cpp.class != NONE && self.cpp_is(b"this"))
            || is_decl
        {
            return Ok(false);
        }
        let m = self.mark();
        if self.scope.depth > 0 {
            self.cpp_full_open()?;
            self.cpp.direct_full = true;
        }
        self.cpp_argument_list(system, b")", false)?;
        self.expect(system, b")")?;
        self.cpp.arguments = self.cpp_keep(system, m)?;
        self.cpp.direct = true;
        Ok(true)
    }

    pub(crate) fn cpp_direct_braced(
        &mut self,
        system: &mut System,
        name: &Name,
    ) -> Result<bool, Error> {
        if self.scope.depth == 0 || !name.given || self.cpp.variable_count == 0 {
            return Ok(false);
        }
        let var = self.cpp.variables[self.cpp.variable_count - 1];
        if var.reach != Reach::Value || var.class == NONE {
            return Ok(false);
        }
        let class = self.cpp.class_at(var.class);
        if !class.construct && class.constructor == NONE {
            return Ok(false);
        }
        {
            let save = self.cpp_record(system)?;
            self.advance(system)?;
            let is_designated = self.is(b".");
            let empty = self.is(b"}");
            let r = self.cpp_range(save);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            if is_designated || (class.constructor == NONE && !empty) {
                return Ok(false);
            }
        }
        self.advance(system)?;
        self.cpp.argument_count = 0;
        let m = self.mark();
        if self.scope.depth > 0 {
            self.cpp_full_open()?;
            self.cpp.direct_full = true;
        }
        if !self.is(b"}") {
            self.cpp_argument_list(system, b"}", false)?;
        }
        self.expect(system, b"}")?;
        self.cpp.arguments = self.cpp_keep(system, m)?;
        self.cpp.direct = true;
        Ok(true)
    }

    pub(crate) fn cpp_direct_scalar_init(
        &mut self,
        system: &mut System,
        name: &Name,
    ) -> Result<(), Error> {
        if !self.cpp.direct || self.cpp.variable_count == 0 || !name.given {
            return Ok(());
        }
        let var = self.cpp.variables[self.cpp.variable_count - 1];
        if var.reach == Reach::Value && var.class != NONE {
            if self.scope.depth == 0 && self.cpp.arguments.1 > self.cpp.arguments.0 {
                self.cpp.direct = false;
                let mut val = Line::new();
                self.cpp_get(system, self.cpp.arguments, &mut val)?;
                self.cpp.arguments = (0, 0);
                let mut has_fields = self.cpp.class_at(var.class).base != NONE;
                if !has_fields {
                    let mut mi = 0usize;
                    while mi < self.cpp.member_count {
                        let m = self.cpp.member_at(mi);
                        if m.class == var.class && m.role == super::state::Role::Field && !m.static_
                        {
                            has_fields = true;
                            break;
                        }
                        mi += 1;
                    }
                }
                if has_fields {
                    self.write(system, b" [")?;
                    self.write(system, val.get())?;
                    self.write(system, b"]")?;
                } else {
                    self.write(system, b" []")?;
                }
                self.cpp.initialized = true;
            }
            return Ok(());
        }
        self.cpp.direct = false;
        if self.cpp.arguments.1 > self.cpp.arguments.0 {
            let mut val = Line::new();
            self.cpp_get(system, self.cpp.arguments, &mut val)?;
            self.cpp.arguments = (0, 0);
            self.write(system, b" ")?;
            let start = self.mark();
            self.write(system, val.get())?;
            self.cpp.initialized = true;
            let full = self.scope.depth > 0;
            self.cpp_initialized(system, name, start, false)?;
            let _ = full;
        }
        Ok(())
    }

    pub(crate) fn cpp_enum_class(&self) -> usize {
        self.cpp.enum_owner
    }

    pub(crate) fn cpp_enum_name(&mut self, system: &mut System, tag: &[u8]) -> Result<(), Error> {
        let mut line = Line::new();
        let ns = self.cpp_tag_space();
        let c = self.cpp_enum_class();
        if c != NONE && !self.cpp_anonymous_tag(tag) {
            line.put(self.cpp.class_at(c).lisp());
            line.put(b".");
            line.put(tag);
        } else if ns == super::state::GLOBAL || self.cpp_anonymous_tag(tag) {
            line.put(b"enum.");
            line.put(tag);
        } else {
            self.cpp_put_item(ns, tag, &mut line);
        }
        self.cpp_write_line(system, &line)
    }

    pub(crate) fn cpp_enumerator(
        &mut self,
        system: &mut System,
        at: &crate::lex::token::Token,
        name: &[u8],
    ) -> Result<bool, Error> {
        let scoped = self.cpp.scoped_enum;
        if scoped != NONE {
            let mut line = Line::new();
            self.cpp_tag_lisp(scoped, &mut line);
            line.put(b".");
            line.put(name);
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.cpp_write_line(system, &line)?;
            self.cpp.scoped_cases.put(name);
            self.cpp.scoped_cases.put(b" ");
            if self.cpp.scoped_cases.overflow {
                return Err(self.cpp_long());
            }
            if name.len() <= super::state::NAME {
                let mut e = super::state::ClassEnumerator::new();
                e.class = 0x4000_0000 | scoped;
                super::state::keep(&mut e.name, &mut e.length, name);
                let _ = self.cpp.push_class_enum(&e);
            }
            return Ok(true);
        }
        let c = self.cpp_enum_class();
        if c != NONE {
            if name.len() > super::state::NAME {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many enumerators in classes (CLASS_ENUMERATORS)"],
                ));
            }
            let mut e = super::state::ClassEnumerator::new();
            e.class = c;
            e.length = name.len();
            e.name[..name.len()].copy_from_slice(name);
            if self.cpp.push_class_enum(&e).is_none() {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many enumerators in classes (CLASS_ENUMERATORS)"],
                ));
            }
            let mut line = Line::new();
            let cl = self.cpp.class_at(c);
            line.put(cl.lisp());
            line.put(b".");
            line.put(name);
            self.cpp_write_line(system, &line)?;
            return Ok(true);
        }
        let ns = self.cpp_tag_space();
        if ns == super::state::GLOBAL {
            self.cpp_global(at, name, true)?;
            return Ok(false);
        }
        self.cpp_global(at, name, true)?;
        let mut line = Line::new();
        self.cpp_put_item(ns, name, &mut line);
        self.cpp_write_line(system, &line)?;
        Ok(true)
    }

    fn cpp_enumerator_name_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        self.advance(system)?;
        if !self.is(b":") {
            return Ok(false);
        }
        self.advance(system)?;
        if !self.is(b":") {
            return Ok(false);
        }
        self.advance(system)?;
        Ok(self.is_name())
    }

    pub(crate) fn cpp_function_declared(
        &mut self,
        system: &mut System,
        c: u64,
        name: &Name,
    ) -> Result<(), Error> {
        let mut line = Line::new();
        let end = self.mark();
        self.cpp_copy(system, c, end, &mut line)?;
        let unprototyped: &[u8] = b"{:unprototyped true} ";
        let joined: &[u8] = b", :unprototyped true";
        if let Some(at) = find(line.get(), unprototyped) {
            self.out
                .remove(system, c + at as u64, c + (at + unprototyped.len()) as u64)?;
        } else if let Some(at) = find(line.get(), joined) {
            self.out
                .remove(system, c + at as u64, c + (at + joined.len()) as u64)?;
        }
        if !name.given {
            return Ok(());
        }
        let spelled = name.spelling();
        let mut mangled = Line::new();
        let mut kept = NONE;
        if self.cpp.instance != NONE && self.scope.depth == 0 {
            let i = self.cpp.instance;
            mangled.put(self.cpp.instance_at(i).mangled());
            line.clear();
            let end = self.mark();
            self.cpp_copy(system, c, end, &mut line)?;
            let mut l = Lisp::new();
            if let Some(form) = l.read(line.get()) {
                let params = parameters_of(&l, form);
                let mut lease = Line::new();
                let copies = self.by_value_leases(&l, params, &mut lease);
                if lease.overflow {
                    return Err(self.cpp_long());
                }
                if copies != 0 {
                    self.out.truncate(c);
                    self.write(system, lease.get())?;
                }
            }
        } else if self.cpp.c_linkage
            || spelled == b"main"
            || (self.cpp.namespace == super::state::GLOBAL
                && self.cpp.qualified_c_fn(super::state::GLOBAL, spelled))
        {
            if self.cpp.c_count < FUNCTIONS && spelled.len() <= NAME {
                let result = self.declared_result(system, c)?;
                let mut sig_line = Line::new();
                let end = self.mark();
                self.cpp_copy(system, c, end, &mut sig_line)?;
                let sig = if !sig_line.overflow {
                    self.cpp_put(system, sig_line.get())?
                } else {
                    (0, 0)
                };
                self.cpp.push_c_fn(spelled, result, sig);
            }
            return Ok(());
        } else {
            line.clear();
            let end = self.mark();
            self.cpp_copy(system, c, end, &mut line)?;
            let mut l = Lisp::new();
            let form = match l.read(line.get()) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            };
            let params = parameters_of(&l, form);
            let mut m = Mangler::new();
            let t = self.cpp.typedefs();
            m.function(self.cpp.namespace, spelled, &l, params, &t);
            if m.unknown || m.out.overflow {
                return Err(Error::at(
                    b"X005",
                    &name.token,
                    &[
                        b"a parameter type of `",
                        spelled,
                        b"` cannot be mangled in the covered C++ subset",
                    ],
                ));
            }
            mangled.put(m.out.get());
            let (refs, reads) = super::support::references_with_rref(&l, params);
            let mut lease = Line::new();
            let copies = self.by_value_leases(&l, params, &mut lease);
            if lease.overflow {
                return Err(self.cpp_long());
            }
            let mut f = NONE;
            let mut i = 0;
            while i < self.cpp.function_count {
                if self.cpp.function_at(i).mangled() == m.out.get() {
                    f = i;
                }
                i += 1;
            }
            if f == NONE {
                if self.cpp.function_count == FUNCTIONS || spelled.len() > NAME {
                    return Err(Error::at(
                        b"R010",
                        &name.token,
                        &[b"too many C++ functions (FUNCTIONS)"],
                    ));
                }
                let mut fun = Function::new();
                fun.references = refs;
                fun.reads = reads;
                fun.classes = self.parameter_classes(&l, params);
                super::temporaries::mark_copies(&mut fun.classes, copies);
                fun.namespace = self.cpp.namespace;
                let (count, variadic) = arity(&l, params);
                fun.count = count;
                fun.variadic = variadic;
                keep(&mut fun.name, &mut fun.length, spelled);
                keep(&mut fun.mangled, &mut fun.mangled_length, m.out.get());
                fun.signature = self.cpp_put(system, line.get())?;
                f = match self.cpp.push_function(&fun) {
                    Some(idx) => idx,
                    None => {
                        return Err(Error::at(
                            b"R010",
                            &name.token,
                            &[b"too many C++ functions"],
                        ));
                    }
                };
            } else if copies != 0 {
                let mut fun = self.cpp.function_at(f);
                fun.references |= refs;
                fun.reads |= reads;
                fun.classes = self.parameter_classes(&l, params);
                super::temporaries::mark_copies(&mut fun.classes, copies);
                self.cpp.set_function(f, &fun);
            }
            if find(line.get(), b":cpp/default ").is_some() {
                let mut fun = self.cpp.function_at(f);
                fun.defaults = self.cpp_put(system, line.get())?;
                self.cpp.set_function(f, &fun);
            } else {
                let kept = self.cpp.function_at(f).defaults;
                self.cpp_carry_defaults(system, c, &line, kept)?;
            }
            kept = f;
            if copies != 0 {
                self.out.truncate(c);
                self.write(system, lease.get())?;
            }
        }
        let result = self.declared_result(system, c)?;
        if self.cpp.instance != NONE && self.scope.depth == 0 {
            let i = self.cpp.instance;
            let mut it = self.cpp.instance_at(i);
            it.result = result;
            self.cpp.set_instance(i, &it);
        } else if kept != NONE {
            let mut fun = self.cpp.function_at(kept);
            fun.result = result;
            self.cpp.set_function(kept, &fun);
            self.cpp.current_function = kept;
            if self.scope.depth > 0 && self.cpp.variable_count < VARIABLES {
                let id = self.pp.intern(system, spelled)?;
                self.cpp.variables[self.cpp.variable_count] = Variable {
                    name: id,
                    depth: self.scope.depth,
                    class: NONE,
                    reach: Reach::Plain,
                    destroy: false,
                    ty: (0, 0),
                    namespace: self.cpp.namespace,
                    static_symbol: (0, 0),
                    const_val: None,
                    local_fn: kept,
                };
                self.cpp.variable_count += 1;
            }
        }
        let at = c + 9;
        self.out.remove(system, at, at + spelled.len() as u64)?;
        self.out.insert(system, at, mangled.get())
    }

    pub(crate) fn cpp_global(
        &mut self,
        at: &crate::lex::token::Token,
        name: &[u8],
        enumerator: bool,
    ) -> Result<(), Error> {
        let ns = self.cpp.namespace;
        let mut i = 0;
        while i < self.cpp.global_count {
            if self.cpp.global_at(i).namespace == ns && self.cpp.global_at(i).name() == name {
                return Ok(());
            }
            i += 1;
        }
        if self.cpp.global_count == super::state::GLOBALS {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many variables in namespaces (GLOBALS)"],
            ));
        }
        let mut g = super::state::Global {
            name: [0; NAME],
            length: 0,
            namespace: ns,
            enumerator,
        };
        if !keep(&mut g.name, &mut g.length, name) {
            return Err(Error::at(b"R010", at, &[b"a variable name is too long"]));
        }
        if self.cpp.push_global(&g).is_none() {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many namespace variables (GLOBALS)"],
            ));
        }
        Ok(())
    }

    pub(crate) fn cpp_global_constructed(
        &mut self,
        system: &mut System,
        name: &Name,
    ) -> Result<(), Error> {
        let direct = self.cpp.direct;
        self.cpp.direct = false;
        let direct_full = self.cpp.direct_full;
        self.cpp.direct_full = false;
        let copying = self.cpp.copying;
        self.cpp.copying = false;
        if direct_full && self.cpp.full_count > 0 {
            self.cpp.full_count -= 1;
            self.cpp.temp_count = self.cpp.fulls[self.cpp.full_count].first;
        }
        if !name.given
            || self.cpp.initialized
            || self.cpp.dependent
            || self.cpp.evaluation.specifier != 0
            || self.cpp.variable_count == 0
        {
            return Ok(());
        }
        let var = self.cpp.variables[self.cpp.variable_count - 1];
        if var.reach != Reach::Value || var.class == NONE {
            return Ok(());
        }
        let class = self.cpp.class_at(var.class);
        if !class.construct && !direct {
            return Ok(());
        }
        if !direct && !copying && !self.cpp.initialized {
            let mut gname = Line::new();
            let g0 = self.mark();
            self.cpp_item_name(system, name.spelling(), true)?;
            let g1 = self.mark();
            self.cpp_copy(system, g0, g1, &mut gname)?;
            self.out.truncate(g0);
            let mut static_init = Line::new();
            if !gname.overflow
                && self.cpp_static_self_init(system, var.class, gname.get(), &mut static_init, 0)?
                && !static_init.overflow
            {
                let end = self.mark();
                let mut tail = [0u8; 2];
                let tstart = end.saturating_sub(2);
                let tn = self.out.copy(system, tstart, &mut tail)?;
                let close_pos = if tn >= 1 && tail[tn - 1] == b')' {
                    Some(end - 1)
                } else if tn >= 2 && tail[tn - 1] == b'\n' && tail[tn - 2] == b')' {
                    Some(end - 2)
                } else {
                    None
                };
                if let Some(pos) = close_pos {
                    let mut insert = Line::new();
                    insert.put(b" ");
                    insert.put(static_init.get());
                    if !insert.overflow {
                        self.out.insert(system, pos, insert.get())?;
                        return Ok(());
                    }
                }
            }
        }
        let mut k = self.cpp_constructor(var.class);
        if !copying {
            if let Some(chosen) = self.cpp_chosen_constructor(system, k, direct)? {
                k = chosen;
            }
            if k == NONE {
                return Ok(());
            }
            let cm = self.cpp.member_at(k);
            if cm.defaulted || cm.constexpr_ {
                return Ok(());
            }
        }
        let mut call_line = Line::new();
        call_line.put(b"(call ");
        if copying {
            self.copy_name(system, var.class, false, &mut call_line)?;
        } else {
            self.cpp.mark_member_used(k);
            call_line.put(self.cpp.member_at(k).mangled());
        }
        call_line.put(b" (addr-of ");
        let g0 = self.mark();
        self.cpp_item_name(system, name.spelling(), true)?;
        let g1 = self.mark();
        self.cpp_copy(system, g0, g1, &mut call_line)?;
        self.out.truncate(g0);
        call_line.put(b")");
        if direct && self.cpp.arguments.1 > self.cpp.arguments.0 {
            call_line.put(b" ");
            let mut text = Line::new();
            self.cpp_get(system, self.cpp.arguments, &mut text)?;
            let (refs, reads) = if k != NONE && !copying {
                (
                    self.cpp.member_at(k).references,
                    self.cpp.member_at(k).reads,
                )
            } else {
                (0, 0)
            };
            super::choose::borrowed(
                text.get(),
                &self.cpp.argument_bounds,
                self.cpp.argument_count,
                refs,
                reads,
                &mut call_line,
            );
        }
        if k != NONE && !copying {
            let given = if direct { self.cpp.argument_count } else { 0 };
            let signature = self.cpp.member_at(k).signature;
            let _ = self.cpp_defaults_into(system, signature, given, &mut call_line)?;
        }
        call_line.put(b")");
        if call_line.overflow {
            return Err(self.cpp_long());
        }
        self.cpp.temporaries += 1;
        let n = self.cpp.temporaries;
        let mut out = Line::new();
        out.put(b"\n(defn __cxx_global_var_init_");
        out.number(n);
        out.put(b" {:static true} [] void (begin\n");
        out.put(call_line.get());
        out.put(b"))\n(def __cap_init_array_");
        out.number(n);
        out.put(b" {:static true, :used true, :section \".init_array\"} (ptr (fn [] void)) __cxx_global_var_init_");
        out.number(n);
        out.put(b")");
        if out.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, out.get())
    }

    pub(crate) fn cpp_initialized(
        &mut self,
        system: &mut System,
        name: &Name,
        start: u64,
        full: bool,
    ) -> Result<(), Error> {
        if name.given && self.cpp.variable_count > 0 {
            let vi = self.cpp.variable_count - 1;
            let var = self.cpp.variables[vi];
            let vidx = self.pp.lookup(system, name.spelling())?;
            if vidx != crate::lex::token::NO_NAME && var.name == vidx && var.ty.1 > var.ty.0 {
                let mut vty = Line::new();
                self.cpp_get(system, var.ty, &mut vty)?;
                let mut vl = Lisp::new();
                if let Some(vn) = vl.read(vty.get())
                    && vl.is(vn, b"array")
                    && vl.nth(vn, 1) != NIL
                    && vl.nth(vn, 2) == NIL
                {
                    let end = self.mark();
                    let mut init_line = Line::new();
                    let _ = self.cpp_copy(system, start, end, &mut init_line);
                    let mut il = Lisp::new();
                    if !init_line.overflow
                        && let Some(in_node) = il.read(init_line.get())
                        && il.shape(in_node) == Shape::Vector
                    {
                        let mut count = 0u64;
                        let mut cur = il.first(in_node);
                        while cur != NIL {
                            count += 1;
                            cur = il.next(cur);
                        }
                        if count > 0 {
                            let mut sized = Line::new();
                            sized.put(b"(array ");
                            sized.put(vl.bytes(vl.nth(vn, 1)));
                            sized.put(b" ");
                            sized.number(count);
                            sized.put(b")");
                            if !sized.overflow {
                                let span = self.cpp_put(system, sized.get())?;
                                self.cpp.variables[vi].ty = span;
                            }
                        }
                    }
                }
            }
        }
        if name.given {
            self.cpp_fold(system, name.spelling(), start)?;
        }
        if full && self.cpp_initializer_close(system, name)? {
            return Ok(());
        }
        if self.scope.depth == 0 {
            let end = self.mark();
            let o = self.cpp.operand;
            if o.at == start && o.end == end && o.class != NONE && self.cpp_empty_class(o.class) {
                let mut prefix = [0u8; 20];
                let pn = ((end - start) as usize).min(prefix.len());
                self.out.copy(system, start, &mut prefix[..pn])?;
                if pn >= 15 && &prefix[..15] == b"(deref (begin (" {
                    let mut zi = Line::new();
                    zi.put(b"(zero-init ");
                    zi.put(self.cpp.class_at(o.class).lisp());
                    zi.put(b")");
                    if !zi.overflow {
                        self.out.truncate(start);
                        self.write(system, zi.get())?;
                        self.cpp.operand.end = self.mark();
                    }
                }
            }
            if name.given && end - start == 2 && self.cpp.variable_count > 0 {
                let mut br = [0u8; 2];
                if self.out.copy(system, start, &mut br)? == 2 && &br == b"[]" {
                    let vi = self.cpp.variable_count - 1;
                    let gv = self.cpp.variables[vi];
                    if gv.reach == Reach::Value && gv.class != NONE {
                        let mut gname = Line::new();
                        let g0 = self.mark();
                        self.cpp_item_name(system, name.spelling(), true)?;
                        let g1 = self.mark();
                        self.cpp_copy(system, g0, g1, &mut gname)?;
                        self.out.truncate(g0);
                        let mut static_init = Line::new();
                        if !gname.overflow
                            && self.cpp_static_self_init(
                                system,
                                gv.class,
                                gname.get(),
                                &mut static_init,
                                0,
                            )?
                            && !static_init.overflow
                        {
                            self.out.truncate(start);
                            self.write(system, static_init.get())?;
                            self.cpp.operand.at = u64::MAX;
                        }
                    }
                }
            }
        }
        if !name.given || self.cpp.variable_count == 0 {
            return Ok(());
        }
        let index = self.pp.intern(system, name.spelling())?;
        let vi = self.cpp.variable(index, self.scope.depth);
        if vi == NONE {
            return Ok(());
        }
        let mut var = self.cpp.variables[vi];
        let mut is_auto = false;
        if var.name == index && var.ty.1 > var.ty.0 {
            let mut t = Line::new();
            self.cpp_get(system, var.ty, &mut t)?;
            let mut d = Line::new();
            is_auto = find(t.get(), b"__auto_type").is_some();
            if is_auto
                && self
                    .cpp_expression_type(system, start, false, &mut d)
                    .is_ok()
                && !d.overflow
            {
                let mut saved_ty = Line::new();
                if self.cpp.variables[vi].reach == Reach::Reference
                    && !d.get().starts_with(b"(lease ")
                    && find(d.get(), b"(array ").is_none()
                {
                    saved_ty.put(if t.get().starts_with(b"(lease read ") {
                        b"(lease read "
                    } else {
                        b"(lease write "
                    });
                    saved_ty.put(d.get());
                    saved_ty.put(b")");
                } else {
                    saved_ty.put(d.get());
                }
                let ty = self.cpp_put(system, saved_ty.get())?;
                self.cpp.variables[vi].ty = ty;
                let mut l = Lisp::new();
                if let Some(root) = l.read(d.get()) {
                    let (ac, ar) = self.cpp_reach(&l, root);
                    if ac != NONE {
                        if self.cpp.variables[vi].reach == Reach::Reference {
                            if ar == Reach::Value || ar == Reach::Reference {
                                self.cpp.variables[vi].class = ac;
                            }
                        } else {
                            self.cpp.variables[vi].class = ac;
                            self.cpp.variables[vi].reach = ar;
                        }
                    }
                }
            }
            var = self.cpp.variables[vi];
        }
        if self.scope.depth == 0 {
            return Ok(());
        }
        if var.name != index || (var.class == NONE && var.reach != Reach::Reference) {
            let end = self.mark();
            if var.name == index
                && var.class == NONE
                && var.reach == Reach::Plain
                && var.ty.1 > var.ty.0
            {
                let mut tbuf = Line::new();
                if self.cpp_get(system, var.ty, &mut tbuf).is_ok()
                    && tbuf.get().starts_with(b"(const ")
                {
                    let mut vbuf = Line::new();
                    if self.cpp_copy(system, start, end, &mut vbuf).is_ok() && !vbuf.overflow {
                        let mut s = vbuf.get();
                        if s.starts_with(b"(the ") && s.ends_with(b")") {
                            let mut sp = 5usize;
                            while sp < s.len() && s[sp] != b' ' {
                                sp += 1;
                            }
                            if sp + 1 < s.len() {
                                s = &s[sp + 1..s.len() - 1];
                            }
                        }
                        if !s.is_empty() {
                            let (neg, digits) = if s[0] == b'-' {
                                (true, &s[1..])
                            } else {
                                (false, s)
                            };
                            if !digits.is_empty() {
                                let mut acc: i128 = 0;
                                let mut ok = true;
                                let mut k = 0usize;
                                while k < digits.len() {
                                    let b = digits[k];
                                    if b.is_ascii_digit() {
                                        acc = acc
                                            .saturating_mul(10)
                                            .saturating_add((b - b'0') as i128);
                                    } else {
                                        ok = false;
                                        break;
                                    }
                                    k += 1;
                                }
                                if ok {
                                    self.cpp.variables[vi].const_val =
                                        Some(if neg { -acc } else { acc });
                                }
                            }
                        }
                    }
                }
            }
            let o = self.cpp.operand;
            if !is_auto
                && var.name == index
                && var.class == NONE
                && var.reach == Reach::Plain
                && o.at == start
                && o.end == end
                && o.class != NONE
                && (o.reach == Reach::Value || o.reach == Reach::Reference)
            {
                self.cpp_full_open()?;
                let fc = self.cpp.full_count - 1;
                self.cpp.fulls[fc].at = start;
                let _ = self.cpp_implicit_conversion(system, o.class, start, end)?;
                self.cpp_full_close(system, false)?;
            }
            return Ok(());
        }
        let kind = match var.reach {
            Reach::Value => {
                let end = self.mark();
                let o = self.cpp.operand;
                let same_or_derived = o.at == start
                    && o.end == end
                    && o.class != NONE
                    && (o.reach == Reach::Value || o.reach == Reach::Reference)
                    && (o.class == var.class || self.base_steps(o.class, var.class) > 0);
                if var.class != NONE
                    && !same_or_derived
                    && o.at == start
                    && o.end == end
                    && o.class != NONE
                    && (o.reach == Reach::Value || o.reach == Reach::Reference)
                {
                    self.cpp_full_open()?;
                    let fc = self.cpp.full_count - 1;
                    self.cpp.fulls[fc].at = start;
                    let converted =
                        self.cpp_implicit_convert_to(system, o.class, var.class, start, end)?;
                    self.cpp_full_close(system, false)?;
                    if converted {
                        return Ok(());
                    }
                }
                if var.class != NONE && self.cpp.class_at(var.class).construct && !same_or_derived {
                    let mut prefix = [0u8; 11];
                    let pn = ((end - start) as usize).min(prefix.len());
                    if pn > 0 {
                        self.out.copy(system, start, &mut prefix[..pn])?;
                    }
                    let is_direct_lit = (pn >= 6 && &prefix[..6] == b"(make ")
                        || (pn >= 11 && &prefix[..11] == b"(zero-init ");
                    let mut already_same = is_direct_lit;
                    if !already_same {
                        let mut dt = Line::new();
                        if self
                            .cpp_expression_type(system, start, false, &mut dt)
                            .is_ok()
                            && !dt.overflow
                        {
                            let dc = self.class_through(dt.get());
                            if dc != NONE && (dc == var.class || self.base_steps(dc, var.class) > 0)
                            {
                                already_same = true;
                            }
                        }
                    }
                    if !already_same {
                        self.cpp_full_open()?;
                        let fc = self.cpp.full_count - 1;
                        self.cpp.fulls[fc].at = start;
                        let ok = self.cpp_implicit_construct(system, var.class, start)?;
                        self.cpp_full_close(system, false)?;
                        if ok {
                            return Ok(());
                        }
                    }
                }
                BY_VALUE
            }
            Reach::Pointer => {
                let end = self.mark();
                let o = self.cpp.operand;
                if o.at == start
                    && o.end == end
                    && o.class != NONE
                    && (o.reach == Reach::Value || o.reach == Reach::Reference)
                {
                    self.cpp_full_open()?;
                    let fc = self.cpp.full_count - 1;
                    self.cpp.fulls[fc].at = start;
                    let ok = self.cpp_implicit_pointer_conversion(system, o.class, start, end)?;
                    self.cpp_full_close(system, false)?;
                    if ok {
                        return Ok(());
                    }
                }
                BY_POINTER
            }
            Reach::Reference => {
                if var.class != NONE {
                    self.upcast(system, start, var.class as u32 | (BY_LEASE << 24))?;
                }
                let read = self.cpp.declared_read;
                self.wrap(
                    system,
                    start,
                    if read { b"(borrow " } else { b"(borrow-mut " },
                )?;
                return self.write(system, b")");
            }
            _ => return Ok(()),
        };
        self.upcast(system, start, var.class as u32 | (kind << 24))
    }

    pub(crate) fn cpp_instance_name(
        &self,
        ns: usize,
        name: &[u8],
        signature: &[u8],
        line: &mut Line,
    ) {
        line.put(b"{:cpp/name \"");
        self.cpp_put_item(ns, name, line);
        line.put(b"\", :cpp/template \"");
        self.cpp_put_item(ns, name, line);
        line.put(b"\"");
        if !signature.is_empty() && signature[0] == b'{' {
            line.put(b", ");
            line.put(&signature[1..]);
        } else {
            line.put(b"} ");
            line.put(signature);
        }
    }

    pub(crate) fn cpp_instantiate_constructor(
        &mut self,
        system: &mut System,
        cls: usize,
        token: &crate::lex::token::Token,
        require_success: bool,
    ) -> Result<Option<usize>, Error> {
        let mut cands = [NONE; 16];
        let mut cand_count = 0usize;
        let mut mi = 0usize;
        while mi < self.cpp.member_count && cand_count < cands.len() {
            let m = self.cpp.member_at(mi);
            if m.class == cls
                && m.role == super::state::Role::Constructor
                && m.template != NONE
                && !m.deleted
            {
                cands[cand_count] = mi;
                cand_count += 1;
            }
            mi += 1;
        }
        if cand_count == 0 {
            return Ok(None);
        }
        let saved_arg_count = self.cpp.argument_count;
        let saved_arg_bounds = self.cpp.argument_bounds;
        let mut saved_arg_types = Line::new();
        saved_arg_types.put(self.cpp.argument_types.get());
        let mut args = super::deduce::Arguments {
            count: self.cpp.argument_count,
            starts: [0; super::state::PARAMS],
            ends: [0; super::state::PARAMS],
            types: Line::new(),
            rvalues: 0,
        };
        args.types.put(self.cpp.argument_types.get());
        let mut chosen_k2 = NONE;
        let mut last_err: Option<Error> = None;
        let mut ci = 0usize;
        while ci < cand_count {
            let ck = cands[ci];
            let saved_members = self.cpp.member_count;
            let saved_hoisted = self.hoisted.length();
            let saved_scope = self.scope.depth;
            let resume = self.cpp_resume_point(system)?;
            let member = self.cpp.member_at(ck);
            let mut sig = Line::new();
            self.cpp_get(system, member.signature, &mut sig)?;
            let mut ps = self.params(system, member.template)?;
            let mut types = Line::new();
            let none = Line::new();
            let mut ok = true;
            let mut count = 0usize;
            let saved_class = self.cpp.class;
            self.cpp.class = cls;
            match self.cpp_deduce(
                system,
                &mut ps,
                sig.get(),
                &args,
                (&none, 0),
                member.template,
                token,
                &mut types,
            ) {
                Ok(c) => count = c,
                Err(e) => {
                    last_err = Some(e);
                    ok = false;
                }
            }
            if ok {
                let tp = self.cpp.template_at(member.template);
                if count < tp.count && tp.pack == NONE {
                    match self.cpp_defaults(system, member.template, count, &mut types, token) {
                        Ok(row) => {
                            if self.cpp.instance_count == row + 1 {
                                self.cpp.instance_count = row;
                            }
                        }
                        Err(e) => {
                            last_err = Some(e);
                            ok = false;
                        }
                    }
                }
            }
            self.cpp.class = saved_class;
            if ok {
                match self.cpp_member_instance_of(system, ck, &types, token) {
                    Ok(k2) => {
                        let m2 = self.cpp.member_at(k2);
                        let mut k2_sig = Line::new();
                        self.cpp_get(system, m2.signature, &mut k2_sig)?;
                        if m2.deleted
                            || (cand_count > 1 && find(k2_sig.get(), b"(member-type ").is_some())
                        {
                            ok = false;
                        } else {
                            chosen_k2 = k2;
                            break;
                        }
                    }
                    Err(e) => {
                        last_err = Some(e);
                        ok = false;
                    }
                }
            }
            if !ok && (ci + 1 < cand_count || !require_success) {
                self.cpp.member_count = saved_members;
                self.hoisted.truncate(saved_hoisted);
                while self.scope.depth > saved_scope {
                    let _ = self.scope.leave(system);
                }
                self.cpp_back_to(system, &resume)?;
            }
            ci += 1;
        }
        self.cpp.argument_count = saved_arg_count;
        self.cpp.argument_bounds = saved_arg_bounds;
        self.cpp.argument_types.clear();
        self.cpp.argument_types.put(saved_arg_types.get());
        if chosen_k2 != NONE {
            return Ok(Some(chosen_k2));
        }
        if require_success && let Some(e) = last_err {
            return Err(e);
        }
        Ok(None)
    }

    pub(crate) fn cpp_keep_result(
        &mut self,
        system: &mut System,
        form: &[u8],
    ) -> Result<(u64, u64), Error> {
        let mut l = Lisp::new();
        let f = match l.read(form) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = parameters_of(&l, f);
        let r = if params == NIL { NIL } else { l.next(params) };
        if r == NIL {
            return Ok((0, 0));
        }
        self.cpp_put(system, l.bytes(r))
    }

    pub(crate) fn cpp_last_is_aggregate(&self) -> bool {
        if self.scope.depth == 0 || self.cpp.variable_count == 0 {
            return false;
        }
        let var = self.cpp.variables[self.cpp.variable_count - 1];
        var.reach == Reach::Value && var.class != NONE
    }

    pub(crate) fn cpp_member_pointer_declarator(
        &mut self,
        system: &mut System,
        c: u64,
        n: u64,
        name: &mut Name,
    ) -> Result<Option<u64>, Error> {
        if !self.is(b"(") && self.t.kind != Kind::TypedefName {
            return Ok(None);
        }
        let rec = self.cpp_record(system)?;
        let mut found = false;
        if self.is(b"(") {
            self.advance(system)?;
        }
        if self.is_name() {
            self.advance(system)?;
            if self.is(b":") {
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    if self.is(b"*") {
                        found = true;
                    }
                }
            }
        }
        let r = self.cpp_range(rec);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if !found {
            return Ok(None);
        }
        let mut base_ty = Line::new();
        self.cpp_copy(system, c, c + n, &mut base_ty)?;
        let has_paren = self.is(b"(");
        if has_paren {
            self.advance(system)?;
        }
        let (cw, cn) = self.cpp_word();
        let class = self.cpp_class_or_typedef(&cw[..cn]);
        let mut cname = Line::new();
        if class != NONE {
            cname.put(self.cpp.class_at(class).lisp());
        } else {
            cname.put(&cw[..cn]);
        }
        self.advance(system)?;
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        self.expect(system, b"*")?;
        while self.is_keyword(Keyword::Const) || self.is_keyword(Keyword::Volatile) {
            self.advance(system)?;
        }
        if self.is_name() {
            let (spelled, length) = self.pp.word(&self.t);
            name.text = spelled;
            name.length = length;
            name.index = self.t.name;
            name.given = true;
            name.token = self.t;
            self.advance(system)?;
        }
        if has_paren {
            self.expect(system, b")")?;
        }
        let mut full_ty = Line::new();
        if has_paren && self.is(b"(") {
            self.advance(system)?;
            let mut params = Line::new();
            let mut pi = 0;
            while !self.is(b")") && self.t.kind != Kind::End {
                if pi > 0 {
                    self.expect(system, b",")?;
                    params.put(b" ");
                }
                if self.is(b"...") {
                    self.advance(system)?;
                    params.put(b"...");
                    break;
                }
                let pm = self.mark();
                self.type_name(system)?;
                if self.is_name() {
                    self.advance(system)?;
                }
                let mut piece = Line::new();
                self.cpp_copy(system, pm, self.mark(), &mut piece)?;
                self.out.truncate(pm);
                if pi == 0 && self.is(b")") && piece.get() == b"void" {
                    break;
                }
                params.put(piece.get());
                pi += 1;
            }
            self.expect(system, b")")?;
            let mut is_const = false;
            loop {
                if self.is_keyword(Keyword::Const) {
                    is_const = true;
                    self.advance(system)?;
                } else if self.is_keyword(Keyword::Volatile) || self.is(b"&") || self.is(b"&&") {
                    self.advance(system)?;
                } else if self.cpp_noexcept(system)? {
                    continue;
                } else {
                    break;
                }
            }
            full_ty.put(b"(member-fn-ptr ");
            if is_const {
                full_ty.put(b"(const ");
                full_ty.put(cname.get());
                full_ty.put(b")");
            } else {
                full_ty.put(cname.get());
            }
            full_ty.put(b" [");
            full_ty.put(params.get());
            full_ty.put(b"] ");
            full_ty.put(base_ty.get());
            full_ty.put(b")");
        } else {
            full_ty.put(b"(member-ptr ");
            full_ty.put(cname.get());
            full_ty.put(b" ");
            full_ty.put(base_ty.get());
            full_ty.put(b")");
        }
        if full_ty.overflow || base_ty.overflow {
            return Err(self.cpp_long());
        }
        self.out.truncate(c);
        self.cpp_write_line(system, &full_ty)?;
        Ok(Some(0))
    }

    pub(crate) fn cpp_member_ptr_decl(&mut self, system: &mut System) -> Result<bool, Error> {
        if self.cpp.class_count == 0 {
            return Ok(false);
        }
        if self.t.kind == Kind::Keyword {
            match self.t.keyword {
                Keyword::For
                | Keyword::While
                | Keyword::Do
                | Keyword::If
                | Keyword::Else
                | Keyword::Switch
                | Keyword::Case
                | Keyword::Default
                | Keyword::Return
                | Keyword::Break
                | Keyword::Continue
                | Keyword::Goto => return Ok(false),
                _ => {}
            }
        } else if self.is(b"{") || self.is(b"}") || self.is(b";") {
            return Ok(false);
        }
        let start = self.cpp_record(system)?;
        let mut found = false;
        let mut depth = 0u32;
        let mut angles = 0u32;
        let mut prev_colon = false;
        let mut saw_double_colon = false;
        let mut paren_tokens = 0usize;
        let mut steps = 0usize;
        while steps < 16 && self.t.kind != Kind::End {
            if depth == 0
                && angles == 0
                && (self.is(b";")
                    || self.is(b"{")
                    || self.is(b"}")
                    || self.is(b"=")
                    || self.is(b","))
            {
                break;
            }
            if depth > 0 && self.is(b",") {
                break;
            }
            if angles == 0
                && depth <= 1
                && (depth == 0 || paren_tokens == 3)
                && saw_double_colon
                && self.is(b"*")
            {
                found = true;
                break;
            }
            saw_double_colon = prev_colon && self.is(b":");
            prev_colon = self.is(b":") && !saw_double_colon;
            if self.is(b"(") || self.is(b"[") {
                depth += 1;
                if depth == 1 {
                    paren_tokens = 0;
                }
            } else if self.is(b")") || self.is(b"]") {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            } else if depth == 0 && self.is(b"<") {
                angles += 1;
            } else if depth == 0 && self.is(b">") {
                angles = angles.saturating_sub(1);
            } else if depth == 0 && self.is(b">>") {
                angles = angles.saturating_sub(2);
            } else if depth == 1 {
                paren_tokens += 1;
            }
            self.advance(system)?;
            steps += 1;
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if !found {
            return Ok(false);
        }
        let m = self.mark();
        let mut s = Specifiers::new(m);
        self.declaration_specifiers(system, &mut s)?;
        let mut base_ty = Line::new();
        self.cpp_copy(system, s.type_start, s.end, &mut base_ty)?;
        self.out.truncate(m);
        let is_fn = self.is(b"(");
        if is_fn {
            self.advance(system)?;
        }
        if !self.is_name() {
            return Err(self.expected(b"a class name before `::*`"));
        }
        let (cw, cn) = self.cpp_word();
        let class = self.cpp_class_or_typedef(&cw[..cn]);
        let mut cname = Line::new();
        if class != NONE {
            cname.put(self.cpp.class_at(class).lisp());
        } else {
            cname.put(&cw[..cn]);
        }
        self.advance(system)?;
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        self.expect(system, b"*")?;
        while self.is_keyword(Keyword::Const) || self.is_keyword(Keyword::Volatile) {
            self.advance(system)?;
        }
        let mut vname = Line::new();
        if self.is_name() {
            let (vw, vn) = self.cpp_word();
            vname.put(&vw[..vn]);
            self.advance(system)?;
        } else {
            vname.put(b"_");
        }
        let mut full_ty = Line::new();
        if is_fn {
            self.expect(system, b")")?;
        }
        if is_fn && self.is(b"(") {
            self.expect(system, b"(")?;
            let mut params = Line::new();
            let mut pi = 0;
            while !self.is(b")") && self.t.kind != Kind::End {
                if pi > 0 {
                    self.expect(system, b",")?;
                    params.put(b" ");
                }
                if self.is(b"...") {
                    self.advance(system)?;
                    params.put(b"...");
                    break;
                }
                let pm = self.mark();
                self.type_name(system)?;
                if self.is_name() {
                    self.advance(system)?;
                }
                let mut piece = Line::new();
                self.cpp_copy(system, pm, self.mark(), &mut piece)?;
                self.out.truncate(pm);
                if pi == 0 && self.is(b")") && piece.get() == b"void" {
                    break;
                }
                params.put(piece.get());
                pi += 1;
            }
            self.expect(system, b")")?;
            let mut is_const = false;
            loop {
                if self.is_keyword(Keyword::Const) {
                    is_const = true;
                    self.advance(system)?;
                } else if self.is_keyword(Keyword::Volatile) || self.is(b"&") || self.is(b"&&") {
                    self.advance(system)?;
                } else if self.cpp_noexcept(system)? {
                    continue;
                } else {
                    break;
                }
            }
            full_ty.put(b"(member-fn-ptr ");
            if is_const {
                full_ty.put(b"(const ");
                full_ty.put(cname.get());
                full_ty.put(b")");
            } else {
                full_ty.put(cname.get());
            }
            full_ty.put(b" [");
            full_ty.put(params.get());
            full_ty.put(b"] ");
            full_ty.put(base_ty.get());
            full_ty.put(b")");
        } else {
            full_ty.put(b"(member-ptr ");
            full_ty.put(cname.get());
            full_ty.put(b" ");
            full_ty.put(base_ty.get());
            full_ty.put(b")");
        }
        let mut init = Line::new();
        if self.is(b"=") {
            self.advance(system)?;
            let im = self.mark();
            self.assignment_expression(system)?;
            self.cpp_copy(system, im, self.mark(), &mut init)?;
            self.out.truncate(im);
        }
        self.expect(system, b";")?;
        let mut out = Line::new();
        if self.scope.depth > 0 {
            out.put(b"(local ");
        } else {
            out.put(b"(def ");
        }
        out.put(vname.get());
        out.put(b" ");
        out.put(full_ty.get());
        if init.length > 0 {
            out.put(b" ");
            out.put(init.get());
        }
        out.put(b")");
        if self.scope.depth == 0 {
            out.put(b"\n");
        }
        if out.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_write_line(system, &out)?;
        Ok(true)
    }

    pub(crate) fn cpp_parameter_variables(
        &mut self,
        system: &mut System,
        l: &Lisp,
        params: usize,
        depth: usize,
    ) -> Result<(), Error> {
        if params == NIL || l.shape(params) != Shape::Vector {
            return Ok(());
        }
        let mut p = l.first(params);
        let at = self.t;
        while p != NIL {
            let (ty, next) = super::lisp::parameter(l, p);
            if ty != NIL && l.bytes(p) != b"_" {
                let (class, reach) = self.cpp_reach(l, ty);
                let index = self.pp.intern(system, l.bytes(p))?;
                if self.scope.depth > 0 {
                    self.scope.bind(system, index, false)?;
                }
                let kept = self.cpp_put(system, l.bytes(ty))?;
                self.cpp_variable(&at, index, class, reach, false, depth, kept)?;
            }
            p = next;
        }
        Ok(())
    }

    pub(crate) fn cpp_parameters(
        &mut self,
        system: &mut System,
        l: &Lisp,
        params: usize,
        result: usize,
    ) -> Result<(), Error> {
        self.cpp.function_depth = self.scope.depth + 1;
        self.cpp.result = if result == NIL {
            self.cpp_put(system, b"void")?
        } else {
            self.cpp_put(system, l.bytes(result))?
        };
        let depth = self.scope.depth + 1;
        self.cpp_parameter_variables(system, l, params, depth)
    }

    pub(crate) fn cpp_qualified(&mut self, system: &mut System, name: &Name) -> Result<(), Error> {
        if name.given
            && let Some(what) = super::dialect::not_covered(name.spelling())
        {
            return Err(Error::at(
                b"X005",
                &name.token,
                &[
                    what,
                    b" are not in the covered C++ subset (specification section 11.4)",
                ],
            ));
        }
        if !self.is(b":") || self.cpp.class != NONE && self.scope.depth > 0 {
            return Ok(());
        }
        self.advance(system)?;
        if !self.is(b":") {
            return Err(self.expected(b"`;`"));
        }
        self.advance(system)?;
        if self.is(b"*") {
            return Err(self.cpp_not_covered(b"pointers to members"));
        }
        if self.scope.depth == 0 {
            return Err(Error::at(
                b"X005",
                &name.token,
                &[b"this qualified declarator is not in the covered C++ subset (specification section 11.4)"],
            ));
        }
        Err(Error::at(
            b"X005",
            &name.token,
            &[b"qualified names (`A::x`) are not in the covered C++ subset (specification section 11.4)"],
        ))
    }

    pub(crate) fn cpp_scoped_case(
        &mut self,
        system: &mut System,
        word: &[u8],
    ) -> Result<bool, Error> {
        let e = self.cpp.scoped_enum;
        if e == NONE {
            return Ok(false);
        }
        let cases = self.cpp.scoped_cases.get();
        let mut start = 0;
        let mut found = false;
        let mut i = 0;
        while i < cases.len() {
            if cases[i] == b' ' {
                found |= &cases[start..i] == word;
                start = i + 1;
            }
            i += 1;
        }
        if !found {
            return Ok(false);
        }
        let mut line = Line::new();
        self.cpp_tag_lisp(e, &mut line);
        line.put(b".");
        line.put(word);
        self.cpp_write_line(system, &line)?;
        self.advance(system)?;
        Ok(true)
    }

    pub(crate) fn cpp_scoped_enumerator_use(
        &mut self,
        system: &mut System,
        found: Found,
    ) -> Result<bool, Error> {
        let i = match found {
            Found::Tag(i) if self.cpp.tags[i].1 == b"enum." => i,
            _ => return Ok(false),
        };
        let start = self.cpp_record(system)?;
        let ahead = self.cpp_enumerator_name_ahead(system);
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if !ahead? {
            return Ok(false);
        }
        self.advance(system)?;
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        let (w, n) = self.cpp_word();
        let mut line = Line::new();
        let class = self.cpp.tag_classes[i];
        let space = self.cpp.tag_spaces[i];
        if self.cpp.tag_scoped[i] {
            self.cpp_tag_lisp(i, &mut line);
            line.put(b".");
            line.put(&w[..n]);
        } else if class != NONE {
            line.put(self.cpp.class_at(class).lisp());
            line.put(b".");
            line.put(&w[..n]);
        } else if space != super::state::GLOBAL {
            self.cpp_put_item(space, &w[..n], &mut line);
        } else {
            line.put(&w[..n]);
        }
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_write_line(system, &line)?;
        self.advance(system)?;
        Ok(true)
    }

    pub(crate) fn cpp_static_self_init(
        &mut self,
        system: &mut System,
        c: usize,
        global: &[u8],
        out: &mut Line,
        depth: usize,
    ) -> Result<bool, Error> {
        if depth > 4 || c == NONE {
            return Ok(false);
        }
        let cl = self.cpp.class_at(c);
        if cl.base != NONE || cl.union {
            return Ok(false);
        }
        let mut fields = [NONE; 8];
        let mut fcount = 0usize;
        let mut mi = 0usize;
        while mi < self.cpp.member_count {
            let m = self.cpp.member_at(mi);
            if m.class == c && m.role == Role::Field && m.instance == NONE {
                if fcount >= fields.len() {
                    return Ok(false);
                }
                fields[fcount] = mi;
                fcount += 1;
            }
            mi += 1;
        }
        if fcount == 0 {
            return Ok(false);
        }
        if cl.constructor == NONE {
            if fcount != 1 {
                return Ok(false);
            }
            let fm = self.cpp.member_at(fields[0]);
            if fm.field_class == NONE || fm.field_reach != Reach::Value {
                return Ok(false);
            }
            let mut inner = Line::new();
            if !self.cpp_static_self_init(system, fm.field_class, global, &mut inner, depth + 1)?
                || inner.overflow
            {
                return Ok(false);
            }
            out.put(b"(make ");
            out.put(cl.lisp());
            out.put(b" {:");
            out.put(fm.name());
            out.put(b" ");
            out.put(inner.get());
            out.put(b"})");
            return Ok(!out.overflow);
        }
        let mut i = 0usize;
        while i < fcount {
            let fm = self.cpp.member_at(fields[i]);
            if fm.field_class != c || fm.field_reach != Reach::Pointer {
                return Ok(false);
            }
            i += 1;
        }
        let k = self.cpp_constructor(c);
        if k == NONE {
            return Ok(false);
        }
        let cm = self.cpp.member_at(k);
        if cm.body.1 <= cm.body.0 {
            return Ok(false);
        }
        if !self.cpp_body_assigns_this(system, c, cm.body, &fields[..fcount], 0)? {
            return Ok(false);
        }
        out.put(b"(make ");
        out.put(cl.lisp());
        out.put(b" {");
        i = 0;
        while i < fcount {
            let fm = self.cpp.member_at(fields[i]);
            if i > 0 {
                out.put(b", ");
            }
            out.put(b":");
            out.put(fm.name());
            out.put(b" (cast (ptr ");
            out.put(cl.lisp());
            out.put(b") (addr-of ");
            out.put(global);
            out.put(b"))");
            i += 1;
        }
        out.put(b"})");
        Ok(!out.overflow)
    }

    pub(crate) fn cpp_tag(
        &mut self,
        system: &mut System,
        name: &[u8],
        kind: &'static [u8],
    ) -> Result<usize, Error> {
        let ns = self.cpp_tag_space();
        let class = self.cpp_enum_class();
        let mut i = 0;
        while i < self.cpp.tag_count {
            let (t, _, n) = self.cpp.tags[i];
            if &t[..n] == name && self.cpp.tag_spaces[i] == ns && self.cpp.tag_classes[i] == class {
                self.declare(system, name, crate::lex::token::NO_NAME, true)?;
                return Ok(i);
            }
            i += 1;
        }
        if self.cpp.tag_count == TAGS || name.len() > NAME {
            return Err(self.cpp_long());
        }
        let mut t = [0u8; NAME];
        t[..name.len()].copy_from_slice(name);
        self.cpp.tags[self.cpp.tag_count] = (t, kind, name.len());
        self.cpp.tag_spaces[self.cpp.tag_count] = ns;
        self.cpp.tag_classes[self.cpp.tag_count] = class;
        if class != NONE && self.cpp.nested_tag_count < 256 {
            let ntc = self.cpp.nested_tag_count;
            self.cpp.nested_tags[ntc] = self.cpp.tag_count as u16;
            self.cpp.nested_tag_count = ntc + 1;
        }
        self.cpp.tag_scoped[self.cpp.tag_count] = false;
        self.cpp.tag_underlying[self.cpp.tag_count] = (0, 0);
        self.cpp.tag_count += 1;
        self.declare(system, name, crate::lex::token::NO_NAME, true)?;
        Ok(self.cpp.tag_count - 1)
    }

    pub(crate) fn cpp_tag_lisp(&self, i: usize, line: &mut Line) {
        let (name, kind, n) = self.cpp.tags[i];
        let class = self.cpp.tag_classes[i];
        if class != NONE {
            line.put(self.cpp.class_at(class).lisp());
            line.put(b".");
            line.put(&name[..n]);
        } else if self.cpp.tag_spaces[i] == super::state::GLOBAL {
            line.put(kind);
            line.put(&name[..n]);
        } else {
            self.cpp_put_item(self.cpp.tag_spaces[i], &name[..n], line);
        }
    }

    pub(crate) fn cpp_tag_space(&self) -> usize {
        if self.scope.depth == 0 && self.cpp.class == NONE {
            self.cpp.namespace
        } else {
            super::state::GLOBAL
        }
    }

    fn cpp_type_found(&mut self, system: &mut System, found: Found) -> Result<bool, Error> {
        let at = self.t;
        match found {
            Found::Class(c) => {
                self.cpp_complete_pending_class(system, c, &at)?;
                if self.cpp.class_at(c).namespace != super::state::GLOBAL {
                    let k = self.cpp.class_at(c);
                    self.write(system, k.lisp())?;
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            Found::Typedef(i) => {
                let mut ty = [0u8; super::state::TYPE];
                let k = self.cpp.typedef_type(i, &mut ty);
                let c = self.cpp_class_of_type(&ty[..k]);
                if c != NONE {
                    self.cpp_complete_pending_class(system, c, &at)?;
                }
                if i < super::state::HASH_CAP
                    && self.cpp.typedef_depth[i] > 0
                    && self.cpp.typedef_depth[i] != super::state::NO_U16
                {
                    self.write(system, &ty[..k])?;
                    return Ok(true);
                }
                if self.cpp.typedef_meta(i).0 != super::state::GLOBAL {
                    let mut n = [0u8; NAME];
                    let l = self.cpp.typedef_name(i, &mut n);
                    self.write(system, &n[..l])?;
                    Ok(true)
                } else {
                    Ok(false)
                }
            }
            Found::Tag(i) => {
                let mut line = Line::new();
                self.cpp_tag_lisp(i, &mut line);
                self.cpp_write_line(system, &line)?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub(crate) fn cpp_type_specifier(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        if self.cpp_is(b"decltype") {
            self.decltype_specifier(system, s)?;
            return Ok(true);
        }
        if self.cpp.class != NONE && self.cpp_is(b"this") {
            self.cpp.deducing_this = true;
            self.advance(system)?;
            return Ok(true);
        }
        if self.t.kind == Kind::Identifier {
            let txt = self.text();
            if txt == b"__remove_cv" || txt == b"__remove_const" || txt == b"__remove_volatile" {
                return self.cpp_remove_qualifiers(system, s);
            }
            if txt == b"__underlying_type" {
                return self.cpp_underlying_type(system, s);
            }
            if txt == b"__make_integer_seq" {
                return self.cpp_make_integer_seq(system, s);
            }
            if txt == b"__type_pack_element" {
                return self.cpp_type_pack_element(system, s);
            }
        }
        if self.cpp_is(b"typename") && self.cpp_template_member_type(system, s)? {
            return Ok(true);
        }
        if (self.cpp_is(b"typename") || self.t.kind == Kind::TypedefName)
            && (self.cpp_dependent_type(system, s)? || self.cpp_member_type(system, s)?)
        {
            return Ok(true);
        }
        if self.cpp_is(b"typename") {
            self.advance(system)?;
            return self.cpp_type_specifier(system, s);
        }
        if self.is(b":") {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let is_global = self.is(b":");
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            if is_global {
                self.advance(system)?;
                self.expect(system, b":")?;
                let ns = self.nested_name_specifier(system, super::state::GLOBAL)?;
                if self.is_name() && self.cpp.concept(self.text()) != NONE {
                    self.advance(system)?;
                    if self.is(b"<") {
                        self.skip_angles(system)?;
                    }
                    return self.cpp_type_specifier(system, s);
                }
                if !(self.is_name() || self.t.kind == Kind::TypedefName) {
                    return Err(self.expected(b"a type name after `::`"));
                }
                let mut t = self.cpp.class_template_in(ns, self.text());
                if t == NONE {
                    t = self.cpp.type_template_in(ns, self.text(), true);
                }
                if t != NONE {
                    return self.cpp_template_type_member(system, s, t);
                }
                let found = self
                    .cpp
                    .type_in(ns, self.text(), self.scope.depth, USING_STEPS);
                if found == Found::Nothing && self.t.kind != Kind::TypedefName {
                    return Err(self.expected(b"a type name after `::`"));
                }
                let before = self.mark();
                if !self.cpp_type_found(system, found)? {
                    self.write_token(system)?;
                }
                s.written = true;
                self.advance(system)?;
                if let Found::Class(c) = found {
                    self.cpp_class_qualifier(system, before, c, NONE)?;
                }
                return Ok(true);
            }
        }
        if self.t.kind == Kind::TypedefName && self.cpp_bound_type(system, s)? {
            return Ok(true);
        }
        let active_class = if self.cpp.class != NONE {
            self.cpp.class
        } else if self.cpp.qualified.found {
            self.cpp.qualified.class
        } else {
            NONE
        };
        if (self.t.kind == Kind::TypedefName || self.t.kind == Kind::Identifier)
            && active_class != NONE
            && !self.cpp_is(b"decltype")
            && !self.cpp_is(b"typename")
        {
            let i = self.cpp.member_typedef_visible(active_class, self.text());
            if i != NONE {
                let mut t = [0u8; TYPE];
                let n = self.cpp.typedef_type(i, &mut t);
                self.write(system, &t[..n])?;
                s.written = true;
                self.advance(system)?;
                return Ok(true);
            }
            let nc = self.cpp.nested_class_visible(active_class, self.text());
            if nc != NONE {
                let at = self.t;
                self.cpp_complete_pending_class(system, nc, &at)?;
                let mut ln = Line::new();
                ln.put(self.cpp.class_at(nc).lisp());
                self.write(system, ln.get())?;
                s.written = true;
                self.advance(system)?;
                return Ok(true);
            }
            let mut mct = self.cpp.member_class_template(active_class, self.text());
            if mct == NONE {
                mct = self.cpp.member_alias_template(active_class, self.text());
            }
            if mct != NONE {
                return self.cpp_template_type_member(system, s, mct);
            }
        }
        if self.t.kind == Kind::TypedefName {
            if self.scope.depth > 0 {
                let i = self.cpp.local_typedef(self.text());
                if i != NONE {
                    let mut t = [0u8; TYPE];
                    let n = self.cpp.typedef_type(i, &mut t);
                    let at = self.t;
                    let c = self.cpp_class_of_type(&t[..n]);
                    if c != NONE {
                        self.cpp_complete_pending_class(system, c, &at)?;
                    }
                    self.write(system, &t[..n])?;
                    s.written = true;
                    self.advance(system)?;
                    return Ok(true);
                }
            }
            let ns = self.cpp_namespace_here();
            if ns != NONE
                && !(self.text() == b"std"
                    && self.cpp.namespace_in(super::state::GLOBAL, b"std") == NONE)
            {
                self.advance(system)?;
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                let ns = self.nested_name_specifier(system, ns)?;
                if self.is_name() && self.cpp.concept(self.text()) != NONE {
                    self.advance(system)?;
                    if self.is(b"<") {
                        self.skip_angles(system)?;
                    }
                    return self.cpp_type_specifier(system, s);
                }
                if !(self.is_name() || self.t.kind == Kind::TypedefName) {
                    return Err(self.expected(b"a type name after `::`"));
                }
                let mut t = self.cpp.class_template_in(ns, self.text());
                if t == NONE {
                    t = self.cpp.type_template_in(ns, self.text(), true);
                }
                if t != NONE {
                    return self.cpp_template_type_member(system, s, t);
                }
                let found = self
                    .cpp
                    .type_in(ns, self.text(), self.scope.depth, USING_STEPS);
                if found == Found::Nothing && self.t.kind != Kind::TypedefName {
                    return Err(self.expected(b"a type name after `::`"));
                }
                let before = self.mark();
                if !self.cpp_type_found(system, found)? {
                    self.write_token(system)?;
                }
                s.written = true;
                self.advance(system)?;
                if let Found::Class(c) = found {
                    self.cpp_class_qualifier(system, before, c, NONE)?;
                }
                return Ok(true);
            }
            let parameter = self.cpp_declaring_name(self.t.name);
            let mut t = if parameter {
                NONE
            } else {
                self.cpp.class_template(self.text())
            };
            if t == NONE && !parameter {
                t = self.cpp.type_template(self.text(), true);
            }
            if t != NONE {
                return self.cpp_template_type_member(system, s, t);
            }
            let found = self.cpp.type_named(self.text(), self.scope.depth);
            if let Found::Class(c) = found {
                let before = self.mark();
                let k = self.cpp.class_at(c);
                self.write(system, k.lisp())?;
                s.written = true;
                self.advance(system)?;
                if !self.cpp_top_level() && self.is(b":") {
                    let start = self.cpp_record(system)?;
                    self.advance(system)?;
                    if self.is(b":") {
                        self.advance(system)?;
                        if self.cpp_is(b"template") {
                            self.advance(system)?;
                        }
                        if self.is_name() {
                            let at_c = self.t;
                            self.cpp_complete_pending_class(system, c, &at_c)?;
                            let (mw, mn) = self.cpp_word();
                            let td = self.cpp.member_typedef_of(c, &mw[..mn]);
                            let nested = if td == NONE {
                                self.cpp.nested_class_visible(c, &mw[..mn])
                            } else {
                                NONE
                            };
                            let mct = if td == NONE && nested == NONE {
                                let mt = self.cpp.member_class_template(c, &mw[..mn]);
                                if mt != NONE {
                                    mt
                                } else {
                                    self.cpp.member_alias_template(c, &mw[..mn])
                                }
                            } else {
                                NONE
                            };
                            if mct != NONE {
                                self.cpp_stop();
                                self.out.truncate(before);
                                return self.cpp_template_type_member(system, s, mct);
                            }
                            if td != NONE || nested != NONE {
                                self.cpp_stop();
                                self.out.truncate(before);
                                if td != NONE {
                                    let mut tbuf = [0u8; TYPE];
                                    let tn = self.cpp.typedef_type(td, &mut tbuf);
                                    self.write(system, &tbuf[..tn])?;
                                } else {
                                    let nk = self.cpp.class_at(nested);
                                    self.write(system, nk.lisp())?;
                                }
                                self.advance(system)?;
                                return Ok(true);
                            }
                        }
                    }
                    let r = self.cpp_range(start);
                    self.cpp_replay(system, r.start, r.end, NONE)?;
                }
                self.cpp_class_qualifier(system, before, c, NONE)?;
                return Ok(true);
            }
            if self.cpp_type_found(system, found)? {
                s.written = true;
                self.advance(system)?;
                return Ok(true);
            }
            if self.text() == b"bool" {
                self.write(system, b"_Bool")?;
                s.written = true;
                self.advance(system)?;
                return Ok(true);
            }
            let t = self.text();
            if t == b"wchar_t" || t == b"char8_t" || t == b"char16_t" || t == b"char32_t" {
                let (w, n) = self.cpp_word();
                self.write(system, &w[..n])?;
                s.written = true;
                self.advance(system)?;
                return Ok(true);
            }
            if self.text() == b"std" {
                self.standard_type(system)?;
                s.written = true;
                return Ok(true);
            }
            let mut i = 0;
            while i < self.cpp.tag_count {
                let (name, _, n) = self.cpp.tags[i];
                if &name[..n] == self.text() {
                    let mut line = Line::new();
                    self.cpp_tag_lisp(i, &mut line);
                    self.cpp_write_line(system, &line)?;
                    s.written = true;
                    self.advance(system)?;
                    return Ok(true);
                }
                i += 1;
            }
            return Ok(false);
        }
        if self.cpp.generic
            && self.cpp.qualified.found
            && self.cpp.qualified.class == NONE
            && self.cpp.in_param_spec
            && !self.cpp.in_pattern
            && self.t.kind == Kind::Identifier
        {
            let (w, n) = self.cpp_word();
            self.write(system, &w[..n])?;
            s.written = true;
            self.advance(system)?;
            return Ok(true);
        }
        if self.is_keyword(Keyword::Struct) {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            self.cpp_class_attributes(system)?;
            let mut defined = false;
            if self.is_name() {
                let (w, n) = self.cpp_word();
                let unknown = self.cpp.class_named(&w[..n], self.scope.depth) == NONE;
                self.advance(system)?;
                defined = unknown && (self.is(b"{") || self.is(b":"));
            }
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            if defined {
                return Ok(false);
            }
            self.advance(system)?;
            self.cpp_class_attributes(system)?;
            if !self.is_name() {
                if self.is(b"{") {
                    self.cpp_replay(system, r.start, r.end, NONE)?;
                    let a0 = self.mark();
                    let c0 = self.cpp.class_count;
                    self.cpp.class_in_declaration = true;
                    let read = self.class_specifier(system);
                    self.cpp.class_in_declaration = false;
                    read?;
                    self.hoist(system, a0)?;
                    let c = if c0 < self.cpp.class_count {
                        c0
                    } else {
                        self.cpp.class_count - 1
                    };
                    let k = self.cpp.class_at(c);
                    self.write(system, k.lisp())?;
                    s.written = true;
                    s.anonymous = true;
                    return Ok(true);
                }
                return Err(self.expected(b"a class name or `{`"));
            }
            let (w, n) = self.cpp_word();
            let mut c = self.cpp.class_named(&w[..n], self.scope.depth);
            if c == NONE {
                c = self.cpp_class_elaborated(system)?;
            }
            let k = self.cpp.class_at(c);
            self.advance(system)?;
            if self.is(b"{") || self.is(b":") {
                if !k.complete {
                    self.cpp_replay(system, r.start, r.end, NONE)?;
                    let a0 = self.mark();
                    self.cpp.class_in_declaration = true;
                    let read = self.class_specifier(system);
                    self.cpp.class_in_declaration = false;
                    read?;
                    self.hoist(system, a0)?;
                    let k2 = self.cpp.class_at(c);
                    self.write(system, k2.lisp())?;
                    s.written = true;
                    return Ok(true);
                }
                return Err(self.cpp_not_covered(b"classes defined inside a declaration"));
            }
            self.write(system, k.lisp())?;
            s.written = true;
            return Ok(true);
        }
        Ok(false)
    }

    pub(crate) fn cpp_typedef(
        &mut self,
        system: &mut System,
        name: &[u8],
        at: &crate::lex::token::Token,
        c: u64,
        end: u64,
    ) -> Result<(), Error> {
        let mut line = Line::new();
        self.cpp_copy(system, c, end, &mut line)?;
        let ns = if self.scope.depth == 0 {
            self.cpp.namespace
        } else {
            super::state::GLOBAL
        };
        let mut dotted = Line::new();
        let class = self.cpp.member_typedef;
        if class != NONE {
            let k = self.cpp.class_at(class);
            dotted.put(k.lisp());
            dotted.put(b".");
            dotted.put(name);
            let i = self.cpp.member_typedef_of(class, name);
            if i != NONE && self.cpp.typedef_meta(i).2 == class && line.length <= TYPE {
                self.cpp.typedef_set_type(i, line.get());
                return Ok(());
            }
        } else {
            self.cpp_put_item(ns, name, &mut dotted);
        }
        if line.get() == dotted.get() {
            return Ok(());
        }
        if line.length > TYPE || dotted.length > NAME {
            return Err(Error::at(
                b"R010",
                at,
                &[b"a C++ typedef whose name or type is too long (NAME, TYPE)"],
            ));
        }
        let short = dotted.length - name.len();
        if let Some(idx) = self
            .cpp
            .typedef_add(dotted.get(), line.get(), ns, short, class)
        {
            if class == NONE && self.scope.depth > 0 && idx < super::state::HASH_CAP {
                self.cpp.typedef_depth[idx] = self.scope.depth as u16;
            }
        } else {
            return Err(Error::at(
                b"R010",
                at,
                &[b"more than 4096 C++ typedefs (TYPEDEFS)"],
            ));
        }
        Ok(())
    }

    pub(crate) fn cpp_variable(
        &mut self,
        at: &crate::lex::token::Token,
        name: u32,
        class: usize,
        reach: Reach,
        destroy: bool,
        depth: usize,
        ty: (u64, u64),
    ) -> Result<(), Error> {
        if self.cpp.variable_count == VARIABLES {
            return Err(Error::at(b"R010", at, &[b"too many local names in scope"]));
        }
        self.cpp.variables[self.cpp.variable_count] = Variable {
            name,
            depth,
            class,
            reach,
            destroy,
            ty,
            namespace: self.cpp.namespace,
            static_symbol: (0, 0),
            const_val: None,
            local_fn: NONE,
        };
        self.cpp.variable_count += 1;
        Ok(())
    }

    fn declared_result(&mut self, system: &mut System, c: u64) -> Result<(u64, u64), Error> {
        let mut line = Line::new();
        let end = self.mark();
        self.cpp_copy(system, c, end, &mut line)?;
        self.cpp_keep_result(system, line.get())
    }

    pub(crate) fn destructor_name(&self, c: usize, line: &mut Line) {
        if !self.generic_special(c, b"~", line) {
            let d = self.cpp.special(c, super::state::Role::Destructor);
            if d != NONE {
                let dm = self.cpp.member_at(d);
                if dm.mangled_length > 0 {
                    line.put(dm.mangled());
                    return;
                }
            }
            self.class_nested(c, line);
            line.put(b"D1Ev");
        }
    }

    pub(crate) fn generic_special(&self, c: usize, prefix: &[u8], line: &mut Line) -> bool {
        let k = self.cpp.class_at(c);
        if !self.cpp.dependent || !super::generic::is_generic_class(k.lisp()) {
            return false;
        }
        line.put(k.lisp());
        line.put(b".");
        line.put(prefix);
        line.put(k.name());
        true
    }

    pub(crate) fn oracle_mangled(
        &mut self,
        system: &mut System,
        c: u64,
        name: &Name,
    ) -> Result<(), Error> {
        let mut line = Line::new();
        let end = self.mark();
        self.cpp_copy(system, c, end, &mut line)?;
        if line.overflow {
            return Ok(());
        }
        let asm_id = self.pp.intern(system, name.spelling())?;
        if self.cpp.asm_labelled(asm_id) {
            return Ok(());
        }
        let text = line.get();
        let head: &[u8] = b"(declare ";
        if !text.starts_with(head) {
            return Ok(());
        }
        let mut after = head.len();
        while after < text.len() && text[after] != b' ' {
            after += 1;
        }
        after += 1;
        if after >= text.len() {
            return Ok(());
        }
        let own_map = text[after] == b'{';
        let spellings: [&[u8]; 4] = [
            b":cheri_compartment ",
            b":cheriot_compartment ",
            b":cheri_libcall ",
            b":cheriot_libcall ",
        ];
        let mut entry = false;
        let mut si = 0;
        while si < spellings.len() {
            if find(text, spellings[si]).is_some() {
                entry = true;
                break;
            }
            si += 1;
        }
        if !entry || find(text, b":asm ").is_some() || find(text, b":cpp/mangled ").is_some() {
            return Ok(());
        }
        let mut l = Lisp::new();
        let form = match l.read(text) {
            Some(f) => f,
            None => {
                let mut whole = Line::new();
                whole.put(text);
                whole.put(b")");
                match l.read(whole.get()) {
                    Some(f) => f,
                    None => return Ok(()),
                }
            }
        };
        let params = parameters_of(&l, form);
        let mut m = Mangler::new();
        let t = self.cpp.typedefs();
        m.function(super::state::GLOBAL, name.spelling(), &l, params, &t);
        if m.unknown || m.out.overflow {
            return Ok(());
        }
        let mangled = m.out.get();
        let symbol = if mangled.starts_with(b"cxx/") {
            &mangled[4..]
        } else {
            mangled
        };
        let mut key = Line::new();
        if own_map {
            key.put(b":cpp/mangled \"");
            key.put(symbol);
            key.put(b"\", ");
        } else {
            key.put(b"{:cpp/mangled \"");
            key.put(symbol);
            key.put(b"\"} ");
        }
        if key.overflow {
            return Ok(());
        }
        let at = if own_map { after + 1 } else { after };
        self.out.insert(system, c + at as u64, key.get())?;
        Ok(())
    }
}

impl Parser {
    fn cpp_empty_class(&self, c: usize) -> bool {
        let mut cur = c;
        let mut guard = 0usize;
        while cur != NONE && guard < 32 {
            let cl = self.cpp.class_at(cur);
            if cl.vptr || self.cpp.class_has_fields(cur) {
                return false;
            }
            if cl.base_count > 1 {
                let mut bi = 0usize;
                while bi < cl.base_count {
                    if !self.cpp_empty_class(cl.bases[bi]) {
                        return false;
                    }
                    bi += 1;
                }
                return true;
            }
            cur = cl.base;
            guard += 1;
        }
        true
    }

    pub(crate) fn cpp_make_integer_seq(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        let at = self.t;
        self.advance(system)?;
        self.expect(system, b"<")?;
        if self.cpp.dependent || self.cpp.generic {
            self.skip_angles_inner(system)?;
            return Err(self.cpp_not_covered(b"clang's `__make_integer_seq` in a generic form"));
        }
        let mut ns = self.cpp.namespace;
        let mut qualified = false;
        if self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            ns = super::state::GLOBAL;
            qualified = true;
            ns = self.nested_name_specifier(system, ns)?;
        } else if self.is_name() || self.t.kind == Kind::TypedefName {
            let lead = self.cpp_namespace_here();
            if lead != NONE {
                self.advance(system)?;
                self.expect(system, b":")?;
                self.expect(system, b":")?;
                ns = self.nested_name_specifier(system, lead)?;
                qualified = true;
            }
        }
        let tpl = if self.is_name() || self.t.kind == Kind::TypedefName {
            if qualified {
                self.cpp.class_template_in(ns, self.text())
            } else {
                self.cpp.class_template(self.text())
            }
        } else {
            NONE
        };
        if tpl == NONE {
            return Err(self.expected(b"a class template in `__make_integer_seq`"));
        }
        self.advance(system)?;
        self.expect(system, b",")?;
        let a0 = self.mark();
        self.type_name(system)?;
        let a1 = self.mark();
        let mut elem_ty = Line::new();
        self.cpp_copy(system, a0, a1, &mut elem_ty)?;
        self.out.truncate(a0);
        self.expect(system, b",")?;
        let r = self.cpp_record_template_arg(system)?;
        self.close_angle(system)?;
        let n_val = match self.cpp_evaluate(system, r)? {
            Some(v) if v.v >= 0 => v.v as usize,
            _ => {
                return Err(Error::at(
                    b"X005",
                    &at,
                    &[b"could not evaluate count in `__make_integer_seq`"],
                ));
            }
        };
        let mut types = Line::new();
        types.put(elem_ty.get());
        let mut k = 0usize;
        while k < n_val {
            types.put(b" (the ");
            types.put(elem_ty.get());
            types.put(b" ");
            types.number(k as u64);
            types.put(b")");
            k += 1;
        }
        if elem_ty.overflow || types.overflow {
            return Err(self.cpp_long());
        }
        let c = self.instance_for(system, tpl, types.get(), &at)?;
        let mut base = Line::new();
        base.put(self.cpp.class_at(c).lisp());
        if self.is(b":") {
            let mut line = Line::new();
            self.dependent_member(system, base.get(), &at, b"(member-type ", &mut line)?;
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.cpp_member_types(&mut line);
            self.cpp_write_line(system, &line)?;
        } else {
            self.cpp_write_line(system, &base)?;
        }
        s.written = true;
        Ok(true)
    }

    pub(crate) fn cpp_record_enum_underlying(
        &mut self,
        system: &mut System,
        row: usize,
        u0: u64,
        u1: u64,
    ) -> Result<(), Error> {
        let mut ty = Line::new();
        self.cpp_copy(system, u0, u1, &mut ty)?;
        if !ty.overflow && ty.length > 0 {
            self.cpp.tag_underlying[row] = self.cpp_put(system, ty.get())?;
        }
        Ok(())
    }

    fn cpp_record_template_arg(
        &mut self,
        system: &mut System,
    ) -> Result<super::state::Range, Error> {
        let start = self.cpp_record(system)?;
        let mut angles = 0u32;
        let mut parens = 0u32;
        loop {
            if self.t.kind == Kind::End {
                self.cpp_stop();
                return Err(self.expected(b"`,` or `>` in template argument"));
            }
            if angles == 0 && parens == 0 && (self.is(b",") || self.is(b">") || self.is(b">>")) {
                break;
            }
            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                parens += 1;
            } else if (self.is(b")") || self.is(b"]") || self.is(b"}")) && parens > 0 {
                parens -= 1;
            } else if parens == 0 && self.is(b"<") {
                angles += 1;
            } else if parens == 0 && self.is(b">") && angles > 0 {
                angles -= 1;
            } else if parens == 0 && self.is(b">>") && angles > 0 {
                if angles >= 2 {
                    angles -= 2;
                } else {
                    break;
                }
            }
            self.advance(system)?;
        }
        Ok(self.cpp_range(start))
    }

    fn cpp_remove_qualifiers(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        let (w, n) = self.cpp_word();
        let word = &w[..n];
        let remove_const = word != b"__remove_volatile";
        let remove_volatile = word != b"__remove_const";
        self.advance(system)?;
        self.expect(system, b"(")?;
        let a0 = self.mark();
        self.type_name(system)?;
        let a1 = self.mark();
        let mut ty = Line::new();
        self.cpp_copy(system, a0, a1, &mut ty)?;
        self.out.truncate(a0);
        self.expect(system, b")")?;
        if ty.overflow {
            return Err(self.cpp_long());
        }
        if self.cpp.dependent || self.cpp.generic {
            return Err(self.cpp_not_covered(
                b"clang's `__remove_cv` and its kin over a template parameter in a generic form",
            ));
        }
        let mut t = ty.get();
        loop {
            if remove_const && t.starts_with(b"(const ") && t.ends_with(b")") {
                t = &t[7..t.len() - 1];
            } else if remove_volatile && t.starts_with(b"(volatile ") && t.ends_with(b")") {
                t = &t[10..t.len() - 1];
            } else {
                break;
            }
        }
        let mut out = [0u8; super::support::LINE];
        let k = t.len();
        out[..k].copy_from_slice(t);
        self.write(system, &out[..k])?;
        s.written = true;
        Ok(true)
    }

    pub(crate) fn cpp_type_pack_element(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        let at = self.t;
        self.advance(system)?;
        self.expect(system, b"<")?;
        if self.cpp.dependent || self.cpp.generic {
            self.skip_angles_inner(system)?;
            return Err(self.cpp_not_covered(b"clang's `__type_pack_element` in a generic form"));
        }
        let r = self.cpp_record_template_arg(system)?;
        let idx = match self.cpp_evaluate(system, r)? {
            Some(v) if v.v >= 0 => v.v as usize,
            _ => {
                return Err(Error::at(
                    b"X005",
                    &at,
                    &[b"could not evaluate index in `__type_pack_element`"],
                ));
            }
        };
        let mut chosen = Line::new();
        let mut found = false;
        let mut k = 0usize;
        while self.is(b",") {
            self.advance(system)?;
            let a0 = self.mark();
            self.type_name(system)?;
            let a1 = self.mark();
            if k == idx {
                self.cpp_copy(system, a0, a1, &mut chosen)?;
                found = true;
            }
            self.out.truncate(a0);
            k += 1;
        }
        self.close_angle(system)?;
        if !found || chosen.overflow {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"`__type_pack_element` index out of range"],
            ));
        }
        if self.is(b":") {
            let mut line = Line::new();
            self.dependent_member(system, chosen.get(), &at, b"(member-type ", &mut line)?;
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.cpp_member_types(&mut line);
            self.cpp_write_line(system, &line)?;
        } else {
            self.cpp_write_line(system, &chosen)?;
        }
        s.written = true;
        Ok(true)
    }

    fn cpp_underlying_type(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        let a0 = self.mark();
        self.type_name(system)?;
        let a1 = self.mark();
        let mut ty = Line::new();
        self.cpp_copy(system, a0, a1, &mut ty)?;
        self.out.truncate(a0);
        self.expect(system, b")")?;
        if ty.overflow {
            return Err(self.cpp_long());
        }
        if self.cpp.dependent || self.cpp.generic {
            return Err(self.cpp_not_covered(
                b"clang's `__underlying_type` over a template parameter in a generic form",
            ));
        }
        let mut t = ty.get();
        loop {
            if t.starts_with(b"(const ") && t.ends_with(b")") {
                t = &t[7..t.len() - 1];
            } else if t.starts_with(b"(volatile ") && t.ends_with(b")") {
                t = &t[10..t.len() - 1];
            } else {
                break;
            }
        }
        let bare = t.strip_prefix(b"enum.").unwrap_or(t);
        let mut found = (0u64, 0u64);
        let mut i = self.cpp.tag_count;
        while i > 0 {
            i -= 1;
            let mut lisp = Line::new();
            self.cpp_tag_lisp(i, &mut lisp);
            let tag_name = &self.cpp.tags[i].0[..self.cpp.tags[i].2];
            if lisp.get() == t || tag_name == bare || tag_name == t {
                found = self.cpp.tag_underlying[i];
                if found.1 > found.0 {
                    break;
                }
            }
        }
        if found.1 > found.0 {
            let mut u = Line::new();
            self.cpp_get(system, found, &mut u)?;
            self.write(system, u.get())?;
        } else {
            self.write(system, b"int")?;
        }
        s.written = true;
        Ok(true)
    }

    fn skip_angles_inner(&mut self, system: &mut System) -> Result<(), Error> {
        let mut depth = 1u32;
        while depth > 0 && self.t.kind != Kind::End {
            if self.is(b"<") {
                depth += 1;
                self.advance(system)?;
            } else if self.is(b">") {
                depth -= 1;
                self.advance(system)?;
            } else if self.is(b">>") {
                if depth >= 2 {
                    depth -= 2;
                    self.advance(system)?;
                } else {
                    self.close_angle(system)?;
                    depth = 0;
                }
            } else {
                self.advance(system)?;
            }
        }
        Ok(())
    }
}

pub fn arity(l: &Lisp, params: usize) -> (usize, bool) {
    if params == NIL || l.shape(params) != Shape::Vector {
        return (0, false);
    }
    let mut count = 0;
    let mut variadic = false;
    let mut p = l.first(params);
    while p != NIL {
        if l.bytes(p) == b"..." {
            variadic = true;
        } else {
            count += 1;
        }
        let (_, next) = super::lisp::parameter(l, p);
        p = next;
    }
    (count, variadic)
}

pub fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > hay.len() {
        return None;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

pub fn parameters_of(l: &Lisp, form: usize) -> usize {
    let mut p = l.nth(form, 2);
    if p != NIL && l.shape(p) == Shape::Vector && l.first(p) == NIL {
        let nx = l.next(p);
        if nx != NIL && (l.shape(nx) == Shape::Map || l.shape(nx) == Shape::Vector) {
            p = nx;
        }
    }
    if p != NIL && l.shape(p) == Shape::Map {
        p = l.next(p);
    }
    if p != NIL && l.shape(p) == Shape::Vector {
        p
    } else {
        NIL
    }
}
