// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::lisp::{Lisp, NIL};
use super::state::{
    CLASSES, Class, Member, NONE, PARAMETERS, Reach, Role, TEMPLATES, Template, keep,
};
use super::support::Line;
use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::token::Token;
use crate::parse::declarations::Name;
use crate::parse::parser::Parser;
use cap_common::system::system::System;

pub const CAPTURES: usize = 32;
pub const LAMBDA: &[u8] = b"__cap_lambda_";
pub const AUTO: &[u8] = b"__cap_auto_";
pub const THIS: &[u8] = b"__this";
pub const SELF: &[u8] = b"__self";

struct Captures {
    rows: [usize; CAPTURES],
    names: [u32; CAPTURES],
    types: [(u64, u64); CAPTURES],
    inits: [(u64, u64); CAPTURES],
    by_reference: [bool; CAPTURES],
    count: usize,
    default: u8,
    this: bool,
    copy_this: bool,
}

impl Captures {
    fn has(&self, row: usize) -> bool {
        let mut i = 0;
        while i < self.count {
            if self.rows[i] == row {
                return true;
            }
            i += 1;
        }
        false
    }
}

impl Parser {
    pub(crate) fn cpp_lambda(&mut self, system: &mut System, m: u64) -> Result<(), Error> {
        self.advance(system)?;
        let mut caps = Captures {
            rows: [NONE; CAPTURES],
            names: [0; CAPTURES],
            types: [(0, 0); CAPTURES],
            inits: [(0, 0); CAPTURES],
            by_reference: [false; CAPTURES],
            count: 0,
            default: 0,
            this: false,
            copy_this: false,
        };
        let mut listed = false;
        while !self.is(b"]") {
            if listed {
                self.expect(system, b",")?;
            }
            listed = true;
            let reference = self.is(b"&");
            if reference || self.is(b"=") {
                let d = if reference { b'&' } else { b'=' };
                self.advance(system)?;
                if !reference || !self.is_name() {
                    caps.default = d;
                    continue;
                }
            }
            if self.is(b"*") {
                self.advance(system)?;
                if !self.cpp_is(b"this") {
                    return Err(self.expected(b"`this` after `*` in a capture"));
                }
                self.need_this(&mut caps, true)?;
                caps.copy_this = true;
                self.advance(system)?;
                continue;
            }
            if self.cpp_is(b"this") {
                self.need_this(&mut caps, true)?;
                self.advance(system)?;
                continue;
            }
            if self.is(b"...") {
                self.advance(system)?;
            }
            if !self.is_name() {
                return Err(self.expected(b"a capture"));
            }
            let name = if self.t.name != crate::lex::token::NO_NAME {
                self.t.name
            } else {
                let (w, k) = self.cpp_word();
                self.pp.intern(system, &w[..k])?
            };
            let at = self.t;
            self.advance(system)?;
            if self.is(b"...") {
                self.advance(system)?;
            }
            if self.is(b"=") {
                self.advance(system)?;
                let start = self.mark();
                self.assignment_expression(system)?;
                let mut ty = Line::new();
                self.cpp_argument_type(system, start, &mut ty)?;
                if ty.overflow {
                    return Err(self.cpp_long());
                }
                let init = self.cpp_keep(system, start)?;
                let types = self.cpp_put(system, ty.get())?;
                self.add_init_capture(&mut caps, name, types, init, reference, &at)?;
                continue;
            }
            if self.is(b"(") || self.is(b"{") {
                let close: &[u8] = if self.is(b"(") { b")" } else { b"}" };
                self.advance(system)?;
                let start = self.mark();
                self.assignment_expression(system)?;
                let mut ty = Line::new();
                self.cpp_argument_type(system, start, &mut ty)?;
                if ty.overflow {
                    return Err(self.cpp_long());
                }
                let init = self.cpp_keep(system, start)?;
                let types = self.cpp_put(system, ty.get())?;
                self.expect(system, close)?;
                self.add_init_capture(&mut caps, name, types, init, reference, &at)?;
                continue;
            }
            let v = self.cpp.variable(name, self.scope.depth);
            if v == NONE || self.cpp.variables[v].depth == 0 {
                return Err(Error::at(b"X006", &at, &[b"a capture that is not a local"]));
            }
            self.add_capture(&mut caps, v, reference)?;
        }
        self.advance(system)?;
        let mut tparam_scope = false;
        let mut tparams = [0u32; PARAMETERS];
        let mut tparam_count = 0usize;
        if self.is(b"<") {
            self.advance(system)?;
            self.scope.enter(&self.t)?;
            tparam_scope = true;
            while !self.is(b">") && !self.is(b">>") && self.t.kind != Kind::End {
                if self.cpp_is(b"typename") || self.cpp_is(b"class") {
                    self.advance(system)?;
                }
                if self.is(b"...") {
                    self.advance(system)?;
                }
                if self.is_name() {
                    let (tw, tn) = self.cpp_word();
                    let tname = if self.t.name != crate::lex::token::NO_NAME {
                        self.t.name
                    } else {
                        self.pp.intern(system, &tw[..tn])?
                    };
                    self.declare(system, &tw[..tn], tname, true)?;
                    if tparam_count < PARAMETERS {
                        tparams[tparam_count] = tname;
                        tparam_count += 1;
                    }
                    self.advance(system)?;
                }
                if self.is(b"=") {
                    self.advance(system)?;
                    let _ = self.default_argument(system)?;
                }
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
            self.close_angle(system)?;
            if self.cpp_is(b"requires") {
                let _ = self.cpp_requires_clause(system)?;
            }
        }
        let s0 = self.mark();
        self.write(system, b"(fn [")?;
        if self.is(b"(") {
            self.advance(system)?;
            if !self.is(b")") {
                let outer = self.cpp.lambda_parameters;
                self.cpp.lambda_parameters = true;
                let r = self.parameter_type_list(system);
                self.cpp.lambda_parameters = outer;
                if r.is_err() {
                    if tparam_scope {
                        let _ = self.scope.leave(system);
                    }
                    r?;
                }
            }
            self.expect(system, b")")?;
        }
        self.write(system, b"] ")?;
        let mut mutable = false;
        loop {
            if self.cpp_is(b"mutable") {
                mutable = true;
            } else if self.cpp_noexcept(system)? {
                continue;
            } else if self.cpp_is(b"requires") {
                let _ = self.cpp_requires_clause(system)?;
                continue;
            } else if !(self.cpp_is(b"constexpr")
                || self.cpp_is(b"consteval")
                || self.is_keyword(Keyword::Static))
            {
                break;
            }
            self.advance(system)?;
        }
        let deduced = !self.is(b"->");
        if deduced {
            self.write(system, b"void")?;
        } else {
            self.advance(system)?;
            let tr = self.type_name(system);
            if tr.is_err() {
                if tparam_scope {
                    let _ = self.scope.leave(system);
                }
                tr?;
            }
        }
        if tparam_scope {
            self.scope.leave(system)?;
        }
        self.write(system, b")")?;
        let mut signature = Line::new();
        let s1 = self.mark();
        self.cpp_copy(system, s0, s1, &mut signature)?;
        self.out.truncate(s0);
        if !self.is(b"{") {
            return Err(self.expected(b"a lambda's body"));
        }
        let start = self.cpp_record(system)?;
        let mut depth = 0u32;
        let mut returns_value = false;
        let mut accessed = false;
        let mut prev_colon = false;
        let mut locals = [0u32; 64];
        let mut local_count = 0usize;
        let mut after_type = false;
        loop {
            if self.is(b"[[") {
                depth += 2;
                after_type = false;
            } else if self.is(b"{") || self.is(b"(") || self.is(b"[") {
                depth += 1;
                after_type = false;
            } else if self.is(b"}") || self.is(b")") || self.is(b"]") {
                depth -= 1;
                after_type = false;
                if depth == 0 {
                    self.advance(system)?;
                    break;
                }
            } else if self.t.kind == Kind::End {
                return Err(self.expected(b"the end of a lambda's body"));
            } else if self.is_keyword(Keyword::Return) {
                self.advance(system)?;
                after_type = false;
                if deduced && !self.is(b";") {
                    returns_value = true;
                }
                continue;
            } else if !accessed && self.cpp_is(b"this") {
                self.need_this(&mut caps, false)?;
                after_type = false;
            } else if self.t.kind == Kind::TypedefName
                || self.is_keyword(Keyword::Int)
                || self.is_keyword(Keyword::Char)
                || self.is_keyword(Keyword::Short)
                || self.is_keyword(Keyword::Long)
                || self.is_keyword(Keyword::Signed)
                || self.is_keyword(Keyword::Unsigned)
                || self.is_keyword(Keyword::Bool)
                || self.is_keyword(Keyword::Float)
                || self.is_keyword(Keyword::Double)
                || self.is_keyword(Keyword::Void)
                || self.is_keyword(Keyword::Const)
                || self.is_keyword(Keyword::Volatile)
                || self.is_keyword(Keyword::Auto)
                || self.is_keyword(Keyword::Struct)
                || self.is_keyword(Keyword::Static)
            {
                after_type = true;
            } else if after_type && (self.is(b"*") || self.is(b"&") || self.is(b"&&")) {
            } else if self.t.kind == Kind::Identifier
                && !accessed
                && self.cpp.type_named(self.text(), self.scope.depth)
                    != super::state::Found::Nothing
                && self.cpp.variable(self.t.name, self.scope.depth) == NONE
            {
                after_type = true;
            } else if after_type && self.t.kind == Kind::Identifier && !accessed {
                if local_count < locals.len() {
                    locals[local_count] = self.t.name;
                    local_count += 1;
                }
                after_type = false;
            } else if self.t.kind == Kind::Identifier
                && !accessed
                && self.cpp.method != NONE
                && self.cpp.variable(self.t.name, self.scope.depth) == NONE
                && !is_parameter(&signature, self.text())
                && {
                    let m = self.member_through(self.text());
                    m != NONE && !self.cpp.member_at(m).static_
                }
            {
                self.need_this(&mut caps, false)?;
                after_type = false;
            } else if caps.default != 0 && self.t.kind == Kind::Identifier && !accessed {
                let mut is_local = false;
                let mut li = 0usize;
                while li < local_count {
                    if locals[li] == self.t.name {
                        is_local = true;
                        break;
                    }
                    li += 1;
                }
                if !is_local {
                    let v = self.cpp.variable(self.t.name, self.scope.depth);
                    if v != NONE
                        && self.cpp.variables[v].depth > 0
                        && self.cpp.variables[v].static_symbol.1 == 0
                        && self.cpp.variables[v].const_val.is_none()
                        && !caps.has(v)
                        && !is_parameter(&signature, self.text())
                    {
                        let reference = caps.default == b'&';
                        self.add_capture(&mut caps, v, reference)?;
                    }
                }
                after_type = false;
            } else {
                after_type = false;
            }
            let is_colon = self.is(b":");
            accessed = self.is(b".") || self.is(b"->") || (prev_colon && is_colon);
            prev_colon = is_colon;
            self.advance(system)?;
        }
        let end = self.cpp_stop();
        if returns_value {
            signature.length -= b"void)".len();
            signature.put(b"__auto_type)");
        }
        let c = self.closure_class(
            system,
            &caps,
            &signature,
            (start, end),
            mutable,
            &tparams[..tparam_count],
        )?;
        if !self.cpp.dependent {
            self.write_closure(system, c, NONE)?;
        }
        let mut line = Line::new();
        line.put(b"(make ");
        line.put(self.cpp.class_at(c).lisp());
        line.put(b" {");
        let mut i = 0;
        while i < caps.count {
            if i > 0 {
                line.put(b", ");
            }
            line.put(b":");
            let mut spelled = [0u8; 64];
            let n = self.pp.spelling(system, caps.names[i], &mut spelled)?;
            let name = &spelled[..if n < 64 { n } else { 64 }];
            line.put(name);
            line.put(b" ");
            let through =
                caps.rows[i] != NONE && self.cpp.variables[caps.rows[i]].reach == Reach::Reference;
            let row = caps.rows[i];
            let owned = row != NONE
                && !caps.by_reference[i]
                && self.cpp.variables[row].class != NONE
                && self.cpp.class_at(self.cpp.variables[row].class).destructor;
            let mut value = Line::new();
            if through {
                value.put(b"(deref ");
            }
            if row == NONE {
                self.cpp_get(system, caps.inits[i], &mut value)?;
            } else {
                value.put(name);
            }
            if through {
                value.put(b")");
            }
            if owned {
                self.cpp_moved_copy(
                    system,
                    value.get(),
                    self.cpp.variables[row].class,
                    &mut line,
                )?;
            } else if caps.by_reference[i] {
                line.put(b"(addr-of ");
                line.put(value.get());
                line.put(b")");
            } else {
                line.put(value.get());
            }
            i += 1;
        }
        if caps.this {
            if caps.count > 0 {
                line.put(b", ");
            }
            line.put(b":");
            if caps.copy_this {
                line.put(SELF);
                line.put(b" (deref this)");
            } else {
                line.put(THIS);
                line.put(b" this");
            }
        }
        line.put(b"})");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())?;
        self.cpp_operand(m, c, Reach::Value);
        Ok(())
    }

    fn add_capture(&self, caps: &mut Captures, v: usize, reference: bool) -> Result<(), Error> {
        if caps.count == CAPTURES {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"a lambda captures too many names (CAPTURES)"],
            ));
        }
        let var = self.cpp.variables[v];
        if !reference
            && var.class != NONE
            && self.cpp.class_at(var.class).destructor
            && !self.cpp.class_at(var.class).copyable
        {
            return Err(self.cpp_not_covered(b"capturing an object that cannot be copied by copy"));
        }
        if var.ty.1 <= var.ty.0 {
            return Err(self.cpp_not_covered(b"capturing a name whose type was not kept"));
        }
        caps.rows[caps.count] = v;
        caps.names[caps.count] = var.name;
        caps.by_reference[caps.count] = reference;
        caps.count += 1;
        Ok(())
    }

    fn add_init_capture(
        &self,
        caps: &mut Captures,
        name: u32,
        types: (u64, u64),
        init: (u64, u64),
        reference: bool,
        at: &crate::lex::token::Token,
    ) -> Result<(), Error> {
        if caps.count == CAPTURES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"a lambda captures too many names (CAPTURES)"],
            ));
        }
        caps.rows[caps.count] = NONE;
        caps.names[caps.count] = name;
        caps.types[caps.count] = types;
        caps.inits[caps.count] = init;
        caps.by_reference[caps.count] = reference;
        caps.count += 1;
        Ok(())
    }

    fn need_this(&self, caps: &mut Captures, listed: bool) -> Result<(), Error> {
        if self.cpp.method == NONE {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"`this` outside a member function"],
            ));
        }
        if !listed && !caps.this && caps.default == 0 {
            return Err(Error::at(
                b"X006",
                &self.t,
                &[b"a lambda uses `this` without capturing it"],
            ));
        }
        caps.this = true;
        Ok(())
    }

    pub(crate) fn cpp_this(&self, text: &mut Line) -> usize {
        if self.cpp.method == NONE {
            return NONE;
        }
        let mut c = self.cpp.class;
        text.put(b"this");
        while c != NONE && self.cpp.class_at(c).lambda {
            let outer = self.cpp.class_at(c).outer;
            let has_this = self.cpp.member(c, THIS).0 != NONE || self.cpp.member(c, SELF).0 != NONE;
            if outer == NONE || !has_this {
                return NONE;
            }
            through_this(text, self.cpp.class_at(c).self_copy);
            c = outer;
        }
        c
    }

    pub(crate) fn cpp_member_through(&self, word: &[u8], text: &mut Line) -> (usize, usize, usize) {
        let mut c = self.cpp.class;
        let mut static_only = false;
        text.put(b"this");
        while c != NONE {
            let (k, steps) = self.cpp.member(c, word);
            if k != NONE && (!static_only || self.cpp.member_at(k).static_) {
                return (k, steps, c);
            }
            if !self.cpp.class_at(c).lambda || self.cpp.class_at(c).outer == NONE {
                break;
            }
            let has_this = self.cpp.member(c, THIS).0 != NONE || self.cpp.member(c, SELF).0 != NONE;
            if has_this && !static_only {
                through_this(text, self.cpp.class_at(c).self_copy);
            } else {
                static_only = true;
            }
            c = self.cpp.class_at(c).outer;
        }
        (NONE, 0, NONE)
    }

    fn member_through(&self, word: &[u8]) -> usize {
        let mut text = Line::new();
        self.cpp_member_through(word, &mut text).0
    }

    fn closure_class(
        &mut self,
        system: &mut System,
        caps: &Captures,
        signature: &Line,
        body: (u64, u64),
        mutable: bool,
        tparams: &[u32],
    ) -> Result<usize, Error> {
        if self.cpp.class_count == CLASSES {
            return Err(Error::at(b"R010", &self.t, &[b"too many classes"]));
        }
        self.cpp.temporaries += 1;
        let mut name = Line::new();
        name.put(LAMBDA);
        name.number(self.cpp.temporaries);
        let c = self.cpp.class_count;
        let mut k = Class::new();
        k.namespace = self.cpp.namespace;
        keep(&mut k.name, &mut k.length, name.get());
        keep(&mut k.lisp, &mut k.lisp_length, name.get());
        k.lambda = true;
        let mut ui = 0;
        while ui < self.cpp.using_count && (k.using_target_count as usize) < 4 {
            let u = self.cpp.using_at(ui);
            if u.kind == super::state::Use::Directive && u.depth > 0 {
                let mut dup = false;
                let mut di = 0;
                while di < k.using_target_count as usize {
                    if k.using_targets[di] as usize == u.target {
                        dup = true;
                        break;
                    }
                    di += 1;
                }
                if !dup {
                    k.using_targets[k.using_target_count as usize] = u.target as u16;
                    k.using_target_count += 1;
                }
            }
            ui += 1;
        }
        if self.cpp.class != NONE {
            k.outer = self.cpp.class;
        }
        if caps.this {
            k.self_copy = caps.copy_this;
        }
        if self.cpp.push_class(&k).is_none() {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many classes (CLASSES)"],
            ));
        }
        let at = self.t;
        let mut i = 0;
        while i < caps.count {
            let ty_range = if caps.rows[i] == NONE {
                caps.types[i]
            } else {
                self.cpp.variables[caps.rows[i]].ty
            };
            let mut ty = Line::new();
            self.cpp_get(system, ty_range, &mut ty)?;
            let mut l = Lisp::new();
            let node = match l.read(ty.get()) {
                Some(n) => n,
                None => return Err(self.cpp_long()),
            };
            let referred = if l.is(node, b"lease") {
                l.nth(node, 2)
            } else {
                node
            };
            if referred == NIL {
                return Err(self.cpp_long());
            }
            let mut field = Line::new();
            let mut member = Member::new();
            member.role = Role::Field;
            member.capture = if caps.by_reference[i] { b'&' } else { b'=' };
            let (class, reach) = self.cpp_reach(&l, referred);
            if caps.by_reference[i] {
                field.put(b"(ptr ");
                field.put(l.bytes(referred));
                field.put(b")");
                member.field_class = class;
                member.field_reach = if reach == Reach::Pointer {
                    Reach::Pointer
                } else {
                    Reach::Reference
                };
            } else {
                field.put(l.bytes(referred));
                member.field_class = class;
                member.field_reach = reach;
            }
            member.signature = self.cpp_put(system, field.get())?;
            let mut spelled = [0u8; 64];
            let n = self.pp.spelling(system, caps.names[i], &mut spelled)?;
            let field_name = named(at, &spelled[..if n < 64 { n } else { 64 }]);
            self.add_member(c, member, &field_name)?;
            i += 1;
        }
        if caps.this {
            let outer = self.cpp.class;
            let mut field = Line::new();
            let mut member = Member::new();
            member.role = Role::Field;
            member.field_class = outer;
            if caps.copy_this {
                field.put(self.cpp.class_at(outer).lisp());
                member.field_reach = Reach::Value;
                member.capture = b'=';
            } else {
                field.put(b"(ptr ");
                field.put(self.cpp.class_at(outer).lisp());
                field.put(b")");
                member.field_reach = Reach::Pointer;
            }
            member.signature = self.cpp_put(system, field.get())?;
            self.add_member(
                c,
                member,
                &named(at, if caps.copy_this { SELF } else { THIS }),
            )?;
        }
        let mut call = Member::new();
        call.role = Role::Method;
        call.constant = !mutable;
        call.body = body;
        let mut generic = Line::new();
        let (autos, forwards) = auto_parameters(signature.get(), &mut generic);
        if generic.overflow {
            return Err(self.cpp_long());
        }
        let is_template = autos != 0 || !tparams.is_empty();
        if !is_template {
            call.signature = self.cpp_put(system, signature.get())?;
            self.mangle_member(system, c, &mut call, b"operator()", &at)?;
        } else {
            let base_sig = if autos != 0 {
                generic.get()
            } else {
                signature.get()
            };
            let mut marked = Line::new();
            if !mark_autos(base_sig, forwards, &mut marked) || marked.overflow {
                return Err(self.cpp_long());
            }
            call.signature = self.cpp_put(system, marked.get())?;
            call.template = self.auto_template(system, c, tparams, autos, &at)?;
        }
        let call_name = named(at, b"operator()");
        self.add_member(c, call, &call_name)?;
        if is_template {
            let last = self.cpp.member_count - 1;
            let t = self.cpp.member_at(last).template;
            let mut tp = self.cpp.template_at(t);
            tp.member = last;
            self.cpp.set_template(t, &tp);
        }
        Ok(c)
    }

    fn auto_template(
        &mut self,
        system: &mut System,
        c: usize,
        tparams: &[u32],
        autos: usize,
        at: &crate::lex::token::Token,
    ) -> Result<usize, Error> {
        if self.cpp.template_count == TEMPLATES {
            return Err(Error::at(b"R010", at, &[b"too many templates (TEMPLATES)"]));
        }
        let total = tparams.len() + autos;
        if total > PARAMETERS {
            return Err(Error::at(
                b"R010",
                at,
                &[b"a generic lambda has too many template/`auto` parameters (PARAMETERS)"],
            ));
        }
        let mut tp = Template::new(*at, self.cpp.class_at(c).namespace);
        keep(&mut tp.name, &mut tp.length, b"operator()");
        let mut i = 0;
        while i < tparams.len() {
            tp.parameters[i] = tparams[i];
            i += 1;
        }
        let mut j = 0;
        while j < autos {
            let mut name = Line::new();
            name.put(AUTO);
            name.number((j + 1) as u64);
            tp.parameters[tparams.len() + j] = self.pp.intern(system, name.get())?;
            j += 1;
        }
        tp.count = total;
        tp.defined = true;
        let t = match self.cpp.push_template(&tp) {
            Some(idx) => idx,
            None => return Err(Error::at(b"R010", at, &[b"too many templates (TEMPLATES)"])),
        };
        Ok(t)
    }

    pub(crate) fn write_closure(
        &mut self,
        system: &mut System,
        c: usize,
        member: usize,
    ) -> Result<(), Error> {
        let kept = self.cpp_suspend();
        let ns = self.cpp.namespace;
        let class = self.cpp.class;
        let method = self.cpp.method;
        let function_depth = self.cpp.function_depth;
        let result_type = self.cpp.result;
        let operand = self.cpp.operand;
        let item = self.cpp.item;
        let arguments = self.cpp.arguments;
        let direct = self.cpp.direct;
        let direct_full = self.cpp.direct_full;
        let initialized = self.cpp.initialized;
        let declared_read = self.cpp.declared_read;
        let instance = self.cpp.instance;
        let variables = self.cpp.variable_count;
        let floor = self.cpp.variable_floor;
        let saved_typedef_floor = self.cpp.typedef_floor;
        let saved_using_floor = self.cpp.using_floor;
        let saved_using_count = self.cpp.using_count;
        let saved_eval_active = self.cpp.evaluation.active;
        let saved_eval_folded = self.cpp.evaluation.folded;
        let saved_eval_non_scalar = self.cpp.evaluation.non_scalar;
        let saved_eval_fold = self.cpp.evaluation.fold;
        let saved_eval_last_struct = self.cpp.evaluation.last_struct;
        let saved_eval_specifier = self.cpp.evaluation.specifier;
        let saved_eval_array_len = self.cpp.evaluation.last_array_len;
        let saved_full_count = self.cpp.full_count;
        let saved_temp_count = self.cpp.temp_count;
        let saved_conditional = self.cpp.conditional;
        let saved_block_count = self.cpp.block_count;
        let saved_copying = self.cpp.copying;
        let cls_row = self.cpp.class_at(c);
        self.cpp.namespace = cls_row.namespace;
        self.cpp.class = NONE;
        self.cpp.method = NONE;
        self.cpp.instance = NONE;
        self.cpp.direct = false;
        self.cpp.direct_full = false;
        self.cpp.conditional = 0;
        self.cpp.copying = false;
        self.cpp.variable_floor = variables;
        self.cpp.typedef_floor = self.cpp.typedef_count;
        let mut uti = 0;
        while uti < cls_row.using_target_count as usize {
            let _ = self.cpp.push_using(&super::state::Using {
                kind: super::state::Use::Directive,
                scope: cls_row.namespace,
                depth: 0,
                target: cls_row.using_targets[uti] as usize,
                name: [0; super::state::NAME],
                length: 0,
            });
            uti += 1;
        }
        self.cpp.using_floor = self.cpp.using_count;
        self.cpp.evaluation.active = false;
        self.cpp.evaluation.folded = false;
        self.cpp.evaluation.non_scalar = false;
        self.cpp.evaluation.specifier = 0;
        let m = self.mark();
        self.hold += 1;
        let result = if member == NONE {
            let r = self.complete_class(system, c);
            if r.is_ok() && self.cpp.class_at(c).lambda {
                self.write_lambda_trampoline(system, c)
            } else {
                r
            }
        } else {
            self.method_definition(system, member)
        };
        self.hold -= 1;
        self.cpp.variable_count = variables;
        self.cpp.variable_floor = floor;
        self.cpp.typedef_floor = saved_typedef_floor;
        self.cpp.using_floor = saved_using_floor;
        self.cpp.using_count = saved_using_count;
        self.cpp.evaluation.active = saved_eval_active;
        self.cpp.evaluation.folded = saved_eval_folded;
        self.cpp.evaluation.non_scalar = saved_eval_non_scalar;
        self.cpp.evaluation.fold = saved_eval_fold;
        self.cpp.evaluation.last_struct = saved_eval_last_struct;
        self.cpp.evaluation.specifier = saved_eval_specifier;
        self.cpp.evaluation.last_array_len = saved_eval_array_len;
        self.cpp.full_count = saved_full_count;
        self.cpp.temp_count = saved_temp_count;
        self.cpp.conditional = saved_conditional;
        self.cpp.block_count = saved_block_count;
        self.cpp.copying = saved_copying;
        self.cpp.namespace = ns;
        self.cpp.class = class;
        self.cpp.method = method;
        self.cpp.function_depth = function_depth;
        self.cpp.result = result_type;
        self.cpp.operand = operand;
        self.cpp.item = item;
        self.cpp.arguments = arguments;
        self.cpp.direct = direct;
        self.cpp.direct_full = direct_full;
        self.cpp.initialized = initialized;
        self.cpp.declared_read = declared_read;
        self.cpp.instance = instance;
        self.cpp_resume(kept);
        result?;
        self.hoist(system, m)
    }

    fn write_lambda_trampoline(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let mut has_fields = false;
        let mut op_call = NONE;
        let mut mi = 0usize;
        while mi < self.cpp.member_count {
            let m = self.cpp.member_at(mi);
            if m.class == c {
                if m.role == Role::Field {
                    has_fields = true;
                } else if m.role == Role::Method && m.template == NONE && m.name() == b"operator()"
                {
                    op_call = mi;
                }
            }
            mi += 1;
        }
        if has_fields || op_call == NONE {
            return Ok(());
        }
        if !self.cpp.member_at(op_call).written {
            self.cpp.mark_member_used(op_call);
            self.cpp.mark_member_written(op_call);
            self.method_definition(system, op_call)?;
        }
        let m = self.cpp.member_at(op_call);
        let mut sig = Line::new();
        self.cpp_get(system, m.signature, &mut sig)?;
        let mut l = Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Ok(()),
        };
        let params = super::classes::fn_parameters(&l, form);
        let ret = if params != NIL { l.next(params) } else { NIL };
        if params == NIL || ret == NIL {
            return Ok(());
        }
        let is_void = l.bytes(ret) == b"void";
        let mut out = Line::new();
        out.put(b"\n(defn ");
        out.put(m.mangled());
        out.put(b"__fn ");
        out.put(l.bytes(params));
        out.put(b" ");
        out.put(l.bytes(ret));
        out.put(b" (begin ");
        if !is_void {
            out.put(b"(return ");
        }
        out.put(b"(call ");
        out.put(m.mangled());
        out.put(b" (cast (ptr ");
        out.put(self.cpp.class_at(c).lisp());
        out.put(b") (the int 0))");
        let mut p = l.first(params);
        while p != NIL {
            let (ty, next) = super::lisp::parameter(&l, p);
            if ty == NIL {
                break;
            }
            out.put(b" ");
            out.put(l.bytes(p));
            p = next;
        }
        out.put(b")");
        if !is_void {
            out.put(b")");
        }
        out.put(b"))\n");
        if out.overflow {
            return Ok(());
        }
        self.write(system, out.get())
    }

    pub(crate) fn cpp_call_operator(&mut self, system: &mut System, m: u64) -> Result<bool, Error> {
        let o = self.cpp.operand;
        if o.at != m || o.end != self.mark() || o.class == NONE {
            return Ok(false);
        }
        if o.reach != Reach::Value && o.reach != Reach::Reference {
            return Ok(false);
        }
        let (k, steps) = self.cpp.member(o.class, b"operator()");
        if k == NONE || self.cpp.member_at(k).role != Role::Method {
            return Ok(false);
        }
        let end = self.mark();
        self.cpp_materialize_this(system, o.class, m, end)?;
        let mut object = Line::new();
        let end = self.mark();
        self.cpp_copy(system, m, end, &mut object)?;
        let c = o.class;
        if self.cpp.member_at(k).template != NONE {
            self.generic_call(system, m, &object, k, c)?;
            return Ok(true);
        }
        self.cpp_member_call(system, m, &object, c, steps, k)?;
        Ok(true)
    }

    pub(crate) fn generic_call(
        &mut self,
        system: &mut System,
        m: u64,
        object: &Line,
        k: usize,
        receiver: usize,
    ) -> Result<(), Error> {
        let at = self.t;
        self.out.truncate(m);
        let args = self.cpp_read_arguments(system)?;
        let orig_member = self.cpp.member_at(k);
        let orig_class = orig_member.class;
        let mut cands = [NONE; 16];
        cands[0] = k;
        let mut cand_count = 1usize;
        let mut mi = 0usize;
        while mi < self.cpp.member_count && cand_count < cands.len() {
            if mi != k {
                let mm = self.cpp.member_at(mi);
                if mm.class == orig_class && mm.template != NONE && mm.name() == orig_member.name()
                {
                    cands[cand_count] = mi;
                    cand_count += 1;
                }
            }
            mi += 1;
        }
        let mut chosen_k2 = NONE;
        let mut last_err: Option<Error> = None;
        let mut ci = 0usize;
        while ci < cand_count {
            let mut ck = cands[ci];
            let saved_members = self.cpp.member_count;
            let saved_hoisted = self.hoisted.length();
            let saved_scope = self.scope.depth;
            let resume = self.cpp_resume_point(system)?;
            let mut ok = true;
            let init_tp = self.cpp.template_at(self.cpp.member_at(ck).template);
            if init_tp.pack != NONE {
                match self.pack_member_fixed_params(system, init_tp.tokens) {
                    Ok(fixed) => {
                        let arity = args.count.saturating_sub(fixed);
                        match self.pack_member_row_of(system, ck, arity, &at) {
                            Ok(new_k) => ck = new_k,
                            Err(e) => {
                                last_err = Some(e);
                                ok = false;
                            }
                        }
                    }
                    Err(e) => {
                        last_err = Some(e);
                        ok = false;
                    }
                }
            }
            let mut types = Line::new();
            let mut count = 0usize;
            let member = self.cpp.member_at(ck);
            if ok {
                let mut sig = Line::new();
                self.cpp_get(system, member.signature, &mut sig)?;
                let mut ps = self.params(system, member.template)?;
                let none = Line::new();
                let d_res = if member.explicit_this {
                    let mut dargs = super::deduce::Arguments::new();
                    let target_cls = if receiver != NONE {
                        receiver
                    } else {
                        member.class
                    };
                    let mut recv_ty = Line::new();
                    self.cpp_receiver_type(system, object.get(), target_cls, &mut recv_ty)?;
                    dargs.types.put(recv_ty.get());
                    if args.count > 0 {
                        dargs.types.put(b" ");
                        dargs.types.put(args.types.get());
                    }
                    dargs.count = args.count + 1;
                    dargs.rvalues = 1 | (args.rvalues << 1);
                    self.cpp_deduce(
                        system,
                        &mut ps,
                        sig.get(),
                        &dargs,
                        (&none, 0),
                        member.template,
                        &at,
                        &mut types,
                    )
                } else {
                    self.cpp_deduce(
                        system,
                        &mut ps,
                        sig.get(),
                        &args,
                        (&none, 0),
                        member.template,
                        &at,
                        &mut types,
                    )
                };
                match d_res {
                    Ok(c) => count = c,
                    Err(e) => {
                        last_err = Some(e);
                        ok = false;
                    }
                }
            }
            if ok {
                let tp = self.cpp.template_at(member.template);
                if count < tp.count && tp.pack == NONE {
                    let saved_class = self.cpp.class;
                    self.cpp.class = member.class;
                    let def_res =
                        self.cpp_defaults(system, member.template, count, &mut types, &at);
                    self.cpp.class = saved_class;
                    match def_res {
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
            if ok {
                match self.cpp_member_instance_of(system, ck, &types, &at) {
                    Ok(k2) => {
                        let mut k2_sig_check = Line::new();
                        self.cpp_get(system, self.cpp.member_at(k2).signature, &mut k2_sig_check)?;
                        if cand_count > 1
                            && super::declarations::find(k2_sig_check.get(), b"(member-type ")
                                .is_some()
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
            if !ok && ci + 1 < cand_count {
                self.cpp.member_count = saved_members;
                self.hoisted.truncate(saved_hoisted);
                while self.scope.depth > saved_scope {
                    let _ = self.scope.leave(system);
                }
                self.cpp_back_to(system, &resume)?;
            }
            ci += 1;
        }
        let k2 = if chosen_k2 != NONE {
            chosen_k2
        } else if let Some(e) = last_err {
            return Err(e);
        } else {
            return Err(Error::at(
                b"X005",
                &at,
                &[
                    b"no member template overload of `",
                    orig_member.name(),
                    b"` matched",
                ],
            ));
        };
        let member = self.cpp.member_at(k2);
        self.cpp.mark_member_used(k2);
        let mut k2_sig = Line::new();
        self.cpp_get(system, self.cpp.member_at(k2).signature, &mut k2_sig)?;
        let auto_ret = super::declarations::find(k2_sig.get(), b"__auto_type").is_some();
        if (self.cpp.class_at(member.class).lambda || auto_ret) && !self.cpp.member_at(k2).written {
            self.cpp.mark_member_written(k2);
            self.write_closure(system, member.class, k2)?;
        }
        let instance = self.cpp.member_at(k2);
        let (refs, reads, mut arg_classes) = if instance.explicit_this {
            let mut shifted = [super::state::NO_PARAM; super::state::PARAMS];
            let mut ci = 0;
            while ci + 1 < super::state::PARAMS {
                shifted[ci] = instance.classes[ci + 1];
                ci += 1;
            }
            (instance.references >> 1, instance.reads >> 1, shifted)
        } else {
            (instance.references, instance.reads, instance.classes)
        };
        let mut ai = args.count;
        while ai > 0 {
            ai -= 1;
            let cls = if ai < super::state::PARAMS {
                arg_classes[ai]
            } else {
                super::state::NO_PARAM
            };
            if cls != super::state::NO_PARAM && (cls >> 24) == super::state::BY_COPY {
                self.cpp_copy_argument_span(
                    system,
                    args.starts[ai],
                    args.ends[ai],
                    (cls & 0x00ff_ffff) as usize,
                )?;
            } else if ai < 32 && refs & (1 << ai) != 0 {
                self.out.insert(system, args.ends[ai], b")")?;
                let head: &[u8] = if reads & (1 << ai) != 0 {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                };
                self.out.insert(system, args.starts[ai], head)?;
            }
        }
        let _ = &mut arg_classes;
        let mut head = Line::new();
        head.put(b"(call ");
        head.put(instance.mangled());
        head.put(b" ");
        if instance.explicit_this {
            let ob = object.get();
            let place = if ob.starts_with(b"(addr-of ") && ob.ends_with(b")") {
                &ob[9..ob.len() - 1]
            } else {
                ob
            };
            let is_const_ref = instance.reads & 1 != 0;
            head.put(if is_const_ref {
                b"(borrow "
            } else {
                b"(borrow-mut "
            });
            head.put(place);
            head.put(b")");
        } else {
            head.put(object.get());
        }
        if head.overflow {
            return Err(self.cpp_long());
        }
        self.wrap(system, m, head.get())?;
        let saved_class = self.cpp.class;
        self.cpp.class = instance.class;
        let given = if instance.explicit_this {
            args.count + 1
        } else {
            args.count
        };
        let def_res = self.cpp_defaults_after(system, instance.signature, given);
        self.cpp.class = saved_class;
        let defaults = def_res?;
        self.write(system, b")")?;
        self.cpp_mark_defaults(system, m, defaults)?;
        self.cpp.operand.at = u64::MAX;
        self.cpp_reference_result(system, m, instance.signature)
    }
}

fn through_this(text: &mut Line, copy: bool) {
    let mut t = Line::new();
    if copy {
        t.put(b"(addr-of ");
    }
    t.put(b"(field (deref ");
    t.put(text.get());
    t.put(b") ");
    t.put(if copy { SELF } else { THIS });
    t.put(b")");
    if copy {
        t.put(b")");
    }
    text.clear();
    text.put(t.get());
}

fn auto_parameters(sig: &[u8], out: &mut Line) -> (usize, u32) {
    const WORD: &[u8] = b"__auto_type";
    let forward = super::declarations::FORWARD;
    let open = match find_byte(sig, b'[') {
        Some(i) => i,
        None => return (0, 0),
    };
    let mut depth = 0usize;
    let mut close = sig.len();
    let mut i = open;
    while i < sig.len() {
        if sig[i] == b'[' || sig[i] == b'(' {
            depth += 1;
        } else if sig[i] == b']' || sig[i] == b')' {
            depth -= 1;
            if depth == 0 {
                close = i;
                break;
            }
        }
        i += 1;
    }
    let mut count = 0usize;
    let mut forwards = 0u32;
    let mut from = 0usize;
    i = open;
    while i < close {
        let before = i == 0 || is_delimiter(sig[i - 1]);
        let length = if word_at(sig, i, close, WORD) {
            WORD.len()
        } else if word_at(sig, i, close, forward) {
            if count < 32 {
                forwards |= 1 << count;
            }
            forward.len()
        } else {
            0
        };
        if before && length > 0 {
            out.put(&sig[from..i]);
            count += 1;
            out.put(AUTO);
            out.number(count as u64);
            i += length;
            from = i;
            continue;
        }
        i += 1;
    }
    if count > 0 {
        out.put(&sig[from..]);
    }
    (count, forwards)
}

fn word_at(sig: &[u8], i: usize, close: usize, word: &[u8]) -> bool {
    if i + word.len() > close || &sig[i..i + word.len()] != word {
        return false;
    }
    i + word.len() >= sig.len() || is_delimiter(sig[i + word.len()])
}

fn mark_autos(sig: &[u8], forwards: u32, out: &mut Line) -> bool {
    let mut l = Lisp::new();
    let form = match l.read(sig) {
        Some(f) => f,
        None => return false,
    };
    let params = super::classes::fn_parameters(&l, form);
    let text = &l.text[..l.length];
    let mut from = 0usize;
    let mut n = 0usize;
    let mut p = if params == NIL { NIL } else { l.first(params) };
    while p != NIL {
        let (ty, next) = super::lisp::parameter(&l, p);
        if ty != NIL && contains(l.bytes(ty), AUTO) {
            let end = l.nodes[ty].end;
            out.put(&text[from..end]);
            if n < 32 && forwards & (1 << n) != 0 {
                out.put(b" {:cpp/auto :forward}");
            } else {
                out.put(b" {:cpp/auto true}");
            }
            n += 1;
            from = end;
        }
        p = next;
    }
    out.put(&text[from..]);
    true
}

pub(crate) fn contains(text: &[u8], word: &[u8]) -> bool {
    let mut i = 0;
    while i + word.len() <= text.len() {
        if &text[i..i + word.len()] == word {
            return true;
        }
        i += 1;
    }
    false
}

fn find_byte(text: &[u8], b: u8) -> Option<usize> {
    let mut i = 0;
    while i < text.len() {
        if text[i] == b {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_delimiter(b: u8) -> bool {
    b == b' '
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b','
        || b == b'{'
        || b == b'}'
}

fn named(at: Token, word: &[u8]) -> Name {
    let mut n = Name::new();
    n.token = at;
    n.given = true;
    let k = if word.len() < n.text.len() {
        word.len()
    } else {
        n.text.len()
    };
    n.text[..k].copy_from_slice(&word[..k]);
    n.length = k;
    n
}

fn is_parameter(signature: &Line, word: &[u8]) -> bool {
    let mut l = Lisp::new();
    let form = match l.read(signature.get()) {
        Some(f) => f,
        None => return false,
    };
    let params = super::classes::fn_parameters(&l, form);
    if params == NIL {
        return false;
    }
    let mut p = l.first(params);
    while p != NIL {
        if l.bytes(p) == word {
            return true;
        }
        let (_, next) = super::lisp::parameter(&l, p);
        p = next;
    }
    false
}
