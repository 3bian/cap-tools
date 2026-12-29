// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::token::Token;
use crate::parse::parser::Parser;

use super::evaluate::Value;
use super::state::{INSTANCES, Instance, NONE, Range, Template, keep};
use super::support::Line;

impl Parser {
    pub(crate) fn concept_definition(
        &mut self,
        system: &mut System,
        mut tp: Template,
    ) -> Result<(), Error> {
        self.advance(system)?;
        if !self.is_name() {
            return Err(self.expected(b"a concept's name"));
        }
        let (w, n) = self.cpp_word();
        if !keep(&mut tp.name, &mut tp.length, &w[..n]) {
            return Err(self.cpp_long());
        }
        self.advance(system)?;
        if !self.is(b"=") {
            return Err(self.expected(b"`=` after a concept's name"));
        }
        self.advance(system)?;
        let start = self.cpp_record(system)?;
        if let Err(e) = self.cpp_skip_until(system, b";", b";") {
            self.cpp_stop();
            return Err(e);
        }
        tp.tokens = self.cpp_range(start);
        self.advance(system)?;
        tp.concept = true;
        if self.template_count_full() {
            return Err(Error::at(
                b"R010",
                &tp.token,
                &[b"too many templates (TEMPLATES)"],
            ));
        }
        let t = match self.cpp.push_template(&tp) {
            Some(idx) => idx,
            None => {
                return Err(Error::at(
                    b"R010",
                    &tp.token,
                    &[b"too many templates (TEMPLATES)"],
                ));
            }
        };
        self.expression_template(system, &tp, t, b" {:kind :concept")
    }

    pub(crate) fn concept_id(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let tp = self.cpp.template_at(c);
        let at = self.t;
        self.advance(system)?;
        if !self.is(b"<") {
            return Err(self.expected(b"`<` after a concept's name"));
        }
        let mut types = Line::new();
        self.cpp.arguments_of = c;
        self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
        if !self.cpp.dependent {
            return match self.cpp_satisfied(system, c, &types, &at)? {
                Some(b) => self.write(system, if b { b"true" } else { b"false" }),
                None => {
                    Err(self.cpp_not_covered(b"this concept-id (the parse pass cannot answer it)"))
                }
            };
        }
        let mut line = Line::new();
        line.put(b"(satisfies ");
        self.cpp_put_item(tp.namespace, tp.name(), &mut line);
        if types.length > 0 {
            line.put(b" ");
            line.put(types.get());
        }
        line.put(b")");
        if line.overflow || types.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_write_line(system, &line)
    }

    fn concept_implies(
        &mut self,
        system: &mut System,
        a: usize,
        b: usize,
        depth: usize,
    ) -> Result<bool, Error> {
        if a == b {
            return Ok(true);
        }
        if depth >= 8 || a == NONE || b == NONE {
            return Ok(false);
        }
        let ta = self.cpp.template_at(a);
        let tb = self.cpp.template_at(b);
        if ta.name() == tb.name() && ta.namespace == tb.namespace {
            return Ok(true);
        }
        let mut i = 0;
        while i < ta.count {
            if ta.constraints[i] != NONE
                && self.concept_implies(system, ta.constraints[i], b, depth + 1)?
            {
                return Ok(true);
            }
            i += 1;
        }
        if ta.tokens.end > ta.tokens.start {
            let mut refs = [NONE; 8];
            let mut ref_count = 0usize;
            let mut has_or = false;
            let floor = self.cpp_bounded(system, ta.tokens, NONE)?;
            let mut paren = 0usize;
            let mut group_parens = 0usize;
            let mut brace = 0usize;
            let mut angle = 0usize;
            let mut at_start = true;
            while self.t.kind != crate::lex::kind::Kind::End {
                if paren == 0 && brace == 0 && angle == 0 {
                    if self.is(b"||") {
                        has_or = true;
                        self.advance(system)?;
                        continue;
                    }
                    if self.is(b"&&") {
                        at_start = true;
                        self.advance(system)?;
                        continue;
                    }
                    if at_start && self.is(b"(") {
                        group_parens += 1;
                        self.advance(system)?;
                        continue;
                    }
                    if at_start && self.t.kind == crate::lex::kind::Kind::Identifier {
                        let (w0, n0) = self.cpp_word();
                        let mut cname = w0;
                        let mut clen = n0;
                        let mut cns = ta.namespace;
                        self.advance(system)?;
                        while self.is(b"::") {
                            let found_ns = self.cpp.namespace_in(cns, &cname[..clen]);
                            if found_ns != NONE {
                                cns = found_ns;
                            }
                            self.advance(system)?;
                            if self.t.kind == crate::lex::kind::Kind::Identifier {
                                let (wn, nn) = self.cpp_word();
                                cname = wn;
                                clen = nn;
                                self.advance(system)?;
                            }
                        }
                        if self.is(b"<") {
                            let mut c_ref = self.cpp_expression_template_in(&cname[..clen], cns);
                            if c_ref == NONE {
                                c_ref = self.cpp_expression_template_in(&cname[..clen], NONE);
                            }
                            if c_ref != NONE
                                && self.cpp.template_at(c_ref).concept
                                && ref_count < refs.len()
                            {
                                refs[ref_count] = c_ref;
                                ref_count += 1;
                            }
                        }
                        at_start = false;
                        continue;
                    }
                    at_start = false;
                }
                if self.is(b"(") {
                    paren += 1;
                } else if self.is(b")") {
                    if paren > 0 {
                        paren -= 1;
                    } else {
                        group_parens = group_parens.saturating_sub(1);
                    }
                } else if self.is(b"{") {
                    brace += 1;
                } else if self.is(b"}") && brace > 0 {
                    brace -= 1;
                } else if self.is(b"<") && paren == 0 && brace == 0 {
                    angle += 1;
                } else if self.is(b">") && paren == 0 && brace == 0 && angle > 0 {
                    angle -= 1;
                } else if self.is(b">>") && paren == 0 && brace == 0 && angle >= 2 {
                    angle -= 2;
                }
                self.advance(system)?;
            }
            let _ = self.cpp_bounded_end(system, floor, true, b"a concept");
            if !has_or {
                let mut ri = 0usize;
                while ri < ref_count {
                    if self.concept_implies(system, refs[ri], b, depth + 1)? {
                        return Ok(true);
                    }
                    ri += 1;
                }
            }
        }
        Ok(false)
    }

    fn cpp_call_on_non_callable(&mut self, system: &mut System, start: u64) -> Result<bool, Error> {
        let end = self.mark();
        let mut text = Line::new();
        self.cpp_copy(system, start, end, &mut text)?;
        if text.overflow {
            return Ok(false);
        }
        let mut l = super::lisp::Lisp::new();
        let node = match l.read(text.get()) {
            Some(n) => n,
            None => return Ok(false),
        };
        let callee = if l.is(node, b"call") {
            l.nth(node, 1)
        } else if l.shape(node) == super::lisp::Shape::List {
            l.first(node)
        } else {
            return Ok(false);
        };
        if callee == super::lisp::NIL {
            return Ok(false);
        }
        let mut ty = Line::new();
        if !self.cpp_text_type(system, l.bytes(callee), false, &mut ty)? {
            return Ok(false);
        }
        let mut c = Line::new();
        self.canonical_types(ty.get(), &mut c, 0);
        let mut t = super::lisp::Lisp::new();
        let mut tn = match t.read(c.get()) {
            Some(n) => n,
            None => return Ok(false),
        };
        while t.is(tn, b"const") || t.is(tn, b"volatile") {
            tn = t.nth(tn, 1);
        }
        if t.is(tn, b"fn") {
            return Ok(false);
        }
        if t.is(tn, b"ptr") {
            let inner = t.nth(tn, 1);
            if inner != super::lisp::NIL && t.is(inner, b"fn") {
                return Ok(false);
            }
            return Ok(true);
        }
        if t.shape(tn) == super::lisp::Shape::Atom {
            let b = t.bytes(tn);
            if self.cpp.class(b) != NONE {
                let cl = self.cpp.class(b);
                let (m, _) = self.cpp.member(cl, b"operator()");
                return Ok(m == NONE);
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn cpp_clause_holds(
        &mut self,
        system: &mut System,
        t: usize,
        r: Range,
        types: &Line,
        at: &Token,
        trailing: bool,
    ) -> Result<Option<bool>, Error> {
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        let tp = self.cpp.template_at(t);
        let inst = Instance::new(t, *at);
        let row = match self.cpp.push_instance(&inst) {
            Some(r) => r,
            None => {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        let outer = self.cpp.evaluation.unknown;
        let here = self.cpp.namespace;
        let saved_class = self.cpp.class;
        self.cpp.namespace = tp.namespace;
        if tp.owner != NONE {
            self.cpp.class = tp.owner;
        } else if tp.member != NONE {
            self.cpp.class = self.cpp.member_at(tp.member).class;
        }
        let bound = self.bind_types(system, row, types.get(), 0, at);
        let v = match bound {
            Ok(()) if trailing => self.cpp_with_parameters(system, t, r, row, types),
            Ok(()) => self.cpp_evaluate_in(system, r, row),
            Err(e) => Err(e),
        };
        self.cpp.class = saved_class;
        self.cpp.namespace = here;
        self.cpp.evaluation.unknown = outer;
        if self.cpp.instance_count == row + 1 {
            self.cpp.instance_count = row;
        }
        Ok(match v? {
            Some(v) => Some(v.truth()),
            None => None,
        })
    }

    fn cpp_clause_parameters(
        &mut self,
        system: &mut System,
        t: usize,
        types: &Line,
    ) -> Result<(), Error> {
        let tp = self.cpp.template_at(t);
        let sig_range = if tp.signature.1 > tp.signature.0 {
            tp.signature
        } else if tp.member != NONE {
            self.cpp.member_at(tp.member).signature
        } else {
            return Ok(());
        };
        if sig_range.1 <= sig_range.0 {
            return Ok(());
        }
        let mut sig = Line::new();
        self.cpp_get(system, sig_range, &mut sig)?;
        let mut l = super::lisp::Lisp::new();
        let mut a = super::lisp::Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let mut v = Line::new();
        v.put(b"[");
        v.put(types.get());
        v.put(b"]");
        let args = match a.read(v.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = super::choose::first_vector(&l, form);
        if params == super::lisp::NIL {
            return Ok(());
        }
        let mut names = [[0u8; 64]; super::state::PARAMETERS];
        let mut lengths = [0usize; super::state::PARAMETERS];
        let mut i = 0;
        while i < tp.count && i < super::state::PARAMETERS {
            let k = self.pp.spelling(system, tp.parameters[i], &mut names[i])?;
            lengths[i] = if k < 64 { k } else { 64 };
            i += 1;
        }
        let mut out = Line::new();
        out.put(b"[");
        let mut p = l.first(params);
        while p != super::lisp::NIL {
            let (ty, next) = super::lisp::parameter(&l, p);
            if ty != super::lisp::NIL {
                out.put(l.bytes(p));
                out.put(b" ");
                substituted(&l, ty, &names, &lengths, tp.count, &a, args, &mut out);
                out.put(b" ");
            }
            p = next;
        }
        out.put(b"]");
        if out.overflow {
            return Err(self.cpp_long());
        }
        let mut bound = super::lisp::Lisp::new();
        let vector = match bound.read(out.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let depth = self.scope.depth;
        self.cpp_parameter_variables(system, &bound, vector, depth)
    }

    fn cpp_compound_requirement(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.write(system, b"(compound ")?;
        self.expression(system)?;
        self.expect(system, b"}")?;
        if self.cpp_is(b"noexcept") {
            self.advance(system)?;
            self.write(system, b" {:noexcept true}")?;
        }
        if self.is(b"->") {
            self.advance(system)?;
            let c = self.cpp_concept_ahead(system)?;
            if c == NONE {
                self.write(system, b" ")?;
                self.type_name(system)?;
                return self.write(system, b")");
            }
            let tp = self.cpp.template_at(c);
            self.advance(system)?;
            let mut line = Line::new();
            line.put(b" ");
            if self.is(b"<") {
                let mut types = Line::new();
                self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
                line.put(b"(");
                self.cpp_put_item(tp.namespace, tp.name(), &mut line);
                line.put(b" ");
                line.put(types.get());
                line.put(b")");
                if types.overflow {
                    return Err(self.cpp_long());
                }
            } else {
                self.cpp_put_item(tp.namespace, tp.name(), &mut line);
            }
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.cpp_write_line(system, &line)?;
        }
        self.write(system, b")")
    }

    fn cpp_concept_ahead(&mut self, system: &mut System) -> Result<usize, Error> {
        if !self.is_name() {
            return Ok(NONE);
        }
        if self.cpp_namespace_here() == NONE {
            let (w, k) = self.cpp_word();
            let c = self.cpp_expression_template_in(&w[..k], NONE);
            if c == NONE || !self.cpp.template_at(c).concept {
                return Ok(NONE);
            }
            return Ok(c);
        }
        let start = self.cpp_record(system)?;
        let mut within = NONE;
        loop {
            let ns = if within == NONE {
                self.cpp_namespace_here()
            } else if self.is_name() {
                let (w, k) = self.cpp_word();
                self.cpp.namespace_in(within, &w[..k])
            } else {
                NONE
            };
            if ns == NONE {
                break;
            }
            self.advance(system)?;
            if !self.is(b":") {
                break;
            }
            self.advance(system)?;
            if !self.is(b":") {
                break;
            }
            self.advance(system)?;
            within = ns;
        }
        let (w, k) = self.cpp_word();
        let mut c = if self.is_name() {
            self.cpp_expression_template_in(&w[..k], within)
        } else {
            NONE
        };
        if c != NONE && !self.cpp.template_at(c).concept {
            c = NONE;
        }
        if c == NONE {
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
            return Ok(NONE);
        }
        self.cpp_stop();
        Ok(c)
    }

    pub(crate) fn cpp_constrained_choice(
        &mut self,
        system: &mut System,
        t: usize,
        types: &Line,
        at: &Token,
    ) -> Result<usize, Error> {
        let tp = self.cpp.template_at(t);
        let mut any = false;
        let mut i = 0;
        while i < self.cpp.template_count {
            let o = self.cpp.template_at(i);
            any = any || (is_rival(&tp, &o) && constrained(&o));
            i += 1;
        }
        if !any {
            return Ok(t);
        }
        let mut plain = NONE;
        let mut chosen = NONE;
        i = 0;
        while i < self.cpp.template_count {
            let o = self.cpp.template_at(i);
            if is_rival(&tp, &o)
                && (i == t || self.cpp_same_signature(system, t, i)?)
                && self.cpp_constraints_hold(system, i, types, at)?
            {
                if constrained(&o) {
                    if chosen == NONE {
                        chosen = i;
                    } else {
                        let tc = self.cpp.template_at(chosen);
                        if self.cpp_constraints_subsume(system, &o, &tc)?
                            && !self.cpp_constraints_subsume(system, &tc, &o)?
                        {
                            chosen = i;
                        }
                    }
                } else if plain == NONE {
                    plain = i;
                }
            }
            i += 1;
        }
        if chosen != NONE {
            return Ok(chosen);
        }
        if plain != NONE {
            return Ok(plain);
        }
        Err(Error::at(
            b"X006",
            at,
            &[
                if tp.owner == NONE {
                    b"no function template `" as &[u8]
                } else {
                    b"no member template `"
                },
                tp.name(),
                b"` whose constraints these arguments satisfy",
            ],
        ))
    }

    pub(crate) fn cpp_constrained_parameter(
        &mut self,
        system: &mut System,
        tp: &mut Template,
    ) -> Result<bool, Error> {
        let c = self.cpp_concept_ahead(system)?;
        if c == NONE {
            return Ok(false);
        }
        self.cpp_constrained_rest(system, tp, c)
    }

    fn cpp_constrained_rest(
        &mut self,
        system: &mut System,
        tp: &mut Template,
        c: usize,
    ) -> Result<bool, Error> {
        self.advance(system)?;
        let mut extra = Range::new();
        if self.is(b"<") {
            let start = self.cpp_record(system)?;
            self.skip_angles(system)?;
            extra = self.cpp_range(start);
        }
        let i = tp.count;
        self.template_type_name(system, tp)?;
        tp.constraints[i] = c;
        tp.constraint_args[i] = extra;
        Ok(true)
    }

    pub(crate) fn cpp_constraints_hold(
        &mut self,
        system: &mut System,
        t: usize,
        types: &Line,
        at: &Token,
    ) -> Result<bool, Error> {
        let tp = self.cpp.template_at(t);
        let mut args = super::lisp::Lisp::new();
        let mut a = if types.length == 0 {
            super::lisp::NIL
        } else {
            match args.read(types.get()) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            }
        };
        let mut i = 0;
        while i < tp.count && a != super::lisp::NIL {
            let c = tp.constraints[i];
            if c != NONE {
                let mut one = Line::new();
                one.put(args.bytes(a));
                let extra_range = tp.constraint_args[i];
                if !extra_range.is_empty() {
                    let depth =
                        self.cpp_replay(system, extra_range.start, extra_range.end, NONE)?;
                    let mut extra = Line::new();
                    let prev_args_of = self.cpp.arguments_of;
                    self.cpp.arguments_of = c;
                    let res = self.template_arguments(system, super::state::PARAMETERS, &mut extra);
                    self.cpp.arguments_of = prev_args_of;
                    if self.cpp.frame_count > depth {
                        let _ = self.cpp_abandon(system, depth);
                    }
                    res?;
                    if extra.length > 0 {
                        one.put(b" ");
                        one.put(extra.get());
                    }
                }
                match self.cpp_satisfied(system, c, &one, at)? {
                    Some(true) => {}
                    Some(false) => return Ok(false),
                    None => {
                        return Err(self.cpp_not_covered(b"this constrained parameter's concept"));
                    }
                }
            }
            a = args.next(a);
            i += 1;
        }
        let clauses = [tp.requires, tp.trailing];
        let mut k = 0;
        while k < clauses.len() {
            if !clauses[k].is_empty() {
                match self.cpp_clause_holds(system, t, clauses[k], types, at, k == 1)? {
                    Some(true) => {}
                    Some(false) => return Ok(false),
                    None => return Err(self.cpp_not_covered(b"this `requires` clause")),
                }
            }
            k += 1;
        }
        Ok(true)
    }

    pub(crate) fn cpp_constraints_subsume(
        &mut self,
        system: &mut System,
        a: &Template,
        b: &Template,
    ) -> Result<bool, Error> {
        if !constrained(b) {
            return Ok(constrained(a));
        }
        if !constrained(a) {
            return Ok(false);
        }
        let mut i = 0;
        while i < b.count && i < a.count {
            let bc = b.constraints[i];
            if bc != NONE {
                let ac = a.constraints[i];
                if ac == NONE || !self.concept_implies(system, ac, bc, 0)? {
                    return Ok(false);
                }
            }
            i += 1;
        }
        if !b.requires.is_empty() && a.requires.is_empty() {
            return Ok(false);
        }
        if !b.trailing.is_empty() && a.trailing.is_empty() {
            return Ok(false);
        }
        Ok(true)
    }

    fn cpp_drop_trial_instances(&mut self, from: usize, members: usize) -> bool {
        let mut i = from;
        while i < self.cpp.instance_count {
            if self.cpp.instance_at(i).class != NONE {
                return false;
            }
            i += 1;
        }
        self.cpp.instance_count = from;
        self.cpp.member_count = members;
        true
    }

    fn cpp_requirement_holds(
        &mut self,
        system: &mut System,
        params: Range,
        requirement: Range,
        row: usize,
    ) -> Result<bool, Error> {
        let out = self.mark();
        let hoisted = self.hoisted.length();
        let variables = self.cpp.variable_count;
        let instances = self.cpp.instance_count;
        let members = self.cpp.member_count;
        let written_log = self.cpp.written_log_count;
        let active = self.cpp.evaluation.active;
        self.cpp.evaluation.active = false;
        self.scope.enter(&self.t)?;
        let mut read = Ok(());
        let trial_sfinae = self.cpp.sfinae;
        self.cpp.sfinae = true;
        if !params.is_empty() {
            read = self.cpp_trial(system, params, row, false);
            if read.is_ok() {
                read = self.cpp_trial_variables(system, out);
            }
        }
        if read.is_ok() {
            let trial = self.cpp.trial;
            self.cpp.trial = true;
            read = self.cpp_trial(system, requirement, row, true);
            self.cpp.trial = trial;
        }
        self.cpp.sfinae = trial_sfinae;
        let left = self.scope.leave(system);
        self.cpp.variable_count = variables;
        let dropped = self.cpp_drop_trial_instances(instances, members);
        self.cpp.evaluation.active = active;
        self.out.truncate(out);
        if dropped {
            let mut wj = self.cpp.written_log_count;
            while wj > written_log {
                wj -= 1;
                let mi = self.cpp.written_members[wj] as usize;
                if mi < members {
                    let mut m = self.cpp.member_at(mi);
                    m.written = false;
                    self.cpp.set_member(mi, &m);
                }
            }
            self.cpp.written_log_count = written_log;
            self.hoisted.truncate(hoisted);
        }
        left?;
        match read {
            Ok(()) => Ok(true),
            Err(e) if e.code == b"X005" => {
                self.eval_unknown(b"a requirement the parse pass cannot answer");
                Ok(true)
            }
            Err(e) if e.code == b"X006" => Ok(false),
            Err(e) => Err(e),
        }
    }

    fn cpp_requirements(&mut self, system: &mut System) -> Result<(), Error> {
        if self.is(b"(") {
            self.advance(system)?;
            if !self.is(b")") {
                self.parameter_type_list(system)?;
            }
            if !self.is(b")") {
                return Err(self.expected(b"`)`"));
            }
            self.advance(system)?;
        }
        self.write(system, b"]")?;
        if !self.is(b"{") {
            return Err(self.expected(b"`{` after a requires-expression's parameters"));
        }
        self.advance(system)?;
        while !self.is(b"}") {
            if self.t.kind == crate::lex::kind::Kind::End {
                return Err(self.expected(b"`}`"));
            }
            self.write(system, b" ")?;
            if self.is(b"{") {
                self.cpp_compound_requirement(system)?;
            } else if self.cpp_is(b"typename") {
                self.advance(system)?;
                self.write(system, b"(type ")?;
                self.type_name(system)?;
                self.write(system, b")")?;
            } else if self.cpp_is(b"requires") {
                self.advance(system)?;
                self.write(system, b"(nested ")?;
                self.expression(system)?;
                self.write(system, b")")?;
            } else {
                self.expression(system)?;
            }
            if !self.is(b";") {
                return Err(self.expected(b"`;` after a requirement"));
            }
            self.advance(system)?;
        }
        Ok(())
    }

    pub(crate) fn cpp_requires_clause(&mut self, system: &mut System) -> Result<Range, Error> {
        self.advance(system)?;
        let start = self.cpp_record(system)?;
        let r = self.cpp_skip_constraint(system);
        let range = self.cpp_range(start);
        r?;
        Ok(range)
    }

    pub(crate) fn cpp_requires_expression(&mut self, system: &mut System) -> Result<(), Error> {
        if !self.cpp.dependent {
            let start = self.cpp_record(system)?;
            let eval = self.eval_requires(system, true);
            if let Ok(v) = eval
                && self.cpp.evaluation.unknown.is_none()
            {
                self.cpp_stop();
                return self.write(system, if v.truth() { b"true" } else { b"false" });
            }
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, NONE)?;
        }
        self.advance(system)?;
        self.write(system, b"(requires [")?;
        self.scope.enter(&self.t)?;
        let r = self.cpp_requirements(system);
        let left = self.scope.leave(system);
        r?;
        left?;
        self.expect(system, b"}")?;
        self.write(system, b")")
    }

    pub(crate) fn cpp_same_constraints(
        &mut self,
        system: &mut System,
        a: &Template,
        b: &Template,
    ) -> Result<bool, Error> {
        Ok(a.constraints == b.constraints
            && self.cpp_same_tokens(system, a.requires, b.requires)?
            && self.cpp_same_tokens(system, a.trailing, b.trailing)?)
    }

    fn cpp_same_tokens(&mut self, system: &mut System, a: Range, b: Range) -> Result<bool, Error> {
        let (mut x, mut y) = (a.start, b.start);
        let mut first = [0u8; 256];
        let kept = self.cpp_keep_spelling();
        let mut same = true;
        while same && x < a.end && y < b.end {
            let (s, nx) = self.cpp_load(system, x)?;
            let n = if s.length < 256 { s.length } else { 256 };
            first[..n].copy_from_slice(&self.pp.text[..n]);
            let (t, ny) = self.cpp_load(system, y)?;
            same = t.kind == s.kind && t.length == s.length && self.pp.text[..n] == first[..n];
            x = nx;
            y = ny;
        }
        self.cpp_restore_spelling(&kept);
        Ok(same && x >= a.end && y >= b.end)
    }

    pub(crate) fn cpp_satisfied(
        &mut self,
        system: &mut System,
        c: usize,
        types: &Line,
        at: &Token,
    ) -> Result<Option<bool>, Error> {
        Ok(match self.cpp_template_value(system, c, types, at)? {
            Some(v) => Some(v.truth()),
            None => None,
        })
    }

    fn cpp_skip_angles(&mut self, system: &mut System) -> Result<(), Error> {
        let mut depth = 0usize;
        loop {
            if self.t.kind == crate::lex::kind::Kind::End {
                return Err(self.expected(b"`>`"));
            }
            if self.is(b"<") {
                depth += 1;
            } else if self.is(b">") {
                depth -= 1;
            } else if self.is(b">>") {
                depth = depth.saturating_sub(2);
            } else if self.is(b"(") {
                self.advance(system)?;
                self.cpp_skip_until(system, b")", b")")?;
            }
            self.advance(system)?;
            if depth == 0 {
                return Ok(());
            }
        }
    }

    fn cpp_skip_constraint(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            if self.is(b"(") {
                self.advance(system)?;
                self.cpp_skip_until(system, b")", b")")?;
                self.advance(system)?;
            } else if self.cpp_is(b"requires") {
                self.advance(system)?;
                if self.is(b"(") {
                    self.advance(system)?;
                    self.cpp_skip_until(system, b")", b")")?;
                    self.advance(system)?;
                }
                self.expect(system, b"{")?;
                self.cpp_skip_until(system, b"}", b"}")?;
                self.advance(system)?;
            } else if self.is_name() || self.is(b":") {
                while self.is_name() || self.is(b":") {
                    self.advance(system)?;
                }
                if self.is(b"<") {
                    self.cpp_skip_angles(system)?;
                }
            } else {
                return Err(self.expected(b"a constraint after `requires`"));
            }
            if !(self.is(b"&&") || self.is(b"||")) {
                return Ok(());
            }
            self.advance(system)?;
        }
    }

    pub(crate) fn cpp_template_value(
        &mut self,
        system: &mut System,
        c: usize,
        types: &Line,
        at: &Token,
    ) -> Result<Option<Value>, Error> {
        if self.cpp.dependent && self.cpp_names_parameter(system, types.get())? {
            return Ok(None);
        }
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        let tp = self.cpp.template_at(c);
        let mut filled = Line::new();
        filled.put(types.get());
        let mut count = 0usize;
        if !types.get().is_empty() {
            let mut l = super::lisp::Lisp::new();
            if let Some(mut a) = l.read(types.get()) {
                while a != super::lisp::NIL {
                    count += 1;
                    a = l.next(a);
                }
            }
        }
        if count < tp.count && tp.pack == NONE {
            let drow = self.cpp_defaults(system, c, count, &mut filled, at)?;
            if self.cpp.instance_count == drow + 1 {
                self.cpp.instance_count = drow;
            }
        }
        let chosen = if tp.variable {
            self.cpp_variable_special(system, c, &filled)?
        } else {
            c
        };
        let ctp = self.cpp.template_at(chosen);
        let inst = Instance::new(chosen, *at);
        let row = match self.cpp.push_instance(&inst) {
            Some(r) => r,
            None => {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        let outer = self.cpp.evaluation.unknown;
        let here = self.cpp.namespace;
        let here_class = self.cpp.class;
        self.cpp.namespace = ctp.namespace;
        if ctp.owner != NONE {
            self.cpp.class = ctp.owner;
        }
        let bound = if chosen == c {
            self.bind_types(system, row, filled.get(), 0, at)
        } else {
            Ok(())
        };
        let v = match bound {
            Ok(()) => self.cpp_evaluate_in(system, ctp.tokens, row),
            Err(e) => Err(e),
        };
        self.cpp.namespace = here;
        self.cpp.class = here_class;
        self.cpp.evaluation.unknown = outer;
        if self.cpp.instance_count == row + 1 {
            self.cpp.instance_count = row;
        }
        let v = match v? {
            Some(v) => v,
            None => return Ok(None),
        };
        if !ctp.variable {
            return Ok(Some(v));
        }
        let mut ty = Line::new();
        self.cpp_get(system, ctp.signature, &mut ty)?;
        Ok(Some(self.cpp_converted(system, v, ty.get())?))
    }

    pub(crate) fn cpp_trailing_requires(&mut self, system: &mut System) -> Result<(), Error> {
        let r = self.cpp_requires_clause(system)?;
        self.cpp.trailing = r;
        Ok(())
    }

    fn cpp_trial(
        &mut self,
        system: &mut System,
        r: Range,
        row: usize,
        requirement: bool,
    ) -> Result<(), Error> {
        let frames = self.cpp.frame_count;
        let floor = self.cpp_bounded(system, r, row)?;
        self.cpp.trial_unknown = false;
        let read = if !requirement {
            self.parameter_type_list(system)
        } else if self.is(b"{") {
            self.cpp_trial_compound(system)
        } else if self.cpp_is(b"typename") {
            match self.advance(system) {
                Ok(()) => self.type_name(system),
                Err(e) => Err(e),
            }
        } else if self.cpp_is(b"requires") {
            self.cpp_trial_nested(system)
        } else {
            self.expression(system)
        };
        let failed = read.is_err();
        let end = self.cpp_bounded_end(system, floor, !failed, b"a requirement");
        if failed && self.cpp.frame_count > frames {
            self.cpp_abandon(system, frames + 1)?;
        }
        read?;
        end
    }

    fn cpp_trial_cannot(&mut self, what: &[u8]) -> Error {
        self.cpp.trial_unknown = true;
        self.cpp_not_covered(what)
    }

    fn cpp_trial_compound(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        let start = self.mark();
        self.expression(system)?;
        self.expect(system, b"}")?;
        if self.cpp_is(b"noexcept") {
            return Err(self.cpp_trial_cannot(b"a `noexcept` compound requirement"));
        }
        if !self.is(b"->") {
            return Ok(());
        }
        let mut types = Line::new();
        if self
            .cpp_expression_type(system, start, true, &mut types)
            .is_err()
        {
            if self.cpp_call_on_non_callable(system, start)? {
                return Err(Error::at(
                    b"X006",
                    &self.t,
                    &[b"a compound requirement calls a non-callable expression"],
                ));
            }
            return Err(self.cpp_trial_cannot(b"the type of a compound requirement's expression"));
        }
        if super::lambdas::contains(types.get(), b"__auto_") {
            return Err(self.cpp_trial_cannot(b"the type of a compound requirement's expression"));
        }
        if self.cpp_written_lvalue(system, start)? {
            let end = self.mark();
            let mut expr_text = Line::new();
            self.cpp_copy(system, start, end, &mut expr_text)?;
            let mut el = super::lisp::Lisp::new();
            let mut recovered = Line::new();
            if let Some(en) = el.read(expr_text.get())
                && el.is(en, b"deref")
                && el.nth(en, 1) != super::lisp::NIL
            {
                let mut inner_ty = Line::new();
                if self.written_type(system, &el, el.nth(en, 1), &mut inner_ty, 0)?
                    && inner_ty.get().starts_with(b"(lease ")
                {
                    recovered.put(inner_ty.get());
                }
            }
            if recovered.length > 0 {
                types = recovered;
            } else if !types.get().starts_with(b"(lease ") {
                let mut wrapped = Line::new();
                if types.get().starts_with(b"(const ") && types.get().ends_with(b")") {
                    wrapped.put(b"(lease read ");
                    wrapped.put(&types.get()[7..types.length - 1]);
                    wrapped.put(b")");
                } else {
                    wrapped.put(b"(lease write ");
                    wrapped.put(types.get());
                    wrapped.put(b")");
                }
                types = wrapped;
            }
        }
        self.advance(system)?;
        let c = self.cpp_concept_ahead(system)?;
        if c == NONE {
            return Err(self.cpp_trial_cannot(b"a compound requirement's `->` without a concept"));
        }
        let at = self.t;
        self.advance(system)?;
        if self.is(b"<") {
            let mut rest = Line::new();
            self.template_arguments(system, super::state::PARAMETERS, &mut rest)?;
            types.put(b" ");
            types.put(rest.get());
        }
        if types.overflow {
            return Err(self.cpp_long());
        }
        match self.cpp_satisfied(system, c, &types, &at)? {
            Some(true) => Ok(()),
            Some(false) => Err(Error::at(
                b"X006",
                &at,
                &[b"a compound requirement whose type-constraint does not hold"],
            )),
            None => Err(self.cpp_trial_cannot(b"a compound requirement's type-constraint")),
        }
    }

    fn cpp_trial_nested(&mut self, system: &mut System) -> Result<(), Error> {
        self.advance(system)?;
        self.cpp.evaluation.active = true;
        let v = self.eval_assignment(system, true);
        self.cpp.evaluation.active = false;
        if self.cpp.evaluation.unknown.is_some() {
            return Err(self.cpp_trial_cannot(b"a nested requirement the parse pass cannot answer"));
        }
        if v?.truth() {
            return Ok(());
        }
        Err(Error::at(
            b"X006",
            &self.t,
            &[b"a nested requirement that does not hold"],
        ))
    }

    fn cpp_trial_variables(&mut self, system: &mut System, out: u64) -> Result<(), Error> {
        let mut line = Line::new();
        line.put(b"[");
        let end = self.mark();
        self.cpp_copy(system, out, end, &mut line)?;
        line.put(b"]");
        let mut l = super::lisp::Lisp::new();
        let params = match l.read(line.get()) {
            Some(f) if !line.overflow => f,
            _ => return Err(self.cpp_long()),
        };
        let depth = self.scope.depth;
        self.cpp_parameter_variables(system, &l, params, depth)
    }

    pub(crate) fn cpp_variable_special(
        &mut self,
        _system: &mut System,
        primary: usize,
        types: &Line,
    ) -> Result<usize, Error> {
        let mut i = 0;
        while i < self.cpp.template_count {
            let t = self.cpp.template_at(i);
            if t.variable && t.primary == primary && t.pattern() == types.get() {
                return Ok(i);
            }
            i += 1;
        }
        Ok(primary)
    }

    fn cpp_with_parameters(
        &mut self,
        system: &mut System,
        t: usize,
        r: Range,
        row: usize,
        types: &Line,
    ) -> Result<Option<Value>, Error> {
        let variables = self.cpp.variable_count;
        self.scope.enter(&self.t)?;
        let outer = self.cpp.clause_parameters;
        let v = match self.cpp_clause_parameters(system, t, types) {
            Ok(()) => {
                self.cpp.clause_parameters = true;
                let v = self.cpp_evaluate_in(system, r, row);
                self.cpp.clause_parameters = outer;
                v
            }
            Err(e) => Err(e),
        };
        let left = self.scope.leave(system);
        self.cpp.variable_count = variables;
        let v = v?;
        left?;
        Ok(v)
    }

    #[allow(dead_code)]
    pub(crate) fn cpp_write_normalized_constraint(
        &mut self,
        system: &mut System,
        expr: &[u8],
    ) -> Result<(), Error> {
        let mut l = super::lisp::Lisp::new();
        let node = match l.read(expr) {
            Some(n) => n,
            None => return self.write(system, expr),
        };
        let mut out = Line::new();
        normalize_node(&l, node, &mut out);
        if out.overflow {
            return self.write(system, expr);
        }
        self.cpp_write_line(system, &out)
    }

    fn cpp_written_lvalue(&mut self, system: &mut System, start: u64) -> Result<bool, Error> {
        let end = self.mark();
        let mut text = Line::new();
        self.cpp_copy(system, start, end, &mut text)?;
        let w = text.get();
        let mut i = 0;
        while i < w.len() && w[i] == b' ' {
            i += 1;
        }
        let mut w = &w[i..];
        if w.starts_with(b"^{") {
            let mut j = 1usize;
            let mut d = 0usize;
            while j < w.len() {
                if w[j] == b'{' {
                    d += 1;
                } else if w[j] == b'}' {
                    d -= 1;
                    if d == 0 {
                        j += 1;
                        break;
                    }
                }
                j += 1;
            }
            while j < w.len() && w[j] == b' ' {
                j += 1;
            }
            w = &w[j..];
        }
        if w.is_empty() {
            return Ok(false);
        }
        if w[0] == b'(' {
            return Ok(w.starts_with(b"(field ")
                || w.starts_with(b"(deref ")
                || w.starts_with(b"(index "));
        }
        Ok(!(w[0].is_ascii_digit()
            || w[0] == b'-'
            || w[0] == b'"'
            || w.starts_with(b"true")
            || w.starts_with(b"false")))
    }

    pub(crate) fn eval_requires(
        &mut self,
        system: &mut System,
        live: bool,
    ) -> Result<Value, Error> {
        let row = if self.cpp.frame_count > 0 {
            self.cpp.frames[self.cpp.frame_count - 1].instance
        } else {
            NONE
        };
        self.advance(system)?;
        let mut params = Range::new();
        if self.is(b"(") {
            self.advance(system)?;
            if !self.is(b")") {
                let start = self.cpp_record(system)?;
                let r = self.cpp_skip_until(system, b")", b")");
                params = self.cpp_range(start);
                r?;
            }
            self.advance(system)?;
        }
        self.expect(system, b"{")?;
        let mut all = true;
        while !self.is(b"}") {
            let start = self.cpp_record(system)?;
            let r = self.cpp_skip_until(system, b";", b";");
            let requirement = self.cpp_range(start);
            r?;
            self.advance(system)?;
            if live && all {
                all = self.cpp_requirement_holds(system, params, requirement, row)?;
            }
        }
        self.advance(system)?;
        Ok(Value::boolean(all))
    }

    pub(crate) fn expression_template(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
        kind: &[u8],
    ) -> Result<(), Error> {
        let mut line = Line::new();
        line.put(b"(template ");
        self.cpp_put_item(tp.namespace, tp.name(), &mut line);
        line.put(kind);
        if self.cpp_generic_or_text(system, tp, t, &line)? {
            return Ok(());
        }
        let what: &[u8] = if tp.variable {
            b"this initializer"
        } else {
            b"this constraint"
        };
        self.bodiless_rest(system, tp, what, &mut line)?;
        self.cpp_warn(
            b"W017",
            &tp.token,
            &[
                if tp.variable {
                    b"variable template `" as &[u8]
                } else {
                    b"concept `"
                },
                tp.name(),
                b"` is written without its expression: ",
                what,
                b" has no LISP form yet",
            ],
        );
        self.cpp_write_line(system, &line)
    }

    pub(crate) fn generic_concept(
        &mut self,
        system: &mut System,
        tp: &Template,
        row: usize,
    ) -> Result<(), Error> {
        self.cpp.instance = row;
        if tp.variable {
            let mut ty = Line::new();
            self.cpp_get(system, tp.signature, &mut ty)?;
            self.write(system, b"(the ")?;
            self.cpp_write_line(system, &ty)?;
            self.write(system, b" ")?;
        }
        let floor = self.cpp_bounded(system, tp.tokens, row)?;
        let read = self.assignment_expression(system);
        let end = self.cpp_bounded_end(system, floor, read.is_ok(), b"a template's expression");
        read?;
        end?;
        if tp.variable {
            self.write(system, b")")?;
        }
        Ok(())
    }

    pub(crate) fn variable_id(&mut self, system: &mut System, v: usize) -> Result<(), Error> {
        let m = self.mark();
        let at = self.t;
        let tp = self.cpp.template_at(v);
        self.advance(system)?;
        if !self.is(b"<") {
            return Err(self.expected(b"`<` after a variable template's name"));
        }
        let mut types = Line::new();
        self.cpp.arguments_of = v;
        self.template_arguments(system, super::state::PARAMETERS, &mut types)?;
        if self.dependent_arguments(system, types.get())? {
            let mut line = Line::new();
            line.put(b"(instance ");
            self.cpp_put_item(tp.namespace, tp.name(), &mut line);
            line.put(b" ");
            line.put(types.get());
            line.put(b")");
            if types.overflow {
                return Err(self.cpp_long());
            }
            return self.cpp_write_line(system, &line);
        }
        let chosen = self.cpp_variable_special(system, v, &types)?;
        let ctp = self.cpp.template_at(chosen);
        let mut sig = Line::new();
        self.cpp_get(system, ctp.signature, &mut sig)?;
        let mut subst = Line::new();
        if chosen == v {
            let mut al = super::lisp::Lisp::new();
            if let Some(first) = al.read(types.get()) {
                let _ = self.instance_signature(system, sig.get(), &ctp, &al, first, &mut subst);
            }
        }
        let sig_src = if subst.length > 0 && !subst.overflow {
            subst.get()
        } else {
            sig.get()
        };
        let mut realised = Line::new();
        if super::declarations::find(sig_src, b"(instance ").is_some()
            && self.realise(system, sig_src, &mut realised, &at).is_ok()
            && !realised.overflow
        {
        } else {
            realised.clear();
            realised.put(sig_src);
        }
        let mut canon = Line::new();
        self.canonical_types(realised.get(), &mut canon, 0);
        let cb = canon.get();
        let inner = if cb.starts_with(b"(const ") && cb.ends_with(b")") {
            &cb[7..cb.len() - 1]
        } else {
            cb
        };
        let mut cls = self.cpp.class(inner);
        if cls == NONE {
            let rb = realised.get();
            let rinner = if rb.starts_with(b"(const ") && rb.ends_with(b")") {
                &rb[7..rb.len() - 1]
            } else {
                rb
            };
            cls = self.cpp.class(rinner);
        }
        let value = if cls != NONE {
            None
        } else {
            self.cpp_template_value(system, v, &types, &at)?
        };
        let value = match value {
            Some(val) => val,
            None => {
                let inst = Instance::new(chosen, at);
                let row = match self.cpp.push_instance(&inst) {
                    Some(r) => r,
                    None => {
                        return Err(Error::at(
                            b"R010",
                            &at,
                            &[b"too many template instances (INSTANCES)"],
                        ));
                    }
                };
                let here_ns = self.cpp.namespace;
                let here_cls = self.cpp.class;
                self.cpp.namespace = ctp.namespace;
                if ctp.owner != NONE {
                    self.cpp.class = ctp.owner;
                }
                let bound = if chosen == v {
                    self.bind_types(system, row, types.get(), 0, &at)
                } else {
                    Ok(())
                };
                let res = match bound {
                    Ok(()) => {
                        let floor = self.cpp_bounded(system, ctp.tokens, row)?;
                        let r = if cls != NONE && self.is(b"{") {
                            self.cpp_temporary_object_args(system, m, cls)
                        } else {
                            self.assignment_expression(system)
                        };
                        let end = self.cpp_bounded_end(
                            system,
                            floor,
                            r.is_ok(),
                            b"a variable template's initializer",
                        );
                        r?;
                        end
                    }
                    Err(e) => Err(e),
                };
                self.cpp.namespace = here_ns;
                self.cpp.class = here_cls;
                if self.cpp.instance_count == row + 1 {
                    self.cpp.instance_count = row;
                }
                return res;
            }
        };
        let mut line = Line::new();
        if value.bits == 1 {
            line.put(if value.v != 0 { b"true" } else { b"false" });
        } else {
            line.put(b"(the ");
            let mut sig_raw = Line::new();
            self.cpp_get(system, ctp.signature, &mut sig_raw)?;
            let sb = sig_raw.get();
            let sb_inner = if sb.starts_with(b"(const ") && sb.ends_with(b")") {
                &sb[7..sb.len() - 1]
            } else {
                sb
            };
            let mut substituted = false;
            if chosen == v
                && let Ok(ps) = self.params(system, chosen)
            {
                let mut args = super::lisp::Lisp::new();
                if let Some(mut a) = args.read(types.get()) {
                    let mut pi = 0usize;
                    while a != super::lisp::NIL && pi < ps.count {
                        if &ps.names[pi][..ps.lengths[pi]] == sb_inner {
                            line.put(args.bytes(a));
                            substituted = true;
                            break;
                        }
                        a = args.next(a);
                        pi += 1;
                    }
                }
            }
            if !substituted {
                line.put(sb);
            }
            line.put(b" ");
            if value.v < 0 {
                line.put(b"-");
                line.number((-value.v) as u64);
            } else {
                line.number(value.v as u64);
            }
            line.put(b")");
        }
        self.cpp_write_line(system, &line)
    }
}

pub(crate) fn constrained(tp: &Template) -> bool {
    if !tp.requires.is_empty() || !tp.trailing.is_empty() {
        return true;
    }
    let mut i = 0;
    while i < tp.count {
        if tp.constraints[i] != NONE {
            return true;
        }
        i += 1;
    }
    false
}

fn is_rival(tp: &Template, o: &Template) -> bool {
    !o.class
        && !o.concept
        && !o.variable
        && o.member_of == NONE
        && o.owner == tp.owner
        && o.specialises == NONE
        && o.expanded_from == NONE
        && o.pack == NONE
        && tp.pack == NONE
        && o.count == tp.count
        && o.namespace == tp.namespace
        && o.name() == tp.name()
}

#[allow(dead_code)]
fn normalize_node(l: &super::lisp::Lisp, n: usize, out: &mut Line) {
    if n == super::lisp::NIL {
        return;
    }
    if l.is(n, b"and") {
        let a = l.nth(n, 1);
        let b = l.nth(n, 2);
        if a != super::lisp::NIL && b != super::lisp::NIL {
            out.put(b"(concept-and ");
            normalize_node(l, a, out);
            out.put(b" ");
            normalize_node(l, b, out);
            out.put(b")");
            return;
        }
    }
    if l.is(n, b"or") {
        let a = l.nth(n, 1);
        let b = l.nth(n, 2);
        if a != super::lisp::NIL && b != super::lisp::NIL {
            out.put(b"(concept-or ");
            normalize_node(l, a, out);
            out.put(b" ");
            normalize_node(l, b, out);
            out.put(b")");
            return;
        }
    }
    out.put(b"(concept-atomic ");
    out.put(l.bytes(n));
    out.put(b")");
}

#[allow(clippy::too_many_arguments)]
fn substituted(
    l: &super::lisp::Lisp,
    n: usize,
    names: &[[u8; 64]; super::state::PARAMETERS],
    lengths: &[usize; super::state::PARAMETERS],
    count: usize,
    a: &super::lisp::Lisp,
    args: usize,
    out: &mut Line,
) {
    if l.shape(n) != super::lisp::Shape::List {
        let word = l.bytes(n);
        let mut i = 0;
        let mut arg = a.first(args);
        while i < count && i < super::state::PARAMETERS && arg != super::lisp::NIL {
            if &names[i][..lengths[i]] == word {
                out.put(a.bytes(arg));
                return;
            }
            arg = a.next(arg);
            i += 1;
        }
        out.put(word);
        return;
    }
    out.put(b"(");
    let mut c = l.first(n);
    let mut first = true;
    while c != super::lisp::NIL {
        if !first {
            out.put(b" ");
        }
        substituted(l, c, names, lengths, count, a, args, out);
        first = false;
        c = l.next(c);
    }
    out.put(b")");
}
