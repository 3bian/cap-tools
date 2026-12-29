// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::WORD;
use crate::parse::name::Name;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::state::{
    BY_COPY, BY_VALUE, Candidates, NO_PARAM, NONE, PARAMS, Reach, Role, USING_STEPS,
};
use super::support::Line;

pub type Next = fn(&mut Parser, &mut System) -> Result<(), Error>;

impl Parser {
    pub fn decltype_specifier(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(), Error> {
        self.advance(system)?;
        self.expect(system, b"(")?;
        if self.is_keyword(crate::lex::keyword::Keyword::Auto)
            || self.is_keyword(crate::lex::keyword::Keyword::AutoType)
        {
            self.advance(system)?;
            self.expect(system, b")")?;
            s.auto_type += 1;
            return Ok(());
        }
        if self.cpp.class != NONE
            && (self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName)
        {
            let (w, n) = self.cpp_word();
            let (mk, _) = self.cpp.member(self.cpp.class, &w[..n]);
            if mk != NONE {
                let mem = self.cpp.member_at(mk);
                if mem.role == super::state::Role::Field && mem.signature.1 > mem.signature.0 {
                    let rec = self.cpp_record(system)?;
                    self.advance(system)?;
                    let is_bare = self.is(b")");
                    if is_bare {
                        self.cpp_stop();
                        self.advance(system)?;
                        let mut ty = Line::new();
                        self.cpp_get(system, mem.signature, &mut ty)?;
                        if mem.capture == b'&'
                            && ty.get().starts_with(b"(ptr ")
                            && ty.get().ends_with(b")")
                        {
                            let mut inner = Line::new();
                            inner.put(&ty.get()[5..ty.length - 1]);
                            ty = inner;
                        }
                        return self.cpp_finish_decltype(system, s, &mut ty);
                    }
                    let r = self.cpp_range(rec);
                    self.cpp_replay(system, r.start, r.end, NONE)?;
                }
            }
        }
        if self.t.kind == Kind::TypedefName {
            let cls = self.cpp_class_or_typedef(self.text());
            if cls != NONE {
                let rec = self.cpp_record(system)?;
                self.advance(system)?;
                let mut resolved_member = NONE;
                if self.is(b":") {
                    self.advance(system)?;
                    if self.is(b":") {
                        self.advance(system)?;
                        if self.is_name() {
                            let (mw, mn) = self.cpp_word();
                            let (mk, _) = self.cpp.member(cls, &mw[..mn]);
                            self.advance(system)?;
                            if mk != NONE && self.is(b")") {
                                let mem = self.cpp.member_at(mk);
                                if mem.role == super::state::Role::Field
                                    && mem.signature.1 > mem.signature.0
                                {
                                    resolved_member = mk;
                                }
                            }
                        }
                    }
                }
                if resolved_member != NONE {
                    self.cpp_stop();
                    self.advance(system)?;
                    let mem = self.cpp.member_at(resolved_member);
                    let mut ty = Line::new();
                    self.cpp_get(system, mem.signature, &mut ty)?;
                    return self.cpp_finish_decltype(system, s, &mut ty);
                }
                let r = self.cpp_range(rec);
                self.cpp_replay(system, r.start, r.end, NONE)?;
            }
        }
        let at = self.mark();
        self.write(system, b"(typeof ")?;
        let start = self.mark();
        let paren_lvalue = self.is(b"(");
        let saved_floor = self.cpp.variable_floor;
        self.cpp.variable_floor = 0;
        let expr_res = self.expression(system);
        self.cpp.variable_floor = saved_floor;
        expr_res?;
        self.expect(system, b")")?;
        let end = self.mark();
        let mut expr = Line::new();
        self.cpp_copy(system, start, end, &mut expr)?;
        if self.cpp.class != NONE && !expr.overflow {
            let word = expr.get();
            let mut simple = !word.is_empty();
            let mut wi = 0;
            while wi < word.len() {
                if word[wi] == b' ' || word[wi] == b'(' || word[wi] == b')' {
                    simple = false;
                    break;
                }
                wi += 1;
            }
            if simple {
                let (mk, _) = self.cpp.member(self.cpp.class, word);
                if mk != NONE {
                    let mem = self.cpp.member_at(mk);
                    if mem.role == super::state::Role::Field && mem.signature.1 > mem.signature.0 {
                        let mut ty = Line::new();
                        self.cpp_get(system, mem.signature, &mut ty)?;
                        if mem.capture == b'&'
                            && ty.get().starts_with(b"(ptr ")
                            && ty.get().ends_with(b")")
                        {
                            let mut inner = Line::new();
                            inner.put(&ty.get()[5..ty.length - 1]);
                            ty = inner;
                        }
                        self.out.truncate(at);
                        return self.cpp_finish_decltype(system, s, &mut ty);
                    }
                }
                let sm = self.cpp_static_member(self.cpp.class, word);
                if sm != NONE {
                    let mem = self.cpp.member_at(sm);
                    if mem.signature.1 > mem.signature.0 {
                        let mut ty = Line::new();
                        self.cpp_get(system, mem.signature, &mut ty)?;
                        if mem.capture == b'&'
                            && ty.get().starts_with(b"(ptr ")
                            && ty.get().ends_with(b")")
                        {
                            let mut inner = Line::new();
                            inner.put(&ty.get()[5..ty.length - 1]);
                            ty = inner;
                        }
                        self.out.truncate(at);
                        return self.cpp_finish_decltype(system, s, &mut ty);
                    }
                }
            }
        }
        if self.cpp.clause_parameters {
            let mut word = expr.get();
            if word.starts_with(b"(deref ") && word.ends_with(b")") {
                word = &word[7..word.len() - 1];
            }
            let index = self.pp.intern(system, word)?;
            let v = self.cpp.variable(index, self.scope.depth);
            if v != NONE && self.cpp.variables[v].ty.1 > self.cpp.variables[v].ty.0 {
                let mut ty = Line::new();
                self.cpp_get(system, self.cpp.variables[v].ty, &mut ty)?;
                self.out.truncate(at);
                return self.cpp_finish_decltype(system, s, &mut ty);
            }
        } else if self.cpp.instance != NONE && !self.cpp.dependent && !expr.overflow {
            let mut word = expr.get();
            if word.starts_with(b"(deref ") && word.ends_with(b")") {
                word = &word[7..word.len() - 1];
            }
            let sig = self.cpp.instance_at(self.cpp.instance).signature;
            if sig.1 > sig.0 {
                let mut sline = Line::new();
                self.cpp_get(system, sig, &mut sline)?;
                let mut l = super::lisp::Lisp::new();
                if let Some(f) = l.read(sline.get()) {
                    let mut params = l.first(f);
                    while params != super::lisp::NIL
                        && l.shape(params) != super::lisp::Shape::Vector
                    {
                        params = l.next(params);
                    }
                    if params != super::lisp::NIL {
                        let mut p = l.first(params);
                        while p != super::lisp::NIL {
                            let (pt, next) = super::lisp::parameter(&l, p);
                            if pt != super::lisp::NIL && l.bytes(p) == word {
                                let mut ty = Line::new();
                                ty.put(l.bytes(pt));
                                self.out.truncate(at);
                                return self.cpp_finish_decltype(system, s, &mut ty);
                            }
                            p = next;
                        }
                    }
                }
            }
        }
        if !self.cpp.dependent && !expr.overflow {
            let mut ty = Line::new();
            let saved_floor = self.cpp.variable_floor;
            self.cpp.variable_floor = 0;
            let got = self.cpp_text_type(system, expr.get(), false, &mut ty);
            self.cpp.variable_floor = saved_floor;
            if let Ok(true) = got {
                let concrete_in_generic = !self.cpp.generic
                    || self.cpp.class(ty.get()) != NONE
                    || self.cpp.typedef_by_full_name(ty.get()) != NONE;
                if concrete_in_generic
                    && !ty.overflow
                    && ty.length > 0
                    && ty.get() != b"__auto_type"
                {
                    if paren_lvalue {
                        let eb = expr.get();
                        let is_lval = eb.starts_with(b"(field ")
                            || eb.starts_with(b"(deref ")
                            || eb.starts_with(b"(index ")
                            || (!eb.is_empty() && !eb.starts_with(b"("));
                        let tb = ty.get();
                        if is_lval && !tb.starts_with(b"(lease ") && !tb.starts_with(b"(rref ") {
                            let mut wrapped = Line::new();
                            if tb.starts_with(b"(const ") && tb.ends_with(b")") {
                                wrapped.put(b"(lease read ");
                                wrapped.put(&tb[7..tb.len() - 1]);
                                wrapped.put(b")");
                            } else {
                                wrapped.put(b"(lease write ");
                                wrapped.put(tb);
                                wrapped.put(b")");
                            }
                            if !wrapped.overflow {
                                ty = wrapped;
                            }
                        }
                    }
                    self.out.truncate(at);
                    return self.cpp_finish_decltype(system, s, &mut ty);
                }
            }
        }
        self.write(system, b")")?;
        s.written = true;
        Ok(())
    }

    pub fn operator_name(&mut self, system: &mut System, out: &mut Line) -> Result<(), Error> {
        out.put(b"operator");
        if self.is(b"(") {
            self.advance(system)?;
            self.expect(system, b")")?;
            out.put(b"()");
            return Ok(());
        }
        if self.is(b"[") {
            self.advance(system)?;
            self.expect(system, b"]")?;
            out.put(b"[]");
            return Ok(());
        }
        if self.cpp_is(b"new") || self.cpp_is(b"delete") {
            let (w, k) = self.cpp_word();
            out.put(&w[..k]);
            self.advance(system)?;
            if self.is(b"[") {
                self.advance(system)?;
                self.expect(system, b"]")?;
                out.put(b"[]");
            }
            return Ok(());
        }
        if self.t.kind == Kind::Punctuator {
            let n = self.t.length;
            let mut op = [0u8; 4];
            if n > 3 {
                return Err(self.expected(b"an operator after `operator`"));
            }
            op[..n].copy_from_slice(&self.pp.text[..n]);
            self.advance(system)?;
            let mut k = n;
            if (&op[..k] == b"<=" && self.is(b">")) || (&op[..k] == b"->" && self.is(b"*")) {
                op[k] = self.pp.text[0];
                k += 1;
                self.advance(system)?;
            }
            if super::mangle::operator_code(&op[..k]).is_none() {
                return Err(self.expected(b"an operator that can be overloaded"));
            }
            out.put(&op[..k]);
            return Ok(());
        }
        let m = self.mark();
        let mut s = Specifiers::new(m);
        self.specifier_qualifier_list(system, &mut s)?;
        while self.is(b"*") {
            self.advance(system)?;
            self.wrap(system, m, b"(ptr ")?;
            self.write(system, b")")?;
        }
        if self.is(b"&&") {
            self.advance(system)?;
            self.wrap(system, m, b"(rref ")?;
            self.write(system, b")")?;
        } else if self.is(b"&") {
            self.advance(system)?;
            let mut head = [0u8; 7];
            let n = self.out.copy(system, m, &mut head)?;
            if n == 7 && &head == b"(const " {
                let end = self.mark();
                self.out.remove(system, end - 1, end)?;
                self.out.remove(system, m, m + 7)?;
                self.wrap(system, m, b"(lease read ")?;
            } else {
                self.wrap(system, m, b"(lease write ")?;
            }
            self.write(system, b")")?;
        }
        out.put(b" ");
        let end = self.mark();
        self.cpp_copy(system, m, end, out)?;
        self.out.truncate(m);
        Ok(())
    }

    pub fn qualified_id(&mut self, system: &mut System, m: u64, ns: usize) -> Result<(), Error> {
        let ns = self.nested_name_specifier(system, ns)?;
        let mut name = Line::new();
        let mut taken = false;
        if self.cpp_is(b"operator") {
            self.advance(system)?;
            self.operator_name(system, &mut name)?;
            taken = true;
        } else if self.is_name() {
            let (w, k) = self.cpp_word();
            name.put(&w[..k]);
        } else {
            return Err(self.expected(b"a name after `::`"));
        }
        if !taken
            && self.cpp.namespace_at(ns).name() == b"magic_enum"
            && (name.get() == b"enum_count"
                || name.get() == b"enum_values"
                || name.get() == b"enum_cast"
                || name.get() == b"enum_name"
                || name.get() == b"enum_for_each"
                || name.get() == b"enum_switch")
        {
            if name.get() == b"enum_switch" {
                return self.cpp_magic_enum_switch(system, m);
            }
            return self.cpp_magic_enum(system, m, name.get());
        }
        if !taken
            && name.get() == b"apply"
            && (self.cpp.namespace_at(ns).name() == b"std"
                || self.cpp.namespace_at(ns).name() == b"__1")
        {
            return self.cpp_std_apply(system, m);
        }
        let mut found = Candidates::new();
        self.cpp.qualified(ns, name.get(), &mut found, USING_STEPS);
        let t_in_ns = self.cpp.template_in(ns, name.get());
        if found.count == 0 && t_in_ns == NONE && self.cpp.template(name.get()) != NONE {
            self.cpp_poisoned_in(ns, name.get())?;
        }
        if found.count > 0 && taken {
            return self.cpp_function_after(system, m, name.get(), found, false);
        }
        if found.count > 0 {
            return self.cpp_function_use(system, m, name.get(), found, false);
        }
        if !taken && self.cpp.qualified_c_fn(ns, name.get()) {
            self.write(system, name.get())?;
            return self.advance(system);
        }
        let t = self.cpp.template_in(ns, name.get());
        if t != NONE && self.cpp.class_template_in(ns, name.get()) == NONE {
            return self.template_call(system, t);
        }
        let c = self.cpp.concept(name.get());
        if !taken && c != NONE && self.cpp.member_of(self.cpp.template_at(c).namespace, ns) {
            return self.concept_id(system, c);
        }
        let v = self.cpp.variable_template(name.get());
        if !taken && v != NONE && self.cpp.member_of(self.cpp.template_at(v).namespace, ns) {
            return self.variable_id(system, v);
        }
        let g = self
            .cpp
            .global_in(ns, name.get(), self.scope.depth, USING_STEPS);
        if !taken && g != NONE {
            let mut line = Line::new();
            let is_enum = self.cpp.enumerator(g, name.get());
            if is_enum {
                self.cpp_put_item(g, name.get(), &mut line);
            } else {
                self.cpp_put_variable(g, name.get(), &mut line);
            }
            self.cpp_write_line(system, &line)?;
            if !is_enum {
                let idx = self.pp.intern(system, name.get())?;
                let vi = self.cpp.variable(idx, 0);
                if vi != NONE {
                    let var = self.cpp.variables[vi];
                    if var.reach == Reach::Reference {
                        self.wrap(system, m, b"(deref ")?;
                        self.write(system, b")")?;
                    }
                    if var.class != NONE {
                        self.operand(m, var.class, var.reach);
                    }
                }
            }
            return self.advance(system);
        }
        if !taken {
            let found = self
                .cpp
                .type_in(ns, name.get(), self.scope.depth, USING_STEPS);
            if self.cpp_scoped_enumerator_use(system, found)? {
                return Ok(());
            }
            if let super::state::Found::Tag(i) = found
                && self.cpp.tags[i].1 == b"enum."
                && self.cpp_cast_ahead(system)?
            {
                return self.cpp_enum_cast(system, i);
            }
            if let super::state::Found::Class(c) = found {
                self.advance(system)?;
                if self.is(b":") {
                    self.out.truncate(m);
                    self.cpp_class_enumerator_use(system, c)?;
                    return Ok(());
                }
                if self.is(b"(") || self.is(b"{") {
                    self.out.truncate(m);
                    self.cpp_temporary_object_args(system, m, c)?;
                    return Ok(());
                }
                return Err(self.cpp_not_covered(b"a class's name used as a value"));
            }
            let ct = self.cpp.class_template_in(ns, name.get());
            if ct != NONE {
                self.out.truncate(m);
                let at = self.t;
                self.advance(system)?;
                if self.is(b"<") {
                    let mut types = Line::new();
                    self.cpp.arguments_of = ct;
                    self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
                    if types.overflow {
                        return Err(self.cpp_long());
                    }
                    if self.cpp.dependent {
                        if self.is(b":") {
                            let mut base = Line::new();
                            base.put(b"(instance ");
                            let tp = self.cpp.template_at(ct);
                            self.cpp_put_item(tp.namespace, tp.name(), &mut base);
                            if types.length > 0 {
                                base.put(b" ");
                                base.put(types.get());
                            }
                            base.put(b")");
                            let mut line = Line::new();
                            self.dependent_member(
                                system,
                                base.get(),
                                &at,
                                b"(member-value ",
                                &mut line,
                            )?;
                            if base.overflow || line.overflow {
                                return Err(self.cpp_long());
                            }
                            return self.cpp_write_line(system, &line);
                        }
                        if self.dependent_arguments(system, types.get())?
                            && (self.is(b"(") || self.is(b"{"))
                        {
                            let mut head = Line::new();
                            head.put(b"(call (instance ");
                            let tp = self.cpp.template_at(ct);
                            self.cpp_put_item(tp.namespace, tp.name(), &mut head);
                            if types.length > 0 {
                                head.put(b" ");
                                head.put(types.get());
                            }
                            head.put(b")");
                            if head.overflow {
                                return Err(self.cpp_long());
                            }
                            self.cpp_write_line(system, &head)?;
                            let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
                            self.advance(system)?;
                            while !self.is(close) && self.t.kind != Kind::End {
                                self.write(system, b" ")?;
                                self.assignment_expression(system)?;
                                if !self.is(b",") {
                                    break;
                                }
                                self.advance(system)?;
                            }
                            self.expect(system, close)?;
                            return self.write(system, b")");
                        }
                    }
                    let inst = self.instance_for(system, ct, types.get(), &at)?;
                    if self.is(b":") {
                        self.cpp_class_enumerator_use(system, inst)?;
                        return Ok(());
                    }
                    if self.is(b"(") || self.is(b"{") {
                        self.cpp_temporary_object_args(system, m, inst)?;
                        return Ok(());
                    }
                } else if self.is(b"(") || self.is(b"{") {
                    let inst = self.cpp_ctad_instance(system, ct, &at)?;
                    self.cpp_temporary_object_args(system, m, inst)?;
                    return Ok(());
                }
            }
            let at_tmpl = self.cpp.type_template_in(ns, name.get(), true);
            if at_tmpl != NONE {
                self.out.truncate(m);
                let at = self.t;
                self.advance(system)?;
                if self.is(b"<") {
                    let mut resolved = Line::new();
                    self.cpp_alias_type_name(system, at_tmpl, &at, &mut resolved)?;
                    let cls = self.cpp.class_unqualified(resolved.get());
                    if cls != NONE {
                        if self.is(b":") {
                            self.cpp_class_enumerator_use(system, cls)?;
                            return Ok(());
                        }
                        if self.is(b"(") || self.is(b"{") {
                            self.cpp_temporary_object_args(system, m, cls)?;
                            return Ok(());
                        }
                    } else if self.is(b"(") || self.is(b"{") {
                        let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
                        self.advance(system)?;
                        if self.is(close) {
                            self.advance(system)?;
                            self.write(system, b"(zero-init ")?;
                            self.cpp_write_line(system, &resolved)?;
                            self.write(system, b")")?;
                            return Ok(());
                        }
                        self.write(system, b"(cast ")?;
                        self.cpp_write_line(system, &resolved)?;
                        self.write(system, b" ")?;
                        self.assignment_expression(system)?;
                        self.expect(system, close)?;
                        self.write(system, b")")?;
                        return Ok(());
                    }
                }
            }
            let td = self.cpp.typedef_in(ns, name.get());
            if td != NONE {
                let mut tbuf = [0u8; super::state::TYPE];
                let tlen = self.cpp.typedef_type(td, &mut tbuf);
                if tlen > 0 {
                    let mut resolved = Line::new();
                    self.canonical_types(&tbuf[..tlen], &mut resolved, 0);
                    let cls = self.cpp.class_unqualified(resolved.get());
                    let cls = if cls != NONE {
                        cls
                    } else {
                        self.cpp.class_unqualified(&tbuf[..tlen])
                    };
                    if cls != NONE {
                        self.out.truncate(m);
                        self.advance(system)?;
                        if self.is(b":") {
                            self.cpp_class_enumerator_use(system, cls)?;
                            return Ok(());
                        }
                        if self.is(b"(") || self.is(b"{") {
                            self.cpp_temporary_object_args(system, m, cls)?;
                            return Ok(());
                        }
                    } else if self.is(b"(") || self.is(b"{") {
                        self.out.truncate(m);
                        self.advance(system)?;
                        let close: &[u8] = if self.is(b"{") { b"}" } else { b")" };
                        self.advance(system)?;
                        if self.is(close) {
                            self.advance(system)?;
                            self.write(system, b"(zero-init ")?;
                            self.cpp_write_line(system, &resolved)?;
                            self.write(system, b")")?;
                            return Ok(());
                        }
                        self.write(system, b"(cast ")?;
                        self.cpp_write_line(system, &resolved)?;
                        self.write(system, b" ")?;
                        self.assignment_expression(system)?;
                        self.expect(system, close)?;
                        self.write(system, b")")?;
                        return Ok(());
                    }
                }
            }
        }
        let mut what = Line::new();
        what.put(b"`");
        self.cpp_spell_namespace(ns, &mut what);
        what.put(b"::");
        what.put(name.get());
        what.put(b"` names neither a function nor a function template");
        Err(Error::at(
            b"X005",
            &self.t,
            &[what.get(), b" (the covered C++ subset)"],
        ))
    }

    fn cpp_finish_decltype(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
        ty: &mut Line,
    ) -> Result<(), Error> {
        let mut cur = Line::new();
        cur.put(ty.get());
        while self.is(b":") {
            let mut raw_s = cur.get();
            loop {
                if raw_s.starts_with(b"(const ") && raw_s.ends_with(b")") {
                    raw_s = &raw_s[7..raw_s.len() - 1];
                } else if raw_s.starts_with(b"(volatile ") && raw_s.ends_with(b")") {
                    raw_s = &raw_s[10..raw_s.len() - 1];
                } else if raw_s.starts_with(b"(lease read ") && raw_s.ends_with(b")") {
                    raw_s = &raw_s[12..raw_s.len() - 1];
                } else if raw_s.starts_with(b"(lease write ") && raw_s.ends_with(b")") {
                    raw_s = &raw_s[13..raw_s.len() - 1];
                } else if raw_s.starts_with(b"(rref ") && raw_s.ends_with(b")") {
                    raw_s = &raw_s[6..raw_s.len() - 1];
                } else {
                    break;
                }
            }
            let mut c = self.cpp.class(raw_s);
            if c == NONE {
                let mut canon = Line::new();
                self.canonical_types(cur.get(), &mut canon, 0);
                let mut cs = canon.get();
                loop {
                    if cs.starts_with(b"(const ") && cs.ends_with(b")") {
                        cs = &cs[7..cs.len() - 1];
                    } else if cs.starts_with(b"(volatile ") && cs.ends_with(b")") {
                        cs = &cs[10..cs.len() - 1];
                    } else if cs.starts_with(b"(lease read ") && cs.ends_with(b")") {
                        cs = &cs[12..cs.len() - 1];
                    } else if cs.starts_with(b"(lease write ") && cs.ends_with(b")") {
                        cs = &cs[13..cs.len() - 1];
                    } else if cs.starts_with(b"(rref ") && cs.ends_with(b")") {
                        cs = &cs[6..cs.len() - 1];
                    } else {
                        break;
                    }
                }
                c = self.cpp.class(cs);
                if c == NONE && cs.starts_with(b"(instance ") {
                    let tok = self.t;
                    let mut realised = Line::new();
                    if self.realise(system, cs, &mut realised, &tok).is_ok() && !realised.overflow {
                        c = self.cpp.class(realised.get());
                        if c != NONE {
                            cur = realised;
                        }
                    }
                }
            }
            if c == NONE {
                if !self.cpp.dependent && !self.cpp.generic {
                    break;
                }
                let tok = self.t;
                let mut line = Line::new();
                self.dependent_member(system, cur.get(), &tok, b"(member-type ", &mut line)?;
                if line.overflow {
                    return Err(self.cpp_long());
                }
                self.cpp_member_types(&mut line);
                cur = line;
                break;
            }
            let rec = self.cpp_record(system)?;
            self.advance(system)?;
            if !self.is(b":") {
                let r = self.cpp_range(rec);
                self.cpp_replay(system, r.start, r.end, NONE)?;
                break;
            }
            self.advance(system)?;
            if !self.is_name() {
                let r = self.cpp_range(rec);
                self.cpp_replay(system, r.start, r.end, NONE)?;
                break;
            }
            let (w, n) = self.cpp_word();
            let word = &w[..n];
            let td = self.cpp.member_typedef_visible(c, word);
            if td != NONE {
                self.cpp_stop();
                self.advance(system)?;
                let mut tbuf = [0u8; super::state::TYPE];
                let tl = self.cpp.typedef_type(td, &mut tbuf);
                let mut tcanon = Line::new();
                self.canonical_types(&tbuf[..tl], &mut tcanon, 0);
                let outer = self.cpp.enclosing_of(c);
                if self.cpp.class(tcanon.get()) == NONE
                    && outer != NONE
                    && self.cpp.class_at(outer).name() == word
                {
                    cur = Line::new();
                    cur.put(self.cpp.class_at(outer).lisp());
                } else {
                    cur = Line::new();
                    cur.put(&tbuf[..tl]);
                }
                continue;
            }
            let nc = self.cpp.nested_class_visible(c, word);
            if nc != NONE {
                self.cpp_stop();
                self.advance(system)?;
                cur = Line::new();
                cur.put(self.cpp.class_at(nc).lisp());
                continue;
            }
            let outer = self.cpp.enclosing_of(c);
            if outer != NONE && self.cpp.class_at(outer).name() == word {
                self.cpp_stop();
                self.advance(system)?;
                cur = Line::new();
                cur.put(self.cpp.class_at(outer).lisp());
                continue;
            }
            let r = self.cpp_range(rec);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            break;
        }
        self.write(system, cur.get())?;
        s.written = true;
        Ok(())
    }
}

impl Parser {
    fn cpp_agreed(
        &self,
        word: &[u8],
        found: &Candidates,
    ) -> Result<(u32, u32, [u32; PARAMS]), Error> {
        if found.count == 0 {
            return Ok((0, 0, [NO_PARAM; PARAMS]));
        }
        let first = self.cpp.function_at(found.found[0]);
        let mut classes = first.classes;
        let mut i = 1;
        while i < found.count {
            let f = self.cpp.function_at(found.found[i]);
            if f.references != first.references || f.reads != first.reads {
                return Err(Error::at(
                    b"X005",
                    &self.t,
                    &[
                        b"overloads of `",
                        word,
                        b"` that differ in which parameters are references are not in the covered C++ subset",
                    ],
                ));
            }
            let mut k = 0;
            while k < PARAMS {
                if f.classes[k] != classes[k] {
                    classes[k] = NO_PARAM;
                }
                k += 1;
            }
            i += 1;
        }
        Ok((first.references, first.reads, classes))
    }

    fn cpp_agreed_result(
        &mut self,
        system: &mut System,
        word: &[u8],
        found: &Candidates,
    ) -> Result<(u64, u64), Error> {
        let mut leases = 0;
        let mut kept = (0, 0);
        let mut i = 0;
        while i < found.count {
            let r = self.cpp.function_at(found.found[i]).result;
            if self.cpp_result_is_lease(system, r)? {
                leases += 1;
                kept = r;
            }
            i += 1;
        }
        if leases != 0 && leases != found.count {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[
                    b"overloads of `",
                    word,
                    b"` that differ in returning a reference are not in the covered C++ subset",
                ],
            ));
        }
        if leases == 0 && found.count > 0 {
            let first = self.cpp.function_at(found.found[0]).result;
            if self.cpp_result_points_to_class(system, first)? {
                let mut a = Line::new();
                self.cpp_get(system, first, &mut a)?;
                let mut same = true;
                let mut i = 1;
                while i < found.count && same {
                    let mut b = Line::new();
                    self.cpp_get(system, self.cpp.function_at(found.found[i]).result, &mut b)?;
                    same = a.get() == b.get();
                    i += 1;
                }
                if same {
                    kept = first;
                }
            }
        }
        Ok(kept)
    }

    pub(crate) fn cpp_arguments(
        &mut self,
        system: &mut System,
        refs: u32,
        reads: u32,
        classes: &[u32; PARAMS],
        seen: &mut [usize; PARAMS],
    ) -> Result<usize, Error> {
        self.cpp_arguments_to(system, b")", refs, reads, classes, seen)
    }

    pub(crate) fn cpp_arguments_to(
        &mut self,
        system: &mut System,
        close: &[u8],
        refs: u32,
        reads: u32,
        classes: &[u32; PARAMS],
        seen: &mut [usize; PARAMS],
    ) -> Result<usize, Error> {
        let mut i = 0u32;
        let noting = self.cpp.noting_arguments;
        self.cpp.noting_arguments = false;
        let mut types = Line::new();
        let mut bounds = [(0u64, 0u64); PARAMS];
        let mut all_noted = true;
        while !self.is(close) {
            if i > 0 {
                self.expect(system, b",")?;
            }
            self.write(system, b" ")?;
            let lease = i < 32 && refs & (1 << i) != 0;
            if lease {
                if reads & (1 << i) != 0 {
                    self.write(system, b"(borrow ")?;
                } else {
                    self.write(system, b"(borrow-mut ")?;
                }
            }
            let start = self.mark();
            if self.is(b"{") && (i as usize) < PARAMS && classes[i as usize] != NO_PARAM {
                let cls = (classes[i as usize] & 0x00ff_ffff) as usize;
                self.cpp_temporary_object_args(system, start, cls)?;
            } else {
                self.assignment_expression(system)?;
            }
            if noting && all_noted {
                all_noted =
                    self.cpp_note_argument(system, i as usize, start, 0, &mut types, &mut bounds)?;
            }
            if (i as usize) < PARAMS && bounds[i as usize].1 == 0 {
                bounds[i as usize] = (start, self.mark());
            }
            if (i as usize) < PARAMS {
                let o = self.cpp.operand;
                if o.at == start
                    && o.end == self.mark()
                    && (o.reach == Reach::Value || o.reach == Reach::Reference)
                {
                    seen[i as usize] = o.class;
                }
                let class = classes[i as usize];
                if class != NO_PARAM && class >> 24 == BY_COPY {
                    self.cpp_copy_argument(system, start, (class & 0x00ff_ffff) as usize)?;
                } else if class != NO_PARAM && class >> 24 == BY_VALUE {
                    let target = (class & 0x00ff_ffff) as usize;
                    let mut already = false;
                    if o.at == start
                        && o.end == self.mark()
                        && (o.reach == Reach::Value || o.reach == Reach::Reference)
                        && o.class != NONE
                    {
                        let mut cur = o.class;
                        let mut steps = 0usize;
                        while cur != NONE && steps < 16 {
                            if cur == target {
                                already = true;
                                break;
                            }
                            cur = self.cpp.class_at(cur).base;
                            steps += 1;
                        }
                    }
                    if already {
                        self.upcast(system, start, class)?;
                    } else {
                        let converted = if o.at == start
                            && o.end == self.mark()
                            && (o.reach == Reach::Value || o.reach == Reach::Reference)
                            && o.class != NONE
                        {
                            self.cpp_implicit_convert_to(
                                system,
                                o.class,
                                target,
                                start,
                                self.mark(),
                            )?
                        } else {
                            false
                        };
                        if converted || self.cpp_implicit_construct(system, target, start)? {
                            seen[i as usize] = target;
                        } else {
                            self.upcast(system, start, class)?;
                        }
                    }
                } else {
                    self.upcast(system, start, class)?;
                }
            }
            if lease {
                self.write(system, b")")?;
            }
            i += 1;
        }
        self.expect(system, close)?;
        if noting {
            if !all_noted {
                types.clear();
                types.put(b"?");
            }
            self.cpp_keep_arguments(&types, &bounds, i as usize);
        }
        Ok(i as usize)
    }

    fn cpp_callee(&self, word: &[u8], found: &Candidates, line: &mut Line) {
        if found.count == 1 {
            line.put(self.cpp.function_at(found.found[0]).mangled());
            return;
        }
        line.put(b"(overload \"");
        line.put(word);
        line.put(b"\"");
        let mut i = 0;
        while i < found.count {
            line.put(b" ");
            line.put(self.cpp.function_at(found.found[i]).mangled());
            i += 1;
        }
        line.put(b")");
    }

    fn cpp_chosen_function(
        &mut self,
        system: &mut System,
        all: &Candidates,
    ) -> Result<usize, Error> {
        if all.count < 2 {
            return Ok(if all.count == 1 { all.found[0] } else { NONE });
        }
        let mut signatures = [(0u64, 0u64); super::state::CANDIDATES];
        let mut i = 0;
        while i < all.count {
            signatures[i] = self.cpp.function_at(all.found[i]).signature;
            i += 1;
        }
        let choice = self.cpp_best(system, &signatures, all.count)?;
        if choice.best == NONE || choice.tied != NONE || choice.unknown {
            return Ok(NONE);
        }
        Ok(all.found[choice.best])
    }

    pub(crate) fn cpp_declarator_name(
        &mut self,
        system: &mut System,
        name: &mut Name,
    ) -> Result<(), Error> {
        if &name.text[..name.length] == b"operator" {
            let mut spelled = Line::new();
            if self.cpp.conversion.length > 0 {
                spelled.put(self.cpp.conversion.get());
                self.cpp.conversion.length = 0;
            } else {
                self.operator_name(system, &mut spelled)?;
            }
            if spelled.overflow || spelled.length > WORD {
                return Err(self.cpp_long());
            }
            name.text[..spelled.length].copy_from_slice(spelled.get());
            name.length = spelled.length;
            name.index = crate::lex::token::NO_NAME;
        }
        if self.cpp.specialising {
            return self.cpp_specialised_name(system, name);
        }
        self.qualified_declarator(system, name)
    }

    fn cpp_elsewhere(&self, word: &[u8], found: &Candidates) -> bool {
        let mut i = 0;
        while i < self.cpp.function_count {
            if self.cpp.function_at(i).name() == word {
                let mut k = 0;
                let mut held = false;
                while k < found.count {
                    if found.found[k] == i {
                        held = true;
                    }
                    k += 1;
                }
                if !held {
                    return true;
                }
            }
            i += 1;
        }
        false
    }

    fn cpp_function_after(
        &mut self,
        system: &mut System,
        m: u64,
        word: &[u8],
        found: Candidates,
        adl: bool,
    ) -> Result<(), Error> {
        if self.is(b"(") && self.cpp_consteval_call_named(system, m, word)? {
            return Ok(());
        }
        let use_token = self.t;
        if found.overflow {
            return Err(Error::at(
                b"R010",
                &use_token,
                &[
                    b"more overloads of `",
                    word,
                    b"` than one lookup holds (CANDIDATES)",
                ],
            ));
        }
        let adl = adl && self.is(b"(") && self.cpp_elsewhere(word, &found);
        if !self.is(b"(") {
            if found.count == 0 {
                return self.write(system, word);
            }
            if found.count != 1 {
                return Err(Error::at(
                    b"X005",
                    &use_token,
                    &[
                        b"the address of overloaded function `",
                        word,
                        b"` is not in the covered C++ subset",
                    ],
                ));
            }
            let mut line = Line::new();
            self.cpp_callee(word, &found, &mut line);
            return self.cpp_write_line(system, &line);
        }
        let mut found = found;
        let (refs, reads, mut classes) = match self.cpp_agreed(word, &found) {
            Ok(v) => v,
            Err(e) if found.count > 1 && self.is(b"(") => {
                let save = self.cpp_record(system)?;
                self.advance(system)?;
                let mut arg_count = 0usize;
                if !self.is(b")") {
                    arg_count = 1;
                    let mut pdepth = 0u32;
                    while self.t.kind != Kind::End {
                        if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                            pdepth += 1;
                        } else if self.is(b")") {
                            if pdepth == 0 {
                                break;
                            }
                            pdepth -= 1;
                        } else if self.is(b"]") || self.is(b"}") {
                            pdepth = pdepth.saturating_sub(1);
                        } else if pdepth == 0 && self.is(b",") {
                            arg_count += 1;
                        }
                        self.advance(system)?;
                    }
                }
                let r = self.cpp_range(save);
                self.cpp_replay(system, r.start, r.end, NONE)?;
                let mut narrowed = Candidates::new();
                let mut fi = 0usize;
                while fi < found.count {
                    let f = self.cpp.function_at(found.found[fi]);
                    let ok = f.count == arg_count
                        || (f.variadic && arg_count >= f.count)
                        || (f.defaults.1 > f.defaults.0 && arg_count <= f.count);
                    if ok {
                        narrowed.add(found.found[fi]);
                    }
                    fi += 1;
                }
                if narrowed.count > 0 {
                    found = narrowed;
                    self.cpp_agreed(word, &found)?
                } else {
                    return Err(e);
                }
            }
            Err(e) => return Err(e),
        };
        let mut c_fn_sig = (0u64, 0u64);
        if found.count == 0
            && let Some(sig) = self.cpp.c_fn_sig(word)
        {
            c_fn_sig = sig;
            let mut sig_line = Line::new();
            self.cpp_get(system, sig, &mut sig_line)?;
            let mut l = super::lisp::Lisp::new();
            if let Some(form) = l.read(sig_line.get()) {
                let params = super::declarations::parameters_of(&l, form);
                classes = self.parameter_classes(&l, params);
            }
        }
        if found.count == 1 && !adl {
            let fun = self.cpp.function_at(found.found[0]);
            self.write(system, fun.mangled())?;
            let lease = self.cpp_result_is_lease(system, fun.result)?
                || self.cpp_result_points_to_class(system, fun.result)?;
            if self.is(b"(") {
                self.advance(system)?;
                self.wrap(system, m, b"(call ")?;
                let mut seen = [NONE; PARAMS];
                self.cpp.noting_arguments = true;
                let n =
                    self.cpp_arguments(system, fun.references, fun.reads, &fun.classes, &mut seen)?;
                let bounds = self.cpp.argument_bounds;
                let count = self.cpp.argument_count;
                let mut ai = if n < count { n } else { count };
                if ai > PARAMS {
                    ai = PARAMS;
                }
                while ai > 0 {
                    ai -= 1;
                    if seen[ai] != NONE
                        && (fun.classes[ai] == NO_PARAM
                            || (fun.classes[ai] & 0x00ff_ffff) as usize != seen[ai])
                        && bounds[ai].1 > bounds[ai].0
                    {
                        let mut converted = false;
                        if fun.classes[ai] != NO_PARAM {
                            let target = (fun.classes[ai] & 0x00ff_ffff) as usize;
                            converted = self.cpp_implicit_convert_to(
                                system,
                                seen[ai],
                                target,
                                bounds[ai].0,
                                bounds[ai].1,
                            )?;
                        }
                        if !converted {
                            let _ = self.cpp_implicit_conversion(
                                system,
                                seen[ai],
                                bounds[ai].0,
                                bounds[ai].1,
                            )?;
                        }
                    }
                }
                let defaults = self.cpp_defaults_after(system, fun.defaults, n)?;
                self.write(system, b")")?;
                self.cpp_mark_defaults(system, m, defaults)?;
                let _ = lease;
                self.cpp_kept_lease_result(system, m, fun.result)?;
            }
            return Ok(());
        }
        self.advance(system)?;
        self.write(system, b"(call")?;
        let callee = self.mark();
        let mut seen = [NONE; PARAMS];
        self.cpp.noting_arguments = true;
        let n = self.cpp_arguments(system, refs, reads, &classes, &mut seen)?;
        let mut all = found;
        if adl {
            self.cpp
                .associated(word, &seen, if n < PARAMS { n } else { PARAMS }, &mut all);
            if all.overflow {
                return Err(Error::at(
                    b"R010",
                    &use_token,
                    &[
                        b"more overloads of `",
                        word,
                        b"` than one lookup holds (CANDIDATES)",
                    ],
                ));
            }
            let (r2, w2, _) = self.cpp_agreed(word, &all)?;
            if all.count > found.count && found.count > 0 && (r2 != refs || w2 != reads) {
                return Err(Error::at(
                    b"X005",
                    &use_token,
                    &[b"overloads of `", word, b"` found by argument-dependent lookup that differ in reference parameters are not in the covered C++ subset"],
                ));
            }
        }
        let mut line = Line::new();
        line.put(b" ");
        let chosen = self.cpp_chosen_function(system, &all)?;
        let mut defaults = 0;
        if all.count == 0 {
            let bounds = self.cpp.argument_bounds;
            let count = self.cpp.argument_count;
            let mut ai = if n < count { n } else { count };
            if ai > PARAMS {
                ai = PARAMS;
            }
            while ai > 0 {
                ai -= 1;
                if seen[ai] != NONE
                    && (classes[ai] == NO_PARAM || (classes[ai] & 0x00ff_ffff) as usize != seen[ai])
                    && bounds[ai].1 > bounds[ai].0
                {
                    let mut converted = false;
                    if classes[ai] != NO_PARAM {
                        let target = (classes[ai] & 0x00ff_ffff) as usize;
                        converted = self.cpp_implicit_convert_to(
                            system,
                            seen[ai],
                            target,
                            bounds[ai].0,
                            bounds[ai].1,
                        )?;
                    }
                    if !converted {
                        let _ = self.cpp_implicit_conversion(
                            system,
                            seen[ai],
                            bounds[ai].0,
                            bounds[ai].1,
                        )?;
                    }
                }
            }
            line.put(word);
            if c_fn_sig.1 > c_fn_sig.0 {
                defaults = self.cpp_defaults_after(system, c_fn_sig, n)?;
            }
        } else if chosen != NONE {
            let fun = self.cpp.function_at(chosen);
            let bounds = self.cpp.argument_bounds;
            let count = self.cpp.argument_count;
            let mut ai = if n < count { n } else { count };
            if ai > PARAMS {
                ai = PARAMS;
            }
            while ai > 0 {
                ai -= 1;
                if bounds[ai].1 > bounds[ai].0
                    && (fun.classes[ai] == NO_PARAM
                        || (fun.classes[ai] & 0x00ff_ffff) as usize != seen[ai])
                {
                    let mut converted = false;
                    if fun.classes[ai] != NO_PARAM {
                        let target = (fun.classes[ai] & 0x00ff_ffff) as usize;
                        if seen[ai] != NONE {
                            converted = self.cpp_implicit_convert_to(
                                system,
                                seen[ai],
                                target,
                                bounds[ai].0,
                                bounds[ai].1,
                            )?;
                        }
                        if !converted {
                            converted = self.cpp_construct_from_span(
                                system,
                                target,
                                bounds[ai].0,
                                bounds[ai].1,
                                false,
                            )?;
                        }
                    }
                    if !converted && seen[ai] != NONE {
                        let _ = self.cpp_implicit_conversion(
                            system,
                            seen[ai],
                            bounds[ai].0,
                            bounds[ai].1,
                        )?;
                    }
                }
            }
            line.put(fun.mangled());
            defaults = self.cpp_defaults_after(system, fun.defaults, n)?;
        } else {
            self.cpp_callee(word, &all, &mut line);
        }
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.wrap(system, callee, line.get())?;
        self.write(system, b")")?;
        self.cpp_mark_defaults(system, m, defaults)?;
        if all.count > 0 {
            let result = if chosen != NONE {
                self.cpp.function_at(chosen).result
            } else {
                self.cpp_agreed_result(system, word, &all)?
            };
            self.cpp_kept_lease_result(system, m, result)?;
        }
        Ok(())
    }

    pub(crate) fn cpp_function_found(
        &mut self,
        system: &mut System,
        m: u64,
        word: &[u8],
        found: Candidates,
    ) -> Result<bool, Error> {
        self.cpp_function_after(system, m, word, found, true)?;
        Ok(true)
    }

    pub(crate) fn cpp_function_use(
        &mut self,
        system: &mut System,
        m: u64,
        word: &[u8],
        found: Candidates,
        adl: bool,
    ) -> Result<(), Error> {
        self.advance(system)?;
        self.cpp_function_after(system, m, word, found, adl)
    }

    pub(crate) fn cpp_operator(
        &mut self,
        system: &mut System,
        m: u64,
        next: Next,
    ) -> Result<bool, Error> {
        let n = self.t.length;
        if n > 3 {
            return Ok(false);
        }
        let mut spaceship = false;
        if self.is(b"<=") {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            spaceship = self.is(b">");
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        let mut name = Line::new();
        name.put(b"operator");
        if spaceship {
            name.put(b"<=>");
        } else {
            name.put(&self.pp.text[..n]);
        }
        let o = self.cpp.operand;
        let class = o.at == m
            && o.end == self.mark()
            && o.class != NONE
            && (o.reach == Reach::Value || o.reach == Reach::Reference);
        let mut seeded = Candidates::new();
        if !class {
            if spaceship {
                self.advance(system)?;
                self.advance(system)?;
                self.wrap(system, m, b"(spaceship ")?;
                self.write(system, b" ")?;
                next(self, system)?;
                self.write(system, b")")?;
                self.cpp.operand.at = u64::MAX;
                return Ok(true);
            }
            match self.cpp_enum_operator(system, m, name.get())? {
                Some(found) => seeded = found,
                None => return Ok(false),
            }
        }
        let at = self.t;
        let left = if class { o.class } else { NONE };
        let left_end = self.mark();
        let (k, _) = if class {
            self.cpp.member(left, name.get())
        } else {
            (NONE, 0)
        };
        if k != NONE && self.cpp.member_at(k).role == Role::Method {
            let mut k = k;
            let mut member = self.cpp.member_at(k);
            let differ = self.cpp_overloads_differ(system, k)?;
            self.advance(system)?;
            if spaceship {
                self.advance(system)?;
            }
            self.write(system, b" ")?;
            let r = self.mark();
            if self.is(b"{") {
                let mut sig = Line::new();
                self.cpp_get(system, member.signature, &mut sig)?;
                let mut l = super::lisp::Lisp::new();
                let mut done = false;
                if let Some(form) = l.read(sig.get()) {
                    let params = super::classes::fn_parameters(&l, form);
                    if params != super::lisp::NIL {
                        let p0 = l.first(params);
                        let p_rhs = if p0 != super::lisp::NIL && l.bytes(p0) == b"this" {
                            super::lisp::parameter(&l, p0).1
                        } else {
                            p0
                        };
                        let (ty_n, _) = if p_rhs != super::lisp::NIL {
                            super::lisp::parameter(&l, p_rhs)
                        } else {
                            (super::lisp::NIL, super::lisp::NIL)
                        };
                        if ty_n != super::lisp::NIL {
                            let (pc, reach) = self.cpp_reach(&l, ty_n);
                            if pc != NONE && (reach == Reach::Value || reach == Reach::Reference) {
                                let pcl = self.cpp.class_at(pc);
                                if pcl.constructor != NONE || pcl.construct {
                                    self.cpp_temporary_object_args(system, r, pc)?;
                                    done = true;
                                }
                            }
                            if !done {
                                self.write(system, b"(compound-literal ")?;
                                self.write(system, l.bytes(ty_n))?;
                                self.write(system, b" ")?;
                                self.compound_literal(system)?;
                                self.write(system, b")")?;
                                done = true;
                            }
                        }
                    }
                }
                if !done {
                    next(self, system)?;
                }
            } else {
                next(self, system)?;
            }
            let ro = self.cpp.operand;
            let rhs_end = self.mark();
            let mut single_chosen = false;
            if member.template != NONE {
                let tp = self.cpp.template_at(member.template);
                let mut targs = Line::new();
                if member.explicit_this {
                    let mut lhs_ty = Line::new();
                    self.cpp_copy(system, m, left_end, &mut lhs_ty)?;
                    let mut rty = Line::new();
                    if !lhs_ty.overflow
                        && self.cpp_text_type(system, lhs_ty.get(), false, &mut rty)?
                        && rty.length > 0
                    {
                        let mut rb = rty.get();
                        let mut is_const_ref = false;
                        while (rb.starts_with(b"(lease write ")
                            || rb.starts_with(b"(lease read ")
                            || rb.starts_with(b"(rref "))
                            && rb.ends_with(b")")
                        {
                            if rb.starts_with(b"(lease write ") {
                                rb = &rb[13..rb.len() - 1];
                            } else if rb.starts_with(b"(lease read ") {
                                is_const_ref = true;
                                rb = &rb[12..rb.len() - 1];
                            } else {
                                rb = &rb[6..rb.len() - 1];
                            }
                        }
                        if is_const_ref && !rb.starts_with(b"(const ") {
                            targs.put(b"(const ");
                            targs.put(rb);
                            targs.put(b")");
                        } else {
                            targs.put(rb);
                        }
                    } else {
                        targs.put(self.cpp.class_at(left).lisp());
                    }
                }
                let self_slots = if member.explicit_this { 1 } else { 0 };
                if tp.count > self_slots {
                    let mut rhs_text = Line::new();
                    self.cpp_copy(system, r, rhs_end, &mut rhs_text)?;
                    let mut rhs_ty = Line::new();
                    if !rhs_text.overflow
                        && self.cpp_text_type(system, rhs_text.get(), false, &mut rhs_ty)?
                        && rhs_ty.length > 0
                    {
                        if targs.length > 0 {
                            targs.put(b" ");
                        }
                        targs.put(rhs_ty.get());
                    }
                }
                if targs.length > 0 {
                    k = self.cpp_member_instance_of(system, k, &targs, &at)?;
                    member = self.cpp.member_at(k);
                    single_chosen = true;
                }
            }
            if ro.at == r
                && ro.end == rhs_end
                && ro.class != NONE
                && (ro.reach == Reach::Value || ro.reach == Reach::Reference)
            {
                let ovs = self.cpp.overloads(k);
                let mut rhs_matches = false;
                let mut oi = 0;
                while oi < ovs.count {
                    let om = self.cpp.member_at(ovs.found[oi]);
                    let ridx = if om.explicit_this { 1 } else { 0 };
                    if om.classes[ridx] != NO_PARAM {
                        let pc = (om.classes[ridx] & 0x00ff_ffff) as usize;
                        if pc == ro.class || self.base_steps(ro.class, pc) > 0 {
                            rhs_matches = true;
                            break;
                        }
                    }
                    oi += 1;
                }
                let mridx = if member.explicit_this { 1 } else { 0 };
                if !rhs_matches && member.classes[mridx] != NO_PARAM {
                    let pc = (member.classes[mridx] & 0x00ff_ffff) as usize;
                    if pc == ro.class || self.base_steps(ro.class, pc) > 0 {
                        rhs_matches = true;
                    }
                }
                if !rhs_matches {
                    let _ = self.cpp_implicit_conversion(system, ro.class, r, rhs_end)?;
                }
            }
            let is_cmp = name.get() == b"operator=="
                || name.get() == b"operator!="
                || name.get() == b"operator<=>";
            if !single_chosen && (differ || is_cmp) {
                let mut rhs_is_nullptr = false;
                if is_cmp {
                    let mut rhs_text = Line::new();
                    let _ = self.cpp_copy(system, r, rhs_end, &mut rhs_text);
                    if rhs_text.get() == b"(cast (ptr void) (the int 0))" {
                        rhs_is_nullptr = true;
                    }
                }
                let mut picked_nullptr = false;
                if rhs_is_nullptr {
                    let ovs = self.cpp.overloads(k);
                    let mut oi = 0;
                    while oi < ovs.count {
                        let om = self.cpp.member_at(ovs.found[oi]);
                        if om.mangled().ends_with(b"EDn") {
                            k = ovs.found[oi];
                            member = om;
                            single_chosen = true;
                            picked_nullptr = true;
                            break;
                        }
                        oi += 1;
                    }
                }
                if !picked_nullptr {
                    let mut types = Line::new();
                    let mut bounds = [(0u64, 0u64); super::state::PARAMS];
                    self.cpp_note_argument(system, 0, r, r, &mut types, &mut bounds)?;
                    self.cpp_keep_arguments(&types, &bounds, 1);
                    if differ {
                        k = self.cpp_choose_member(system, k)?;
                        member = self.cpp.member_at(k);
                        single_chosen = true;
                    } else {
                        let (choice, found) = self.cpp_member_choice(system, k)?;
                        if choice.best == NONE && !choice.unknown {
                            if self.cpp_implicit_conversion(system, left, m, left_end)? {
                                let c_head: &[u8] = if spaceship {
                                    b"(spaceship "
                                } else if name.get() == b"operator==" {
                                    b"(eq "
                                } else {
                                    b"(ne "
                                };
                                self.wrap(system, m, c_head)?;
                                self.write(system, b")")?;
                                self.cpp.operand.at = u64::MAX;
                                return Ok(true);
                            }
                        } else if choice.best != NONE && choice.tied == NONE && !choice.unknown {
                            k = found.found[choice.best];
                            member = self.cpp.member_at(k);
                            single_chosen = true;
                        }
                    }
                }
            }
            self.cpp.mark_member_used(k);
            let rhs_pidx = if member.explicit_this { 1 } else { 0 };
            if member.classes[rhs_pidx] != NO_PARAM {
                let pc = (member.classes[rhs_pidx] & 0x00ff_ffff) as usize;
                let rhs_ok = ro.at == r
                    && ro.end == rhs_end
                    && ro.class != NONE
                    && (ro.class == pc || self.base_steps(ro.class, pc) > 0);
                if !rhs_ok && self.cpp.class_at(pc).construct {
                    let _ = self.cpp_implicit_construct(system, pc, r)?;
                }
            }
            let (op_refs, op_reads) = if member.explicit_this {
                (member.references >> 1, member.reads >> 1)
            } else {
                (member.references, member.reads)
            };
            if op_refs & 1 != 0 {
                self.wrap(
                    system,
                    r,
                    if op_reads & 1 != 0 {
                        b"(borrow "
                    } else {
                        b"(borrow-mut "
                    },
                )?;
                self.write(system, b")")?;
            }
            self.cpp_materialize_this(system, left, m, left_end)?;
            let mut head = Line::new();
            head.put(b"(call ");
            if single_chosen {
                head.put(member.mangled());
            } else {
                self.cpp_member_callee(system, k, &mut head)?;
            }
            head.put(b" ");
            if head.overflow {
                return Err(self.cpp_long());
            }
            self.wrap(system, m, head.get())?;
            self.write(system, b")")?;
            self.cpp.operand.at = u64::MAX;
            self.cpp_reference_result(system, m, member.signature)?;
            return Ok(true);
        }
        let depth = self.scope.depth;
        let mut found = self.cpp.lookup(name.get(), depth);
        let mut i = 0;
        while i < seeded.count {
            found.add(seeded.found[i]);
            i += 1;
        }
        self.advance(system)?;
        if spaceship {
            self.advance(system)?;
        }
        self.write(system, b" ")?;
        let r = self.mark();
        next(self, system)?;
        let ro = self.cpp.operand;
        let right = if ro.at == r && ro.end == self.mark() {
            ro.class
        } else {
            NONE
        };
        let classes = if class { [left, right] } else { [right, NONE] };
        let count = if class { 2 } else { (right != NONE) as usize };
        self.cpp.associated(name.get(), &classes, count, &mut found);
        if found.count > 0 && class {
            let mut filtered = Candidates::new();
            let mut fi = 0;
            while fi < found.count {
                let f = self.cpp.function_at(found.found[fi]);
                let p0_ok = if f.classes[0] == NO_PARAM {
                    right != NONE
                        && f.classes[1] != NO_PARAM
                        && ((f.classes[1] & 0x00ff_ffff) as usize == right
                            || self.base_steps(right, (f.classes[1] & 0x00ff_ffff) as usize) > 0)
                } else {
                    let p0 = (f.classes[0] & 0x00ff_ffff) as usize;
                    p0 == left || self.base_steps(left, p0) > 0
                };
                if p0_ok {
                    filtered.add(found.found[fi]);
                }
                fi += 1;
            }
            found = filtered;
            if found.count > 1 {
                let mut narrowed = Candidates::new();
                let mut fi = 0;
                while fi < found.count {
                    let f = self.cpp.function_at(found.found[fi]);
                    let p1 = if f.classes[1] == NO_PARAM {
                        NONE
                    } else {
                        (f.classes[1] & 0x00ff_ffff) as usize
                    };
                    let ok = if right != NONE {
                        p1 == right
                    } else {
                        p1 != left
                    };
                    if ok {
                        narrowed.add(found.found[fi]);
                    }
                    fi += 1;
                }
                if narrowed.count > 0 {
                    found = narrowed;
                }
            }
        }
        if found.count == 0 {
            if class {
                let mut left_inst = NONE;
                let mut ii = 0usize;
                while ii < self.cpp.instance_count {
                    if self.cpp.instance_at(ii).class == left {
                        left_inst = ii;
                        break;
                    }
                    ii += 1;
                }
                if left_inst != NONE {
                    let cinst = self.cpp.instance_at(left_inst);
                    let ctp = self.cpp.template_at(cinst.template);
                    let mut targs = Line::new();
                    let mut argc = 0usize;
                    let mut ok_args = true;
                    while argc < ctp.count && argc < super::state::PARAMETERS {
                        let b = cinst.bindings[argc];
                        if b == NONE {
                            ok_args = false;
                            break;
                        }
                        if argc > 0 {
                            targs.put(b" ");
                        }
                        targs.put(self.cpp.binding_at(b).lisp());
                        argc += 1;
                    }
                    if ok_args && argc > 0 && !targs.overflow {
                        let lns = self.cpp.class_at(left).namespace;
                        let mut cname_buf = [0u8; super::state::NAME];
                        let cname_len = ctp.name().len().min(super::state::NAME);
                        cname_buf[..cname_len].copy_from_slice(&ctp.name()[..cname_len]);
                        let cname = &cname_buf[..cname_len];
                        let mut ft = NONE;
                        let mut use_argc = argc;
                        let mut use_targs = targs;
                        let mut ti = 0usize;
                        while ti < self.cpp.template_count {
                            let tp = self.cpp.template_at(ti);
                            if tp.owner == NONE
                                && tp.member == NONE
                                && !tp.class
                                && !tp.alias
                                && tp.count == argc
                                && tp.name() == name.get()
                                && (tp.namespace == lns || self.cpp.member_of(tp.namespace, lns))
                                && tp.signature.1 > tp.signature.0
                            {
                                let mut sig = Line::new();
                                if self.cpp_get(system, tp.signature, &mut sig).is_ok()
                                    && super::declarations::find(sig.get(), cname).is_some()
                                    && super::declarations::find(sig.get(), b"common_type")
                                        .is_none()
                                {
                                    ft = ti;
                                    break;
                                }
                            }
                            ti += 1;
                        }
                        if ft == NONE && right != NONE {
                            let right_inst = self.cpp.instance_of(right);
                            if right_inst != NONE {
                                let rinst = self.cpp.instance_at(right_inst);
                                let rtp = self.cpp.template_at(rinst.template);
                                let mut both_targs = Line::new();
                                both_targs.put(use_targs.get());
                                let mut rargc = 0usize;
                                let mut rok = true;
                                while rargc < rtp.count && argc + rargc < super::state::PARAMETERS {
                                    let b = rinst.bindings[rargc];
                                    if b == NONE {
                                        rok = false;
                                        break;
                                    }
                                    both_targs.put(b" ");
                                    both_targs.put(self.cpp.binding_at(b).lisp());
                                    rargc += 1;
                                }
                                if rok && rargc > 0 && !both_targs.overflow {
                                    let total_argc = argc + rargc;
                                    let mut ti2 = 0usize;
                                    while ti2 < self.cpp.template_count {
                                        let tp = self.cpp.template_at(ti2);
                                        if tp.owner == NONE
                                            && tp.member == NONE
                                            && !tp.class
                                            && !tp.alias
                                            && tp.count == total_argc
                                            && tp.name() == name.get()
                                            && (tp.namespace == lns
                                                || self.cpp.member_of(tp.namespace, lns))
                                            && tp.signature.1 > tp.signature.0
                                        {
                                            let mut sig = Line::new();
                                            if self.cpp_get(system, tp.signature, &mut sig).is_ok()
                                                && super::declarations::find(sig.get(), cname)
                                                    .is_some()
                                                && super::declarations::find(
                                                    sig.get(),
                                                    b"common_type",
                                                )
                                                .is_none()
                                            {
                                                ft = ti2;
                                                use_argc = total_argc;
                                                use_targs = both_targs;
                                                break;
                                            }
                                        }
                                        ti2 += 1;
                                    }
                                }
                            }
                        }
                        if ft != NONE
                            && let Ok((inst_id, _)) = self
                                .function_instance_of(system, ft, &at, true, use_argc, &use_targs)
                        {
                            let inst = self.cpp.instance_at(inst_id);
                            let mut mangled = Line::new();
                            mangled.put(&inst.mangled[..inst.mangled_length]);
                            if right != left && self.cpp.class_at(left).construct {
                                let _ = self.cpp_implicit_construct(system, left, r)?;
                            }
                            let mut head = Line::new();
                            head.put(b"(call ");
                            head.put(mangled.get());
                            head.put(b" ");
                            if !head.overflow {
                                self.wrap(system, m, head.get())?;
                                self.write(system, b")")?;
                                self.cpp.operand.at = u64::MAX;
                                return Ok(true);
                            }
                        }
                    }
                }
            }
            if spaceship {
                self.wrap(system, m, b"(spaceship ")?;
                self.write(system, b")")?;
                self.cpp.operand.at = u64::MAX;
                return Ok(true);
            }
            if class && let Some(c_head) = c_binary_head(&name.get()[8..]) {
                let end = self.mark();
                let mut converted_any = false;
                if right != NONE && self.cpp_implicit_conversion(system, right, r, end)? {
                    converted_any = true;
                }
                if self.cpp_implicit_conversion(system, left, m, left_end)? {
                    converted_any = true;
                }
                if converted_any {
                    self.wrap(system, m, c_head)?;
                    self.write(system, b")")?;
                    self.cpp.operand.at = u64::MAX;
                    return Ok(true);
                }
            }
            return Err(Error::at(
                b"X006",
                &at,
                &[
                    b"no `",
                    name.get(),
                    b"` for class `",
                    self.cpp.class_at(left).name(),
                    b"`",
                ],
            ));
        }
        if found.overflow {
            return Err(Error::at(
                b"R010",
                &at,
                &[
                    b"more overloads of `",
                    name.get(),
                    b"` than one lookup holds (CANDIDATES)",
                ],
            ));
        }
        let (refs, reads, op_classes) = self.cpp_agreed(name.get(), &found)?;
        if right == NONE && op_classes[1] != NO_PARAM && op_classes[1] >> 24 == BY_VALUE {
            let target = (op_classes[1] & 0x00ff_ffff) as usize;
            if !self.cpp_implicit_construct(system, target, r)? {
                let tcls = self.cpp.class_at(target);
                let tname = tcls.lisp();
                if tname.ends_with(b"_CmpUnspecifiedParam") {
                    let mut zi = Line::new();
                    zi.put(b"(zero-init ");
                    zi.put(tname);
                    zi.put(b")");
                    if !zi.overflow {
                        self.out.truncate(r);
                        self.write(system, zi.get())?;
                    }
                }
            }
        }
        if refs & 2 != 0 {
            self.wrap(
                system,
                r,
                if reads & 2 != 0 {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                },
            )?;
            self.write(system, b")")?;
        }
        if refs & 1 != 0 {
            self.out.insert(system, left_end, b")")?;
            self.wrap(
                system,
                m,
                if reads & 1 != 0 {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                },
            )?;
        }
        let mut head = Line::new();
        head.put(b"(call ");
        self.cpp_callee(name.get(), &found, &mut head);
        head.put(b" ");
        if head.overflow {
            return Err(self.cpp_long());
        }
        self.wrap(system, m, head.get())?;
        self.write(system, b")")?;
        self.cpp.operand.at = u64::MAX;
        let result = self.cpp_agreed_result(system, name.get(), &found)?;
        self.cpp_kept_lease_result(system, m, result)?;
        Ok(true)
    }

    pub(crate) fn cpp_result_is_lease(
        &mut self,
        system: &mut System,
        result: (u64, u64),
    ) -> Result<bool, Error> {
        if result.1 <= result.0 {
            return Ok(false);
        }
        let mut text = Line::new();
        self.cpp_get(system, result, &mut text)?;
        let bytes = text.get();
        Ok(bytes.starts_with(b"(lease ") || bytes.starts_with(b"(rref "))
    }

    pub(crate) fn cpp_result_points_to_class(
        &mut self,
        system: &mut System,
        result: (u64, u64),
    ) -> Result<bool, Error> {
        if result.1 <= result.0 {
            return Ok(false);
        }
        let mut text = Line::new();
        self.cpp_get(system, result, &mut text)?;
        let mut l = super::lisp::Lisp::new();
        let r = match l.read(text.get()) {
            Some(r) => r,
            None => return Ok(false),
        };
        let (class, reach) = self.cpp_reach(&l, r);
        Ok(class != NONE && reach == Reach::Pointer)
    }

    pub(crate) fn cpp_rhs_operator(
        &mut self,
        system: &mut System,
        m: u64,
        head_len: u64,
        op: &[u8],
        rhs_start: u64,
        rhs_end: u64,
        right: usize,
    ) -> Result<bool, Error> {
        if op.is_empty() || self.cpp.generic || self.cpp.dependent {
            return Ok(false);
        }
        let mut name = Line::new();
        name.put(b"operator");
        name.put(op);
        let ns = self.cpp.class_at(right).namespace;
        let mut t = self.cpp.template_in(ns, name.get());
        if t == NONE {
            t = self.cpp.template(name.get());
        }
        let lhs_start = m + head_len;
        let lhs_end = if rhs_start > 0 {
            rhs_start - 1
        } else {
            lhs_start
        };
        if t != NONE && lhs_end > lhs_start {
            let mut lhs_text = Line::new();
            self.cpp_copy(system, lhs_start, lhs_end, &mut lhs_text)?;
            let mut lhs_ty = Line::new();
            if !lhs_text.overflow
                && self.cpp_text_type(system, lhs_text.get(), false, &mut lhs_ty)?
                && lhs_ty.length > 0
            {
                let mut args = super::deduce::Arguments::new();
                args.count = 2;
                args.starts[0] = lhs_start;
                args.ends[0] = lhs_end;
                args.starts[1] = rhs_start;
                args.ends[1] = rhs_end;
                args.types.put(lhs_ty.get());
                args.types.put(b" ");
                args.types.put(self.cpp.class_at(right).lisp());
                let none = Line::new();
                let mut deduced = Line::new();
                let at = self.t;
                if let Ok((chosen, count)) =
                    self.cpp_deduce_among(system, t, &args, (&none, 0), &at, &mut deduced)
                {
                    let (row, _) =
                        self.function_instance_of(system, chosen, &at, true, count, &deduced)?;
                    let tp = self.cpp.template_at(chosen);
                    let it = self.cpp.instance_at(row);
                    self.cpp_lease_arguments(system, &args, tp.references, tp.reads)?;
                    let mut call_head = Line::new();
                    call_head.put(b"(call ");
                    call_head.put(it.mangled());
                    call_head.put(b" ");
                    self.out.remove(system, m, m + head_len)?;
                    self.out.insert(system, m, call_head.get())?;
                    self.write(system, b")")?;
                    self.cpp_kept_lease_result(system, m, it.result)?;
                    return Ok(true);
                }
            }
        }
        let mut found = self.cpp.lookup(name.get(), self.scope.depth);
        self.cpp.associated(name.get(), &[right], 1, &mut found);
        if found.count > 0 {
            let mut fi = 0usize;
            while fi < found.count {
                let f = self.cpp.function_at(found.found[fi]);
                if f.classes[1] != NO_PARAM {
                    let p1 = (f.classes[1] & 0x00ff_ffff) as usize;
                    if p1 == right || self.base_steps(right, p1) > 0 {
                        let mut args = super::deduce::Arguments::new();
                        args.count = 2;
                        args.starts[0] = lhs_start;
                        args.ends[0] = lhs_end;
                        args.starts[1] = rhs_start;
                        args.ends[1] = rhs_end;
                        self.cpp_lease_arguments(system, &args, f.references, f.reads)?;
                        let mut call_head = Line::new();
                        call_head.put(b"(call ");
                        call_head.put(f.mangled());
                        call_head.put(b" ");
                        self.out.remove(system, m, m + head_len)?;
                        self.out.insert(system, m, call_head.get())?;
                        self.write(system, b")")?;
                        self.cpp_kept_lease_result(system, m, f.result)?;
                        return Ok(true);
                    }
                }
                fi += 1;
            }
        }
        Ok(false)
    }

    pub(crate) fn cpp_type_word(&self) -> bool {
        self.cpp_is(b"decltype")
            || self.cpp_is(b"typename")
            || self.cpp_is(b"__remove_cv")
            || self.cpp_is(b"__remove_const")
            || self.cpp_is(b"__remove_volatile")
            || self.cpp_is(b"__underlying_type")
            || self.cpp_is(b"__make_integer_seq")
            || self.cpp_is(b"__type_pack_element")
            || (self.cpp.class != NONE && self.in_params() && self.cpp_is(b"this"))
            || (self.cpp.class != NONE
                && self.t.kind == Kind::Identifier
                && (self.cpp.member_typedef_visible(self.cpp.class, self.text()) != NONE
                    || self.cpp.nested_class_visible(self.cpp.class, self.text()) != NONE
                    || self.cpp.member_class_template(self.cpp.class, self.text()) != NONE
                    || self.cpp.member_alias_template(self.cpp.class, self.text()) != NONE))
    }
}

impl Parser {
    pub(crate) fn cpp_assignment(&mut self, system: &mut System, m: u64) -> Result<bool, Error> {
        let o = self.cpp.operand;
        if o.at != m || o.end != self.mark() || o.class == NONE {
            return self.cpp_operator(system, m, Parser::assignment_expression);
        }
        if o.reach != Reach::Value && o.reach != Reach::Reference {
            return Ok(false);
        }
        let n = self.t.length;
        if n > 3 {
            return Ok(false);
        }
        let mut name = Line::new();
        name.put(b"operator");
        name.put(&self.pp.text[..n]);
        let (k, _) = self.cpp.member(o.class, name.get());
        let member = k != NONE && self.cpp.member_at(k).role == Role::Method;
        if !member {
            let mut found = self.cpp.lookup(name.get(), self.scope.depth);
            let classes = [o.class];
            self.cpp.associated(name.get(), &classes, 1, &mut found);
            if found.count == 0 {
                if name.get() == b"operator=" && self.cpp.class_at(o.class).destructor {
                    self.cpp_made_assignment(system, m, o.class)?;
                    return Ok(true);
                }
                return Ok(false);
            }
        }
        self.cpp_operator(system, m, Parser::assignment_expression)
    }

    pub(crate) fn cpp_class_conversion(
        &mut self,
        system: &mut System,
        c: usize,
        target: usize,
        start: u64,
        end: u64,
    ) -> Result<bool, Error> {
        let mut cur = c;
        let mut steps = 0usize;
        while cur != NONE && steps < 8 {
            let mut i = 0;
            while i < self.cpp.member_count {
                let m = self.cpp.member_at(i);
                if m.class == cur
                    && m.role == Role::Method
                    && m.template == NONE
                    && m.name().starts_with(b"operator ")
                {
                    let mut sig = Line::new();
                    self.cpp_get(system, m.signature, &mut sig)?;
                    let mut l = super::lisp::Lisp::new();
                    let matches_target = if let Some(form) = l.read(sig.get()) {
                        let params = super::classes::fn_parameters(&l, form);
                        let res = if params != super::lisp::NIL {
                            l.next(params)
                        } else {
                            super::lisp::NIL
                        };
                        if res != super::lisp::NIL {
                            let (rc, rr) = self.cpp_reach(&l, res);
                            rc == target && rr == Reach::Value
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if matches_target {
                        self.cpp.mark_member_used(i);
                        let before_len = self.mark();
                        self.cpp_materialize_this(system, c, start, end)?;
                        let delta = self.mark() - before_len;
                        let mut head = Line::new();
                        head.put(b"(call ");
                        head.put(m.mangled());
                        head.put(b" ");
                        if head.overflow {
                            return Err(self.cpp_long());
                        }
                        self.out.insert(system, end + delta, b")")?;
                        self.out.insert(system, start, head.get())?;
                        return Ok(true);
                    }
                }
                i += 1;
            }
            cur = self.cpp.class_at(cur).base;
            steps += 1;
        }
        Ok(false)
    }

    pub(crate) fn cpp_contextual_bool_conversion(
        &mut self,
        system: &mut System,
        c: usize,
        start: u64,
        end: u64,
    ) -> Result<bool, Error> {
        let mut cur = c;
        let mut steps = 0usize;
        while cur != NONE && steps < 8 {
            let mut i = 0;
            while i < self.cpp.member_count {
                let m = self.cpp.member_at(i);
                if m.class == cur
                    && m.role == Role::Method
                    && m.template == NONE
                    && m.name().starts_with(b"operator ")
                    && m.mangled().ends_with(b"cvbEv")
                {
                    self.cpp.mark_member_used(i);
                    let before_len = self.mark();
                    self.cpp_materialize_this(system, c, start, end)?;
                    let delta = self.mark() - before_len;
                    let mut head = Line::new();
                    head.put(b"(call ");
                    head.put(m.mangled());
                    head.put(b" ");
                    if head.overflow {
                        return Err(self.cpp_long());
                    }
                    self.out.insert(system, end + delta, b")")?;
                    self.out.insert(system, start, head.get())?;
                    self.cpp.operand.at = u64::MAX;
                    return Ok(true);
                }
                i += 1;
            }
            cur = self.cpp.class_at(cur).base;
            steps += 1;
        }
        Ok(false)
    }

    pub(crate) fn cpp_enum_operator(
        &mut self,
        system: &mut System,
        m: u64,
        name: &[u8],
    ) -> Result<Option<Candidates>, Error> {
        match name {
            b"operator==" | b"operator!=" | b"operator<" | b"operator>" | b"operator<="
            | b"operator>=" | b"operator<=>" | b"operator&&" | b"operator||" | b"operator,"
            | b"operator=" => return Ok(None),
            _ => {}
        }
        if !self.cpp.any_function(name) {
            return Ok(None);
        }
        let mut text = Line::new();
        self.cpp_copy(system, m, self.mark(), &mut text)?;
        let mut ty = Line::new();
        if text.overflow || !self.cpp_text_type(system, text.get(), false, &mut ty)? {
            return Ok(None);
        }
        let mut i = 0;
        while i < self.cpp.tag_count {
            if self.cpp.tag_scoped[i] {
                let mut lisp = Line::new();
                self.cpp_tag_lisp(i, &mut lisp);
                if lisp.get() == ty.get() {
                    let mut found = self.cpp.lookup(name, self.scope.depth);
                    self.cpp
                        .qualified(self.cpp.tag_spaces[i], name, &mut found, USING_STEPS);
                    return Ok(if found.count > 0 { Some(found) } else { None });
                }
            }
            i += 1;
        }
        Ok(None)
    }

    pub(crate) fn cpp_implicit_conversion(
        &mut self,
        system: &mut System,
        c: usize,
        start: u64,
        end: u64,
    ) -> Result<bool, Error> {
        if self.cpp.class_at(c).lambda {
            let mut has_fields = false;
            let mut op_call = NONE;
            let mut mi = 0usize;
            while mi < self.cpp.member_count {
                let m = self.cpp.member_at(mi);
                if m.class == c {
                    if m.role == Role::Field {
                        has_fields = true;
                    } else if m.role == Role::Method
                        && m.template == NONE
                        && m.name() == b"operator()"
                    {
                        op_call = mi;
                    }
                }
                mi += 1;
            }
            if !has_fields && op_call != NONE {
                let m = self.cpp.member_at(op_call);
                let mut fn_name = Line::new();
                fn_name.put(m.mangled());
                fn_name.put(b"__fn");
                if !fn_name.overflow {
                    self.out.remove(system, start, end)?;
                    self.out.insert(system, start, fn_name.get())?;
                    return Ok(true);
                }
            }
        }
        let mut cur = c;
        let mut steps = 0usize;
        while cur != NONE && steps < 8 {
            let mut i = 0;
            while i < self.cpp.member_count {
                let m = self.cpp.member_at(i);
                if m.class == cur
                    && m.role == Role::Method
                    && !m.explicit_
                    && m.template == NONE
                    && m.name().starts_with(b"operator ")
                {
                    let mut sig = Line::new();
                    self.cpp_get(system, m.signature, &mut sig)?;
                    let mut l = super::lisp::Lisp::new();
                    let is_scalar = if let Some(form) = l.read(sig.get()) {
                        let params = super::classes::fn_parameters(&l, form);
                        let res = if params != super::lisp::NIL {
                            l.next(params)
                        } else {
                            super::lisp::NIL
                        };
                        if res != super::lisp::NIL {
                            let (rc, rr) = self.cpp_reach(&l, res);
                            rc == NONE || rr == Reach::Pointer
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if is_scalar {
                        self.cpp.mark_member_used(i);
                        let before_len = self.mark();
                        self.cpp_materialize_this(system, c, start, end)?;
                        let delta = self.mark() - before_len;
                        let mut head = Line::new();
                        head.put(b"(call ");
                        head.put(m.mangled());
                        head.put(b" ");
                        let mut tail = Line::new();
                        if steps > 0 {
                            head.put(b"(addr-of ");
                            let mut s = 0usize;
                            while s < steps {
                                head.put(b"(field ");
                                s += 1;
                            }
                            head.put(b"(deref ");
                            tail.put(b")");
                            let mut s = 0usize;
                            while s < steps {
                                tail.put(b" __base)");
                                s += 1;
                            }
                            tail.put(b")");
                        }
                        tail.put(b")");
                        if head.overflow || tail.overflow {
                            return Err(self.cpp_long());
                        }
                        self.out.insert(system, end + delta, tail.get())?;
                        self.out.insert(system, start, head.get())?;
                        return Ok(true);
                    }
                }
                i += 1;
            }
            cur = self.cpp.class_at(cur).base;
            steps += 1;
        }
        Ok(false)
    }

    pub(crate) fn cpp_implicit_convert_to(
        &mut self,
        system: &mut System,
        c: usize,
        target: usize,
        start: u64,
        end: u64,
    ) -> Result<bool, Error> {
        let mut cur = c;
        let mut steps = 0usize;
        while cur != NONE && steps < 8 {
            let mut i = 0;
            while i < self.cpp.member_count {
                let m = self.cpp.member_at(i);
                if m.class == cur
                    && m.role == Role::Method
                    && !m.explicit_
                    && m.template == NONE
                    && m.name().starts_with(b"operator ")
                {
                    let mut sig = Line::new();
                    self.cpp_get(system, m.signature, &mut sig)?;
                    let mut l = super::lisp::Lisp::new();
                    let matched = if let Some(form) = l.read(sig.get()) {
                        let params = super::classes::fn_parameters(&l, form);
                        let res = if params != super::lisp::NIL {
                            l.next(params)
                        } else {
                            super::lisp::NIL
                        };
                        if res != super::lisp::NIL {
                            let (rc, rr) = self.cpp_reach(&l, res);
                            if rc == target && (rr == Reach::Value || rr == Reach::Reference) {
                                Some(rr)
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    if let Some(rr) = matched {
                        self.cpp.mark_member_used(i);
                        let before_len = self.mark();
                        self.cpp_materialize_this(system, c, start, end)?;
                        let delta = self.mark() - before_len;
                        let mut head = Line::new();
                        if rr == Reach::Reference {
                            head.put(b"(deref ");
                        }
                        head.put(b"(call ");
                        head.put(m.mangled());
                        head.put(b" ");
                        if head.overflow {
                            return Err(self.cpp_long());
                        }
                        self.out.insert(
                            system,
                            end + delta,
                            if rr == Reach::Reference { b"))" } else { b")" },
                        )?;
                        self.out.insert(system, start, head.get())?;
                        return Ok(true);
                    }
                }
                i += 1;
            }
            cur = self.cpp.class_at(cur).base;
            steps += 1;
        }
        Ok(false)
    }

    pub(crate) fn cpp_implicit_pointer_conversion(
        &mut self,
        system: &mut System,
        c: usize,
        start: u64,
        end: u64,
    ) -> Result<bool, Error> {
        let mut cur = c;
        let mut steps = 0usize;
        while cur != NONE && steps < 8 {
            let mut i = 0;
            while i < self.cpp.member_count {
                let m = self.cpp.member_at(i);
                if m.class == cur
                    && m.role == Role::Method
                    && !m.explicit_
                    && m.template == NONE
                    && m.name().starts_with(b"operator ")
                {
                    let mut sig = Line::new();
                    self.cpp_get(system, m.signature, &mut sig)?;
                    let mut l = super::lisp::Lisp::new();
                    let is_ptr = if let Some(form) = l.read(sig.get()) {
                        let params = super::classes::fn_parameters(&l, form);
                        let res = if params != super::lisp::NIL {
                            l.next(params)
                        } else {
                            super::lisp::NIL
                        };
                        res != super::lisp::NIL && (l.is(res, b"ptr") || l.is(res, b"sealed-cap"))
                    } else {
                        false
                    };
                    if is_ptr {
                        self.cpp.mark_member_used(i);
                        let before_len = self.mark();
                        self.cpp_materialize_this(system, c, start, end)?;
                        let delta = self.mark() - before_len;
                        let mut head = Line::new();
                        head.put(b"(call ");
                        head.put(m.mangled());
                        head.put(b" ");
                        if head.overflow {
                            return Err(self.cpp_long());
                        }
                        self.out.insert(system, end + delta, b")")?;
                        self.out.insert(system, start, head.get())?;
                        return Ok(true);
                    }
                }
                i += 1;
            }
            cur = self.cpp.class_at(cur).base;
            steps += 1;
        }
        Ok(false)
    }

    fn cpp_magic_copy(&mut self, system: &mut System, r: super::state::Range) -> Result<(), Error> {
        let kept = self.cpp_keep_spelling();
        let mut at = r.start;
        let mut result = Ok(());
        while at < r.end && result.is_ok() {
            result = match self.cpp_load(system, at) {
                Ok((t, next)) => {
                    at = next;
                    self.cpp_save(system, &t)
                }
                Err(e) => Err(e),
            };
        }
        self.cpp_restore_spelling(&kept);
        result
    }

    fn cpp_magic_enum(&mut self, system: &mut System, m: u64, which: &[u8]) -> Result<(), Error> {
        let at = self.t;
        self.advance(system)?;
        self.expect(system, b"<")?;
        let e_start = self.cpp_record(system)?;
        let t0 = self.mark();
        self.type_name(system)?;
        let t1 = self.mark();
        let mut e_lisp = Line::new();
        self.cpp_copy(system, t0, t1, &mut e_lisp)?;
        self.out.truncate(m);
        let e_range = self.cpp_range(e_start);
        self.close_angle(system)?;
        self.expect(system, b"(")?;
        let arg_range = if which == b"enum_count" || which == b"enum_values" {
            self.expect(system, b")")?;
            super::state::Range::new()
        } else {
            let a_start = self.cpp_record(system)?;
            let mut depth = 0u32;
            while self.t.kind != Kind::End {
                if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                    depth += 1;
                } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                    if depth == 0 && self.is(b")") {
                        break;
                    }
                    depth = depth.saturating_sub(1);
                }
                self.advance(system)?;
            }
            let r = self.cpp_range(a_start);
            self.expect(system, b")")?;
            r
        };
        if self.cpp.dependent && self.dependent_arguments(system, e_lisp.get())? {
            let mut line = Line::new();
            line.put(b"(call (instance magic_enum.");
            line.put(which);
            line.put(b" ");
            line.put(e_lisp.get());
            line.put(b")");
            self.cpp_write_line(system, &line)?;
            if !arg_range.is_empty() {
                self.write(system, b" ")?;
                let floor = self.cpp_bounded(system, arg_range, self.cpp.instance)?;
                let read = self.assignment_expression(system);
                let end = self.cpp_bounded_end(system, floor, read.is_ok(), b"magic_enum argument");
                read?;
                end?;
            }
            return self.write(system, b")");
        }
        let mut canon = Line::new();
        self.canonical_types(e_lisp.get(), &mut canon, 0);
        let tag_row = self.cpp_enum_tag_from_lisp(canon.get());
        if tag_row == NONE {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"magic_enum requires a known enumeration type"],
            ));
        }
        let mut names = [[0u8; 64]; 64];
        let mut lens = [0usize; 64];
        let mut vals = [0i128; 64];
        let count = self.cpp_enum_distinct_entries(tag_row, &mut names, &mut lens, &mut vals);
        if which == b"enum_count" {
            let mut line = Line::new();
            line.put(b"(the unsigned ");
            line.number(count as u64);
            line.put(b")");
            return self.cpp_write_line(system, &line);
        }
        if which == b"enum_values" {
            self.cpp.count += 1;
            let seq = self.cpp.count;
            let mut arr_name = Line::new();
            arr_name.put(b"__cap_me_vals_");
            arr_name.number(tag_row as u64);
            arr_name.put(b"_");
            arr_name.number(seq);
            let arr_id = self.pp.intern(system, arr_name.get())?;
            if self.cpp.variable(arr_id, 0) == NONE {
                let mut ty = Line::new();
                ty.put(b"(array ");
                ty.put(e_lisp.get());
                ty.put(b" ");
                ty.number(count as u64);
                ty.put(b")");
                let mut def = Line::new();
                def.put(b"(def ");
                def.put(arr_name.get());
                def.put(b" {:private true} ");
                def.put(ty.get());
                def.put(b" [");
                let mut k = 0;
                while k < count {
                    if k > 0 {
                        def.put(b", ");
                    }
                    def.put(b"(cast ");
                    def.put(e_lisp.get());
                    def.put(b" (the int ");
                    if vals[k] < 0 {
                        def.put(b"-");
                        def.number((-vals[k]) as u64);
                    } else {
                        def.number(vals[k] as u64);
                    }
                    def.put(b"))");
                    k += 1;
                }
                def.put(b"])\n");
                if def.overflow || ty.overflow {
                    return Err(self.cpp_long());
                }
                self.hoisted.add(system, def.get())?;
                let ty_span = self.cpp_put(system, ty.get())?;
                self.cpp_variable(&at, arr_id, NONE, Reach::Array, false, 0, ty_span)?;
            }
            self.cpp_write_line(system, &arr_name)?;
            self.operand(m, NONE, Reach::Array);
            return Ok(());
        }
        let made = self.cpp.tokens()?.length();
        if which == b"enum_cast" || which == b"enum_name" {
            let is_cast = which == b"enum_cast";
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_punctuator(system, &at, b"[")?;
            self.cpp_save_punctuator(system, &at, b"]")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_word(system, &at, b"long", b"")?;
            self.cpp_save_word(system, &at, b"long", b"")?;
            self.cpp_save_word(system, &at, b"__cap_me_v", b"")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b"->")?;
            self.cpp_save_word(system, &at, b"std", b"")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            if is_cast {
                self.cpp_save_word(system, &at, b"optional", b"")?;
                self.cpp_save_punctuator(system, &at, b"<")?;
                self.cpp_magic_copy(system, e_range)?;
                self.cpp_save_punctuator(system, &at, b">")?;
            } else {
                self.cpp_save_word(system, &at, b"string_view", b"")?;
            }
            self.cpp_save_punctuator(system, &at, b"{")?;
            self.cpp_save_word(system, &at, b"switch", b"")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_word(system, &at, b"__cap_me_v", b"")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b"{")?;
            let mut k = 0;
            while k < count {
                self.cpp_save_word(system, &at, b"case", b"")?;
                self.cpp_magic_save_i128(system, &at, vals[k])?;
                self.cpp_save_punctuator(system, &at, b":")?;
                if is_cast {
                    self.cpp_save_punctuator(system, &at, b"{")?;
                    self.cpp_save_word(system, &at, b"std", b"")?;
                    self.cpp_save_punctuator(system, &at, b":")?;
                    self.cpp_save_punctuator(system, &at, b":")?;
                    self.cpp_save_word(system, &at, b"optional", b"")?;
                    self.cpp_save_punctuator(system, &at, b"<")?;
                    self.cpp_magic_copy(system, e_range)?;
                    self.cpp_save_punctuator(system, &at, b">")?;
                    self.cpp_save_word(system, &at, b"__cap_r", b"")?;
                    self.cpp_save_punctuator(system, &at, b";")?;
                    self.cpp_save_word(system, &at, b"__cap_r", b"")?;
                    self.cpp_save_punctuator(system, &at, b".")?;
                    self.cpp_save_word(system, &at, b"__val_", b"")?;
                    self.cpp_save_punctuator(system, &at, b"=")?;
                    self.cpp_save_word(system, &at, b"static_cast", b"")?;
                    self.cpp_save_punctuator(system, &at, b"<")?;
                    self.cpp_magic_copy(system, e_range)?;
                    self.cpp_save_punctuator(system, &at, b">")?;
                    self.cpp_save_punctuator(system, &at, b"(")?;
                    self.cpp_magic_save_i128(system, &at, vals[k])?;
                    self.cpp_save_punctuator(system, &at, b")")?;
                    self.cpp_save_punctuator(system, &at, b";")?;
                    self.cpp_save_word(system, &at, b"__cap_r", b"")?;
                    self.cpp_save_punctuator(system, &at, b".")?;
                    self.cpp_save_word(system, &at, b"__engaged_", b"")?;
                    self.cpp_save_punctuator(system, &at, b"=")?;
                    self.cpp_save_word(system, &at, b"true", b"")?;
                    self.cpp_save_punctuator(system, &at, b";")?;
                    self.cpp_save_word(system, &at, b"return", b"")?;
                    self.cpp_save_word(system, &at, b"__cap_r", b"")?;
                    self.cpp_save_punctuator(system, &at, b";")?;
                    self.cpp_save_punctuator(system, &at, b"}")?;
                } else {
                    self.cpp_save_word(system, &at, b"return", b"")?;
                    self.cpp_save_word(system, &at, b"std", b"")?;
                    self.cpp_save_punctuator(system, &at, b":")?;
                    self.cpp_save_punctuator(system, &at, b":")?;
                    self.cpp_save_word(system, &at, b"string_view", b"")?;
                    self.cpp_save_punctuator(system, &at, b"(")?;
                    self.cpp_magic_save_string(system, &at, &names[k][..lens[k]])?;
                    self.cpp_save_punctuator(system, &at, b",")?;
                    self.cpp_magic_save_i128(system, &at, lens[k] as i128)?;
                    self.cpp_save_punctuator(system, &at, b")")?;
                    self.cpp_save_punctuator(system, &at, b";")?;
                }
                k += 1;
            }
            self.cpp_save_word(system, &at, b"default", b"")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_word(system, &at, b"return", b"")?;
            self.cpp_save_word(system, &at, b"std", b"")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            if is_cast {
                self.cpp_save_word(system, &at, b"optional", b"")?;
                self.cpp_save_punctuator(system, &at, b"<")?;
                self.cpp_magic_copy(system, e_range)?;
                self.cpp_save_punctuator(system, &at, b">")?;
                self.cpp_save_punctuator(system, &at, b"(")?;
                self.cpp_save_punctuator(system, &at, b")")?;
            } else {
                self.cpp_save_word(system, &at, b"string_view", b"")?;
                self.cpp_save_punctuator(system, &at, b"(")?;
                self.cpp_magic_save_string(system, &at, b"")?;
                self.cpp_save_punctuator(system, &at, b",")?;
                self.cpp_magic_save_i128(system, &at, 0)?;
                self.cpp_save_punctuator(system, &at, b")")?;
            }
            self.cpp_save_punctuator(system, &at, b";")?;
            self.cpp_save_punctuator(system, &at, b"}")?;
            self.cpp_save_punctuator(system, &at, b"}")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_word(system, &at, b"static_cast", b"")?;
            self.cpp_save_punctuator(system, &at, b"<")?;
            self.cpp_save_word(system, &at, b"long", b"")?;
            self.cpp_save_word(system, &at, b"long", b"")?;
            self.cpp_save_punctuator(system, &at, b">")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_magic_copy(system, arg_range)?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b")")?;
        } else {
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_punctuator(system, &at, b"[")?;
            self.cpp_save_punctuator(system, &at, b"&")?;
            self.cpp_save_punctuator(system, &at, b"]")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b"{")?;
            self.cpp_save_word(system, &at, b"auto", b"")?;
            self.cpp_save_word(system, &at, b"__cap_me_fn", b"")?;
            self.cpp_save_punctuator(system, &at, b"=")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_magic_copy(system, arg_range)?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b";")?;
            let mut k = 0;
            while k < count {
                self.cpp_save_word(system, &at, b"__cap_me_fn", b"")?;
                self.cpp_save_punctuator(system, &at, b"(")?;
                self.cpp_save_word(system, &at, b"std", b"")?;
                self.cpp_save_punctuator(system, &at, b":")?;
                self.cpp_save_punctuator(system, &at, b":")?;
                self.cpp_save_word(system, &at, b"integral_constant", b"")?;
                self.cpp_save_punctuator(system, &at, b"<")?;
                self.cpp_magic_copy(system, e_range)?;
                self.cpp_save_punctuator(system, &at, b",")?;
                self.cpp_save_word(system, &at, b"static_cast", b"")?;
                self.cpp_save_punctuator(system, &at, b"<")?;
                self.cpp_magic_copy(system, e_range)?;
                self.cpp_save_punctuator(system, &at, b">")?;
                self.cpp_save_punctuator(system, &at, b"(")?;
                self.cpp_magic_save_i128(system, &at, vals[k])?;
                self.cpp_save_punctuator(system, &at, b")")?;
                self.cpp_save_punctuator(system, &at, b">")?;
                self.cpp_save_punctuator(system, &at, b"{")?;
                self.cpp_save_punctuator(system, &at, b"}")?;
                self.cpp_save_punctuator(system, &at, b")")?;
                self.cpp_save_punctuator(system, &at, b";")?;
                k += 1;
            }
            self.cpp_save_punctuator(system, &at, b"}")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b")")?;
        }
        let end = self.cpp.tokens()?.length();
        let inst = self.cpp.instance;
        self.cpp_replay(system, made, end, inst)?;
        self.primary_expression(system)
    }

    fn cpp_magic_enum_switch(&mut self, system: &mut System, m: u64) -> Result<(), Error> {
        let at = self.t;
        self.advance(system)?;
        let mut res_range = super::state::Range::new();
        let mut e_range = super::state::Range::new();
        let mut e_lisp = Line::new();
        let mut res_is_void = false;
        if self.is(b"<") {
            self.advance(system)?;
            let r_start = self.cpp_record(system)?;
            let t0 = self.mark();
            self.type_name(system)?;
            let t1 = self.mark();
            let mut r_lisp = Line::new();
            self.cpp_copy(system, t0, t1, &mut r_lisp)?;
            self.out.truncate(m);
            res_range = self.cpp_range(r_start);
            res_is_void = r_lisp.get() == b"void" || r_lisp.get() == b"unit";
            if self.is(b",") {
                self.advance(system)?;
                let e_start = self.cpp_record(system)?;
                let et0 = self.mark();
                self.type_name(system)?;
                let et1 = self.mark();
                self.cpp_copy(system, et0, et1, &mut e_lisp)?;
                self.out.truncate(m);
                e_range = self.cpp_range(e_start);
            }
            self.close_angle(system)?;
        }
        self.expect(system, b"(")?;
        let mut args = [super::state::Range::new(); 4];
        let mut arg_count = 0usize;
        if !self.is(b")") {
            loop {
                let a_start = self.cpp_record(system)?;
                let mut depth = 0u32;
                while self.t.kind != Kind::End {
                    if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                        depth += 1;
                    } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                        if depth == 0 && self.is(b")") {
                            break;
                        }
                        depth = depth.saturating_sub(1);
                    } else if depth == 0 && self.is(b",") {
                        break;
                    }
                    self.advance(system)?;
                }
                let r = self.cpp_range(a_start);
                if arg_count < args.len() {
                    args[arg_count] = r;
                    arg_count += 1;
                }
                if self.is(b",") {
                    self.advance(system)?;
                    continue;
                }
                break;
            }
        }
        self.expect(system, b")")?;
        if arg_count < 2 {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"magic_enum::enum_switch requires at least a lambda and a value"],
            ));
        }
        if e_lisp.get().is_empty() {
            let floor = self.cpp_bounded(system, args[1], self.cpp.instance)?;
            let em0 = self.mark();
            let read = self.assignment_expression(system);
            let em1 = self.mark();
            let end = self.cpp_bounded_end(system, floor, read.is_ok(), b"magic_enum argument");
            read?;
            end?;
            let mut expr_text = Line::new();
            self.cpp_copy(system, em0, em1, &mut expr_text)?;
            self.out.truncate(m);
            let mut el = super::lisp::Lisp::new();
            let got = match el.read(expr_text.get()) {
                Some(en) => self.written_type(system, &el, en, &mut e_lisp, 0)?,
                None => false,
            };
            if !got {
                e_lisp.clear();
            }
        }
        let mut stripped = e_lisp.get();
        loop {
            if stripped.starts_with(b"(lease read ") && stripped.ends_with(b")") {
                stripped = &stripped[12..stripped.len() - 1];
            } else if stripped.starts_with(b"(lease write ") && stripped.ends_with(b")") {
                stripped = &stripped[13..stripped.len() - 1];
            } else if stripped.starts_with(b"(const ") && stripped.ends_with(b")") {
                stripped = &stripped[7..stripped.len() - 1];
            } else if stripped.starts_with(b"(volatile ") && stripped.ends_with(b")") {
                stripped = &stripped[10..stripped.len() - 1];
            } else {
                break;
            }
        }
        let mut canon = Line::new();
        self.canonical_types(stripped, &mut canon, 0);
        let tag_row = self.cpp_enum_tag_from_lisp(canon.get());
        if self.cpp.dependent
            && (tag_row == NONE || self.dependent_arguments(system, canon.get())?)
        {
            self.write(system, b"(call magic_enum.enum_switch")?;
            let mut ai = 0;
            while ai < arg_count {
                self.write(system, b" ")?;
                let floor = self.cpp_bounded(system, args[ai], self.cpp.instance)?;
                let read = self.assignment_expression(system);
                let end = self.cpp_bounded_end(system, floor, read.is_ok(), b"magic_enum argument");
                read?;
                end?;
                ai += 1;
            }
            return self.write(system, b")");
        }
        if tag_row == NONE {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"magic_enum requires a known enumeration type"],
            ));
        }
        let mut names = [[0u8; 64]; 64];
        let mut lens = [0usize; 64];
        let mut vals = [0i128; 64];
        let count = self.cpp_enum_distinct_entries(tag_row, &mut names, &mut lens, &mut vals);
        let made = self.cpp.tokens()?.length();
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_save_punctuator(system, &at, b"[")?;
        self.cpp_save_punctuator(system, &at, b"&")?;
        self.cpp_save_punctuator(system, &at, b"]")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_save_word(system, &at, b"long", b"")?;
        self.cpp_save_word(system, &at, b"long", b"")?;
        self.cpp_save_word(system, &at, b"__cap_me_v", b"")?;
        self.cpp_save_punctuator(system, &at, b")")?;
        if !res_range.is_empty() {
            self.cpp_save_punctuator(system, &at, b"->")?;
            self.cpp_magic_copy(system, res_range)?;
        }
        self.cpp_save_punctuator(system, &at, b"{")?;
        self.cpp_save_word(system, &at, b"auto", b"")?;
        self.cpp_save_word(system, &at, b"__cap_me_fn", b"")?;
        self.cpp_save_punctuator(system, &at, b"=")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_magic_copy(system, args[0])?;
        self.cpp_save_punctuator(system, &at, b")")?;
        self.cpp_save_punctuator(system, &at, b";")?;
        self.cpp_save_word(system, &at, b"switch", b"")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_save_word(system, &at, b"__cap_me_v", b"")?;
        self.cpp_save_punctuator(system, &at, b")")?;
        self.cpp_save_punctuator(system, &at, b"{")?;
        let mut k = 0;
        while k < count {
            self.cpp_save_word(system, &at, b"case", b"")?;
            self.cpp_magic_save_i128(system, &at, vals[k])?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_word(system, &at, b"return", b"")?;
            self.cpp_save_word(system, &at, b"__cap_me_fn", b"")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_save_word(system, &at, b"std", b"")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_word(system, &at, b"integral_constant", b"")?;
            self.cpp_save_punctuator(system, &at, b"<")?;
            self.cpp_magic_save_enum_type(system, &at, tag_row, e_range, args[1])?;
            self.cpp_save_punctuator(system, &at, b",")?;
            self.cpp_save_word(system, &at, b"static_cast", b"")?;
            self.cpp_save_punctuator(system, &at, b"<")?;
            self.cpp_magic_save_enum_type(system, &at, tag_row, e_range, args[1])?;
            self.cpp_save_punctuator(system, &at, b">")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_magic_save_i128(system, &at, vals[k])?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b">")?;
            self.cpp_save_punctuator(system, &at, b"{")?;
            self.cpp_save_punctuator(system, &at, b"}")?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b";")?;
            k += 1;
        }
        self.cpp_save_word(system, &at, b"default", b"")?;
        self.cpp_save_punctuator(system, &at, b":")?;
        if arg_count >= 3 {
            self.cpp_save_word(system, &at, b"return", b"")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_magic_copy(system, args[2])?;
            self.cpp_save_punctuator(system, &at, b")")?;
            self.cpp_save_punctuator(system, &at, b";")?;
        } else if !res_range.is_empty() && !res_is_void {
            self.cpp_save_word(system, &at, b"return", b"")?;
            self.cpp_magic_copy(system, res_range)?;
            self.cpp_save_punctuator(system, &at, b"{")?;
            self.cpp_save_punctuator(system, &at, b"}")?;
            self.cpp_save_punctuator(system, &at, b";")?;
        } else {
            self.cpp_save_word(system, &at, b"return", b"")?;
            self.cpp_save_punctuator(system, &at, b";")?;
        }
        self.cpp_save_punctuator(system, &at, b"}")?;
        self.cpp_save_punctuator(system, &at, b"}")?;
        self.cpp_save_punctuator(system, &at, b")")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_save_word(system, &at, b"static_cast", b"")?;
        self.cpp_save_punctuator(system, &at, b"<")?;
        self.cpp_save_word(system, &at, b"long", b"")?;
        self.cpp_save_word(system, &at, b"long", b"")?;
        self.cpp_save_punctuator(system, &at, b">")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_magic_copy(system, args[1])?;
        self.cpp_save_punctuator(system, &at, b")")?;
        self.cpp_save_punctuator(system, &at, b")")?;
        self.cpp_save_punctuator(system, &at, b")")?;
        let end = self.cpp.tokens()?.length();
        let inst = self.cpp.instance;
        self.cpp_replay(system, made, end, inst)?;
        self.primary_expression(system)
    }

    fn cpp_magic_save_enum_type(
        &mut self,
        system: &mut System,
        like: &crate::lex::token::Token,
        tag_row: usize,
        e_range: super::state::Range,
        val_range: super::state::Range,
    ) -> Result<(), Error> {
        if !e_range.is_empty() {
            return self.cpp_magic_copy(system, e_range);
        }
        if self.cpp.tag_classes[tag_row] != NONE {
            self.cpp_save_word(system, like, b"decltype", b"")?;
            self.cpp_save_punctuator(system, like, b"(")?;
            self.cpp_magic_copy(system, val_range)?;
            return self.cpp_save_punctuator(system, like, b")");
        }
        let mut spaces = [0usize; 16];
        let mut sc = 0usize;
        let mut ns = self.cpp.tag_spaces[tag_row];
        while ns != super::state::GLOBAL && sc < spaces.len() {
            let sp = self.cpp.namespace_at(ns);
            if !sp.anonymous && !sp.name().is_empty() {
                spaces[sc] = ns;
                sc += 1;
            }
            ns = sp.parent;
        }
        while sc > 0 {
            sc -= 1;
            let mut nbuf = [0u8; 128];
            let sp = self.cpp.namespace_at(spaces[sc]);
            let nl = sp.name().len().min(nbuf.len());
            nbuf[..nl].copy_from_slice(&sp.name()[..nl]);
            self.cpp_save_word(system, like, &nbuf[..nl], b"")?;
            self.cpp_save_punctuator(system, like, b":")?;
            self.cpp_save_punctuator(system, like, b":")?;
        }
        let (tname, _, tlen) = self.cpp.tags[tag_row];
        self.cpp_save_word(system, like, &tname[..tlen], b"")
    }

    fn cpp_magic_save_i128(
        &mut self,
        system: &mut System,
        like: &crate::lex::token::Token,
        v: i128,
    ) -> Result<(), Error> {
        let abs = if v < 0 {
            self.cpp_save_punctuator(system, like, b"-")?;
            (-v) as u64
        } else {
            v as u64
        };
        let mut digits = [0u8; 32];
        let n = cap_common::text::number::decimal(abs, &mut digits);
        let mut t = *like;
        t.kind = Kind::Number;
        self.cpp_save_spelled(system, &mut t, &digits[..n])
    }

    fn cpp_magic_save_string(
        &mut self,
        system: &mut System,
        like: &crate::lex::token::Token,
        s: &[u8],
    ) -> Result<(), Error> {
        let mut buf = [0u8; 80];
        let n = s.len().min(78);
        buf[0] = b'"';
        buf[1..1 + n].copy_from_slice(&s[..n]);
        buf[1 + n] = b'"';
        let mut t = *like;
        t.kind = Kind::StringLiteral;
        self.cpp_save_spelled(system, &mut t, &buf[..n + 2])
    }

    pub(crate) fn cpp_prefix(
        &mut self,
        system: &mut System,
        m: u64,
        inner: u64,
        op: &[u8],
    ) -> Result<bool, Error> {
        let mut name = Line::new();
        name.put(b"operator");
        name.put(op);
        let o = self.cpp.operand;
        let is_class = o.at == inner
            && o.end == self.mark()
            && o.class != NONE
            && (o.reach == Reach::Value || o.reach == Reach::Reference);
        let mut seeded = Candidates::new();
        if !is_class {
            match self.cpp_enum_operator(system, inner, name.get())? {
                Some(found) => seeded = found,
                None => return Ok(false),
            }
        }
        let class = if is_class { o.class } else { NONE };
        let (k, _) = if is_class {
            self.cpp.member(class, name.get())
        } else {
            (NONE, 0)
        };
        if k != NONE && self.cpp.member_at(k).role == Role::Method {
            let mut k = k;
            if self.cpp.member_at(k).template != NONE {
                let m0 = self.cpp.member_at(k);
                let at = self.t;
                let mut types = Line::new();
                let saved_class = self.cpp.class;
                self.cpp.class = m0.class;
                let def_res = self.cpp_defaults(system, m0.template, 0, &mut types, &at);
                self.cpp.class = saved_class;
                if let Ok(row) = def_res {
                    if self.cpp.instance_count == row + 1 {
                        self.cpp.instance_count = row;
                    }
                    k = self.cpp_member_instance_of(system, k, &types, &at)?;
                }
            }
            let member = self.cpp.member_at(k);
            self.cpp.mark_member_used(k);
            if member.classes[0] != NO_PARAM || member.references != 0 {
                return Err(self.cpp_not_covered(
                    b"a prefix operator of a class that also has the binary one",
                ));
            }
            self.out.remove(system, m, inner)?;
            let end = self.mark();
            self.cpp_materialize_this(system, class, m, end)?;
            let mut head = Line::new();
            head.put(b"(call ");
            head.put(member.mangled());
            head.put(b" ");
            if head.overflow {
                return Err(self.cpp_long());
            }
            self.wrap(system, m, head.get())?;
            self.write(system, b")")?;
            self.cpp.operand.at = u64::MAX;
            self.cpp_reference_result(system, m, member.signature)?;
            return Ok(true);
        }
        let mut found = self.cpp.lookup(name.get(), self.scope.depth);
        let mut i = 0;
        while i < seeded.count {
            found.add(seeded.found[i]);
            i += 1;
        }
        if is_class {
            let classes = [class];
            self.cpp.associated(name.get(), &classes, 1, &mut found);
        }
        if found.count == 0 {
            if is_class && op == b"!" {
                let end = self.mark();
                let _ = self.cpp_contextual_bool_conversion(system, class, inner, end)?;
            }
            return Ok(false);
        }
        self.out.remove(system, m, inner)?;
        let (refs, reads, _) = self.cpp_agreed(name.get(), &found)?;
        if refs & 1 != 0 {
            self.wrap(
                system,
                m,
                if reads & 1 != 0 {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                },
            )?;
            self.write(system, b")")?;
        }
        let mut head = Line::new();
        head.put(b"(call ");
        self.cpp_callee(name.get(), &found, &mut head);
        head.put(b" ");
        if head.overflow {
            return Err(self.cpp_long());
        }
        self.wrap(system, m, head.get())?;
        self.write(system, b")")?;
        self.cpp.operand.at = u64::MAX;
        let result = self.cpp_agreed_result(system, name.get(), &found)?;
        self.cpp_kept_lease_result(system, m, result)?;
        Ok(true)
    }

    fn cpp_std_apply(&mut self, system: &mut System, m: u64) -> Result<(), Error> {
        let at = self.t;
        self.advance(system)?;
        self.expect(system, b"(")?;
        let mut args = [super::state::Range::new(); 4];
        let mut arg_count = 0usize;
        if !self.is(b")") {
            loop {
                let a_start = self.cpp_record(system)?;
                let mut depth = 0u32;
                while self.t.kind != Kind::End {
                    if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                        depth += 1;
                    } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                        if depth == 0 && self.is(b")") {
                            break;
                        }
                        depth = depth.saturating_sub(1);
                    } else if depth == 0 && self.is(b",") {
                        break;
                    }
                    self.advance(system)?;
                }
                let r = self.cpp_range(a_start);
                if arg_count < args.len() {
                    args[arg_count] = r;
                    arg_count += 1;
                }
                if self.is(b",") {
                    self.advance(system)?;
                    continue;
                }
                break;
            }
        }
        self.expect(system, b")")?;
        if arg_count != 2 {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"std::apply requires a callable and a tuple argument"],
            ));
        }
        if self.cpp.generic {
            self.write(system, b"(call std.apply ")?;
            let floor0 = self.cpp_bounded(system, args[0], self.cpp.instance)?;
            let r0 = self.assignment_expression(system);
            let e0 = self.cpp_bounded_end(system, floor0, r0.is_ok(), b"std::apply fn");
            r0?;
            e0?;
            self.write(system, b" ")?;
            let floor1 = self.cpp_bounded(system, args[1], self.cpp.instance)?;
            let r1 = self.assignment_expression(system);
            let e1 = self.cpp_bounded_end(system, floor1, r1.is_ok(), b"std::apply tuple");
            r1?;
            e1?;
            return self.write(system, b")");
        }
        let mut t_lisp = Line::new();
        {
            let floor = self.cpp_bounded(system, args[1], self.cpp.instance)?;
            let em0 = self.mark();
            let read = self.assignment_expression(system);
            let em1 = self.mark();
            let end = self.cpp_bounded_end(system, floor, read.is_ok(), b"std::apply tuple");
            read?;
            end?;
            let mut expr_text = Line::new();
            self.cpp_copy(system, em0, em1, &mut expr_text)?;
            self.out.truncate(m);
            let mut el = super::lisp::Lisp::new();
            if let Some(en) = el.read(expr_text.get()) {
                let _ = self.written_type(system, &el, en, &mut t_lisp, 0)?;
            }
        }
        let mut stripped = t_lisp.get();
        loop {
            if stripped.starts_with(b"(lease read ") && stripped.ends_with(b")") {
                stripped = &stripped[12..stripped.len() - 1];
            } else if stripped.starts_with(b"(lease write ") && stripped.ends_with(b")") {
                stripped = &stripped[13..stripped.len() - 1];
            } else if stripped.starts_with(b"(rref ") && stripped.ends_with(b")") {
                stripped = &stripped[6..stripped.len() - 1];
            } else if stripped.starts_with(b"(const ") && stripped.ends_with(b")") {
                stripped = &stripped[7..stripped.len() - 1];
            } else if stripped.starts_with(b"(volatile ") && stripped.ends_with(b")") {
                stripped = &stripped[10..stripped.len() - 1];
            } else {
                break;
            }
        }
        let mut canon = Line::new();
        self.canonical_types(stripped, &mut canon, 0);
        let mut cls = self.cpp.class(canon.get());
        let mut realised = Line::new();
        if cls == NONE && !self.dependent_arguments(system, canon.get())? {
            let _ = self.realise(system, canon.get(), &mut realised, &at);
            self.cpp_member_types(&mut realised);
            let mut rstrip = realised.get();
            loop {
                if rstrip.starts_with(b"(const ") && rstrip.ends_with(b")") {
                    rstrip = &rstrip[7..rstrip.len() - 1];
                } else if rstrip.starts_with(b"(volatile ") && rstrip.ends_with(b")") {
                    rstrip = &rstrip[10..rstrip.len() - 1];
                } else {
                    break;
                }
            }
            cls = self.cpp.class(rstrip);
        }
        if self.cpp.dependent
            && (cls == NONE || self.dependent_arguments(system, canon.get())?)
        {
            self.write(system, b"(call std.apply ")?;
            let floor0 = self.cpp_bounded(system, args[0], self.cpp.instance)?;
            let r0 = self.assignment_expression(system);
            let e0 = self.cpp_bounded_end(system, floor0, r0.is_ok(), b"std::apply fn");
            r0?;
            e0?;
            self.write(system, b" ")?;
            let floor1 = self.cpp_bounded(system, args[1], self.cpp.instance)?;
            let r1 = self.assignment_expression(system);
            let e1 = self.cpp_bounded_end(system, floor1, r1.is_ok(), b"std::apply tuple");
            r1?;
            e1?;
            return self.write(system, b")");
        }
        if cls == NONE {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"std::apply requires a concrete tuple or pair type"],
            ));
        }
        let c = self.cpp.class_at(cls);
        let mut elem_count = 0usize;
        if c.name() == b"pair" {
            elem_count = 2;
        } else if !c.args().is_empty() {
            let mut al = super::lisp::Lisp::new();
            if let Some(mut node) = al.read(c.args()) {
                while node != super::lisp::NIL {
                    if al.shape(node) == super::lisp::Shape::List
                        && al.first(node) != super::lisp::NIL
                        && al.bytes(al.first(node)) == b"pack"
                    {
                        let mut p = al.next(al.first(node));
                        while p != super::lisp::NIL {
                            elem_count += 1;
                            p = al.next(p);
                        }
                    } else {
                        elem_count += 1;
                    }
                    node = al.next(node);
                }
            }
        }
        let made = self.cpp.tokens()?.length();
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        self.cpp_magic_copy(system, args[0])?;
        self.cpp_save_punctuator(system, &at, b")")?;
        self.cpp_save_punctuator(system, &at, b"(")?;
        let mut k = 0usize;
        while k < elem_count {
            if k > 0 {
                self.cpp_save_punctuator(system, &at, b",")?;
            }
            self.cpp_save_word(system, &at, b"std", b"")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_punctuator(system, &at, b":")?;
            self.cpp_save_word(system, &at, b"get", b"")?;
            self.cpp_save_punctuator(system, &at, b"<")?;
            self.cpp_magic_save_i128(system, &at, k as i128)?;
            self.cpp_save_punctuator(system, &at, b">")?;
            self.cpp_save_punctuator(system, &at, b"(")?;
            self.cpp_magic_copy(system, args[1])?;
            self.cpp_save_punctuator(system, &at, b")")?;
            k += 1;
        }
        self.cpp_save_punctuator(system, &at, b")")?;
        self.cpp_save_punctuator(system, &at, b")")?;
        let end = self.cpp.tokens()?.length();
        let inst = self.cpp.instance;
        self.cpp_replay(system, made, end, inst)?;
        self.primary_expression(system)
    }
}

fn c_binary_head(op: &[u8]) -> Option<&'static [u8]> {
    match op {
        b"+" => Some(b"(add "),
        b"-" => Some(b"(sub "),
        b"*" => Some(b"(mul "),
        b"/" => Some(b"(div "),
        b"%" => Some(b"(rem "),
        b"<<" => Some(b"(shl "),
        b">>" => Some(b"(shr "),
        b"&" => Some(b"(and "),
        b"|" => Some(b"(or "),
        b"^" => Some(b"(xor "),
        b"==" => Some(b"(eq "),
        b"!=" => Some(b"(ne "),
        b"<" => Some(b"(lt "),
        b"<=" => Some(b"(le "),
        b">" => Some(b"(gt "),
        b">=" => Some(b"(ge "),
        b"&&" => Some(b"(and-then "),
        b"||" => Some(b"(or-else "),
        b"=" => Some(b"(set! "),
        b"+=" => Some(b"(set-op! add "),
        b"-=" => Some(b"(set-op! sub "),
        b"*=" => Some(b"(set-op! mul "),
        b"/=" => Some(b"(set-op! div "),
        b"%=" => Some(b"(set-op! rem "),
        b"<<=" => Some(b"(set-op! shl "),
        b">>=" => Some(b"(set-op! shr "),
        b"&=" => Some(b"(set-op! and "),
        b"|=" => Some(b"(set-op! or "),
        b"^=" => Some(b"(set-op! xor "),
        _ => None,
    }
}
