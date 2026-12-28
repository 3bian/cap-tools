// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::lisp::{Lisp, NIL, Shape, parameter};
use super::mangle::Mangler;
use super::state::{BY_LEASE, FULLS, Full, NO_PARAM, NONE, PARAMS, Reach, Role, TEMPS, Temp};
use super::support::Line;
use crate::error::Error;
use crate::parse::declarations::Name;
use crate::parse::parser::Parser;
use cap_common::system::system::System;

pub const TEMPORARY: &[u8] = b"__cap_tmp.";
pub const COPY: &[u8] = b"__cap_copy.";
pub const MADE: &[u8] = b"{:cpp/made \"copy\"}";

impl Parser {
    pub(crate) fn cpp_full_open(&mut self) -> Result<(), Error> {
        if self.cpp.full_count == FULLS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"full-expressions nested too deeply (FULLS)"],
            ));
        }
        self.cpp.fulls[self.cpp.full_count] = Full {
            at: self.mark(),
            first: self.cpp.temp_count,
            conditional: self.cpp.conditional,
        };
        self.cpp.full_count += 1;
        Ok(())
    }

    pub(crate) fn cpp_full_close(
        &mut self,
        system: &mut System,
        returning: bool,
    ) -> Result<(), Error> {
        if self.cpp.full_count == 0 {
            return Ok(());
        }
        self.cpp.full_count -= 1;
        let f = self.cpp.fulls[self.cpp.full_count];
        if self.cpp.temp_count == f.first {
            return Ok(());
        }
        let end = self.mark();
        let mut head = Line::new();
        head.put(b"(begin");
        let mut i = f.first;
        while i < self.cpp.temp_count {
            head.put(b" (local ");
            self.temp_name(i, &mut head);
            head.put(b" ");
            head.put(self.cpp.class_at(self.cpp.temps[i].class).lisp());
            head.put(b")");
            i += 1;
        }
        head.put(b" ");
        if returning && self.whole_temporary(&f, end) {
            let mut text = Line::new();
            self.cpp_copy(system, f.at, end, &mut text)?;
            let mut name = Line::new();
            self.temp_name(f.first, &mut name);
            let call = temporary_call(text.get(), name.get());
            head.put(call);
            head.put(b" (move ");
            head.put(name.get());
            head.put(b"))");
            if head.overflow {
                return Err(self.cpp_long());
            }
            self.out.truncate(f.at);
            self.write(system, head.get())?;
        } else {
            if head.overflow {
                return Err(self.cpp_long());
            }
            self.wrap(system, f.at, head.get())?;
            self.write(system, b")")?;
            if self.cpp.operand.at == f.at && self.cpp.operand.end == end {
                self.cpp.operand.end = self.mark();
            }
        }
        self.cpp.temp_count = f.first;
        Ok(())
    }

    fn whole_temporary(&self, f: &Full, end: u64) -> bool {
        if self.cpp.temp_count != f.first + 1 {
            return false;
        }
        let t = self.cpp.temps[f.first];
        !t.copy && t.at == f.at && t.end == end
    }

    pub(crate) fn cpp_initializer_close(
        &mut self,
        system: &mut System,
        name: &Name,
    ) -> Result<bool, Error> {
        if self.cpp.full_count == 0 {
            return Ok(false);
        }
        let f = self.cpp.fulls[self.cpp.full_count - 1];
        let end = self.mark();
        let v = self.cpp.variable_count;
        let index = if name.given {
            self.pp.intern(system, name.spelling())?
        } else {
            0
        };
        let var = if v > 0 && name.given {
            self.cpp.variables[v - 1]
        } else {
            super::state::Variable {
                name: 0,
                depth: 0,
                class: NONE,
                reach: Reach::Plain,
                destroy: false,
                ty: (0, 0),
                namespace: super::state::GLOBAL,
                static_symbol: (0, 0),
                const_val: None,
                local_fn: NONE,
            }
        };
        let object =
            var.name == index && var.reach == Reach::Value && var.class != NONE && f.at > 0;
        if object && self.whole_temporary(&f, end) && self.cpp.temps[f.first].class == var.class {
            let mut text = Line::new();
            self.cpp_copy(system, f.at, end, &mut text)?;
            let mut tmp = Line::new();
            self.temp_name(f.first, &mut tmp);
            let args = temporary_arguments(text.get(), tmp.get());
            if text.overflow {
                return Err(self.cpp_long());
            }
            self.cpp.arguments = self.cpp_put(system, args)?;
            self.cpp.direct = true;
            self.cpp.initialized = false;
            self.out.truncate(f.at - 1);
            self.cpp.temp_count = f.first;
            self.cpp.full_count -= 1;
            return Ok(true);
        }
        let o = self.cpp.operand;
        let copied = object
            && self.cpp.temp_count == f.first
            && self.cpp.class_at(var.class).destructor
            && o.at == f.at
            && o.end == end
            && o.class == var.class
            && (o.reach == Reach::Value || o.reach == Reach::Reference);
        if copied {
            let mut text = Line::new();
            self.cpp_copy(system, f.at, end, &mut text)?;
            let t = text.get();
            if !t.starts_with(b"(call") && !t.starts_with(b"(begin") {
                let mut args = Line::new();
                if t.starts_with(b"(borrow-mut ") {
                    args.put(t);
                } else {
                    args.put(b"(borrow ");
                    args.put(t);
                    args.put(b")");
                }
                if args.overflow {
                    return Err(self.cpp_long());
                }
                self.cpp.arguments = self.cpp_put(system, args.get())?;
                self.cpp.direct = true;
                self.cpp.copying = true;
                self.cpp.initialized = false;
                self.out.truncate(f.at - 1);
                self.cpp.full_count -= 1;
                return Ok(true);
            }
        }
        let mut is_auto_var = false;
        if var.name == index && name.given && var.class == NONE && var.ty.1 > var.ty.0 {
            let mut vty = Line::new();
            self.cpp_get(system, var.ty, &mut vty)?;
            is_auto_var = super::declarations::find(vty.get(), b"__auto_type").is_some();
        }
        if is_auto_var
            && var.reach == Reach::Plain
            && o.at == f.at
            && o.end == end
            && o.class != NONE
            && o.reach == Reach::Value
            && (self.cpp.temp_count == f.first || self.cpp.class_at(o.class).lambda)
        {
            let v = self.cpp.variable_count - 1;
            self.cpp.variables[v].class = o.class;
            self.cpp.variables[v].reach = Reach::Value;
            self.cpp.variables[v].destroy = self.cpp.class_at(o.class).destructor;
        }
        if is_auto_var
            && var.reach == Reach::Reference
            && o.at == f.at
            && o.end == end
            && o.class != NONE
            && o.reach != Reach::Pointer
            && o.reach != Reach::Array
        {
            let v = self.cpp.variable_count - 1;
            self.cpp.variables[v].class = o.class;
        }
        self.cpp_full_close(system, false)?;
        Ok(false)
    }

    fn temporary_allowed(&self) -> Result<(), Error> {
        if self.cpp.temp_count == TEMPS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many temporaries in one full-expression (TEMPS)"],
            ));
        }
        Ok(())
    }

    fn temporary_is_scoped(&self) -> bool {
        let k = self.cpp.full_count;
        k == 0 || self.cpp.conditional > self.cpp.fulls[k - 1].conditional
    }

    fn bind_temporary(&mut self, number: u64, copy: bool, c: usize, at: u64) {
        self.cpp.temps[self.cpp.temp_count] = Temp {
            number,
            copy,
            class: c,
            at,
            end: self.mark(),
        };
        self.cpp.temp_count += 1;
    }

    fn temp_name(&self, i: usize, line: &mut Line) {
        let t = self.cpp.temps[i];
        line.put(if t.copy { COPY } else { TEMPORARY });
        line.number(t.number);
    }

    pub(crate) fn cpp_temporary_object(
        &mut self,
        system: &mut System,
        m: u64,
        c: usize,
    ) -> Result<(), Error> {
        self.temporary_allowed()?;
        self.advance(system)?;
        self.cpp_temporary_object_args(system, m, c)
    }

    fn cpp_tuple_temporary(
        &mut self,
        system: &mut System,
        m: u64,
        c: usize,
        close: &[u8],
    ) -> Result<bool, Error> {
        let (base_field, _) = self.cpp.member(c, b"__base_");
        if base_field == NONE {
            return Ok(false);
        }
        let impl_c = self.cpp.member_at(base_field).field_class;
        if impl_c == NONE {
            return Ok(false);
        }
        let impl_cl = self.cpp.class_at(impl_c);
        let leaf_count = impl_cl.base_count;
        if leaf_count == 0 {
            return Ok(false);
        }
        let argc = self.count_delimited_args(system, close)?;
        if argc != leaf_count || (argc == 1 && !self.cpp_tuple_arg_is_element(system, c)?) {
            return Ok(false);
        }
        let cl = self.cpp.class_at(c);
        let mut head = Line::new();
        head.put(b"(make ");
        head.put(cl.lisp());
        head.put(b" {:__base_ (make ");
        head.put(impl_cl.lisp());
        head.put(b" {");
        self.cpp_write_line(system, &head)?;
        let mut bi = 0usize;
        while bi < leaf_count {
            if bi > 0 {
                self.expect(system, b",")?;
                self.write(system, b", ")?;
            }
            let leaf_c = impl_cl.bases[bi];
            let leaf_cl = self.cpp.class_at(leaf_c);
            let mut fhead = Line::new();
            fhead.put(b":__base");
            if bi > 0 {
                fhead.put(b"_");
                fhead.number(bi as u64);
            }
            fhead.put(b" (make ");
            fhead.put(leaf_cl.lisp());
            fhead.put(b" {:__value_ ");
            self.cpp_write_line(system, &fhead)?;
            let mut wrap_close: &[u8] = b"";
            let (vf, _) = self.cpp.member(leaf_c, b"__value_");
            if vf != NONE {
                let mut vsig = Line::new();
                self.cpp_get(system, self.cpp.member_at(vf).signature, &mut vsig)?;
                let vb = vsig.get();
                if vb.starts_with(b"(lease read ") {
                    self.write(system, b"(borrow ")?;
                    wrap_close = b")";
                } else if vb.starts_with(b"(lease write ") || vb.starts_with(b"(rref ") {
                    self.write(system, b"(borrow-mut ")?;
                    wrap_close = b")";
                }
            }
            self.assignment_expression(system)?;
            if !wrap_close.is_empty() {
                self.write(system, wrap_close)?;
            }
            self.write(system, b"})")?;
            bi += 1;
        }
        self.expect(system, close)?;
        self.write(system, b"})})")?;
        self.cpp_operand(m, c, Reach::Value);
        Ok(true)
    }

    fn count_delimited_args(&mut self, system: &mut System, close: &[u8]) -> Result<usize, Error> {
        if self.is(close) {
            return Ok(0);
        }
        let start = self.cpp_record(system)?;
        let mut count = 1usize;
        let mut depth = 0u32;
        while self.t.kind != crate::lex::kind::Kind::End {
            if depth == 0 && self.is(close) {
                break;
            }
            if depth == 0 && self.is(b",") {
                count += 1;
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if (self.is(b")") || self.is(b"]") || self.is(b"}")) && depth > 0 {
                depth -= 1;
            }
            self.advance(system)?;
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(count)
    }

    fn cpp_tuple_arg_is_element(
        &mut self,
        system: &mut System,
        tuple_c: usize,
    ) -> Result<bool, Error> {
        let _ = system;
        if self.is_name() {
            let v = self.cpp.variable(self.t.name, self.scope.depth);
            if v != NONE && self.cpp.variables[v].class == tuple_c {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn cpp_temporary_object_args(
        &mut self,
        system: &mut System,
        m: u64,
        c: usize,
    ) -> Result<(), Error> {
        self.temporary_allowed()?;
        let brace = self.is(b"{");
        if !brace && !self.is(b"(") {
            return Err(self.cpp_not_covered(b"a class name used as a value"));
        }
        let ctor0 = self.cpp_constructor(c);
        if !brace && ctor0 != NONE && self.cpp.member_at(ctor0).template != NONE {
            return self.cpp_templated_temporary_ctor(system, m, c, ctor0);
        }
        self.advance(system)?;
        let close: &[u8] = if brace { b"}" } else { b")" };
        let class = self.cpp.class_at(c);
        if class.name() == b"tuple"
            && class.lisp().starts_with(b"std.__1.tuple<")
            && !self.is(close)
            && self.cpp_tuple_temporary(system, m, c, close)?
        {
            return Ok(());
        }
        let trivial_empty_default = self.is(close)
            && !class.polymorphic
            && class.base == NONE
            && class.constructor != NONE
            && self.cpp.member_at(class.constructor).defaulted
            && !self.cpp.class_has_fields(c);
        if (class.constructor == NONE && !class.construct) || trivial_empty_default {
            if self.is(close) {
                self.advance(system)?;
                let mut line = Line::new();
                line.put(b"(zero-init ");
                line.put(class.lisp());
                line.put(b")");
                self.cpp_write_line(system, &line)?;
            } else {
                let mut line = Line::new();
                line.put(b"(make ");
                line.put(class.lisp());
                self.cpp_write_line(system, &line)?;
                loop {
                    self.write(system, b" ")?;
                    self.assignment_expression(system)?;
                    if !self.is(b",") {
                        break;
                    }
                    self.advance(system)?;
                    if self.is(close) {
                        break;
                    }
                }
                self.expect(system, close)?;
                self.write(system, b")")?;
            }
            self.cpp_operand(m, c, Reach::Value);
            return Ok(());
        }
        let scoped = self.cpp.full_count == 0
            || (self.temporary_is_scoped() && self.cpp.class_at(c).destructor);
        if close == b"}" {
            if let Some((il_ctor, il_cls, elem_ty)) = self.find_initializer_list_ctor(system, c)? {
                let argc = self.count_braced_args(system)?;
                let use_il = argc >= 2 || (argc == 0 && !self.has_zero_arg_ctor(system, c)?);
                if use_il {
                    self.cpp.temporaries += 1;
                    let tmp_num = self.cpp.temporaries;
                    self.cpp.temporaries += 1;
                    let arr_num = self.cpp.temporaries;
                    let mut tmp_name = Line::new();
                    tmp_name.put(TEMPORARY);
                    tmp_name.number(tmp_num);
                    let mut arr_name = Line::new();
                    arr_name.put(b"__cap_il.");
                    arr_name.number(arr_num);
                    let mut line = Line::new();
                    line.put(b"(deref (begin ");
                    if scoped {
                        line.put(b"(local ");
                        line.put(tmp_name.get());
                        line.put(b" ");
                        line.put(class.lisp());
                        line.put(b") ");
                    }
                    if argc > 0 {
                        line.put(b"(local ");
                        line.put(arr_name.get());
                        line.put(b" (array ");
                        line.put(elem_ty.get());
                        line.put(b" ");
                        line.number(argc as u64);
                        line.put(b") [");
                        if line.overflow {
                            return Err(self.cpp_long());
                        }
                        self.write(system, line.get())?;
                        let mut ai = 0usize;
                        while !self.is(b"}") {
                            if ai > 0 {
                                self.expect(system, b",")?;
                                self.write(system, b" ")?;
                            }
                            self.assignment_expression(system)?;
                            ai += 1;
                        }
                        self.expect(system, b"}")?;
                        line.clear();
                        line.put(b"]) (call ");
                        line.put(self.cpp.member_at(il_ctor).mangled());
                        line.put(b" (addr-of ");
                        line.put(tmp_name.get());
                        line.put(b") (make ");
                        line.put(self.cpp.class_at(il_cls).lisp());
                        line.put(b" {:__begin_ (addr-of (index ");
                        line.put(arr_name.get());
                        line.put(b" 0)), :__size_ (the size_t ");
                        line.number(ai as u64);
                        line.put(b")})) (addr-of ");
                        line.put(tmp_name.get());
                        line.put(b")))");
                    } else {
                        self.expect(system, b"}")?;
                        line.put(b"(call ");
                        line.put(self.cpp.member_at(il_ctor).mangled());
                        line.put(b" (addr-of ");
                        line.put(tmp_name.get());
                        line.put(b") (make ");
                        line.put(self.cpp.class_at(il_cls).lisp());
                        line.put(b" {:__begin_ (cast (ptr (const ");
                        line.put(elem_ty.get());
                        line.put(b")) (the int 0)), :__size_ (the size_t 0)})) (addr-of ");
                        line.put(tmp_name.get());
                        line.put(b")))");
                    }
                    if line.overflow {
                        return Err(self.cpp_long());
                    }
                    self.cpp.mark_member_used(il_ctor);
                    self.write(system, line.get())?;
                    if !scoped {
                        self.bind_temporary(tmp_num, false, c, m);
                    }
                    self.cpp_operand(m, c, Reach::Value);
                    return Ok(());
                }
            }
            let argc = self.count_braced_args(system)?;
            if argc == 1
                && (class.lisp().starts_with(b"std.__1.optional<")
                    || class.lisp().starts_with(b"std.optional<"))
            {
                let (ek, esteps) = self.cpp.member(c, b"__engaged_");
                if ek != NONE {
                    let save_pos = self.cpp_record(system)?;
                    let mut is_special = false;
                    let arg_m = self.mark();
                    let arg_res = self.assignment_expression(system);
                    if arg_res.is_ok() {
                        let mut arg_ty = Line::new();
                        if self
                            .cpp_expression_type(system, arg_m, false, &mut arg_ty)
                            .is_ok()
                        {
                            let aty = arg_ty.get();
                            if aty == class.lisp()
                                || aty == b"std.__1.nullopt_t"
                                || aty == b"std.nullopt_t"
                            {
                                is_special = true;
                            }
                        }
                    }
                    self.out.truncate(arg_m);
                    let arg_range = self.cpp_range(save_pos);
                    if !is_special && self.is(b"}") {
                        self.advance(system)?;
                        let after = self.cpp_keep_current(system)?;
                        self.cpp_replay(system, arg_range.start, arg_range.end, NONE)?;
                        let vm = self.mark();
                        self.assignment_expression(system)?;
                        let vend = self.mark();
                        let mut val_text = Line::new();
                        self.cpp_copy(system, vm, vend, &mut val_text)?;
                        self.out.truncate(vm);
                        self.cpp_resume_at(system, after)?;
                        self.cpp.temporaries += 1;
                        let number = self.cpp.temporaries;
                        let mut name = Line::new();
                        name.put(TEMPORARY);
                        name.number(number);
                        let mut line = Line::new();
                        if scoped {
                            line.put(b"(deref (begin (local ");
                            line.put(name.get());
                            line.put(b" ");
                            line.put(class.lisp());
                            line.put(b") ");
                        } else {
                            line.put(b"(deref (begin ");
                        }
                        line.put(b"(call ");
                        self.constructor_name(system, c, &mut line)?;
                        line.put(b" (addr-of ");
                        line.put(name.get());
                        line.put(b")) (set! ");
                        let mut bi = 0;
                        while bi <= esteps {
                            line.put(b"(field ");
                            bi += 1;
                        }
                        line.put(name.get());
                        bi = 0;
                        while bi < esteps {
                            line.put(b" __base)");
                            bi += 1;
                        }
                        line.put(b" __val_) ");
                        line.put(val_text.get());
                        line.put(b") (set! ");
                        bi = 0;
                        while bi <= esteps {
                            line.put(b"(field ");
                            bi += 1;
                        }
                        line.put(name.get());
                        bi = 0;
                        while bi < esteps {
                            line.put(b" __base)");
                            bi += 1;
                        }
                        line.put(b" __engaged_) true) (addr-of ");
                        line.put(name.get());
                        line.put(b")))");
                        if line.overflow {
                            return Err(self.cpp_long());
                        }
                        self.write(system, line.get())?;
                        if !scoped {
                            self.bind_temporary(number, false, c, m);
                        }
                        self.cpp_operand(m, c, Reach::Value);
                        return Ok(());
                    }
                    self.cpp_replay(system, arg_range.start, arg_range.end, NONE)?;
                }
            }
            if argc > 0 && !self.has_ctor_for_argc(system, c, argc)? {
                let mut head = Line::new();
                head.put(b"(compound-literal ");
                head.put(class.lisp());
                head.put(b" [");
                if head.overflow {
                    return Err(self.cpp_long());
                }
                self.write(system, head.get())?;
                let mut ai = 0usize;
                while !self.is(b"}") {
                    if ai > 0 {
                        self.expect(system, b",")?;
                        self.write(system, b" ")?;
                    }
                    self.assignment_expression(system)?;
                    ai += 1;
                }
                self.expect(system, b"}")?;
                self.write(system, b"])")?;
                self.cpp_operand(m, c, Reach::Value);
                return Ok(());
            }
        }
        self.cpp.temporaries += 1;
        let number = self.cpp.temporaries;
        let mut name = Line::new();
        name.put(TEMPORARY);
        name.number(number);
        let mut line = Line::new();
        if scoped {
            line.put(b"(deref (begin (local ");
            line.put(name.get());
            line.put(b" ");
            line.put(class.lisp());
            line.put(b") (call ");
        } else {
            line.put(b"(deref (begin (call ");
        }
        let k = self.cpp_constructor(c);
        if k != NONE && self.cpp_overloads_differ(system, k)? {
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.write(system, line.get())?;
            self.cpp_chosen_temporary_ctor(system, k, name.get(), close)?;
            line.clear();
            line.put(b") (addr-of ");
            line.put(name.get());
            line.put(b")))");
            self.write(system, line.get())?;
            if !scoped {
                self.bind_temporary(number, false, c, m);
            }
            self.cpp_operand(m, c, Reach::Value);
            return Ok(());
        }
        let at = self.mark() + line.length as u64;
        self.constructor_name(system, c, &mut line)?;
        let callee = (at, self.mark() + line.length as u64);
        line.put(b" (addr-of ");
        line.put(name.get());
        line.put(b")");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())?;
        let (refs, reads, classes) = if k == NONE {
            (0, 0, [NO_PARAM; PARAMS])
        } else {
            let member = self.cpp.member_at(k);
            (member.references, member.reads, member.classes)
        };
        if k == NONE && !self.is(close) {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"no constructor of `", class.name(), b"` takes arguments"],
            ));
        }
        let mut seen = [NONE; PARAMS];
        self.cpp.noting_arguments = true;
        let n_args = self.cpp_arguments_to(system, close, refs, reads, &classes, &mut seen)?;
        if n_args == 1
            && seen[0] != NONE
            && seen[0] != c
            && self.cpp.argument_count >= 1
            && self.cpp.argument_bounds[0].1 > self.cpp.argument_bounds[0].0
        {
            let a0 = self.cpp.argument_bounds[0].0;
            let a1 = self.cpp.argument_bounds[0].1;
            if self.cpp_implicit_convert_to(system, seen[0], c, a0, a1)? {
                let conv_end = self.mark();
                let mut conv = Line::new();
                self.cpp_copy(system, a0, conv_end, &mut conv)?;
                if !conv.overflow {
                    self.out.truncate(m);
                    self.write(system, conv.get())?;
                    self.cpp_operand(m, c, Reach::Value);
                    return Ok(());
                }
            }
        }
        let chosen = self.cpp_name_chosen(system, k, callee)?;
        if chosen != NONE {
            let sig = self.cpp.member_at(chosen).signature;
            let _ = self.cpp_defaults_after(system, sig, n_args)?;
        }
        line.clear();
        line.put(b") (addr-of ");
        line.put(name.get());
        line.put(b")))");
        self.write(system, line.get())?;
        if !scoped {
            self.bind_temporary(number, false, c, m);
        }
        self.cpp_operand(m, c, Reach::Value);
        Ok(())
    }

    fn cpp_templated_temporary_ctor(
        &mut self,
        system: &mut System,
        m: u64,
        c: usize,
        ctor0: usize,
    ) -> Result<(), Error> {
        let at = self.t;
        let class = self.cpp.class_at(c);
        let scoped = self.cpp.full_count == 0 || (self.temporary_is_scoped() && class.destructor);
        let args = self.cpp_read_arguments(system)?;
        let mut cands = [NONE; 16];
        let mut cand_count = 0usize;
        let mut mi = 0usize;
        while mi < self.cpp.member_count && cand_count < cands.len() {
            let mem = self.cpp.member_at(mi);
            if mem.class == c
                && mem.role == Role::Constructor
                && mem.template != NONE
                && !mem.deleted
            {
                cands[cand_count] = mi;
                cand_count += 1;
            }
            mi += 1;
        }
        let mut k = NONE;
        if cand_count > 1 || args.count == 0 {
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
                let mut dtypes = Line::new();
                let none = Line::new();
                let mut ok = true;
                let mut count = 0usize;
                let saved_class = self.cpp.class;
                self.cpp.class = c;
                match self.cpp_deduce(
                    system,
                    &mut ps,
                    sig.get(),
                    &args,
                    (&none, 0),
                    member.template,
                    &at,
                    &mut dtypes,
                ) {
                    Ok(cnt) => count = cnt,
                    Err(_) => ok = false,
                }
                if ok {
                    let tp = self.cpp.template_at(member.template);
                    if count < tp.count && tp.pack == NONE {
                        match self.cpp_defaults(system, member.template, count, &mut dtypes, &at) {
                            Ok(row) => {
                                if self.cpp.instance_count == row + 1 {
                                    self.cpp.instance_count = row;
                                }
                            }
                            Err(_) => ok = false,
                        }
                    }
                }
                self.cpp.class = saved_class;
                if ok {
                    if let Ok(k2) = self.cpp_member_instance_of(system, ck, &dtypes, &at) {
                        let m2 = self.cpp.member_at(k2);
                        let mut k2_sig = Line::new();
                        self.cpp_get(system, m2.signature, &mut k2_sig)?;
                        if m2.deleted
                            || (cand_count > 1
                                && super::declarations::find(k2_sig.get(), b"(member-type ")
                                    .is_some())
                        {
                            ok = false;
                        } else {
                            k = k2;
                            break;
                        }
                    } else {
                        ok = false;
                    }
                }
                if !ok {
                    self.cpp.member_count = saved_members;
                    self.hoisted.truncate(saved_hoisted);
                    while self.scope.depth > saved_scope {
                        let _ = self.scope.leave(system);
                    }
                    self.cpp_back_to(system, &resume)?;
                }
                ci += 1;
            }
        }
        if k == NONE {
            let tp = self.cpp.template_at(self.cpp.member_at(ctor0).template);
            let mut types = Line::new();
            let mut l = Lisp::new();
            if let Some(mut node) = l.read(args.types.get()) {
                let mut ti = 0usize;
                while ti < tp.count && node != NIL {
                    if ti > 0 {
                        types.put(b" ");
                    }
                    let ab = l.bytes(node);
                    if ab.starts_with(b"(lease write ") && ab.ends_with(b")") {
                        types.put(&ab[13..ab.len() - 1]);
                    } else if ab.starts_with(b"(lease read ") && ab.ends_with(b")") {
                        types.put(b"(const ");
                        types.put(&ab[12..ab.len() - 1]);
                        types.put(b")");
                    } else if ab.starts_with(b"(rref ") && ab.ends_with(b")") {
                        types.put(&ab[6..ab.len() - 1]);
                    } else {
                        types.put(ab);
                    }
                    node = l.next(node);
                    ti += 1;
                }
            }
            k = self.cpp_member_instance_of(system, ctor0, &types, &at)?;
        }
        self.cpp.mark_member_used(k);
        let member = self.cpp.member_at(k);
        self.cpp_lease_arguments(system, &args, member.references, member.reads)?;
        let _ = self.cpp_defaults_after(system, member.signature, args.count)?;
        self.cpp.temporaries += 1;
        let number = self.cpp.temporaries;
        let mut name = Line::new();
        name.put(TEMPORARY);
        name.number(number);
        let mut head = Line::new();
        if scoped {
            head.put(b"(deref (begin (local ");
            head.put(name.get());
            head.put(b" ");
            head.put(class.lisp());
            head.put(b") (call ");
        } else {
            head.put(b"(deref (begin (call ");
        }
        head.put(member.mangled());
        head.put(b" (addr-of ");
        head.put(name.get());
        head.put(b")");
        if head.overflow {
            return Err(self.cpp_long());
        }
        self.wrap(system, m, head.get())?;
        let mut tail = Line::new();
        tail.put(b") (addr-of ");
        tail.put(name.get());
        tail.put(b")))");
        self.write(system, tail.get())?;
        if !scoped {
            self.bind_temporary(number, false, c, m);
        }
        self.cpp_operand(m, c, Reach::Value);
        Ok(())
    }

    pub(crate) fn cpp_materialize_this(
        &mut self,
        system: &mut System,
        c: usize,
        start: u64,
        end: u64,
    ) -> Result<(), Error> {
        let len = (end - start) as usize;
        let mut prefix = [0u8; 6];
        let n = len.min(6);
        if n > 0 {
            self.out.copy(system, start, &mut prefix[..n])?;
        }
        let mut is_prvalue = &prefix[..n] == b"(call "
            || &prefix[..n] == b"(make "
            || &prefix[..n] == b"(zero-"
            || &prefix[..n] == b"(begin"
            || (n >= 2 && &prefix[..2] == b"^{");
        if !is_prvalue && len > 13 && &prefix[..n] == b"(field" {
            let mut inner = [0u8; 7];
            self.out.copy(system, start + 6, &mut inner)?;
            if inner[0] == b' ' {
                let p2 = &inner[1..7];
                is_prvalue = p2 == b"(call "
                    || p2 == b"(make "
                    || p2 == b"(zero-"
                    || p2 == b"(begin"
                    || &p2[..2] == b"^{";
            }
        }
        if !is_prvalue || c == NONE {
            self.out.insert(system, end, b")")?;
            self.out.insert(system, start, b"(addr-of ")?;
            return Ok(());
        }
        let scoped = self.cpp.full_count == 0
            || (self.temporary_is_scoped() && self.cpp.class_at(c).destructor);
        self.cpp.temporaries += 1;
        let number = self.cpp.temporaries;
        let mut name = Line::new();
        name.put(COPY);
        name.number(number);
        let mut tail = Line::new();
        tail.put(b") (addr-of ");
        tail.put(name.get());
        tail.put(b"))");
        let mut head = Line::new();
        if scoped {
            head.put(b"(begin (local ");
            head.put(name.get());
            head.put(b" ");
            head.put(self.cpp.class_at(c).lisp());
            head.put(b") (set! ");
            head.put(name.get());
            head.put(b" ");
        } else {
            head.put(b"(begin (set! ");
            head.put(name.get());
            head.put(b" ");
        }
        if head.overflow || tail.overflow {
            return Err(self.cpp_long());
        }
        self.out.insert(system, end, tail.get())?;
        self.out.insert(system, start, head.get())?;
        if !scoped {
            self.bind_temporary(number, true, c, start);
        }
        Ok(())
    }

    pub(super) fn find_initializer_list_ctor(
        &mut self,
        system: &mut System,
        c: usize,
    ) -> Result<Option<(usize, usize, Line)>, Error> {
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Constructor && m.template == NONE {
                let mut sig = Line::new();
                self.cpp_get(system, m.signature, &mut sig)?;
                let mut l = Lisp::new();
                if let Some(form) = l.read(sig.get()) {
                    let params = super::classes::fn_parameters(&l, form);
                    if params != NIL {
                        let p0 = l.first(params);
                        let p_arg = if p0 != NIL && l.bytes(p0) == b"this" {
                            parameter(&l, p0).1
                        } else {
                            p0
                        };
                        if p_arg != NIL {
                            let (ty_n, rest) = parameter(&l, p_arg);
                            if ty_n != NIL && rest == NIL {
                                let (pc, _) = self.cpp_reach(&l, ty_n);
                                if pc != NONE {
                                    let pcl = self.cpp.class_at(pc);
                                    let lisp = pcl.lisp();
                                    if lisp.starts_with(b"std.initializer_list<")
                                        || lisp.starts_with(b"std.__1.initializer_list<")
                                    {
                                        let td = self.cpp.member_typedef_of(pc, b"value_type");
                                        let mut elem = Line::new();
                                        if td != NONE {
                                            let mut buf = [0u8; super::state::TYPE];
                                            let n = self.cpp.typedef_type(td, &mut buf);
                                            elem.put(&buf[..n]);
                                        }
                                        if elem.length > 0 {
                                            return Ok(Some((i, pc, elem)));
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        Ok(None)
    }

    fn has_ctor_for_argc(
        &mut self,
        system: &mut System,
        c: usize,
        argc: usize,
    ) -> Result<bool, Error> {
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Constructor && m.template == NONE && !m.deleted {
                let mut sig = Line::new();
                self.cpp_get(system, m.signature, &mut sig)?;
                let mut l = Lisp::new();
                if let Some(form) = l.read(sig.get()) {
                    let params = super::classes::fn_parameters(&l, form);
                    let mut p = if params != NIL { l.first(params) } else { NIL };
                    if p != NIL && l.bytes(p) == b"this" {
                        p = parameter(&l, p).1;
                    }
                    let mut min_p = 0usize;
                    let mut max_p = 0usize;
                    while p != NIL {
                        let (ty_n, next_p) = parameter(&l, p);
                        if ty_n == NIL {
                            break;
                        }
                        max_p += 1;
                        if super::choose::default_of(&l, l.next(ty_n)) == NIL {
                            min_p = max_p;
                        }
                        p = next_p;
                    }
                    if argc >= min_p && argc <= max_p {
                        return Ok(true);
                    }
                }
            }
            i += 1;
        }
        Ok(false)
    }

    fn has_zero_arg_ctor(&mut self, system: &mut System, c: usize) -> Result<bool, Error> {
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Constructor && m.template == NONE {
                let mut sig = Line::new();
                self.cpp_get(system, m.signature, &mut sig)?;
                let mut l = Lisp::new();
                if let Some(form) = l.read(sig.get()) {
                    let params = super::classes::fn_parameters(&l, form);
                    let p0 = if params != NIL { l.first(params) } else { NIL };
                    let p_arg = if p0 != NIL && l.bytes(p0) == b"this" {
                        parameter(&l, p0).1
                    } else {
                        p0
                    };
                    if p_arg == NIL {
                        return Ok(true);
                    }
                }
            }
            i += 1;
        }
        Ok(false)
    }

    fn count_braced_args(&mut self, system: &mut System) -> Result<usize, Error> {
        if self.is(b"}") {
            return Ok(0);
        }
        let start = self.cpp_record(system)?;
        let mut count = 1usize;
        let mut depth = 0u32;
        while self.t.kind != crate::lex::kind::Kind::End {
            if depth == 0 && self.is(b"}") {
                break;
            }
            if depth == 0 && self.is(b",") {
                count += 1;
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = depth.saturating_sub(1);
            }
            self.advance(system)?;
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(count)
    }

    pub(crate) fn cpp_implicit_construct(
        &mut self,
        system: &mut System,
        target: usize,
        start: u64,
    ) -> Result<bool, Error> {
        self.cpp_construct_from(system, target, start, false)
    }

    pub(crate) fn cpp_construct_from(
        &mut self,
        system: &mut System,
        target: usize,
        start: u64,
        allow_explicit: bool,
    ) -> Result<bool, Error> {
        let end = self.mark();
        self.cpp_construct_from_span(system, target, start, end, allow_explicit)
    }

    pub(crate) fn cpp_construct_from_span(
        &mut self,
        system: &mut System,
        target: usize,
        start: u64,
        end: u64,
        allow_explicit: bool,
    ) -> Result<bool, Error> {
        let mut expr = Line::new();
        self.cpp_copy(system, start, end, &mut expr)?;
        if expr.overflow {
            return Ok(false);
        }
        let mut arg_ty = Line::new();
        if !self.cpp_text_type(system, expr.get(), false, &mut arg_ty)? || arg_ty.length == 0 {
            return Ok(false);
        }
        let mut raw = arg_ty.get();
        loop {
            if raw.starts_with(b"(const ") && raw.ends_with(b")") {
                raw = &raw[7..raw.len() - 1];
            } else if raw.starts_with(b"(volatile ") && raw.ends_with(b")") {
                raw = &raw[10..raw.len() - 1];
            } else if raw.starts_with(b"(lease read ") && raw.ends_with(b")") {
                raw = &raw[12..raw.len() - 1];
            } else if raw.starts_with(b"(lease write ") && raw.ends_with(b")") {
                raw = &raw[13..raw.len() - 1];
            } else if raw.starts_with(b"(rref ") && raw.ends_with(b")") {
                raw = &raw[6..raw.len() - 1];
            } else {
                break;
            }
        }
        let raw_cls = self.cpp.class_unqualified(raw);
        if raw == self.cpp.class_at(target).lisp()
            || raw_cls == target
            || (raw_cls != NONE && self.base_steps(raw_cls, target) > 0)
        {
            return Ok(false);
        }
        let mut arg_canon = Line::new();
        self.canonical_types(arg_ty.get(), &mut arg_canon, 0);
        let mut have = if arg_canon.length > 0 {
            arg_canon.get()
        } else {
            arg_ty.get()
        };
        loop {
            if have.starts_with(b"(const ") && have.ends_with(b")") {
                have = &have[7..have.len() - 1];
            } else if have.starts_with(b"(volatile ") && have.ends_with(b")") {
                have = &have[10..have.len() - 1];
            } else if have.starts_with(b"(lease read ") && have.ends_with(b")") {
                have = &have[12..have.len() - 1];
            } else if have.starts_with(b"(lease write ") && have.ends_with(b")") {
                have = &have[13..have.len() - 1];
            } else if have.starts_with(b"(rref ") && have.ends_with(b")") {
                have = &have[6..have.len() - 1];
            } else {
                break;
            }
        }
        let mut target_canon = Line::new();
        self.canonical_types(self.cpp.class_at(target).lisp(), &mut target_canon, 0);
        let have_cls = self.cpp.class_unqualified(have);
        if have == self.cpp.class_at(target).lisp()
            || (target_canon.length > 0 && have == target_canon.get())
            || have_cls == target
            || (have_cls != NONE && self.base_steps(have_cls, target) > 0)
        {
            return Ok(false);
        }
        let is_nullptr_arg = expr.get() == b"(the (ptr void) 0)"
            || expr.get() == b"0"
            || expr.get() == b"(the std.nullptr_t 0)"
            || arg_ty.get().ends_with(b"nullptr_t");
        let mut matched = NONE;
        let mut scalar_fallback = NONE;
        let have_scalar = self.scalar_kind(have).is_some();
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.class == target
                && m.role == Role::Constructor
                && (allow_explicit || !m.explicit_)
                && !m.deleted
                && m.template == NONE
            {
                let is_dn = m.mangled().ends_with(b"Dn");
                if is_dn && !is_nullptr_arg {
                    i += 1;
                    continue;
                }
                let mut sig = Line::new();
                self.cpp_get(system, m.signature, &mut sig)?;
                let mut l = Lisp::new();
                if let Some(form) = l.read(sig.get()) {
                    let params = super::classes::fn_parameters(&l, form);
                    let p0 = if params != NIL { l.first(params) } else { NIL };
                    let p_arg = if p0 != NIL && l.bytes(p0) == b"this" {
                        parameter(&l, p0).1
                    } else {
                        p0
                    };
                    if p_arg != NIL {
                        let (ty_n, rest) = parameter(&l, p_arg);
                        let rest_ok = rest == NIL
                            || super::choose::default_of(&l, l.next(parameter(&l, rest).0)) != NIL;
                        if ty_n != NIL && rest_ok {
                            let mut want_canon = Line::new();
                            self.canonical_types(l.bytes(ty_n), &mut want_canon, 0);
                            let mut want = if want_canon.length > 0 {
                                want_canon.get()
                            } else {
                                l.bytes(ty_n)
                            };
                            loop {
                                if want.starts_with(b"(const ") && want.ends_with(b")") {
                                    want = &want[7..want.len() - 1];
                                } else if want.starts_with(b"(volatile ") && want.ends_with(b")") {
                                    want = &want[10..want.len() - 1];
                                } else {
                                    break;
                                }
                            }
                            if want == have {
                                matched = i;
                                break;
                            }
                            if scalar_fallback == NONE
                                && have_scalar
                                && self.scalar_kind(want).is_some()
                            {
                                scalar_fallback = i;
                            }
                        }
                    }
                }
            }
            i += 1;
        }
        if matched == NONE {
            matched = scalar_fallback;
        }
        if matched == NONE
            && have != self.cpp.class_at(target).lisp()
            && self.cpp.class_unqualified(have) != target
            && !have.is_empty()
        {
            let mut ti = 0usize;
            while ti < self.cpp.member_count {
                let m = self.cpp.member_at(ti);
                if m.class == target
                    && m.role == Role::Constructor
                    && (allow_explicit || !m.explicit_)
                    && !m.deleted
                    && m.template != NONE
                {
                    let tp = self.cpp.template_at(m.template);
                    let mut rest_defaulted =
                        tp.count >= 1 && tp.pack == NONE && (tp.values & 1) == 0;
                    let mut pi = 1usize;
                    while rest_defaulted && pi < tp.count {
                        if tp.defaults[pi].is_empty() {
                            rest_defaulted = false;
                        }
                        pi += 1;
                    }
                    if rest_defaulted {
                        let mut sig = Line::new();
                        self.cpp_get(system, m.signature, &mut sig)?;
                        let mut l = Lisp::new();
                        let mut one_arg = false;
                        if let Some(form) = l.read(sig.get()) {
                            let params = super::classes::fn_parameters(&l, form);
                            let p0 = if params != NIL { l.first(params) } else { NIL };
                            let p_arg = if p0 != NIL && l.bytes(p0) == b"this" {
                                parameter(&l, p0).1
                            } else {
                                p0
                            };
                            if p_arg != NIL {
                                let (ty_n, rest) = parameter(&l, p_arg);
                                let rest_ok = rest == NIL
                                    || super::choose::default_of(&l, l.next(parameter(&l, rest).0))
                                        != NIL;
                                if ty_n != NIL && rest_ok {
                                    let mut pn = ty_n;
                                    loop {
                                        if l.is(pn, b"lease") && l.nth(pn, 2) != NIL {
                                            pn = l.nth(pn, 2);
                                        } else if (l.is(pn, b"rref")
                                            || l.is(pn, b"const")
                                            || l.is(pn, b"volatile"))
                                            && l.nth(pn, 1) != NIL
                                        {
                                            pn = l.nth(pn, 1);
                                        } else {
                                            break;
                                        }
                                    }
                                    let mut p0_name = [0u8; super::state::NAME];
                                    let p0_len =
                                        self.pp.spelling(system, tp.parameters[0], &mut p0_name)?;
                                    if tp.count == 1
                                        || (l.shape(pn) == super::lisp::Shape::Atom
                                            && l.bytes(pn) == &p0_name[..p0_len])
                                    {
                                        one_arg = true;
                                    }
                                }
                            }
                        }
                        if one_arg {
                            let mut targs = Line::new();
                            targs.put(have);
                            let at = self.t;
                            let mut ok_targs = true;
                            if tp.count > 1 {
                                let saved_class = self.cpp.class;
                                self.cpp.class = target;
                                match self.cpp_defaults(system, m.template, 1, &mut targs, &at) {
                                    Ok(row) => {
                                        if self.cpp.instance_count == row + 1 {
                                            self.cpp.instance_count = row;
                                        }
                                    }
                                    Err(_) => ok_targs = false,
                                }
                                self.cpp.class = saved_class;
                            }
                            if ok_targs
                                && self.cpp_holds_if_constrained(system, m.template, &targs, &at)?
                                && let Ok(inst_m) =
                                    self.cpp_member_instance_of(system, ti, &targs, &at)
                            {
                                matched = inst_m;
                                break;
                            }
                        }
                    }
                }
                ti += 1;
            }
        }
        if matched == NONE {
            return Ok(false);
        }
        let mut arg_wrap_open: &[u8] = b"";
        let mut arg_wrap_close: &[u8] = b"";
        {
            let mut msig = Line::new();
            self.cpp_get(system, self.cpp.member_at(matched).signature, &mut msig)?;
            let mut ml = Lisp::new();
            if let Some(form) = ml.read(msig.get()) {
                let params = super::classes::fn_parameters(&ml, form);
                let p0 = if params != NIL { ml.first(params) } else { NIL };
                let p_arg = if p0 != NIL && ml.bytes(p0) == b"this" {
                    parameter(&ml, p0).1
                } else {
                    p0
                };
                if p_arg != NIL {
                    let (ty_n, _) = parameter(&ml, p_arg);
                    if ty_n != NIL {
                        let pb = ml.bytes(ty_n);
                        if pb.starts_with(b"(lease read ") {
                            arg_wrap_open = b"(borrow ";
                            arg_wrap_close = b")";
                        } else if pb.starts_with(b"(lease write ") || pb.starts_with(b"(rref ") {
                            arg_wrap_open = b"(borrow-mut ";
                            arg_wrap_close = b")";
                        }
                    }
                }
            }
        }
        self.cpp.mark_member_used(matched);
        let scoped = self.cpp.full_count == 0
            || (self.temporary_is_scoped() && self.cpp.class_at(target).destructor);
        self.cpp.temporaries += 1;
        let number = self.cpp.temporaries;
        let mut name = Line::new();
        name.put(TEMPORARY);
        name.number(number);
        let mut head = Line::new();
        let mut tail = Line::new();
        if scoped {
            head.put(b"(begin (local ");
            head.put(name.get());
            head.put(b" ");
            head.put(self.cpp.class_at(target).lisp());
            head.put(b") (call ");
            head.put(self.cpp.member_at(matched).mangled());
            head.put(b" (addr-of ");
            head.put(name.get());
            head.put(b") ");
            head.put(arg_wrap_open);
            tail.put(arg_wrap_close);
            tail.put(b") (move ");
            tail.put(name.get());
            tail.put(b"))");
        } else {
            head.put(b"(deref (begin (call ");
            head.put(self.cpp.member_at(matched).mangled());
            head.put(b" (addr-of ");
            head.put(name.get());
            head.put(b") ");
            head.put(arg_wrap_open);
            tail.put(arg_wrap_close);
            tail.put(b") (addr-of ");
            tail.put(name.get());
            tail.put(b")))");
        }
        if head.overflow || tail.overflow {
            return Err(self.cpp_long());
        }
        self.out.insert(system, end, tail.get())?;
        self.out.insert(system, start, head.get())?;
        if !scoped {
            self.bind_temporary(number, false, target, start);
        }
        Ok(true)
    }

    pub(crate) fn cpp_moved_copy(
        &mut self,
        system: &mut System,
        source: &[u8],
        c: usize,
        line: &mut Line,
    ) -> Result<(), Error> {
        self.temporary_allowed()?;
        self.cpp.temporaries += 1;
        let number = self.cpp.temporaries;
        let mut name = Line::new();
        name.put(COPY);
        name.number(number);
        line.put(b"(begin (call ");
        self.copy_name(system, c, false, line)?;
        line.put(b" (addr-of ");
        line.put(name.get());
        line.put(b") (borrow ");
        line.put(source);
        line.put(b")) (move ");
        line.put(name.get());
        line.put(b"))");
        let at = self.mark();
        self.bind_temporary(number, true, c, at);
        Ok(())
    }

    pub(crate) fn cpp_copy_argument(
        &mut self,
        system: &mut System,
        start: u64,
        c: usize,
    ) -> Result<(), Error> {
        let end = self.mark();
        if self.cpp.temp_count > 0 {
            let t = self.cpp.temps[self.cpp.temp_count - 1];
            if !t.copy && t.at == start && t.end == end {
                self.wrap(system, start, b"(borrow-mut ")?;
                return self.write(system, b")");
            }
        }
        let o = self.cpp.operand;
        if !(o.at == start
            && o.end == end
            && o.class == c
            && (o.reach == Reach::Value || o.reach == Reach::Reference))
        {
            return Err(self.cpp_not_covered(
                b"by-value arguments of a class with a destructor that are not an object or a temporary",
            ));
        }
        self.temporary_allowed()?;
        let mut text = Line::new();
        self.cpp_copy(system, start, end, &mut text)?;
        let t = text.get();
        let open: &[u8] = b"(borrow-mut ";
        let source = if t.starts_with(open) && t.len() > open.len() {
            &t[open.len()..t.len() - 1]
        } else {
            t
        };
        self.cpp.temporaries += 1;
        let number = self.cpp.temporaries;
        let mut name = Line::new();
        name.put(COPY);
        name.number(number);
        let mut line = Line::new();
        line.put(b"(borrow-mut (deref (begin (call ");
        self.copy_name(system, c, false, &mut line)?;
        line.put(b" (addr-of ");
        line.put(name.get());
        line.put(b") (borrow ");
        line.put(source);
        line.put(b")) (addr-of ");
        line.put(name.get());
        line.put(b"))))");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.out.truncate(start);
        self.write(system, line.get())?;
        self.bind_temporary(number, true, c, start);
        Ok(())
    }

    pub(crate) fn cpp_copy_argument_span(
        &mut self,
        system: &mut System,
        start: u64,
        end: u64,
        c: usize,
    ) -> Result<(), Error> {
        let mut ti = 0usize;
        while ti < self.cpp.temp_count {
            let t = self.cpp.temps[ti];
            if !t.copy && t.at == start && t.end == end {
                self.out.insert(system, end, b")")?;
                self.out.insert(system, start, b"(borrow-mut ")?;
                return Ok(());
            }
            ti += 1;
        }
        self.temporary_allowed()?;
        let mut text = Line::new();
        self.cpp_copy(system, start, end, &mut text)?;
        if text.overflow {
            return Err(self.cpp_long());
        }
        let t = text.get();
        let open: &[u8] = b"(borrow-mut ";
        let source = if t.starts_with(open) && t.ends_with(b")") && t.len() > open.len() + 1 {
            &t[open.len()..t.len() - 1]
        } else {
            t
        };
        self.cpp.temporaries += 1;
        let number = self.cpp.temporaries;
        let mut name = Line::new();
        name.put(COPY);
        name.number(number);
        let mut line = Line::new();
        line.put(b"(borrow-mut (deref (begin (call ");
        self.copy_name(system, c, false, &mut line)?;
        line.put(b" (addr-of ");
        line.put(name.get());
        line.put(b") (borrow ");
        line.put(source);
        line.put(b")) (addr-of ");
        line.put(name.get());
        line.put(b"))))");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.out.remove(system, start, end)?;
        self.out.insert(system, start, line.get())?;
        self.bind_temporary(number, true, c, start);
        Ok(())
    }

    pub(crate) fn cpp_made_assignment(
        &mut self,
        system: &mut System,
        m: u64,
        c: usize,
    ) -> Result<(), Error> {
        let left_end = self.mark();
        self.advance(system)?;
        self.write(system, b" ")?;
        let r = self.mark();
        self.assignment_expression(system)?;
        let mut head = [0u8; 12];
        let n = self.out.copy(system, r, &mut head)?;
        if !(n == 12 && &head == b"(borrow-mut ") {
            self.wrap(system, r, b"(borrow ")?;
            self.write(system, b")")?;
        }
        self.out.insert(system, left_end, b")")?;
        let mut line = Line::new();
        line.put(b"(call ");
        self.copy_name(system, c, true, &mut line)?;
        line.put(b" (addr-of ");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.wrap(system, m, line.get())?;
        self.write(system, b")")?;
        self.cpp_operand(m, c, Reach::Reference);
        Ok(())
    }

    pub(super) fn user_copy(&self, c: usize, assign: bool) -> usize {
        if !assign {
            let mut i = 0;
            while i < self.cpp.member_count {
                if self.cpp_is_copy_constructor(i) && self.cpp.member_at(i).class == c {
                    return i;
                }
                i += 1;
            }
            return NONE;
        }
        let mut i = 0;
        while i < self.cpp.member_count {
            let member = self.cpp.member_at(i);
            if member.class == c && member.role == Role::Method && member.name() == b"operator=" {
                return i;
            }
            i += 1;
        }
        NONE
    }

    pub(crate) fn cpp_is_copy_constructor(&self, i: usize) -> bool {
        let member = self.cpp.member_at(i);
        member.role == Role::Constructor
            && member.classes[0] == member.class as u32 | (BY_LEASE << 24)
            && member.classes[1] == NO_PARAM
            && member.reads & 1 != 0
    }

    pub(crate) fn cpp_is_move_constructor(&self, i: usize) -> bool {
        let member = self.cpp.member_at(i);
        member.role == Role::Constructor
            && member.classes[0] == member.class as u32 | (BY_LEASE << 24)
            && member.classes[1] == NO_PARAM
            && member.reads & 1 == 0
            && member.references & 1 != 0
    }

    pub(crate) fn copy_name(
        &mut self,
        system: &mut System,
        c: usize,
        assign: bool,
        line: &mut Line,
    ) -> Result<(), Error> {
        let _ = system;
        let k = self.user_copy(c, assign);
        if k != NONE {
            self.cpp.mark_member_used(k);
            let m = self.cpp.member_at(k);
            line.put(m.mangled());
            return Ok(());
        }
        let class = self.cpp.class_at(c);
        if !class.copyable {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[
                    b"class `",
                    class.name(),
                    b"` cannot be copied (a `std::unique_ptr` member: its copy is deleted)",
                ],
            ));
        }
        self.made_copy_name(c, assign, line)
    }

    fn made_copy_name(&self, c: usize, assign: bool, line: &mut Line) -> Result<(), Error> {
        let class = self.cpp.class_at(c);
        let mut signature = Line::new();
        signature.put(b"(fn [other (lease read ");
        signature.put(class.lisp());
        signature.put(b")] void)");
        let mut l = Lisp::new();
        let form = match l.read(signature.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = super::classes::fn_parameters(&l, form);
        let t = self.cpp.typedefs();
        let mut g = Mangler::new();
        g.method(
            class.lisp(),
            if assign { b"aS" } else { b"C1" },
            true,
            false,
            false,
            0,
            &l,
            params,
            &t,
        );
        if g.unknown || g.out.overflow {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[b"a copy of class `", class.name(), b"` cannot be mangled"],
            ));
        }
        line.put(g.out.get());
        Ok(())
    }

    fn made_copy_head(
        &self,
        c: usize,
        assign: bool,
        word: &[u8],
        line: &mut Line,
    ) -> Result<(), Error> {
        line.put(word);
        self.made_copy_name(c, assign, line)?;
        line.put(b" ");
        line.put(MADE);
        line.put(b" [this ");
        self.this_type(c, false, line);
        line.put(if assign {
            super::classes::ONE
        } else {
            super::classes::INITIALIZES
        });
        line.put(b", other (lease read ");
        line.put(self.cpp.class_at(c).lisp());
        if assign {
            line.put(b")] (lease write ");
            line.put(self.cpp.class_at(c).lisp());
            line.put(b")");
        } else {
            line.put(b")] void");
        }
        Ok(())
    }

    pub(crate) fn made_copies(
        &mut self,
        system: &mut System,
        c: usize,
        define: bool,
    ) -> Result<(), Error> {
        let class = self.cpp.class_at(c);
        if !class.destructor || !class.copyable || self.cpp.dependent {
            return Ok(());
        }
        let mut pass = 0;
        while pass < 2 {
            let assign = pass == 1;
            pass += 1;
            if self.user_copy(c, assign) != NONE {
                continue;
            }
            let mut line = Line::new();
            if !define {
                self.made_copy_head(c, assign, b"(declare ", &mut line)?;
                line.put(b")\n");
                self.write(system, line.get())?;
                continue;
            }
            self.made_copy_head(c, assign, b"(defn ", &mut line)?;
            line.put(b" (begin");
            let mut bi = 0usize;
            while bi < class.base_count {
                let bcls = class.bases[bi];
                if bcls != NONE {
                    let mut bname = Line::new();
                    super::support::put_base_field_name(&class, bi, &mut bname);
                    if self.cpp.class_at(bcls).destructor {
                        line.put(b"\n(call ");
                        self.copy_name(system, bcls, assign, &mut line)?;
                        line.put(b" (addr-of (field (deref this) ");
                        line.put(bname.get());
                        line.put(b")) (borrow (field (deref other) ");
                        line.put(bname.get());
                        line.put(b")))");
                    } else {
                        line.put(b"\n(set! (field (deref this) ");
                        line.put(bname.get());
                        line.put(b") (field (deref other) ");
                        line.put(bname.get());
                        line.put(b"))");
                    }
                }
                bi += 1;
            }
            if class.base_count == 0 && class.base != NONE {
                let base = class.base;
                if self.cpp.class_at(base).destructor {
                    line.put(b"\n(call ");
                    self.copy_name(system, base, assign, &mut line)?;
                    line.put(b" (addr-of (field (deref this) __base)) (borrow (field (deref other) __base)))");
                } else {
                    line.put(b"\n(set! (field (deref this) __base) (field (deref other) __base))");
                }
            }
            if !assign && class.polymorphic {
                self.set_vptr(c, &mut line);
            }
            let mut i = 0;
            while i < self.cpp.member_count {
                let m = self.cpp.member_at(i);
                i += 1;
                if m.class != c || m.role != Role::Field {
                    continue;
                }
                let owner = m.field_reach == Reach::Value
                    && m.field_class != NONE
                    && self.cpp.class_at(m.field_class).destructor;
                if owner {
                    line.put(b"\n(call ");
                    self.copy_name(system, m.field_class, assign, &mut line)?;
                    line.put(b" (addr-of (field (deref this) ");
                    line.put(m.name());
                    line.put(b")) (borrow (field (deref other) ");
                    line.put(m.name());
                    line.put(b")))");
                } else {
                    line.put(b"\n(set! (field (deref this) ");
                    line.put(m.name());
                    line.put(b") (field (deref other) ");
                    line.put(m.name());
                    line.put(b"))");
                }
            }
            if assign {
                line.put(b"\n(return (borrow-mut (deref this)))");
            }
            line.put(b"))\n");
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.write(system, line.get())?;
            self.flush(system)?;
        }
        Ok(())
    }

    pub(crate) fn self_copies(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        if !self.cpp.class_at(c).destructor {
            return Ok(());
        }
        let mut i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            i += 1;
            if m.class != c
                || m.role == Role::Field
                || m.template != NONE
                || m.signature.1 <= m.signature.0
            {
                continue;
            }
            let mut sig = Line::new();
            self.cpp_get(system, m.signature, &mut sig)?;
            let mut l = Lisp::new();
            let form = match l.read(sig.get()) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            };
            let params = super::classes::fn_parameters(&l, form);
            let mut lease = Line::new();
            let copies = self.by_value_leases(&l, params, &mut lease);
            if copies == 0 {
                continue;
            }
            if lease.overflow {
                return Err(self.cpp_long());
            }
            let k = i - 1;
            let mut classes = m.classes;
            mark_copies(&mut classes, copies);
            let mut mk = self.cpp.member_at(k);
            mk.classes = classes;
            mk.signature = self.cpp_put(system, lease.get())?;
            self.cpp.set_member(k, &mk);
        }
        Ok(())
    }

    pub(crate) fn by_value_leases(&self, l: &Lisp, params: usize, out: &mut Line) -> u32 {
        if params == NIL || l.shape(params) != Shape::Vector {
            return 0;
        }
        let text = &l.text[..l.length];
        let mut mask = 0u32;
        let mut from = 0usize;
        let mut p = l.first(params);
        let mut i = 0;
        while p != NIL && i < 32 {
            let (ty, next) = parameter(l, p);
            if ty != NIL && l.shape(ty) == Shape::Atom {
                let c = self.cpp.class(l.bytes(ty));
                if c != NONE && self.cpp.class_at(c).destructor {
                    let node = l.nodes[ty];
                    out.put(&text[from..node.start]);
                    out.put(b"(lease write ");
                    out.put(l.bytes(ty));
                    out.put(b")");
                    from = node.end;
                    mask |= 1 << i;
                }
            }
            p = next;
            i += 1;
        }
        if mask == 0 {
            out.clear();
            return 0;
        }
        out.put(&text[from..]);
        mask
    }
}

pub fn mark_copies(classes: &mut [u32; PARAMS], mask: u32) {
    let mut i = 0;
    while i < PARAMS {
        if mask & (1 << i) != 0 && classes[i] != NO_PARAM {
            classes[i] = (classes[i] & 0x00ff_ffff) | (super::state::BY_COPY << 24);
        }
        i += 1;
    }
}

fn temporary_call<'a>(text: &'a [u8], name: &[u8]) -> &'a [u8] {
    let head = b"(deref (begin ".len();
    let tail = 1 + 9 + name.len() + 1 + 2;
    if text.len() < head + tail {
        return text;
    }
    &text[head..text.len() - tail]
}

fn temporary_arguments<'a>(text: &'a [u8], name: &[u8]) -> &'a [u8] {
    let call = temporary_call(text, name);
    let receiver = 9 + name.len() + 1;
    let mut i = 0;
    while i + receiver <= call.len() {
        if call[i..].starts_with(b"(addr-of ")
            && call[i + 9..].starts_with(name)
            && call[i + 9 + name.len()] == b')'
        {
            let mut from = i + receiver;
            while from < call.len() && call[from] == b' ' {
                from += 1;
            }
            let to = if call.len() > from {
                call.len() - 1
            } else {
                from
            };
            return &call[from..to];
        }
        i += 1;
    }
    b""
}
