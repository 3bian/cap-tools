// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::Token;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::declarations::find;
use super::state::{Instance, NONE, PARAMETERS, Range, Template};
use super::support::Line;

impl Parser {
    fn cpp_declaring_here(&self) -> bool {
        let mut i = 0;
        while i < self.cpp.declaring_count {
            if self.cpp.declaring[i] == self.t.name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn cpp_declaring_name(&self, name: u32) -> bool {
        if self.cpp.pattern_parameters[..self.cpp.pattern_count].contains(&name) {
            return true;
        }
        let mut i = 0;
        while i < self.cpp.declaring_count {
            if self.cpp.declaring[i] == name {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn cpp_dependent_primary(&mut self, system: &mut System) -> Result<bool, Error> {
        if !self.cpp.dependent && !self.cpp.generic {
            return Ok(false);
        }
        let b = self.cpp.bound(self.text());
        let mut dep_name = Line::new();
        if b != NONE {
            dep_name.put(self.cpp.binding_at(b).lisp());
        } else if self.cpp.generic && self.cpp_declaring_here() {
            let (w, n) = self.cpp_word();
            dep_name.put(&w[..n]);
        } else if self.cpp.class != NONE {
            let td = self.cpp.member_typedef_visible(self.cpp.class, self.text());
            if td != NONE {
                let mut ty = [0u8; super::state::TYPE];
                let n = self.cpp.typedef_type(td, &mut ty);
                if self.cpp.bound(&ty[..n]) != NONE || self.dependent_arguments(system, &ty[..n])? {
                    dep_name.put(&ty[..n]);
                }
            }
        }
        if dep_name.length == 0 {
            return Ok(false);
        }
        let at = self.t;
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let colon = self.is(b":");
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if !colon {
            return Ok(false);
        }
        self.advance(system)?;
        let mut line = Line::new();
        self.dependent_member(system, dep_name.get(), &at, b"(dependent ", &mut line)?;
        self.cpp_write_line(system, &line)?;
        Ok(true)
    }

    pub(crate) fn cpp_dependent_type(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        if !self.cpp.dependent {
            return Ok(false);
        }
        let typename = self.cpp_is(b"typename");
        if typename {
            self.advance(system)?;
        }
        let b = self.cpp.bound(self.text());
        if b == NONE {
            if typename && self.cpp_typedef_member_type(system, s)? {
                return Ok(true);
            }
            if typename {
                return Err(self.cpp_not_covered(
                    b"`typename` before a name that is not a template parameter's member",
                ));
            }
            return Ok(false);
        }
        let binding = self.cpp.binding_at(b);
        let at = self.t;
        self.advance(system)?;
        if !self.is(b":") {
            if typename {
                return Err(self.expected(b"`::` after `typename T`"));
            }
            self.write(system, binding.lisp())?;
            s.written = true;
            return Ok(true);
        }
        let mut line = Line::new();
        self.dependent_member(system, binding.lisp(), &at, b"(member-type ", &mut line)?;
        self.cpp_write_line(system, &line)?;
        s.written = true;
        Ok(true)
    }

    pub(crate) fn cpp_member_type(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        if self.cpp.dependent {
            return Ok(false);
        }
        let typename = self.cpp_is(b"typename");
        if !typename && self.cpp_named_class() == NONE {
            return Ok(false);
        }
        let start = self.cpp_record(system)?;
        if typename {
            self.advance(system)?;
            if self.cpp.generic && self.cpp_declaring_here() {
                self.cpp_stop();
                let at = self.t;
                let (w, k) = self.cpp_word();
                self.advance(system)?;
                let mut line = Line::new();
                self.dependent_member(system, &w[..k], &at, b"(member-type ", &mut line)?;
                self.cpp_write_line(system, &line)?;
                s.written = true;
                return Ok(true);
            }
        }
        let mut c = self.cpp_named_class();
        let mut i = NONE;
        let mut tag = NONE;
        let mut nested = NONE;
        let mut member_tpl = NONE;
        let mut saw_colons = false;
        if c != NONE {
            self.advance(system)?;
            while self.is(b":") {
                self.advance(system)?;
                if !self.is(b":") {
                    break;
                }
                self.advance(system)?;
                saw_colons = true;
                let at_c = self.t;
                self.cpp_complete_pending_class(system, c, &at_c)?;
                let saw_tpl = self.cpp_is(b"template");
                if saw_tpl {
                    self.advance(system)?;
                }
                if !(self.is_name() || self.t.kind == Kind::TypedefName) {
                    i = NONE;
                    tag = NONE;
                    nested = NONE;
                    member_tpl = NONE;
                    break;
                }
                if saw_tpl {
                    member_tpl = self.cpp.member_alias_template(c, self.text());
                    if member_tpl == NONE {
                        member_tpl = self.cpp.member_class_template(c, self.text());
                    }
                    if member_tpl != NONE {
                        break;
                    }
                }
                if self.text() == self.cpp.class_at(c).name() {
                    self.advance(system)?;
                    nested = c;
                    continue;
                }
                let next_nested = self.cpp.nested_class_visible(c, self.text());
                if next_nested != NONE {
                    self.advance(system)?;
                    c = next_nested;
                    nested = next_nested;
                    i = NONE;
                    tag = NONE;
                    continue;
                }
                i = self.cpp.member_typedef_of(c, self.text());
                if i == NONE {
                    tag = self.cpp_class_tag(c);
                }
                nested = NONE;
                break;
            }
        }
        if !saw_colons {
            i = NONE;
            tag = NONE;
            nested = NONE;
            member_tpl = NONE;
        }
        if member_tpl != NONE {
            self.cpp_stop();
            return self.cpp_template_type_member(system, s, member_tpl);
        }
        if i == NONE && tag == NONE && nested == NONE {
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            return Ok(false);
        }
        self.cpp_stop();
        if nested != NONE {
            let k = self.cpp.class_at(nested);
            self.write(system, k.lisp())?;
            s.written = true;
            return Ok(true);
        }
        if tag != NONE {
            let mut line = Line::new();
            self.cpp_tag_lisp(tag, &mut line);
            self.cpp_write_line(system, &line)?;
            s.written = true;
            self.advance(system)?;
            return Ok(true);
        }
        let mut t = [0u8; super::state::TYPE];
        let n = self.cpp.typedef_type(i, &mut t);
        self.write(system, &t[..n])?;
        s.written = true;
        self.advance(system)?;
        Ok(true)
    }

    fn cpp_named_class(&self) -> usize {
        if !self.is_name() {
            return NONE;
        }
        let b = self.cpp.bound(self.text());
        if b != NONE {
            return self.cpp.bound_class(b);
        }
        self.cpp_class_or_typedef(self.text())
    }

    pub(crate) fn cpp_names_parameter(
        &mut self,
        system: &mut System,
        text: &[u8],
    ) -> Result<bool, Error> {
        let mut at = 0;
        while at < text.len() {
            let mut end = at;
            while end < text.len() && (text[end].is_ascii_alphanumeric() || text[end] == b'_') {
                end += 1;
            }
            if end == at {
                at += 1;
            } else if self.dependent_parameter(system, &text[at..end])? != NONE {
                return Ok(true);
            } else {
                at = end;
            }
        }
        Ok(false)
    }

    pub(crate) fn cpp_template_member_type(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        if self.cpp_is(b"__make_integer_seq") {
            self.cpp_stop();
            return self.cpp_make_integer_seq(system, s);
        }
        if self.cpp_is(b"__type_pack_element") {
            self.cpp_stop();
            return self.cpp_type_pack_element(system, s);
        }
        let mut ns = self.cpp.namespace;
        let mut qualified = false;
        if self.is(b":") {
            self.advance(system)?;
            if self.is(b":") {
                self.advance(system)?;
                ns = super::state::GLOBAL;
                qualified = true;
            }
        }
        if qualified {
            ns = self.nested_name_specifier(system, ns)?;
        } else if self.is_name() || self.t.kind == Kind::TypedefName {
            let lead = self.cpp_namespace_here();
            if lead != NONE {
                self.advance(system)?;
                if self.is(b":") {
                    self.advance(system)?;
                    if self.is(b":") {
                        self.advance(system)?;
                        ns = self.nested_name_specifier(system, lead)?;
                        qualified = true;
                    }
                }
            }
        }
        let t = if self.is_name() || self.t.kind == Kind::TypedefName {
            if qualified {
                self.cpp.class_template_in(ns, self.text())
            } else {
                self.cpp.class_template(self.text())
            }
        } else {
            NONE
        };
        if t == NONE || self.cpp.template_at(t).alias {
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            return Ok(false);
        }
        self.cpp_stop();
        let at = self.t;
        let a0 = self.mark();
        let kept = self.cpp.member_of_type;
        self.cpp.member_of_type = true;
        let read = self.cpp_template_type(system, s, t);
        self.cpp.member_of_type = kept;
        read?;
        let a1 = self.mark();
        let mut base = Line::new();
        self.cpp_copy(system, a0, a1, &mut base)?;
        self.out.truncate(a0);
        if !self.is(b":") {
            return Err(self.expected(b"`::` after `typename X<..>`"));
        }
        let mut line = Line::new();
        self.dependent_member(system, base.get(), &at, b"(member-type ", &mut line)?;
        if line.overflow || base.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_member_types(&mut line);
        if !self.cpp.dependent && !self.cpp.generic && find(line.get(), b"(member-type ").is_some()
        {
            return Err(Error::at(
                b"X006",
                &at,
                &[
                    b"no member type `",
                    line.get(),
                    b"` in the class template's instance",
                ],
            ));
        }
        self.cpp_write_line(system, &line)?;
        s.written = true;
        Ok(true)
    }

    pub(crate) fn cpp_template_type_member(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
        t: usize,
    ) -> Result<bool, Error> {
        let at = self.t;
        let a0 = self.mark();
        let took = self.cpp_template_type(system, s, t)?;
        if !took || !self.is(b":") {
            return Ok(took);
        }
        let a1 = self.mark();
        let mut base = Line::new();
        self.cpp_copy(system, a0, a1, &mut base)?;
        self.out.truncate(a0);
        let mut line = Line::new();
        self.dependent_member(system, base.get(), &at, b"(member-type ", &mut line)?;
        if line.overflow || base.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_member_types(&mut line);
        if !self.cpp.dependent && !self.cpp.generic && find(line.get(), b"(member-type ").is_some()
        {
            return Err(Error::at(
                b"X006",
                &at,
                &[
                    b"no member type `",
                    line.get(),
                    b"` in the class template's instance",
                ],
            ));
        }
        self.cpp_write_line(system, &line)?;
        s.written = true;
        Ok(true)
    }

    fn cpp_typedef_member_type(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        let mut i = NONE;
        if self.cpp.class != NONE {
            i = self.cpp.member_typedef_visible(self.cpp.class, self.text());
        }
        if i == NONE
            && let super::state::Found::Typedef(k) =
                self.cpp.type_named(self.text(), self.scope.depth)
        {
            i = k;
        }
        if i == NONE {
            return Ok(false);
        }
        let mut t = [0u8; super::state::TYPE];
        let n = self.cpp.typedef_type(i, &mut t);
        let mut base = Line::new();
        base.put(&t[..n]);
        let at = self.t;
        self.advance(system)?;
        if !self.is(b":") {
            return Err(self.expected(b"`::` after `typename X`"));
        }
        let mut line = Line::new();
        self.dependent_member(system, base.get(), &at, b"(member-type ", &mut line)?;
        if line.overflow || base.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_member_types(&mut line);
        self.cpp_write_line(system, &line)?;
        s.written = true;
        Ok(true)
    }

    pub(crate) fn dependent_arguments(
        &mut self,
        system: &mut System,
        types: &[u8],
    ) -> Result<bool, Error> {
        self.dependent_arguments_depth(system, types, 0)
    }

    fn dependent_arguments_depth(
        &mut self,
        system: &mut System,
        types: &[u8],
        depth: usize,
    ) -> Result<bool, Error> {
        if (!self.cpp.dependent && !self.cpp.generic) || depth > 4 {
            return Ok(false);
        }
        let mut i = 0;
        while i < types.len() {
            while i < types.len() && !word_byte(types[i]) {
                i += 1;
            }
            let start = i;
            while i < types.len() && word_byte(types[i]) {
                i += 1;
            }
            if i > start {
                let w = &types[start..i];
                if w == b"member-type"
                    || w == b"instance"
                    || w == b"member-value"
                    || w == b"typeof"
                    || is_generic_class(w)
                    || self.dependent_parameter(system, w)? != NONE
                {
                    return Ok(true);
                }
                let td = if self.cpp.class != NONE {
                    let m = self.cpp.member_typedef_visible(self.cpp.class, w);
                    if m != NONE {
                        m
                    } else if let super::state::Found::Typedef(t) =
                        self.cpp.type_named(w, self.scope.depth)
                    {
                        t
                    } else {
                        NONE
                    }
                } else if let super::state::Found::Typedef(t) =
                    self.cpp.type_named(w, self.scope.depth)
                {
                    t
                } else {
                    NONE
                };
                if td != NONE {
                    let mut buf = [0u8; super::state::TYPE];
                    let n = self.cpp.typedef_type(td, &mut buf);
                    if self.dependent_arguments_depth(system, &buf[..n], depth + 1)? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    pub(crate) fn dependent_member(
        &mut self,
        system: &mut System,
        parameter: &[u8],
        at: &Token,
        head: &[u8],
        line: &mut Line,
    ) -> Result<(), Error> {
        let mut inner = Line::new();
        inner.put(parameter);
        while self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            if self.cpp_is(b"template") {
                if !self.cpp.dependent && !self.cpp.generic {
                    self.cpp_member_types(&mut inner);
                    let owner = self.cpp.class(inner.get());
                    if owner != NONE {
                        self.advance(system)?;
                        if self.is_name() || self.t.kind == Kind::TypedefName {
                            let mut mt = self.cpp.member_alias_template(owner, self.text());
                            if mt == NONE {
                                mt = self.cpp.member_class_template(owner, self.text());
                            }
                            if mt != NONE {
                                let a0 = self.mark();
                                let mut ds = Specifiers::new(a0);
                                let kept = self.cpp.member_of_type;
                                self.cpp.member_of_type = true;
                                let r = self.cpp_template_type(system, &mut ds, mt);
                                self.cpp.member_of_type = kept;
                                r?;
                                let a1 = self.mark();
                                let mut outer = Line::new();
                                self.cpp_copy(system, a0, a1, &mut outer)?;
                                self.out.truncate(a0);
                                inner = outer;
                                continue;
                            }
                        }
                    }
                }
                return Err(Error::at(
                    b"X005",
                    at,
                    &[b"`T::template f<..>` is not in the covered C++ subset yet"],
                ));
            }
            if !self.is_name() {
                return Err(self.expected(b"a name after `T::`"));
            }
            let (w, k) = self.cpp_word();
            let mut outer = Line::new();
            outer.put(head);
            outer.put(inner.get());
            outer.put(b" ");
            outer.put(&w[..k]);
            outer.put(b")");
            inner = outer;
            self.advance(system)?;
        }
        if inner.overflow {
            return Err(self.cpp_long());
        }
        line.put(inner.get());
        Ok(())
    }

    pub(crate) fn dependent_parameter(
        &mut self,
        system: &mut System,
        text: &[u8],
    ) -> Result<usize, Error> {
        if !self.cpp.dependent {
            return Ok(NONE);
        }
        let mut i = 0;
        while i < self.cpp.declaring_count {
            let mut spelled = [0u8; 64];
            let k = self
                .pp
                .spelling(system, self.cpp.declaring[i], &mut spelled)?;
            if &spelled[..if k < 64 { k } else { 64 }] == text {
                return Ok(i);
            }
            i += 1;
        }
        Ok(NONE)
    }

    fn generic_class(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
        row: usize,
    ) -> Result<(), Error> {
        let c = self.generic_class_row(system, tp, t, row)?;
        self.cpp.making = c;
        self.instance_body(system, tp, row)
    }

    fn generic_class_row(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
        row: usize,
    ) -> Result<usize, Error> {
        let mut name = Line::new();
        self.cpp_put_item(tp.namespace, tp.name(), &mut name);
        name.put(b"<");
        let mut i = 0;
        while i < tp.count {
            parameter_code(i, &mut name);
            i += 1;
        }
        name.put(b">");
        let mut types = Line::new();
        i = 0;
        let inst = self.cpp.instance_at(row);
        while i < tp.count {
            if i > 0 {
                types.put(b" ");
            }
            let b = inst.bindings[i];
            if b == NONE {
                let mut spelled = [0u8; 64];
                let k = self.pp.spelling(system, tp.parameters[i], &mut spelled)?;
                types.put(&spelled[..if k < 64 { k } else { 64 }]);
            } else {
                let bind = self.cpp.binding_at(b);
                types.put(bind.lisp());
            }
            i += 1;
        }
        if name.overflow || types.overflow {
            return Err(self.cpp_long());
        }
        let primary = if tp.primary != NONE { tp.primary } else { t };
        if primary == NONE || t == NONE {
            return Err(self.cpp_not_covered(b"a class template's generic form without its row"));
        }
        let at = tp.token;
        self.instance_class(primary, name.get(), types.get(), row, &at)
    }

    pub(crate) fn generic_form(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
    ) -> Result<(), Error> {
        let row = self.generic_row(system, tp, t)?;
        let classes = self.cpp.class_count;
        let members = self.cpp.member_count;
        let typedefs = self.cpp.typedef_count;
        let templates = self.cpp.template_count;
        let variables = self.cpp.variable_count;
        let usings = self.cpp.using_count;
        let class_enums = self.cpp.class_enumerator_count;
        let left_outs = self.cpp.left_out_count;
        let poisoneds = self.cpp.poisoned_count;
        let scope_mark = self.scope.mark();
        let kept = self.cpp_suspend();
        let class = self.cpp.class;
        let method = self.cpp.method;
        let instance = self.cpp.instance;
        let namespace = self.cpp.namespace;
        let dependent = self.cpp.dependent;
        let declaring = self.cpp.declaring;
        let declaring_count = self.cpp.declaring_count;
        self.cpp.dependent = true;
        self.cpp.declaring = tp.parameters;
        self.cpp.declaring_count = tp.count;
        self.cpp.namespace = tp.namespace;
        self.cpp.class = NONE;
        self.cpp.method = NONE;
        let depth = self.scope.depth;
        let function_depth = self.cpp.function_depth;
        let result_type = self.cpp.result;
        self.hold += 1;
        let result = self.generic_parts(system, tp, t, row);
        self.hold -= 1;
        while result.is_err() && self.scope.depth > depth {
            self.scope.leave(system)?;
        }
        self.cpp.function_depth = function_depth;
        self.cpp.result = result_type;
        self.cpp.dependent = dependent;
        self.cpp.declaring = declaring;
        self.cpp.declaring_count = declaring_count;
        self.cpp.namespace = namespace;
        self.cpp.class = class;
        self.cpp.method = method;
        self.cpp.instance = instance;
        self.cpp.making = NONE;
        self.cpp_resume(kept);
        if result.is_err() || self.cpp.instance_count == row + 1 {
            self.cpp.instance_count = row;
            self.cpp.class_count = classes;
            self.cpp.member_count = members;
            self.cpp.typedef_count = typedefs;
            self.cpp.template_count = templates;
            self.cpp.class_enumerator_count = class_enums;
            self.cpp.left_out_count = left_outs;
            self.cpp.poisoned_count = poisoneds;
        }
        if result.is_err() {
            self.scope.rewind(system, scope_mark)?;
        }
        self.cpp.variable_count = variables;
        self.cpp.using_count = usings;
        result
    }

    fn generic_function(
        &mut self,
        system: &mut System,
        tp: &Template,
        row: usize,
    ) -> Result<(), Error> {
        let mut name = Line::new();
        self.cpp_put_item(tp.namespace, tp.name(), &mut name);
        if name.overflow {
            return Err(self.cpp_long());
        }
        let mut it = self.cpp.instance_at(row);
        super::state::keep(&mut it.mangled, &mut it.mangled_length, name.get());
        self.cpp.set_instance(row, &it);
        self.cpp.instance = row;
        let tokens = if tp.pack != NONE {
            self.cpp_pack_generic(system, tp)?
        } else {
            tp.tokens
        };
        self.cpp_replay(system, tokens.start, tokens.end, row)?;
        self.external_declaration(system)
    }

    fn generic_member(
        &mut self,
        system: &mut System,
        tp: &Template,
        row: usize,
    ) -> Result<(), Error> {
        let mut m = self.cpp.member_at(tp.member);
        let owner_cl = self.cpp.class_at(tp.owner);
        let mut name = Line::new();
        name.put(owner_cl.lisp());
        name.put(b".");
        name.put(tp.name());
        if name.overflow {
            return Err(self.cpp_long());
        }
        let mut it = self.cpp.instance_at(row);
        super::state::keep(&mut it.mangled, &mut it.mangled_length, name.get());
        self.cpp.set_instance(row, &it);
        self.cpp.instance = row;
        m.template = NONE;
        m.instance = row;
        super::state::keep(&mut m.mangled, &mut m.mangled_length, name.get());
        let k = match self.cpp.push_member(&m) {
            Some(idx) => idx,
            None => {
                return Err(Error::at(
                    b"R010",
                    &tp.token,
                    &[b"too many class members (MEMBERS)"],
                ));
            }
        };
        self.method_definition(system, k)
    }

    fn generic_outside(
        &mut self,
        system: &mut System,
        tp: &Template,
        row: usize,
    ) -> Result<(), Error> {
        let ct = tp.member_of;
        let class = self.cpp.template_at(ct);
        let mut it = Instance::new(ct, tp.token);
        it.done = true;
        it.bindings = self.cpp.instance_at(row).bindings;
        let crow = match self.cpp.push_instance(&it) {
            Some(r) => r,
            None => {
                return Err(Error::at(
                    b"R010",
                    &tp.token,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        let out = self.mark();
        let hoisted = self.hoisted.length();
        let mut read = self.generic_class_row(system, &class, ct, crow);
        if let Ok(c) = read {
            self.cpp.making = c;
            read = match self.instance_body(system, &class, crow) {
                Ok(()) => Ok(c),
                Err(e) => Err(e),
            };
        }
        self.cpp.making = NONE;
        self.out.truncate(out);
        self.hoisted.truncate(hoisted);
        if self.cpp.instance_count == crow + 1 {
            self.cpp.instance_count = crow;
        }
        let c = read?;
        self.cpp.instance = row;
        let owner = self.cpp.generic_owner;
        self.cpp.generic_owner = c;
        let r = match self.cpp_replay(system, tp.tokens.start, tp.tokens.end, row) {
            Ok(_) => self.external_declaration(system),
            Err(e) => Err(e),
        };
        self.cpp.generic_owner = owner;
        r
    }

    pub(crate) fn generic_parameters(
        &mut self,
        system: &mut System,
        tp: &Template,
        row: usize,
    ) -> Result<(), Error> {
        self.write(system, b"[")?;
        let mut i = 0;
        while i < tp.count {
            if i > 0 {
                self.write(system, b" ")?;
            }
            let mut line = Line::new();
            let value = tp.values & (1 << i) != 0;
            line.put(if value {
                b"(value " as &[u8]
            } else {
                b"(typename "
            });
            let mut spelled = [0u8; super::state::NAME];
            let k = self.pp.spelling(system, tp.parameters[i], &mut spelled)?;
            line.put(
                &spelled[..if k < super::state::NAME {
                    k
                } else {
                    super::state::NAME
                }],
            );
            if value {
                line.put(b" ");
                let mut ty = Line::new();
                self.cpp_get(system, tp.value_types[i], &mut ty)?;
                let mut canonical = Line::new();
                self.canonical_types(ty.get(), &mut canonical, 0);
                line.put(canonical.get());
                if !tp.defaults[i].is_empty() {
                    line.put(b" {:default ");
                    self.cpp_write_line(system, &line)?;
                    line = Line::new();
                    let kept = self.cpp_suspend();
                    let read = self.generic_value(system, row, tp.defaults[i]);
                    self.cpp_resume(kept);
                    read?;
                    line.put(b"}");
                }
            } else if !tp.defaults[i].is_empty() {
                let mut ty = Line::new();
                self.generic_type(system, row, tp.defaults[i], &mut ty)?;
                line.put(b" {:default ");
                line.put(ty.get());
                line.put(b"}");
            }
            if i == tp.pack {
                line.put(b" {:pack true}");
            }
            if tp.constraints[i] != NONE {
                let c = self.cpp.template_at(tp.constraints[i]);
                line.put(b" {:concept ");
                self.cpp_put_item(c.namespace, c.name(), &mut line);
                line.put(b"}");
            }
            line.put(b")");
            self.cpp_write_line(system, &line)?;
            i += 1;
        }
        self.write(system, b"]")
    }

    fn generic_parts(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
        row: usize,
    ) -> Result<(), Error> {
        if tp.primary != NONE || tp.specialises != NONE {
            self.write(system, b", :specializes ")?;
            let primary = if tp.primary != NONE {
                tp.primary
            } else {
                tp.specialises
            };
            self.generic_pattern(system, row, tp.pattern_tokens, primary)?;
        }
        let clauses = [
            (tp.requires, b", :requires " as &[u8]),
            (tp.trailing, b", :trailing-requires "),
        ];
        let mut k = 0;
        while k < clauses.len() {
            if !clauses[k].0.is_empty() {
                self.write(system, clauses[k].1)?;
                let kept = self.cpp_suspend();
                let read = self.generic_value(system, row, clauses[k].0);
                self.cpp_resume(kept);
                read?;
            }
            k += 1;
        }
        self.write(system, b"} ")?;
        self.generic_parameters(system, tp, row)?;
        if tp.specialises != NONE {
            return Ok(());
        }
        if tp.class && !tp.defined {
            return Ok(());
        }
        self.write(system, b" ")?;
        if tp.concept || tp.variable {
            self.generic_concept(system, tp, row)
        } else if tp.owner != NONE && tp.member != NONE {
            self.generic_member(system, tp, row)
        } else if tp.member_of != NONE {
            self.generic_outside(system, tp, row)
        } else if tp.class {
            self.generic_class(system, tp, t, row)
        } else {
            self.generic_function(system, tp, row)
        }
    }

    pub(crate) fn generic_pattern(
        &mut self,
        system: &mut System,
        row: usize,
        r: Range,
        primary: usize,
    ) -> Result<(), Error> {
        let kept = self.cpp_suspend();
        let result = self.generic_pattern_read(system, row, r, primary);
        self.cpp_resume(kept);
        let types = result?;
        let mut line = Line::new();
        line.put(b"[");
        line.put(types.get());
        line.put(b"]");
        self.cpp_write_line(system, &line)
    }

    fn generic_pattern_read(
        &mut self,
        system: &mut System,
        row: usize,
        r: Range,
        primary: usize,
    ) -> Result<Line, Error> {
        self.cpp_replay(system, r.start, r.end, row)?;
        let mut types = Line::new();
        if !self.is(b"<") {
            return Err(self.expected(b"`<` at a specialisation's pattern"));
        }
        let dependent = self.cpp.dependent;
        self.cpp.dependent = true;
        self.cpp.arguments_of = primary;
        let read = self.template_arguments(system, PARAMETERS, &mut types);
        self.cpp.dependent = dependent;
        read?;
        if types.overflow {
            return Err(self.cpp_long());
        }
        Ok(types)
    }

    fn generic_row(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
    ) -> Result<usize, Error> {
        let mut it = Instance::new(t, tp.token);
        it.done = true;
        let row = match self.cpp.push_instance(&it) {
            Some(r) => r,
            None => {
                return Err(Error::at(
                    b"R010",
                    &tp.token,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        let mut i = 0;
        while i < tp.count {
            if tp.values & (1 << i) != 0 {
                i += 1;
                continue;
            }
            let mut spelled = [0u8; 64];
            let k = self.pp.spelling(system, tp.parameters[i], &mut spelled)?;
            let b = self.bind(system, &spelled[..if k < 64 { k } else { 64 }], &tp.token)?;
            it.bindings[i] = b;
            i += 1;
        }
        self.cpp.set_instance(row, &it);
        Ok(row)
    }

    fn generic_type(
        &mut self,
        system: &mut System,
        row: usize,
        r: Range,
        out: &mut Line,
    ) -> Result<(), Error> {
        let kept = self.cpp_suspend();
        let result = self.default_read(system, row, r, out);
        self.cpp_resume(kept);
        result
    }

    fn generic_value(&mut self, system: &mut System, row: usize, r: Range) -> Result<(), Error> {
        let floor = self.cpp_bounded(system, r, row)?;
        let read = self.conditional_expression(system);
        let end = self.cpp_bounded_end(system, floor, read.is_ok(), b"a default template argument");
        read?;
        end
    }
}

pub fn is_generic_class(lisp: &[u8]) -> bool {
    let mut i = 0;
    let mut depth = 0usize;
    while i < lisp.len() {
        let c = lisp[i];
        if c == b'<' {
            depth += 1;
        } else if c == b'>' && depth > 0 {
            depth -= 1;
        }
        let starts = i > 0 && matches_delimiter(lisp[i - 1]);
        if depth > 0 && c == b'T' && starts {
            let mut j = i + 1;
            while j < lisp.len() && lisp[j].is_ascii_digit() {
                j += 1;
            }
            if j + 1 < lisp.len() && lisp[j] == b'_' && matches_delimiter(lisp[j + 1]) {
                return true;
            }
        }
        i += 1;
    }
    false
}

fn matches_delimiter(c: u8) -> bool {
    c == b'<' || c == b'>' || c == b' ' || c == b'(' || c == b')' || c == b','
}

pub(crate) fn parameter_code(i: usize, line: &mut Line) {
    line.put(b"T");
    if i > 0 {
        let mut d = [0u8; 20];
        let k = cap_common::text::number::decimal((i - 1) as u64, &mut d);
        line.put(&d[..k]);
    }
    line.put(b"_");
}

fn word_byte(b: u8) -> bool {
    !(b == b' '
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b',')
}
