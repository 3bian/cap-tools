// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::token::Token;
use crate::parse::name::Name;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::state::{
    Found, Instance, NONE, PARAMETERS, Qualified, Role, Template, USING_STEPS, keep,
};
use super::support::Line;

impl Parser {
    pub fn qualified_declarator(
        &mut self,
        system: &mut System,
        name: &mut Name,
    ) -> Result<(), Error> {
        self.cpp.static_definition = false;
        let mut first = Line::new();
        first.put(&name.text[..name.length]);
        if self.cpp.qualified.pending {
            let mut q = self.cpp.qualified;
            q.pending = false;
            let mut member = Line::new();
            if q.destructor {
                member.put(b"~");
            }
            member.put(first.get());
            self.qualified_member(&mut q, member.get(), &name.token)?;
            self.cpp.qualified = q;
            name.given = false;
            return Ok(());
        }
        let operator: &[u8] = b"operator";
        if first.get().starts_with(operator) || !self.cpp_top_level() {
            return Ok(());
        }
        let template = self.cpp.class_template(first.get());
        let double_colon = if self.is(b":") {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let is_dc = self.is(b":");
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            is_dc
        } else {
            false
        };
        if !(double_colon || (self.is(b"<") && template != NONE)) {
            return Ok(());
        }
        let mut q = Qualified::new();
        q.token = name.token;
        let mut ns = NONE;
        let mut word = first;
        let mut at = name.token;
        loop {
            let template = if ns == NONE {
                self.cpp.class_template(word.get())
            } else {
                self.cpp.class_template_in(ns, word.get())
            };
            if template != NONE {
                if !self.is(b"<") {
                    return Err(self.expected(b"`<` after a class template's name"));
                }
                let (c, row) = self.qualifier_instance(system, template, &at)?;
                q.class = c;
                q.template = row;
                self.take_colons(system)?;
                break;
            }
            let mut class = if ns == NONE {
                self.cpp.class_named(word.get(), self.scope.depth)
            } else {
                match self
                    .cpp
                    .type_in(ns, word.get(), self.scope.depth, USING_STEPS)
                {
                    Found::Class(c) => c,
                    _ => NONE,
                }
            };
            if class == NONE {
                let found_td = if ns == NONE {
                    self.cpp.type_named(word.get(), self.scope.depth)
                } else {
                    self.cpp
                        .type_in(ns, word.get(), self.scope.depth, USING_STEPS)
                };
                if let Found::Typedef(ti) = found_td {
                    let mut target = [0u8; super::state::TYPE];
                    let tn = self.cpp.typedef_type(ti, &mut target);
                    let mut c = self.cpp.class(&target[..tn]);
                    if c == NONE {
                        c = self.cpp.class_named(&target[..tn], self.scope.depth);
                    }
                    class = c;
                }
            }
            let space = if ns == NONE {
                self.cpp.namespace_named(word.get(), self.scope.depth)
            } else {
                self.cpp.namespace_in(ns, word.get())
            };
            self.take_colons(system)?;
            if class != NONE {
                q.class = class;
                break;
            }
            if space == NONE {
                return Err(Error::at(
                    b"X006",
                    &at,
                    &[b"`", word.get(), b"` is not a namespace or class"],
                ));
            }
            ns = space;
            if !self.is_name() {
                return Err(self.expected(b"a name after `::`"));
            }
            at = self.t;
            let (w, n) = self.cpp_word();
            word.clear();
            word.put(&w[..n]);
            if !self.cpp_is(b"operator") && !self.cpp_names_more(ns, word.get()) {
                if self.cpp.generic {
                    return Err(self.cpp_not_covered(
                        b"function templates defined outside their namespace (`a::f<T>`)",
                    ));
                }
                name.text[..n].copy_from_slice(&w[..n]);
                name.length = n;
                name.index = self.t.name;
                name.token = self.t;
                self.advance(system)?;
                self.cpp.outside_namespace = Some(self.cpp.namespace);
                self.cpp.namespace = ns;
                return Ok(());
            }
            self.advance(system)?;
        }
        if self.is(b"*") {
            return Err(self.cpp_not_covered(b"pointers to members"));
        }
        let mut member = Line::new();
        if self.is(b"~") {
            member.put(b"~");
            self.advance(system)?;
        }
        if self.cpp_is(b"operator") {
            self.advance(system)?;
            self.operator_name(system, &mut member)?;
        } else {
            if !self.is_name() {
                return Err(self.expected(b"a member's name after `::`"));
            }
            let (w, n) = self.cpp_word();
            member.put(&w[..n]);
            self.advance(system)?;
        }
        if member.overflow {
            return Err(self.cpp_long());
        }
        if q.template == NONE {
            let i = self.cpp.class_constant(q.class, member.get());
            if i != NONE {
                let e = self.cpp.class_enum_at(i);
                if e.symbol != (0, 0) {
                    let mut symbol = Line::new();
                    self.cpp_get(system, e.symbol, &mut symbol)?;
                    let s = symbol.get();
                    if symbol.overflow || s.len() > name.text.len() {
                        return Err(self.cpp_long());
                    }
                    name.text[..s.len()].copy_from_slice(s);
                    name.length = s.len();
                    name.index = self.pp.intern(system, s)?;
                    name.given = true;
                    self.cpp.static_definition = true;
                    return Ok(());
                }
            }
        }
        self.qualified_member(&mut q, member.get(), &name.token)?;
        self.cpp.qualified = q;
        name.given = false;
        Ok(())
    }

    pub(crate) fn cpp_class_qualifier(
        &mut self,
        system: &mut System,
        at: u64,
        class: usize,
        template: usize,
    ) -> Result<(), Error> {
        if !self.is(b":") || !self.cpp_top_level() || self.cpp.member_of_type {
            return Ok(());
        }
        self.take_colons(system)?;
        let mut q = Qualified::new();
        q.pending = true;
        q.class = class;
        q.template = template;
        q.token = self.t;
        if self.is(b"~") {
            q.destructor = true;
            self.advance(system)?;
        }
        self.cpp.qualified = q;
        self.out.truncate(at);
        self.write(system, b"void")
    }

    pub(crate) fn cpp_member_definition(
        &mut self,
        system: &mut System,
        s: &Specifiers,
    ) -> Result<bool, Error> {
        if !self.cpp.qualified.found {
            return Ok(false);
        }
        let q = self.cpp.qualified;
        self.cpp.qualified = Qualified::new();
        if q.member == NONE {
            return Err(self.expected(b"a member of a class"));
        }
        self.out.truncate(s.start);
        self.outside_define(system, &q)?;
        Ok(true)
    }

    fn cpp_names_more(&self, ns: usize, word: &[u8]) -> bool {
        self.cpp.class_template_in(ns, word) != NONE
            || self.cpp.namespace_in(ns, word) != NONE
            || matches_class(self.cpp.type_in(ns, word, self.scope.depth, USING_STEPS))
    }

    pub(crate) fn cpp_outside_namespace_end(&mut self) {
        if let Some(ns) = self.cpp.outside_namespace {
            self.cpp.namespace = ns;
            self.cpp.outside_namespace = None;
        }
    }

    fn cpp_outside_overload(
        &mut self,
        system: &mut System,
        q: &Qualified,
        tail: &super::state::Member,
    ) -> Result<usize, Error> {
        let m = q.member;
        let role = self.cpp.member_at(m).role;
        if role != Role::Method && role != Role::Constructor {
            return Ok(m);
        }
        let found = self.cpp.overloads(m);
        if found.count < 2 {
            return Ok(m);
        }
        let mut d = Line::new();
        self.cpp_get(system, q.signature, &mut d)?;
        let mut i = 0;
        while i < found.count {
            let k = found.found[i];
            let o = self.cpp.member_at(k);
            let mut e = Line::new();
            self.cpp_get(system, o.signature, &mut e)?;
            if o.constant == tail.constant
                && o.volatile_ == tail.volatile_
                && same_parameter_types(d.get(), e.get())
            {
                return Ok(k);
            }
            i += 1;
        }
        Err(Error::at(
            b"X006",
            &q.token,
            &[
                b"no overload of member `",
                q.name(),
                b"` declared with these parameters",
            ],
        ))
    }

    pub(crate) fn cpp_top_level(&self) -> bool {
        self.cpp.class == NONE && self.cpp.block_count == 0
    }

    pub(crate) fn declaring_parameters(
        &mut self,
        system: &mut System,
        types: &[u8],
    ) -> Result<bool, Error> {
        if self.cpp.declaring_count == 0 {
            return Ok(false);
        }
        let mut l = super::lisp::Lisp::new();
        let mut node = match l.read(types) {
            Some(f) => f,
            None => return Ok(false),
        };
        let mut i = 0;
        while i < self.cpp.declaring_count {
            if node == super::lisp::NIL {
                return Ok(false);
            }
            let mut spelled = [0u8; 64];
            let k = self
                .pp
                .spelling(system, self.cpp.declaring[i], &mut spelled)?;
            let want = &spelled[..if k < 64 { k } else { 64 }];
            let got = if l.is(node, b"the") && l.nth(node, 2) != super::lisp::NIL {
                l.bytes(l.nth(node, 2))
            } else {
                l.bytes(node)
            };
            if got != want {
                return Ok(false);
            }
            node = l.next(node);
            i += 1;
        }
        Ok(node == super::lisp::NIL)
    }

    fn outside_define(&mut self, system: &mut System, q: &Qualified) -> Result<(), Error> {
        let at = q.token;
        let mut tail = super::state::Member::new();
        tail.role = q.role;
        self.function_tail(system, &mut tail)?;
        let m = self.cpp_outside_overload(system, q, &tail)?;
        let member = self.cpp.member_at(m);
        let row = self.cpp.outside_row;
        if self.cpp.generic_owner != NONE && row != NONE {
            let mut rtp = self.cpp.template_at(row);
            rtp.overload = self.cpp.overload_index(m);
            self.cpp.set_template(row, &rtp);
        }
        let replaces = q.explicit && !member.written;
        if member.body.1 > member.body.0 && !replaces {
            if self.cpp.outside_probing {
                self.saved_body(system, &mut tail, q.role == Role::Constructor)?;
                return Ok(());
            }
            return Err(Error::at(
                b"X006",
                &at,
                &[
                    b"redefinition of member `",
                    q.name(),
                    b"`, or its explicit specialisation after its use",
                ],
            ));
        }
        if tail.constant != member.constant || tail.volatile_ != member.volatile_ {
            return Err(Error::at(
                b"X006",
                &at,
                &[
                    b"the definition of `",
                    q.name(),
                    b"` differs from its declaration in `const` or `volatile`",
                ],
            ));
        }
        self.saved_body(system, &mut tail, q.role == Role::Constructor)?;
        let signature = self.outside_signature(system, q.signature, member.signature)?;
        let mut mem = self.cpp.member_at(m);
        mem.signature = signature;
        mem.body = tail.body;
        if self.cpp.generic_owner != NONE {
            let mut dotted = Line::new();
            let mcl = self.cpp.class_at(member.class);
            dotted.put(mcl.lisp());
            dotted.put(b".");
            self.outside_name(m, &mut dotted);
            if dotted.overflow {
                return Err(self.cpp_long());
            }
            keep(&mut mem.mangled, &mut mem.mangled_length, dotted.get());
        }
        let instance = self.cpp.class_at(member.class).template != NONE;
        if !instance
            || self.cpp.dependent
            || member.used
            || member.virtual_
            || q.role == Role::Destructor
        {
            mem.written = true;
            self.cpp.set_member(m, &mem);
            self.method_definition(system, m)
        } else {
            mem.deferred = true;
            self.cpp.set_member(m, &mem);
            Ok(())
        }
    }

    pub(crate) fn outside_instance(
        &mut self,
        system: &mut System,
        o: usize,
        row: usize,
        m: usize,
    ) -> Result<(), Error> {
        if self.cpp.instance_count == super::state::INSTANCES {
            return Err(Error::at(
                b"R010",
                &self.cpp.member_at(m).token,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        let tp = self.cpp.template_at(o);
        let mem_tok = self.cpp.member_at(m).token;
        let mut it = Instance::new(o, mem_tok);
        it.bindings = self.cpp.instance_at(row).bindings;
        let i = match self.cpp.push_instance(&it) {
            Some(idx) => idx,
            None => {
                return Err(Error::at(
                    b"R010",
                    &mem_tok,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        let saved_scope = self.scope.suspend(system)?;
        let here = self.cpp.namespace;
        self.cpp.namespace = tp.namespace;
        if let Err(e) = self.cpp_replay(system, tp.tokens.start, tp.tokens.end, i) {
            self.cpp.namespace = here;
            let _ = self.scope.resume(system, saved_scope);
            return Err(e);
        }
        self.hold += 1;
        let result = self.external_declaration(system);
        self.hold -= 1;
        self.cpp.namespace = here;
        self.scope.resume(system, saved_scope)?;
        result?;
        self.flush(system)
    }

    pub(crate) fn outside_name(&self, m: usize, into: &mut Line) {
        let member = self.cpp.member_at(m);
        let c = self.cpp.class_at(member.class);
        match member.role {
            Role::Constructor => into.put(c.name()),
            Role::Destructor => {
                into.put(b"~");
                into.put(c.name());
            }
            _ => into.put(member.name()),
        }
    }

    fn outside_signature(
        &mut self,
        system: &mut System,
        definition: (u64, u64),
        declaration: (u64, u64),
    ) -> Result<(u64, u64), Error> {
        let mut d = Line::new();
        self.cpp_get(system, definition, &mut d)?;
        let mut e = Line::new();
        self.cpp_get(system, declaration, &mut e)?;
        let mut ld = super::lisp::Lisp::new();
        let mut le = super::lisp::Lisp::new();
        let (fd, fe) = match (ld.read(d.get()), le.read(e.get())) {
            (Some(a), Some(b)) => (a, b),
            _ => return Err(self.cpp_long()),
        };
        let params = super::classes::fn_parameters(&ld, fd);
        let declared = super::classes::fn_parameters(&le, fe);
        if params == super::lisp::NIL || declared == super::lisp::NIL {
            return Err(self.expected(b"a member function's parameters"));
        }
        let result = le.next(declared);
        let mut line = Line::new();
        line.put(b"(fn ");
        line.put(ld.bytes(params));
        line.put(b" ");
        line.put(if result == super::lisp::NIL {
            b"void" as &[u8]
        } else {
            le.bytes(result)
        });
        line.put(b")");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_put(system, line.get())
    }

    pub(crate) fn outside_template(
        &mut self,
        system: &mut System,
        mut tp: Template,
    ) -> Result<(), Error> {
        let q = self.cpp.qualified;
        self.cpp.qualified = Qualified::new();
        tp.member_of = q.template;
        tp.namespace = self.cpp.namespace;
        tp.overload = NONE;
        if !keep(&mut tp.name, &mut tp.length, q.name()) {
            return Err(self.cpp_long());
        }
        let row = match self.cpp.push_template(&tp) {
            Some(r) => r,
            None => {
                return Err(Error::at(
                    b"R010",
                    &tp.token,
                    &[b"too many templates (TEMPLATES)"],
                ));
            }
        };
        let outer = self.cpp.outside_row;
        self.cpp.outside_row = row;
        let r = self.template_generic(system, &tp, row);
        self.cpp.outside_row = outer;
        r?;
        let mut rtp = self.cpp.template_at(row);
        let o = rtp.overload;
        if o != NONE {
            rtp.overload = NONE;
            self.cpp.set_template(row, &rtp);
            if self.cpp.outside(q.template, q.name(), o) != NONE {
                return Err(Error::at(
                    b"X006",
                    &tp.token,
                    &[
                        b"redefinition of member `",
                        q.name(),
                        b"` outside its class template",
                    ],
                ));
            }
            rtp.overload = o;
            self.cpp.set_template(row, &rtp);
        }
        Ok(())
    }

    fn qualified_member(
        &mut self,
        q: &mut Qualified,
        member: &[u8],
        at: &Token,
    ) -> Result<(), Error> {
        if !keep(&mut q.name, &mut q.length, member) {
            return Err(self.cpp_long());
        }
        let destructor = !member.is_empty() && member[0] == b'~';
        if q.class == NONE {
            let t = self.cpp.template_at(q.template);
            q.role = if destructor {
                Role::Destructor
            } else if member == t.name() {
                Role::Constructor
            } else {
                Role::Method
            };
            q.found = true;
            return Ok(());
        }
        let c = q.class;
        let k = self.cpp.class_at(c);
        let (role, m) = if destructor {
            if &member[1..] != k.name() {
                return Err(Error::at(
                    b"X006",
                    at,
                    &[b"`~` followed by a name other than class `", k.name(), b"`"],
                ));
            }
            (Role::Destructor, self.cpp.special(c, Role::Destructor))
        } else if member == k.name() {
            (Role::Constructor, self.cpp.special(c, Role::Constructor))
        } else {
            let (m, steps) = self.cpp.member(c, member);
            (Role::Method, if steps == 0 { m } else { NONE })
        };
        if m != NONE && self.cpp.member_at(m).role == Role::Field {
            q.member = m;
            q.role = Role::Field;
            q.found = true;
            return Ok(());
        }
        if m == NONE || self.cpp.member_at(m).role != role {
            return Err(Error::at(
                b"X006",
                at,
                &[
                    b"no member `",
                    member,
                    b"` declared in class `",
                    k.name(),
                    b"`",
                ],
            ));
        }
        q.member = m;
        q.role = role;
        q.found = true;
        Ok(())
    }

    fn qualifier_instance(
        &mut self,
        system: &mut System,
        t: usize,
        at: &Token,
    ) -> Result<(usize, usize), Error> {
        if self.cpp.generic_owner != NONE {
            let mut types = Line::new();
            self.cpp.arguments_of = t;
            self.template_arguments(system, PARAMETERS, &mut types)?;
            return Ok((self.cpp.generic_owner, NONE));
        }
        if !self.cpp.generic && !self.cpp.dependent {
            return Ok((self.template_id(system, t, at)?, NONE));
        }
        let mut types = Line::new();
        self.cpp.arguments_of = t;
        self.template_arguments(system, PARAMETERS, &mut types)?;
        Ok((NONE, self.qualifier_row(system, t, types.get(), at)?))
    }

    pub(crate) fn qualifier_row(
        &mut self,
        system: &mut System,
        t: usize,
        types: &[u8],
        at: &Token,
    ) -> Result<usize, Error> {
        if self.declaring_parameters(system, types)? {
            return Ok(t);
        }
        let s = self.partial_named(system, t, types, at)?;
        if s == NONE {
            return Err(Error::at(
                b"X006",
                at,
                &[
                    b"no partial specialisation of `",
                    self.cpp.template_at(t).name(),
                    b"` has this pattern",
                ],
            ));
        }
        Ok(s)
    }

    fn take_colons(&mut self, system: &mut System) -> Result<(), Error> {
        self.expect(system, b":")?;
        self.expect(system, b":")
    }
}

fn matches_class(found: Found) -> bool {
    match found {
        Found::Class(_) => true,
        _ => false,
    }
}

fn same_parameter_types(a: &[u8], b: &[u8]) -> bool {
    let mut la = super::lisp::Lisp::new();
    let mut lb = super::lisp::Lisp::new();
    let (fa, fb) = match (la.read(a), lb.read(b)) {
        (Some(x), Some(y)) => (x, y),
        _ => return false,
    };
    let pa = super::classes::fn_parameters(&la, fa);
    let pb = super::classes::fn_parameters(&lb, fb);
    if pa == super::lisp::NIL || pb == super::lisp::NIL {
        return false;
    }
    let mut na = la.first(pa);
    let mut nb = lb.first(pb);
    while na != super::lisp::NIL && nb != super::lisp::NIL {
        let (ta, next_a) = super::lisp::parameter(&la, na);
        let (tb, next_b) = super::lisp::parameter(&lb, nb);
        let same = match (ta == super::lisp::NIL, tb == super::lisp::NIL) {
            (true, true) => la.bytes(na) == lb.bytes(nb),
            (false, false) => la.bytes(ta) == lb.bytes(tb),
            _ => false,
        };
        if !same {
            return false;
        }
        na = next_a;
        nb = next_b;
    }
    na == super::lisp::NIL && nb == super::lisp::NIL
}
