// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::origin::Origin;
use cap_common::facts::source::Source;
use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::token::{NO_NAME, Token};
use crate::parse::name::Name;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::lisp::{Lisp, NIL, Shape};
use super::mangle::Mangler;
use super::state::{
    BINDINGS, Binding, CLASSES, Class, INSTANCES, Instance, NAME, NONE, PARAMETERS, Range,
    TEMPLATES, TYPE, Template, keep,
};
use super::support::{Line, references};

pub const EXPLICIT_ARGS: &[u8] = b"^{:cpp/explicit-args true} ";
pub const INSTANCE_HEAD: &[u8] = b"(instance ";
pub const MATCHES: usize = 32;
pub const MEMBER_AND_HEAD: &[u8] = b"(member-and ";
pub const MEMBER_NOT_HEAD: &[u8] = b"(member-not ";
pub const MEMBER_OR_HEAD: &[u8] = b"(member-or ";
pub const MEMBER_VALUE_HEAD: &[u8] = b"(member-value ";
const SPELLED: usize = 400;

pub(crate) struct Params {
    pub(crate) names: [[u8; NAME]; PARAMETERS],
    pub(crate) lengths: [usize; PARAMETERS],
    pub(crate) count: usize,
    pub(crate) bound: [usize; PARAMETERS],
    pub(crate) pack_param: usize,
    pub(crate) pack_nodes: [usize; PARAMETERS],
    pub(crate) pack_count: usize,
    pub(crate) pack2_param: usize,
    pub(crate) pack2_nodes: [usize; PARAMETERS],
    pub(crate) pack2_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Rest {
    Function,
    Variable,
    Other,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Skip {
    Template,
    Plain,
    Typedef,
    Alias,
    Class,
}

impl Params {
    pub(crate) fn index(&self, word: &[u8]) -> usize {
        let mut i = 0;
        while i < self.count {
            if &self.names[i][..self.lengths[i]] == word {
                return i;
            }
            i += 1;
        }
        NONE
    }
}

impl Parser {
    pub fn class_template(&mut self, system: &mut System, mut tp: Template) -> Result<(), Error> {
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        self.cpp_class_attributes(system)?;
        if !self.is_name() {
            self.cpp_stop();
            return Err(self.cpp_not_covered(b"unnamed class templates"));
        }
        let at = self.t;
        let (w, n) = self.cpp_word();
        if !keep(&mut tp.name, &mut tp.length, &w[..n]) {
            self.cpp_stop();
            return Err(Error::at(b"R010", &at, &[b"template name too long"]));
        }
        self.advance(system)?;
        let mut pat_range = Range::new();
        if self.is(b"<") {
            let ps = self.cpp.last;
            if let Err(e) = self.skip_angles(system) {
                self.cpp_stop();
                return Err(e);
            }
            pat_range = Range {
                start: ps,
                end: self.cpp.last,
            };
        } else if tp.count == 0 {
            self.cpp_stop();
            return Err(self.expected(b"`<` after the name of an explicit specialisation"));
        }
        let mut depth = 0u32;
        let mut body = false;
        let last = loop {
            if self.t.kind == Kind::End {
                self.cpp_stop();
                return Err(self.expected(b"the end of the class template"));
            }
            let t = self.t;
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"]]") {
                depth = depth.saturating_sub(2);
            } else if self.is(b"{") || self.is(b"(") || self.is(b"[") {
                body = body || self.is(b"{");
                depth += 1;
            } else if (self.is(b"}") || self.is(b")") || self.is(b"]")) && depth > 0 {
                depth -= 1;
            } else if self.is(b";") && depth == 0 {
                self.advance(system)?;
                break t;
            }
            self.advance(system)?;
        };
        tp.tokens = self.cpp_range(start);
        if !pat_range.is_empty() {
            let resume = self.cpp_resume_point(system)?;
            let floor = self.cpp_bounded(system, pat_range, NONE)?;
            let res = self.specialisation_pattern(system, &mut tp, &at);
            self.cpp.floor = floor;
            self.cpp_back_to(system, &resume)?;
            res?;
            tp.pattern_tokens = pat_range;
        }
        tp.end = last.offset + last.length as u64;
        tp.class = true;
        tp.defined = body;
        if tp.primary != NONE {
            return self.specialisation(system, tp, &at);
        }
        let existing = if tp.owner != NONE {
            self.cpp.member_class_template(tp.owner, tp.name())
        } else {
            self.cpp.class_template_in(self.cpp.namespace, tp.name())
        };
        let row = if existing == NONE {
            self.cpp.template_count
        } else {
            existing
        };
        if existing == NONE {
            self.declare(system, tp.name(), NO_NAME, true)?;
            if self.cpp.push_template(&tp).is_none() {
                return Err(Error::at(b"R010", &at, &[b"too many templates"]));
            }
        } else if body {
            let ex = self.cpp.template_at(existing);
            if ex.defined {
                return Err(Error::at(
                    b"X006",
                    &at,
                    &[b"redefinition of class template `", tp.name(), b"`"],
                ));
            }
            let mut i = 0;
            while i < tp.count {
                if tp.defaults[i].is_empty() {
                    tp.defaults[i] = ex.defaults[i];
                }
                i += 1;
            }
            self.cpp.set_template(existing, &tp);
        }
        if tp.owner != NONE {
            return Ok(());
        }
        self.template_generic(system, &tp, row)
    }

    pub fn default_argument(&mut self, system: &mut System) -> Result<Range, Error> {
        let start = self.cpp_record(system)?;
        let mut parens = 0u32;
        let mut angles = 0u32;
        let mut prev_template = false;
        let mut saw_template_kw = false;
        loop {
            if self.t.kind == Kind::End {
                self.cpp_stop();
                return Err(self.expected(b"the end of a default template argument"));
            }
            if parens == 0 && angles == 0 && (self.is(b",") || self.is(b">") || self.is(b">>")) {
                break;
            }
            let word_is_template = if self.t.kind == Kind::TypedefName {
                true
            } else if self.t.kind == Kind::Identifier {
                let w = self.text();
                saw_template_kw
                    || w == b"template"
                    || w == b"static_cast"
                    || w == b"reinterpret_cast"
                    || w == b"const_cast"
                    || w == b"dynamic_cast"
                    || self.cpp.class_template(w) != NONE
                    || self.cpp.type_template(w, true) != NONE
                    || self.cpp.variable_template(w) != NONE
                    || self.cpp.concept(w) != NONE
                    || self.cpp.template(w) != NONE
                    || self.cpp.any_type_template_named(w, false) != NONE
                    || self.cpp.any_type_template_named(w, true) != NONE
                    || self.cpp_is_poisoned(w)
                    || self.cpp.is_left_out_any(w)
                    || self.cpp.any_member_template_named(w)
                    || (self.cpp.class != NONE
                        && (self.cpp.member_class_template(self.cpp.class, w) != NONE
                            || self.cpp.member_alias_template(self.cpp.class, w) != NONE
                            || self.cpp.static_member_template(self.cpp.class, w) != NONE))
            } else {
                false
            };
            let next_saw_template_kw =
                self.t.kind == Kind::Identifier && self.text() == b"template";
            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                parens += 1;
            } else if (self.is(b")") || self.is(b"]") || self.is(b"}")) && parens > 0 {
                parens -= 1;
            } else if parens == 0 && (self.is(b">>") || self.is(b">>=")) {
                if angles == 1 && self.is(b">>") {
                    let like = self.t;
                    let before = self.cpp_stop();
                    let new_start = self.cpp.tokens()?.length();
                    let mut pos = start;
                    while pos < before {
                        let (tok, next) = self.cpp_load_kept(system, pos)?;
                        let len = (next - pos) as usize;
                        let mut buf = [0u8; 256];
                        if len <= buf.len() {
                            self.cpp.tokens()?.copy(system, pos, &mut buf[..len])?;
                            self.cpp.tokens()?.add(system, &buf[..len])?;
                        } else {
                            let _ = tok;
                            let mut rem = len;
                            let mut off = pos;
                            while rem > 0 {
                                let k = rem.min(buf.len());
                                self.cpp.tokens()?.copy(system, off, &mut buf[..k])?;
                                self.cpp.tokens()?.add(system, &buf[..k])?;
                                off += k as u64;
                                rem -= k;
                            }
                        }
                        pos = next;
                    }
                    self.cpp_save_punctuator(system, &like, b">")?;
                    let new_end = self.cpp.tokens()?.length();
                    self.t.length = 1;
                    self.t.column += 1;
                    self.pp.text[0] = b'>';
                    return Ok(Range {
                        start: new_start,
                        end: new_end,
                    });
                }
                if angles < 2 {
                    self.cpp_stop();
                    return Err(self.cpp_not_covered(
                        b"a default template argument ending in `>>` (write `> >`)",
                    ));
                }
                angles -= 2;
            } else if parens == 0 && self.is(b"<") && prev_template {
                angles += 1;
            } else if parens == 0 && self.is(b">") && angles > 0 {
                angles -= 1;
            }
            prev_template = word_is_template;
            saw_template_kw = next_saw_template_kw;
            self.advance(system)?;
        }
        Ok(self.cpp_range(start))
    }

    pub fn function_specialisation(
        &mut self,
        system: &mut System,
        mut tp: Template,
    ) -> Result<(), Error> {
        let (range, last, defined) = self.save_declaration_body(system)?;
        tp.tokens = range;
        tp.end = last.offset + last.length as u64;
        tp.defined = defined;
        let outer = self.cpp.instance;
        self.cpp.instance = NONE;
        self.cpp.special_member = NONE;
        self.cpp_replay(system, range.start, range.end, NONE)?;
        self.cpp.specialising = true;
        let result = self.external_declaration(system);
        self.cpp.specialising = false;
        let row = self.cpp.instance;
        self.cpp.instance = outer;
        let member = self.cpp.special_member;
        self.cpp.special_member = NONE;
        result?;
        if member != NONE {
            tp.member_of = member;
            tp.namespace = self.cpp.template_at(member).namespace;
            return self.template_generic(system, &tp, NONE);
        }
        if row == NONE {
            return Err(Error::at(b"X006", &tp.token, &[b"`template <>` before a declaration that names no function template's instance"]));
        }
        let primary = self.cpp.template_at(self.cpp.instance_at(row).template);
        tp.specialises = self.cpp.instance_at(row).template;
        tp.namespace = primary.namespace;
        tp.pattern_tokens = self.cpp.special_pattern;
        keep(&mut tp.name, &mut tp.length, primary.name());
        let t = match self.cpp.push_template(&tp) {
            Some(i) => i,
            None => return Err(Error::at(b"R010", &tp.token, &[b"too many templates"])),
        };
        self.template_generic(system, &tp, t)
    }

    pub fn function_template(
        &mut self,
        system: &mut System,
        tp: &mut Template,
    ) -> Result<bool, Error> {
        let (range, last, defined) = self.save_declaration_body(system)?;
        tp.tokens = range;
        tp.end = last.offset + last.length as u64;
        tp.defined = defined;
        self.cpp_note_autos(system, tp)?;
        if tp.pack != NONE || self.cpp.nested_outer != NONE {
            return self.cpp_pack_name(system, tp);
        }
        self.cpp_read_signature(system, tp)
    }

    pub fn template_arguments(
        &mut self,
        system: &mut System,
        limit: usize,
        types: &mut Line,
    ) -> Result<usize, Error> {
        let prev_in_param = self.cpp.in_param_spec;
        self.cpp.in_param_spec = false;
        let res = self.template_arguments_inner(system, limit, types);
        self.cpp.in_param_spec = prev_in_param;
        res
    }

    pub fn template_call(&mut self, system: &mut System, t: usize) -> Result<(), Error> {
        let m = self.mark();
        let use_token = self.t;
        self.advance(system)?;
        let t = self.cpp_value_overload(system, t)?;
        if !self.is(b"<") {
            if self.is(b"(") && !self.cpp.dependent && !self.cpp.generic {
                let none = Line::new();
                return self.cpp_deduced_call(system, t, m, &use_token, (&none, 0));
            }
            if self.is(b"(") {
                return self.cpp_dependent_call(system, t);
            }
            return Err(Error::at(
                b"X005",
                &use_token,
                &[b"template argument deduction outside a call is not in the covered C++ subset: write the arguments (`f<int>`)"],
            ));
        }
        let tp = self.cpp.template_at(t);
        if tp.pack != NONE {
            if tp.pack > 0 {
                let mut types = Line::new();
                self.cpp.arguments_of = t;
                let count = self.template_arguments(system, tp.pack, &mut types)?;
                if self.is(b"(") {
                    self.cpp_deduced_call(system, t, m, &use_token, (&types, count))?;
                    let mut meta = Line::new();
                    meta.put(b"^{:cpp/explicit-args ");
                    meta.number(count as u64);
                    meta.put(b"} ");
                    self.wrap(system, m, meta.get())?;
                    if self.cpp.operand.at == m {
                        self.cpp.operand.end = self.mark();
                    }
                    return Ok(());
                }
            }
            return Err(Error::at(
                b"X005",
                &use_token,
                &[b"explicit arguments to a variadic function template are not in the covered C++ subset: let the call deduce them"],
            ));
        }
        if self.cpp.dependent || self.cpp.generic {
            let mut types = Line::new();
            self.cpp.arguments_of = t;
            let count = self.template_arguments(system, tp.count, &mut types)?;
            if tp.name() == b"declval"
                && count == 1
                && self.is(b"(")
                && !self.cpp.generic
                && !self.dependent_arguments(system, types.get())?
            {
                self.advance(system)?;
                self.expect(system, b")")?;
                let raw = types.get();
                let mut inner = raw;
                let mut is_ref = false;
                if raw.starts_with(b"(lease write ") && raw.ends_with(b")") {
                    inner = &raw[13..raw.len() - 1];
                    is_ref = true;
                } else if raw.starts_with(b"(lease read ") && raw.ends_with(b")") {
                    inner = &raw[12..raw.len() - 1];
                    is_ref = true;
                } else if raw.starts_with(b"(rref ") && raw.ends_with(b")") {
                    inner = &raw[6..raw.len() - 1];
                    is_ref = true;
                }
                if is_ref {
                    self.write(system, b"(deref (cast (ptr ")?;
                    self.write(system, inner)?;
                    self.write(system, b") (the int 0)))")?;
                } else {
                    self.write(system, b"(the ")?;
                    self.write(system, raw)?;
                    self.write(system, b" (the int 0))")?;
                }
                let c = self.cpp.class(inner);
                if c != NONE {
                    self.cpp.operand = super::state::Operand {
                        at: m,
                        end: self.mark(),
                        class: c,
                        reach: if is_ref {
                            super::state::Reach::Reference
                        } else {
                            super::state::Reach::Value
                        },
                    };
                }
                return Ok(());
            }
            if self.cpp.generic || self.dependent_arguments(system, types.get())? {
                let mut line = Line::new();
                line.put(INSTANCE_HEAD);
                if tp.owner != NONE {
                    line.put(self.cpp.class_at(tp.owner).lisp());
                    line.put(b".");
                    line.put(tp.name());
                } else {
                    self.cpp_put_item(tp.namespace, tp.name(), &mut line);
                }
                line.put(b" ");
                line.put(types.get());
                line.put(b")");
                if types.overflow {
                    return Err(self.cpp_long());
                }
                return self.cpp_write_line(system, &line);
            }
            let (row, _) = self.function_instance_of(system, t, &use_token, true, count, &types)?;
            let it = self.cpp.instance_at(row);
            return self.write(system, &it.mangled[..it.mangled_length]);
        }
        let mut max_count = tp.count;
        let mut ti = 0usize;
        while ti < self.cpp.template_count {
            if ti != t {
                let o = self.cpp.template_at(ti);
                if !o.class
                    && !o.concept
                    && !o.variable
                    && o.specialises == NONE
                    && o.member_of == NONE
                    && o.owner == tp.owner
                    && o.namespace == tp.namespace
                    && o.name() == tp.name()
                    && o.count > max_count
                {
                    max_count = o.count;
                }
            }
            ti += 1;
        }
        let mut types = Line::new();
        self.cpp.arguments_of = t;
        let count = self.template_arguments(system, max_count, &mut types)?;
        if tp.name() == b"declval" && count == 1 && self.is(b"(") {
            self.advance(system)?;
            self.expect(system, b")")?;
            let raw = types.get();
            let mut inner = raw;
            let mut is_ref = false;
            if raw.starts_with(b"(lease write ") && raw.ends_with(b")") {
                inner = &raw[13..raw.len() - 1];
                is_ref = true;
            } else if raw.starts_with(b"(lease read ") && raw.ends_with(b")") {
                inner = &raw[12..raw.len() - 1];
                is_ref = true;
            } else if raw.starts_with(b"(rref ") && raw.ends_with(b")") {
                inner = &raw[6..raw.len() - 1];
                is_ref = true;
            }
            if is_ref {
                self.write(system, b"(deref (cast (ptr ")?;
                self.write(system, inner)?;
                self.write(system, b") (the int 0)))")?;
            } else {
                self.write(system, b"(the ")?;
                self.write(system, raw)?;
                self.write(system, b" (the int 0))")?;
            }
            let c = self.cpp.class(inner);
            if c != NONE {
                self.cpp.operand = super::state::Operand {
                    at: m,
                    end: self.mark(),
                    class: c,
                    reach: if is_ref {
                        super::state::Reach::Reference
                    } else {
                        super::state::Reach::Value
                    },
                };
            }
            return Ok(());
        }
        if count < max_count && self.is(b"(") {
            self.cpp_deduced_call(system, t, m, &use_token, (&types, count))?;
            let mut meta = Line::new();
            meta.put(b"^{:cpp/explicit-args ");
            meta.number(count as u64);
            meta.put(b"} ");
            self.wrap(system, m, meta.get())?;
            if self.cpp.operand.at == m {
                self.cpp.operand.end = self.mark();
            }
            return Ok(());
        }
        let (row, _) = self.function_instance_of(system, t, &use_token, true, count, &types)?;
        let it = self.cpp.instance_at(row);
        self.write(system, &it.mangled[..it.mangled_length])?;
        let lease = self.cpp_result_is_lease(system, it.result)?
            || self.cpp_result_points_to_class(system, it.result)?;
        let mut sig = Line::new();
        self.cpp_get(system, tp.signature, &mut sig)?;
        let defaults = super::declarations::find(sig.get(), b":cpp/default ").is_some();
        if self.is(b"(") && (tp.references != 0 || lease || defaults) {
            self.advance(system)?;
            self.wrap(system, m, b"(call ")?;
            let mut seen = [NONE; super::state::PARAMS];
            let n = self.cpp_arguments(
                system,
                tp.references,
                tp.reads,
                &[super::state::NO_PARAM; super::state::PARAMS],
                &mut seen,
            )?;
            let sig_kept = if it.signature.1 > it.signature.0 {
                it.signature
            } else {
                tp.signature
            };
            let defaults = self.cpp_defaults_after(system, sig_kept, n)?;
            self.write(system, b")")?;
            self.cpp_mark_defaults(system, m, defaults)?;
            self.wrap(system, m, EXPLICIT_ARGS)?;
            self.cpp_kept_lease_result(system, m, it.result)?;
        } else {
            self.cpp.explicit_at = m;
        }
        Ok(())
    }

    pub fn template_declaration(&mut self, system: &mut System) -> Result<(), Error> {
        let token = self.t;
        self.advance(system)?;
        self.expect(system, b"<")?;
        if self.template_count_full() {
            return Err(Error::at(
                b"R010",
                &token,
                &[b"too many templates (TEMPLATES)"],
            ));
        }
        let mut tp = Template::new(token, self.cpp.namespace);
        if self.is(b">") {
            self.close_angle(system)?;
            if self.cpp_is(b"class")
                || self.is_keyword(Keyword::Struct)
                || self.is_keyword(Keyword::Union)
            {
                return self.class_template(system, tp);
            }
            if self.cpp_is(b"template") {
                let outer = match self.cpp.push_template(&tp) {
                    Some(i) => i,
                    None => return Err(Error::at(b"R010", &tp.token, &[b"too many templates"])),
                };
                let prev = self.cpp.nested_outer;
                self.cpp.nested_outer = outer;
                let res = self.template_declaration(system);
                self.cpp.nested_outer = prev;
                return res;
            }
            if self.cpp_variable_specialisation(system, &tp)? {
                return Ok(());
            }
            return self.function_specialisation(system, tp);
        }
        loop {
            self.template_parameter(system, &mut tp)?;
            if !self.is(b",") {
                break;
            }
            self.advance(system)?;
        }
        self.close_angle(system)?;
        if self.cpp_is(b"concept") {
            return self.concept_definition(system, tp);
        }
        if self.cpp_is(b"requires") {
            tp.requires = self.cpp_requires_clause(system)?;
        }
        if self.cpp_is(b"class")
            || self.is_keyword(Keyword::Struct)
            || self.is_keyword(Keyword::Union)
        {
            return self.class_template(system, tp);
        }
        if self.cpp_is(b"using") {
            return self.alias_template(system, tp);
        }
        if self.cpp_is(b"template") {
            let outer = match self.cpp.push_template(&tp) {
                Some(i) => i,
                None => return Err(Error::at(b"R010", &tp.token, &[b"too many templates"])),
            };
            let prev = self.cpp.nested_outer;
            self.cpp.nested_outer = outer;
            let res = self.template_declaration(system);
            self.cpp.nested_outer = prev;
            return res;
        }
        if self.cpp_deduction_guide(system, &tp)? {
            return Ok(());
        }
        if self.cpp_static_redefinition(system)? {
            return Ok(());
        }
        if self.function_template(system, &mut tp)? {
            return self.outside_template(system, tp);
        }
        if tp.length == 0 {
            return Ok(());
        }
        let t = match self.cpp.push_template(&tp) {
            Some(i) => i,
            None => return Err(Error::at(b"R010", &tp.token, &[b"too many templates"])),
        };
        if tp.variable {
            return self.expression_template(system, &tp, t, b" {:kind :variable");
        }
        self.template_generic(system, &tp, t)
    }

    pub fn template_parameter(
        &mut self,
        system: &mut System,
        tp: &mut Template,
    ) -> Result<(), Error> {
        if self.cpp_is(b"template") {
            self.advance(system)?;
            self.expect(system, b"<")?;
            let mut depth = 1u32;
            while depth > 0 && self.t.kind != Kind::End {
                if self.is(b"<") {
                    depth += 1;
                } else if self.is(b">") {
                    depth -= 1;
                } else if self.is(b">>") {
                    if depth >= 2 {
                        depth -= 2;
                    } else {
                        self.close_angle(system)?;
                        break;
                    }
                }
                self.advance(system)?;
            }
            if self.cpp_is(b"class") || self.cpp_is(b"typename") {
                self.advance(system)?;
            }
            if tp.count < 32 {
                tp.template_params |= 1u32 << tp.count;
            }
            return self.template_type_name(system, tp);
        }
        if !(self.cpp_is(b"typename") || self.cpp_is(b"class")) {
            if self.cpp_constrained_parameter(system, tp)? {
                return Ok(());
            }
            return self.value_parameter(system, tp);
        }
        self.advance(system)?;
        self.template_type_name(system, tp)
    }

    pub(crate) fn alias_template(
        &mut self,
        system: &mut System,
        mut tp: Template,
    ) -> Result<(), Error> {
        self.advance(system)?;
        if !self.is_name() {
            return Err(self.expected(b"an alias template's name"));
        }
        let at = self.t;
        let (w, n) = self.cpp_word();
        if !keep(&mut tp.name, &mut tp.length, &w[..n]) {
            return Err(Error::at(b"R010", &at, &[b"template name too long"]));
        }
        self.advance(system)?;
        let attr_mark = self.mark();
        while self.starts_attribute() {
            self.attribute_specifier(system)?;
        }
        self.out.truncate(attr_mark);
        self.expect(system, b"=")?;
        let start = self.cpp_record(system)?;
        let mut depth = 0u32;
        loop {
            if self.t.kind == Kind::End {
                self.cpp_stop();
                return Err(self.expected(b"`;` after an alias template"));
            }
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if (self.is(b")") || self.is(b"]") || self.is(b"}")) && depth > 0 {
                depth -= 1;
            } else if self.is(b";") && depth == 0 {
                break;
            }
            self.advance(system)?;
        }
        tp.tokens = self.cpp_range(start);
        self.advance(system)?;
        tp.class = true;
        tp.alias = true;
        tp.defined = true;
        let ns = self.cpp.namespace;
        let duplicate = if tp.owner != NONE {
            self.cpp.member_alias_template(tp.owner, tp.name()) != NONE
        } else {
            self.cpp.class_template_in(ns, tp.name()) != NONE
                || self.cpp.type_template_in(ns, tp.name(), true) != NONE
        };
        if duplicate {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"redefinition of template `", tp.name(), b"`"],
            ));
        }
        if tp.owner == NONE {
            self.declare(system, tp.name(), NO_NAME, true)?;
        }
        if self.cpp.push_template(&tp).is_none() {
            return Err(Error::at(b"R010", &at, &[b"too many templates"]));
        }
        Ok(())
    }

    fn alias_type(
        &mut self,
        system: &mut System,
        s: &mut crate::parse::specifiers::Specifiers,
        t: usize,
        at: &Token,
    ) -> Result<bool, Error> {
        let mut named = Line::new();
        self.cpp_alias_type_name(system, t, at, &mut named)?;
        self.cpp_write_line(system, &named)?;
        s.written = true;
        Ok(true)
    }

    fn count_angle_args(&mut self, system: &mut System) -> Result<usize, Error> {
        let start = self.cpp_record(system)?;
        let mut count = 0usize;
        if self.is(b"<") {
            self.advance(system)?;
            let mut angle = 1u32;
            let mut paren = 0u32;
            let mut brace = 0u32;
            let mut any = false;
            while self.t.kind != Kind::End && angle > 0 {
                if self.is(b">") && paren == 0 && brace == 0 {
                    angle -= 1;
                    if angle == 0 {
                        break;
                    }
                } else if self.is(b">>") && paren == 0 && brace == 0 {
                    if angle <= 2 {
                        break;
                    }
                    angle -= 2;
                } else if self.is(b"<") && paren == 0 && brace == 0 {
                    angle += 1;
                    any = true;
                } else if self.is(b"(") || self.is(b"[") {
                    paren += 1;
                    any = true;
                } else if self.is(b")") || self.is(b"]") {
                    paren = paren.saturating_sub(1);
                } else if self.is(b"{") {
                    brace += 1;
                    any = true;
                } else if self.is(b"}") {
                    brace = brace.saturating_sub(1);
                } else if self.is(b",") && angle == 1 && paren == 0 && brace == 0 {
                    count += 1;
                    any = false;
                } else {
                    any = true;
                }
                self.advance(system)?;
            }
            if any || count > 0 {
                count += 1;
            }
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(count)
    }

    pub(crate) fn cpp_alias_type_name(
        &mut self,
        system: &mut System,
        t: usize,
        at: &Token,
        out: &mut Line,
    ) -> Result<(), Error> {
        if !self.is(b"<") {
            return Err(self.expected(b"`<` after an alias template's name"));
        }
        let mut t = t;
        let mut types = Line::new();
        self.cpp.arguments_of = t;
        let count = self.template_arguments(system, PARAMETERS, &mut types)?;
        let mut tp = self.cpp.template_at(t);
        if tp.name() == b"invoke_result_t" && count >= 1 {
            let mut al = Lisp::new();
            if let Some(first_arg) = al.read(types.get()) {
                let mut resolved_fn = Line::new();
                let mut fn_str: &[u8] = al.bytes(first_arg);
                if al.is(first_arg, b"typeof")
                    && al.nth(first_arg, 1) != NIL
                    && self.written_type(system, &al, al.nth(first_arg, 1), &mut resolved_fn, 0)?
                    && resolved_fn.length > 0
                {
                    fn_str = resolved_fn.get();
                }
                let mut fl = Lisp::new();
                if let Some(mut fnode) = fl.read(fn_str) {
                    while fnode != NIL {
                        if fl.is(fnode, b"lease") && fl.nth(fnode, 2) != NIL {
                            fnode = fl.nth(fnode, 2);
                        } else if (fl.is(fnode, b"rref")
                            || fl.is(fnode, b"const")
                            || fl.is(fnode, b"volatile")
                            || fl.is(fnode, b"ptr"))
                            && fl.nth(fnode, 1) != NIL
                        {
                            fnode = fl.nth(fnode, 1);
                        } else {
                            break;
                        }
                    }
                    if fnode != NIL && fl.is(fnode, b"fn") {
                        let fparams = super::classes::fn_parameters(&fl, fnode);
                        let fres = if fparams != NIL {
                            fl.next(fparams)
                        } else {
                            NIL
                        };
                        if fres != NIL {
                            out.put(fl.bytes(fres));
                            return Ok(());
                        }
                    }
                    if fnode != NIL {
                        let c = self.cpp.class(fl.bytes(fnode));
                        if c != NONE {
                            let (k, _) = self.cpp.member(c, b"operator()");
                            if k != NONE {
                                let mk = if self.cpp.member_at(k).template != NONE {
                                    let mut rest = Line::new();
                                    let mut a = al.next(first_arg);
                                    while a != NIL {
                                        if rest.length > 0 {
                                            rest.put(b" ");
                                        }
                                        rest.put(al.bytes(a));
                                        a = al.next(a);
                                    }
                                    let k2 = self.cpp_member_instance_of(system, k, &rest, at)?;
                                    self.cpp.mark_member_used(k2);
                                    if self.cpp.class_at(c).lambda
                                        && !self.cpp.member_at(k2).written
                                    {
                                        self.cpp.mark_member_written(k2);
                                        self.write_closure(system, c, k2)?;
                                    }
                                    k2
                                } else {
                                    if self.cpp.class_at(c).lambda && !self.cpp.member_at(k).written
                                    {
                                        self.cpp.mark_member_used(k);
                                        self.cpp.mark_member_written(k);
                                        self.write_closure(system, c, k)?;
                                    }
                                    k
                                };
                                let mut sig = Line::new();
                                self.cpp_get(system, self.cpp.member_at(mk).signature, &mut sig)?;
                                let mut sl = Lisp::new();
                                if let Some(sform) = sl.read(sig.get()) {
                                    let sparams = super::classes::fn_parameters(&sl, sform);
                                    let sres = if sparams != NIL {
                                        sl.next(sparams)
                                    } else {
                                        NIL
                                    };
                                    if sres != NIL {
                                        out.put(sl.bytes(sres));
                                        return Ok(());
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if tp.pack != NONE {
            let arity = count.saturating_sub(tp.pack);
            t = self.cpp_class_pack_row(system, t, arity, at)?;
            tp = self.cpp.template_at(t);
        }
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        let mut init_inst = Instance::new(t, *at);
        init_inst.done = true;
        let row = match self.cpp.push_instance(&init_inst) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        let mut result = self.bind_types(system, row, types.get(), 0, at);
        let prev_ns = self.cpp.namespace;
        let prev_class = self.cpp.class;
        self.cpp.namespace = tp.namespace;
        if tp.owner != NONE {
            self.cpp.class = tp.owner;
        }
        let mut i = count;
        while i < tp.count && result.is_ok() {
            if tp.defaults[i].is_empty() {
                result = Err(Error::at(
                    b"X006",
                    at,
                    &[b"too few template arguments for `", tp.name(), b"`"],
                ));
                break;
            }
            result = if tp.values & (1 << i) != 0 {
                self.value_argument(system, t, i, tp.defaults[i], row, &mut types)
            } else {
                self.default_type(system, row, tp.defaults[i], &mut types)
            };
            if result.is_ok() {
                result = self.bind_types(system, row, types.get(), i, at);
            }
            i += 1;
        }
        if result.is_ok() {
            result = self.default_type(system, row, tp.tokens, out);
        }
        self.cpp.namespace = prev_ns;
        self.cpp.class = prev_class;
        if self.cpp.instance_count == row + 1 {
            self.cpp.instance_count -= 1;
        }
        result?;
        if types.overflow || out.overflow {
            return Err(self.cpp_long());
        }
        Ok(())
    }

    pub(crate) fn cpp_between(&mut self, system: &mut System) -> Result<(), Error> {
        loop {
            let mut i = 0;
            while i < self.cpp.instance_count {
                if i < super::state::HASH_CAP && self.cpp.instance_done[i] {
                    i += 1;
                    continue;
                }
                if !self.cpp.instance_at(i).done {
                    self.cpp.set_instance_done(i, true);
                    self.instantiate(system, i)?;
                    i = 0;
                    continue;
                }
                i += 1;
            }
            let mut wrote = false;
            i = 0;
            while i < self.cpp.member_count {
                if i < super::state::HASH_CAP && !self.cpp.member_pending[i] {
                    i += 1;
                    continue;
                }
                let m = self.cpp.member_at(i);
                if !m.used || m.written || m.deleted {
                    i += 1;
                    continue;
                }
                if m.instance == NONE && unbound_parameter(&m.mangled[..m.mangled_length]) {
                    self.cpp.mark_member_written(i);
                    i += 1;
                    continue;
                }
                if m.deferred && m.body.1 > m.body.0 {
                    let mut generic_member = false;
                    if !generic_member {
                        let cls16 = super::state::idx_u16(m.class);
                        let mut ti = 0;
                        while ti < self.cpp.template_count {
                            if ti < super::state::HASH_CAP && self.cpp.template_owner[ti] != cls16 {
                                ti += 1;
                                continue;
                            }
                            let tp = self.cpp.template_at(ti);
                            if tp.owner == m.class && tp.member == i {
                                generic_member = true;
                                break;
                            }
                            ti += 1;
                        }
                    }
                    if generic_member {
                        self.cpp.mark_member_written(i);
                    } else {
                        self.cpp.mark_member_written(i);
                        self.member_instance(system, i)?;
                        wrote = true;
                    }
                } else if !m.pure && m.role != super::state::Role::Field && m.body.1 <= m.body.0 {
                    let t = self.cpp.class_at(m.class).template;
                    let row = if t == NONE {
                        NONE
                    } else {
                        self.cpp.instance_of(m.class)
                    };
                    if row != NONE {
                        let read = self.cpp.instance_at(row).template;
                        let mut name = Line::new();
                        self.outside_name(i, &mut name);
                        let o = self
                            .cpp
                            .outside(read, name.get(), self.cpp.overload_index(i));
                        if o != NONE {
                            self.cpp.mark_member_written(i);
                            self.outside_instance(system, o, row, i)?;
                            wrote = true;
                        } else {
                            let mut tried_any = false;
                            let mut ti = 0usize;
                            while ti < self.cpp.template_count {
                                let tp = self.cpp.template_at(ti);
                                if tp.member_of == read
                                    && tp.overload == NONE
                                    && tp.nested_owner == NONE
                                    && tp.name() == name.get()
                                {
                                    tried_any = true;
                                    let out_mark = self.mark();
                                    let hoisted_mark = self.hoisted.length();
                                    let resume = self.cpp_resume_point(system)?;
                                    let (fulls, temps) = (self.cpp.full_count, self.cpp.temp_count);
                                    let (direct, arguments) = (self.cpp.direct, self.cpp.arguments);
                                    let scope_depth = self.scope.depth;
                                    let prev_probing = self.cpp.outside_probing;
                                    self.cpp.outside_probing = true;
                                    let probe = self.outside_instance(system, ti, row, i);
                                    self.cpp.outside_probing = prev_probing;
                                    match probe {
                                        Ok(()) => {
                                            if self.cpp.member_at(i).body.1
                                                > self.cpp.member_at(i).body.0
                                            {
                                                wrote = true;
                                                break;
                                            }
                                        }
                                        Err(e) if e.code == b"X005" || e.code == b"X006" => {
                                            self.out.truncate(out_mark);
                                            self.hoisted.truncate(hoisted_mark);
                                            self.cpp.full_count = fulls;
                                            self.cpp.temp_count = temps;
                                            self.cpp.direct = direct;
                                            self.cpp.arguments = arguments;
                                            while self.scope.depth > scope_depth {
                                                let _ = self.scope.leave(system);
                                            }
                                            self.cpp_back_to(system, &resume)?;
                                        }
                                        Err(e) => return Err(e),
                                    }
                                }
                                ti += 1;
                            }
                            if tried_any
                                && self.cpp.member_at(i).body.1 <= self.cpp.member_at(i).body.0
                            {
                                self.cpp.mark_member_written(i);
                            }
                        }
                    }
                }
                i += 1;
            }
            if !wrote {
                return Ok(());
            }
        }
    }

    pub(crate) fn cpp_declaration_or_skip(
        &mut self,
        system: &mut System,
        kind: Skip,
    ) -> Result<(), Error> {
        let first = self.t;
        let start = self.cpp_record(system)?;
        let mut name = Line::new();
        let mut class = Line::new();
        let mut body = (u32::MAX, u32::MAX, 0u32, 0u32);
        let mut function = false;
        let skippable = match kind {
            Skip::Template => {
                self.cpp_skip_template(system, &mut name, &mut class, &mut body, &mut function)
            }
            Skip::Plain => self.cpp_skip_declaration(system, &mut name, &mut function),
            _ => self.cpp_skip_plain(system, kind, &mut name),
        };
        let r = self.cpp_range(start);
        let header = self.cpp_in_header(&first);
        let skippable = skippable? && header;
        let out = self.mark();
        let hoisted = self.hoisted.length();
        let floor = self.cpp.floor;
        let snapshot = self.cpp_snapshot();
        let after = self.cpp_keep_current(system)?;
        let bound = self.cpp.frame_count + 1;
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if skippable {
            self.cpp.floor = bound;
        }
        let was_in_pattern = self.cpp.in_pattern;
        self.cpp.in_pattern = false;
        let read = match kind {
            Skip::Template => self.template_declaration(system),
            Skip::Typedef | Skip::Plain => {
                self.cpp.plain = true;
                let read = self.external_declaration(system);
                self.cpp.plain = false;
                read
            }
            Skip::Alias => self.using_declaration(system),
            Skip::Class => self.class_specifier(system),
        };
        let failed_in_pattern = self.cpp.in_pattern;
        self.cpp.in_pattern = was_in_pattern;
        match read {
            Ok(()) => {
                self.cpp.floor = floor;
                Ok(())
            }
            Err(e)
                if header
                    && (skippable
                        || (body.2 == 1
                            && (failed_in_pattern
                                || (e.file == body.0
                                    && (e.line, e.column) <= (body.1, body.3))))
                        || (body.2 == 1 && self.cpp_is_poisoned(class.get())))
                    && (e.code == b"X005" || e.code == b"X006") =>
            {
                self.cpp_restore(system, &snapshot)?;
                self.out.truncate(out);
                self.hoisted.truncate(hoisted);
                self.cpp.floor = floor;
                self.cpp_resume_at(system, after)?;
                let ns = self.cpp.namespace;
                if body.2 == 1 {
                    let p = self.cpp.class_template_in(ns, class.get());
                    if p != NONE {
                        let mut pt = self.cpp.template_at(p);
                        pt.refused = true;
                        self.cpp.set_template(p, &pt);
                    }
                } else if class.length > 0 {
                    self.cpp_poison(class.get())?;
                    self.cpp_leave_out(false, ns, class.get())?;
                } else if function && name.length > 0 && self.cpp.instance == NONE {
                    self.cpp_poison(name.get())?;
                } else if function {
                } else {
                    self.cpp_leave_out(false, ns, name.get())?;
                }
                if name.length == 0 {
                    name.put(class.get());
                }
                let n = e.detail_length.min(160);
                let mut what = [0u8; 160];
                what[..n].copy_from_slice(&e.detail[..n]);
                let what = &what[..n];
                match kind {
                    Skip::Template | Skip::Plain if name.length > 0 => self.cpp_warn(
                        b"W017",
                        &first,
                        &[b"`", name.get(), b"` is left out: ", what],
                    ),
                    _ => self.cpp_warn(b"W017", &first, &[b"a declaration is left out: ", what]),
                }
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    fn cpp_dependent_call(&mut self, system: &mut System, t: usize) -> Result<(), Error> {
        let tp = self.cpp.template_at(t);
        let mut line = Line::new();
        line.put(b"(call (overload \"");
        line.put(tp.name());
        line.put(b"\" ");
        self.cpp_put_item(tp.namespace, tp.name(), &mut line);
        line.put(b")");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.advance(system)?;
        self.cpp_write_line(system, &line)?;
        self.call_arguments(
            system,
            0,
            0,
            &[super::state::NO_PARAM; super::state::PARAMS],
        )?;
        self.write(system, b")")
    }

    fn cpp_earlier_parameter(
        &mut self,
        system: &mut System,
        tp: &Template,
    ) -> Result<usize, Error> {
        if self.t.kind != Kind::Identifier {
            return Ok(NONE);
        }
        let (w, n) = self.cpp_word();
        let name = self.pp.intern(system, &w[..n])?;
        let mut k = 0;
        while k < tp.count {
            if tp.parameters[k] == name && tp.values & (1 << k) == 0 {
                return Ok(k);
            }
            k += 1;
        }
        Ok(NONE)
    }

    fn cpp_fn_template_nttp(
        &mut self,
        system: &mut System,
        r: Range,
        row: usize,
    ) -> Result<Option<Line>, Error> {
        if r.start >= r.end {
            return Ok(None);
        }
        let saved = self.cpp_keep_spelling();
        let mut at = r.start;
        let (mut t0, mut next0) = self.cpp_load(system, at)?;
        if t0.kind == Kind::Punctuator && &self.pp.text[..t0.length] == b"&" && next0 < r.end {
            at = next0;
            let (t1, next1) = self.cpp_load(system, at)?;
            t0 = t1;
            next0 = next1;
        }
        let mut fname = [0u8; NAME];
        let mut flen = 0usize;
        let mut has_angle = false;
        if t0.kind == Kind::Identifier && t0.length <= NAME && next0 < r.end {
            flen = t0.length;
            fname[..flen].copy_from_slice(&self.pp.text[..flen]);
            let (t1, _) = self.cpp_load(system, next0)?;
            if t1.kind == Kind::Punctuator && &self.pp.text[..t1.length] == b"<" {
                has_angle = true;
            }
        }
        self.cpp_restore_spelling(&saved);
        if !has_angle || flen == 0 {
            return Ok(None);
        }
        let ft_raw = self.cpp.template(&fname[..flen]);
        let ft = if ft_raw != NONE && !self.cpp.template_at(ft_raw).variable {
            ft_raw
        } else {
            NONE
        };
        if ft == NONE {
            let vt = self.cpp.variable_template(&fname[..flen]);
            if vt == NONE {
                return Ok(None);
            }
            let floor = self.cpp_bounded(system, r, row)?;
            if self.is(b"&") {
                self.advance(system)?;
            }
            self.advance(system)?;
            let mut vtypes = Line::new();
            self.cpp.arguments_of = vt;
            let res = self.template_arguments(system, super::state::PARAMETERS, &mut vtypes);
            let end_ok = res.is_ok() && self.t.kind == Kind::End;
            if !end_ok {
                let _ = self.cpp_bounded_end(system, floor, false, b"a variable template argument");
                return Ok(None);
            }
            self.cpp_bounded_end(system, floor, true, b"a variable template argument")?;
            if self.dependent_arguments(system, vtypes.get())? {
                return Ok(None);
            }
            let chosen = self.cpp_variable_special(system, vt, &vtypes)?;
            if chosen == vt {
                return Ok(None);
            }
            let init = self.cpp.template_at(chosen).tokens;
            if let Some(sym) = self.cpp_symbol_nttp(system, init)? {
                return Ok(Some(sym));
            }
            return self.cpp_fn_template_nttp(system, init, row);
        }
        let floor = self.cpp_bounded(system, r, row)?;
        if self.is(b"&") {
            self.advance(system)?;
        }
        let use_tok = self.t;
        self.advance(system)?;
        let res = self.function_instance(system, ft, &use_tok, true);
        let end_ok = res.is_ok() && self.t.kind == Kind::End;
        if !end_ok {
            let _ = self.cpp_bounded_end(system, floor, false, b"a function template argument");
            return Ok(None);
        }
        self.cpp_bounded_end(system, floor, true, b"a function template argument")?;
        let (row_idx, _) = res?;
        let mut out = Line::new();
        out.put(self.cpp.instance_at(row_idx).mangled());
        if out.overflow {
            return Err(self.cpp_long());
        }
        Ok(Some(out))
    }

    pub(crate) fn cpp_in_header(&self, t: &Token) -> bool {
        self.pp.base != 0 && t.file != self.pp.base
    }

    pub(crate) fn cpp_is_poisoned(&self, name: &[u8]) -> bool {
        let h = super::state::name_hash(name);
        let mut i = 0;
        while i < self.cpp.poisoned_count {
            if i < super::state::HASH_CAP && self.cpp.poisoned_hashes[i] != h {
                i += 1;
                continue;
            }
            if self.cpp.poisoned_eq(i, name) {
                return true;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn cpp_leave_out(
        &mut self,
        class: bool,
        owner: usize,
        name: &[u8],
    ) -> Result<(), Error> {
        let k = self.cpp.left_out_count;
        if name.is_empty() {
            return Ok(());
        }
        if k == super::state::LEFT_OUT || name.len() > super::state::NAME {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many declarations left out as not covered (LEFT_OUT, NAME)"],
            ));
        }
        let mut l = super::state::LeftOut::new();
        l.class = class;
        l.owner = owner;
        l.name[..name.len()].copy_from_slice(name);
        l.length = name.len();
        if self.cpp.push_left_out(&l).is_none() {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many declarations left out as not covered (LEFT_OUT, NAME)"],
            ));
        }
        Ok(())
    }

    #[allow(dead_code)]
    pub(crate) fn cpp_member_instance(
        &mut self,
        system: &mut System,
        k: usize,
    ) -> Result<usize, Error> {
        let receiver = self.cpp.member_at(k).class;
        self.cpp_member_instance_for(system, k, receiver, b"")
    }

    pub(crate) fn cpp_member_instance_for(
        &mut self,
        system: &mut System,
        k: usize,
        receiver: usize,
        recv_text: &[u8],
    ) -> Result<usize, Error> {
        let mut k = k;
        let member = self.cpp.member_at(k);
        if member.template == NONE {
            return Ok(k);
        }
        let at = self.t;
        if !self.is(b"<") {
            return Err(Error::at(
                b"X005",
                &at,
                &[b"template argument deduction is not in the covered C++ subset: write the arguments (`x.f<int>(...)`)"],
            ));
        }
        let arg_count = self.count_angle_args(system)?;
        let target_cls = if receiver != NONE {
            receiver
        } else {
            member.class
        };
        let matched = self.find_member_template_arity(target_cls, member.name(), arg_count);
        if matched != NONE {
            k = matched;
        }
        let member = self.cpp.member_at(k);
        let tp = self.cpp.template_at(member.template);
        let mut types = Line::new();
        self.cpp.arguments_of = member.template;
        let mut count = self.template_arguments(system, tp.count, &mut types)?;
        if member.explicit_this && count + 1 == tp.count && target_cls != NONE {
            if count > 0 {
                types.put(b" ");
            }
            let mut recv_ty = Line::new();
            self.cpp_receiver_type(system, recv_text, target_cls, &mut recv_ty)?;
            types.put(recv_ty.get());
            count += 1;
        }
        if count != tp.count {
            return Err(Error::at(
                b"X006",
                &at,
                &[b"wrong number of template arguments"],
            ));
        }
        self.cpp_member_instance_of(system, k, &types, &at)
    }

    pub(crate) fn cpp_member_instance_of(
        &mut self,
        system: &mut System,
        k: usize,
        types: &Line,
        at: &Token,
    ) -> Result<usize, Error> {
        let at = *at;
        let t = self.cpp.member_at(k).template;
        let t = self.cpp_constrained_choice(system, t, types, &at)?;
        let k = self.cpp.template_at(t).member;
        let member = self.cpp.member_at(k);
        let tp = self.cpp.template_at(t);
        let mut sig = Line::new();
        self.cpp_get(system, member.signature, &mut sig)?;
        let mut l = Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = super::classes::fn_parameters(&l, form);
        let result = if params == NIL { NIL } else { l.next(params) };
        let mut args = Lisp::new();
        let first = match args.read(types.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let mut g = Mangler::new();
        let mut i = 0;
        while i < tp.count {
            let mut spelled = [0u8; 64];
            let n = self.pp.spelling(system, tp.parameters[i], &mut spelled)?;
            g.parameter(&spelled[..if n < 64 { n } else { 64 }]);
            i += 1;
        }
        let typedefs = self.cpp.typedefs();
        g.member_instance(
            self.cpp.class_at(member.class).lisp(),
            member.name(),
            member.constant,
            member.volatile_,
            member.ref_qual,
            &args,
            first,
            &l,
            params,
            result,
            &typedefs,
        );
        if g.unknown || g.out.overflow {
            return Err(Error::at(
                b"X005",
                &at,
                &[
                    b"a template argument cannot be mangled in the covered C++ subset (",
                    types.get(),
                    b")",
                ],
            ));
        }
        i = 0;
        while i < self.cpp.member_count {
            if self.cpp.member_at(i).instance != NONE
                && self.cpp.member_at(i).mangled() == g.out.get()
            {
                return Ok(i);
            }
            i += 1;
        }
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                &at,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        if self.cpp.member_count == super::state::MEMBERS {
            return Err(Error::at(
                b"R010",
                &at,
                &[b"too many class members (MEMBERS)"],
            ));
        }
        let mut it = Instance::new(member.template, at);
        keep(&mut it.mangled, &mut it.mangled_length, g.out.get());
        let row = match self.cpp.push_instance(&it) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    &it.token,
                    &[b"too many template instances"],
                ));
            }
        };
        self.bind_types(system, row, types.get(), 0, &at)?;
        let mut generic = Line::new();
        generic.put(b"(fn ");
        self.instance_signature(system, l.bytes(form), &tp, &args, first, &mut generic)?;
        let mut signature = Line::new();
        self.realise(system, generic.get(), &mut signature, &at)?;
        self.cpp_member_types(&mut signature);
        if generic.overflow || signature.overflow {
            return Err(self.cpp_long());
        }
        let mut m = member;
        m.template = NONE;
        m.instance = row;
        keep(&mut m.mangled, &mut m.mangled_length, g.out.get());
        let mut ls = Lisp::new();
        if let Some(f) = ls.read(signature.get()) {
            let p = super::classes::fn_parameters(&ls, f);
            let (r, w) = references(&ls, p);
            let mut lease = Line::new();
            let copies = self.by_value_leases(&ls, p, &mut lease);
            if lease.overflow {
                return Err(self.cpp_long());
            }
            m.references = r;
            m.reads = w;
            m.classes = self.parameter_classes(&ls, p);
            super::temporaries::mark_copies(&mut m.classes, copies);
            if copies != 0 {
                signature.clear();
                signature.put(lease.get());
            }
        }
        m.signature = self.cpp_put(system, signature.get())?;
        if m.body.1 <= m.body.0 {
            let class_tpl = self.cpp.class_at(member.class).template;
            if class_tpl != NONE {
                let mut want_p0 = [0u8; 64];
                let want_p0_n = if tp.count > 0 {
                    let n = self.pp.spelling(system, tp.parameters[0], &mut want_p0)?;
                    if n < 64 { n } else { 64 }
                } else {
                    0
                };
                let mut chosen_otp = NONE;
                let mut oi = 0usize;
                while oi < self.cpp.template_count {
                    let otp = self.cpp.template_at(oi);
                    if otp.member_of == class_tpl
                        && otp.nested_owner != NONE
                        && otp.pack == NONE
                        && otp.defined
                        && otp.name() == member.name()
                        && otp.count == tp.count
                    {
                        if chosen_otp == NONE {
                            chosen_otp = oi;
                        }
                        if tp.count > 0 {
                            let mut got_p0 = [0u8; 64];
                            let got_n = self.pp.spelling(system, otp.parameters[0], &mut got_p0)?;
                            let got_n = if got_n < 64 { got_n } else { 64 };
                            if got_n == want_p0_n && got_p0[..got_n] == want_p0[..want_p0_n] {
                                chosen_otp = oi;
                                break;
                            }
                        } else {
                            break;
                        }
                    }
                    oi += 1;
                }
                if chosen_otp != NONE {
                    let otp = self.cpp.template_at(chosen_otp);
                    let kept2 = self.cpp_keep_spelling();
                    let mut pos = otp.tokens.start;
                    let mut pd = 0u32;
                    let mut saw_paren = false;
                    let mut body_start = otp.tokens.end;
                    while pos < otp.tokens.end {
                        let (tok, next) = self.cpp_load(system, pos)?;
                        if tok.kind == Kind::Punctuator {
                            let txt = &self.pp.text[..tok.length];
                            if txt == b"(" || txt == b"[" {
                                pd += 1;
                                if txt == b"(" {
                                    saw_paren = true;
                                }
                            } else if (txt == b")" || txt == b"]") && pd > 0 {
                                pd -= 1;
                            } else if saw_paren && pd == 0 && txt == b"{" {
                                body_start = pos;
                                break;
                            }
                        }
                        pos = next;
                    }
                    self.cpp_restore_spelling(&kept2);
                    if body_start < otp.tokens.end {
                        m.body = (body_start, otp.tokens.end);
                    }
                }
            }
        }
        m.deferred = true;
        m.used = false;
        m.written = false;
        let k2 = match self.cpp.push_member(&m) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    &at,
                    &[b"too many class members (MEMBERS)"],
                ));
            }
        };
        if self.cpp.class_at(member.class).lambda {
            return Ok(k2);
        }
        let auto_ret = super::declarations::find(signature.get(), b"__auto_type").is_some();
        if auto_ret && !self.cpp.member_at(k2).written {
            self.cpp.mark_member_written(k2);
            self.write_closure(system, member.class, k2)?;
            return Ok(k2);
        }
        let mut declare = Line::new();
        self.method_line(system, k2, b"(declare ", &mut declare)?;
        declare.put(b")\n");
        if declare.overflow {
            return Err(self.cpp_long());
        }
        self.hoisted.add(system, declare.get())?;
        Ok(k2)
    }

    fn cpp_pack_name(&mut self, system: &mut System, tp: &mut Template) -> Result<bool, Error> {
        let kept = self.cpp_keep_spelling();
        let mut at = tp.tokens.start;
        let mut name = [0u8; NAME];
        let mut n = 0;
        let mut owner = [0u8; NAME];
        let mut owner_n = 0;
        let mut angles = 0i32;
        let mut parens = 0i32;
        let mut prev_operator = false;
        let mut prev_non_decl = false;
        let mut prev_colon = false;
        let mut qualified = false;
        let mut variable = false;
        while at < tp.tokens.end {
            let (t, next) = self.cpp_load(system, at)?;
            at = next;
            if parens > 0 {
                if t.kind == Kind::Punctuator {
                    let text = &self.pp.text[..t.length];
                    if text == b"(" {
                        parens += 1;
                    } else if text == b")" {
                        parens -= 1;
                    }
                }
                continue;
            }
            if t.kind == Kind::Punctuator {
                let text = &self.pp.text[..t.length];
                if text == b"<" && !prev_operator {
                    angles += 1;
                } else if text == b">" && angles > 0 {
                    angles -= 1;
                } else if text == b">>" && angles > 0 {
                    angles = (angles - 2).max(0);
                } else if angles == 0 && text == b"(" && !prev_operator {
                    if prev_non_decl {
                        parens = 1;
                        prev_non_decl = false;
                        prev_colon = false;
                        continue;
                    }
                    break;
                } else if angles == 0
                    && !prev_operator
                    && (text == b"=" || text == b"{" || text == b";")
                {
                    variable = true;
                    break;
                }
                prev_colon = angles == 0 && (text == b":" || (prev_colon && text == b"~"));
                prev_operator = false;
                prev_non_decl = false;
                continue;
            }
            let word = &self.pp.text[..t.length];
            prev_operator = t.kind == Kind::Identifier && word == b"operator";
            prev_non_decl = word == b"__attribute__"
                || word == b"alignas"
                || word == b"decltype"
                || word == b"__declspec"
                || word == b"noexcept";
            if angles == 0
                && !prev_non_decl
                && (t.kind == Kind::Identifier || t.kind == Kind::TypedefName)
                && t.length <= NAME
            {
                if prev_colon && n > 0 {
                    owner[..n].copy_from_slice(&name[..n]);
                    owner_n = n;
                }
                n = t.length;
                name[..n].copy_from_slice(&self.pp.text[..n]);
                qualified = prev_colon;
            }
            prev_colon = false;
        }
        self.cpp_restore_spelling(&kept);
        if qualified {
            if self.cpp.nested_outer != NONE && owner_n > 0 && n > 0 {
                let mut owner_tpl = self.cpp.class_template(&owner[..owner_n]);
                if owner_tpl == NONE {
                    owner_tpl = self
                        .cpp
                        .class_template_in(self.cpp.namespace, &owner[..owner_n]);
                }
                if owner_tpl != NONE {
                    tp.nested_owner = self.cpp.nested_outer;
                    self.cpp.qualified = super::state::Qualified::new();
                    self.cpp.qualified.found = true;
                    self.cpp.qualified.template = owner_tpl;
                    let _ = keep(
                        &mut self.cpp.qualified.name,
                        &mut self.cpp.qualified.length,
                        &name[..n],
                    );
                    return Ok(true);
                }
            }
            return Err(
                self.cpp_not_covered(b"a variadic member defined outside its class template")
            );
        }
        if variable {
            return Err(self.cpp_not_covered(b"a variadic variable template"));
        }
        if n == 0 || !keep(&mut tp.name, &mut tp.length, &name[..n]) {
            return Err(self.cpp_not_covered(b"a variadic template that is not a named function"));
        }
        Ok(false)
    }

    pub(crate) fn cpp_poison(&mut self, name: &[u8]) -> Result<(), Error> {
        let k = self.cpp.poisoned_count;
        if k == super::state::LEFT_OUT || name.len() > super::state::NAME {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many declarations left out as not covered (LEFT_OUT, NAME)"],
            ));
        }
        let _ = self.cpp.push_poisoned(self.cpp.namespace, name);
        Ok(())
    }

    pub(crate) fn cpp_poisoned(&self, name: &[u8]) -> Result<(), Error> {
        let h = super::state::name_hash(name);
        let mut i = 0;
        while i < self.cpp.poisoned_count {
            if i < super::state::HASH_CAP && self.cpp.poisoned_hashes[i] != h {
                i += 1;
                continue;
            }
            if self.cpp.poisoned_eq(i, name) {
                return Err(Error::at(
                    b"X005",
                    &self.t,
                    &[b"a call of `", name, b"`, one of whose templates was left out as not covered (W017), is not in the covered C++ subset"],
                ));
            }
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn cpp_poisoned_in(&self, ns: usize, name: &[u8]) -> Result<(), Error> {
        let h = super::state::name_hash(name);
        let ns16 = super::state::idx_u16(ns);
        let mut i = 0;
        while i < self.cpp.poisoned_count {
            if i < super::state::HASH_CAP
                && (self.cpp.poisoned_hashes[i] != h || self.cpp.poisoned_ns[i] != ns16)
            {
                i += 1;
                continue;
            }
            if self.cpp.poisoned_eq(i, name) {
                return Err(Error::at(
                    b"X005",
                    &self.t,
                    &[b"a call of `", name, b"`, one of whose templates was left out as not covered (W017), is not in the covered C++ subset"],
                ));
            }
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn cpp_read_signature(
        &mut self,
        system: &mut System,
        tp: &mut Template,
    ) -> Result<bool, Error> {
        let saved_scope = self.scope.suspend(system)?;
        let res = self.cpp_read_signature_inner(system, tp);
        self.scope.resume(system, saved_scope)?;
        res
    }

    fn cpp_read_signature_inner(
        &mut self,
        system: &mut System,
        tp: &mut Template,
    ) -> Result<bool, Error> {
        let start = tp.tokens.start;
        let end = tp.tokens.end;
        self.scope.enter(&self.t)?;
        let mut i = 0;
        while i < tp.count {
            self.scope
                .bind(system, tp.parameters[i], tp.values & (1 << i) == 0)?;
            i += 1;
        }
        let depth = self.cpp_replay(system, start, end, NONE)?;
        let m = self.mark();
        let mut s = Specifiers::new(m);
        self.cpp.generic = true;
        self.cpp.qualified = super::state::Qualified::new();
        self.cpp.declaring = tp.parameters;
        self.cpp.declaring_count = tp.count;
        self.cpp.trailing = Range::new();
        let read = self.template_signature(system, &mut s);
        self.cpp.generic = false;
        self.cpp.declaring_count = 0;
        let (c, name) = match read {
            Ok(v) => v,
            Err(e) => {
                self.cpp.qualified = super::state::Qualified::new();
                self.out.truncate(m);
                let _ = self.cpp_abandon(system, depth);
                let _ = self.scope.leave(system);
                return Err(e);
            }
        };
        tp.trailing = self.cpp.trailing;
        self.cpp.trailing = Range::new();
        if self.cpp.qualified.found {
            self.out.truncate(m);
            self.cpp_abandon(system, depth)?;
            self.scope.leave(system)?;
            return Ok(true);
        }
        let mut head = [0u8; 4];
        self.out.copy(system, c, &mut head)?;
        if &head != b"(fn " && name.given && (self.is(b"=") || self.is(b"{")) {
            let ty = self.cpp_keep(system, c)?;
            if self.is(b"=") {
                self.advance(system)?;
            }
            let first = self.cpp_record(system)?;
            if let Err(e) = self.cpp_skip_until(system, b";", b";") {
                self.cpp_stop();
                self.out.truncate(m);
                let _ = self.cpp_abandon(system, depth);
                let _ = self.scope.leave(system);
                return Err(e);
            }
            let init = self.cpp_range(first);
            self.out.truncate(m);
            self.cpp_abandon(system, depth)?;
            self.scope.leave(system)?;
            if !keep(&mut tp.name, &mut tp.length, name.spelling()) {
                return Err(self.cpp_long());
            }
            tp.signature = ty;
            tp.tokens = init;
            tp.variable = true;
            return Ok(false);
        }
        if &head != b"(fn " || !name.given {
            self.out.truncate(m);
            let _ = self.cpp_abandon(system, depth);
            let _ = self.scope.leave(system);
            return Err(
                self.cpp_not_covered(b"templates other than function and variable templates")
            );
        }
        if self.is(b"=") {
            self.advance(system)?;
            if self.cpp_is(b"delete") {
                let sig = self.cpp_keep(system, c)?;
                self.out.truncate(m);
                self.cpp_abandon(system, depth)?;
                self.scope.leave(system)?;
                if tp.owner != NONE {
                    if !keep(&mut tp.name, &mut tp.length, name.spelling()) {
                        return Err(Error::at(
                            b"R010",
                            &name.token,
                            &[b"template name too long"],
                        ));
                    }
                    tp.signature = sig;
                } else {
                    tp.length = 0;
                }
                return Ok(false);
            }
        }
        if s.type_start > s.start {
            let mut abuf = Line::new();
            let alen = (s.type_start - s.start).min(super::support::LINE as u64);
            let _ = self.cpp_copy(system, s.start, s.start + alen, &mut abuf);
            if !abuf.overflow
                && super::declarations::find(abuf.get(), b":always_inline").is_some()
            {
                tp.always_inline = true;
            }
        }
        let sig = self.cpp_keep(system, c)?;
        self.out.truncate(m);
        self.cpp_abandon(system, depth)?;
        self.scope.leave(system)?;
        if !keep(&mut tp.name, &mut tp.length, name.spelling()) {
            return Err(Error::at(
                b"R010",
                &name.token,
                &[b"template name too long"],
            ));
        }
        tp.signature = sig;
        let mut line = Line::new();
        self.cpp_get(system, sig, &mut line)?;
        let mut l = Lisp::new();
        if let Some(form) = l.read(line.get()) {
            let params = super::classes::fn_parameters(&l, form);
            let (r, w) = references(&l, params);
            tp.references = r;
            tp.reads = w;
        }
        Ok(false)
    }

    pub(crate) fn cpp_receiver_type(
        &mut self,
        system: &mut System,
        recv_text: &[u8],
        target_cls: usize,
        out: &mut Line,
    ) -> Result<(), Error> {
        if !recv_text.is_empty() {
            let mut ty = Line::new();
            if self.cpp_text_type(system, recv_text, true, &mut ty)?
                && !ty.overflow
                && ty.length > 0
            {
                let mut s = ty.get();
                let mut is_const = false;
                loop {
                    if (s.starts_with(b"(ptr ") || s.starts_with(b"(own ")) && s.ends_with(b")") {
                        s = &s[5..s.len() - 1];
                    } else if s.starts_with(b"(rref ") && s.ends_with(b")") {
                        s = &s[6..s.len() - 1];
                    } else if s.starts_with(b"(lease write ") && s.ends_with(b")") {
                        s = &s[13..s.len() - 1];
                    } else if s.starts_with(b"(lease read ") && s.ends_with(b")") {
                        is_const = true;
                        s = &s[12..s.len() - 1];
                    } else {
                        break;
                    }
                }
                if self.cpp.class_unqualified(s) == target_cls {
                    if is_const && !s.starts_with(b"(const ") {
                        out.put(b"(const ");
                        out.put(s);
                        out.put(b")");
                    } else {
                        out.put(s);
                    }
                    return Ok(());
                }
            }
        }
        out.put(self.cpp.class_at(target_cls).lisp());
        Ok(())
    }

    fn cpp_skip_declaration(
        &mut self,
        system: &mut System,
        name: &mut Line,
        function: &mut bool,
    ) -> Result<bool, Error> {
        let mut at = 0;
        while at < 4 {
            if self.cpp_is(b"namespace") || self.t.kind == Kind::StringLiteral || self.is(b"{") {
                return Ok(false);
            }
            if !(self.is_keyword(Keyword::Inline) || self.is_keyword(Keyword::Extern)) {
                break;
            }
            self.advance(system)?;
            at += 1;
        }
        let rest = self.cpp_skip_rest(system, true, name)?;
        *function = rest == Rest::Function;
        Ok(rest != Rest::Other)
    }

    fn cpp_skip_plain(
        &mut self,
        system: &mut System,
        kind: Skip,
        name: &mut Line,
    ) -> Result<bool, Error> {
        let mut skippable = kind == Skip::Typedef;
        self.advance(system)?;
        if kind == Skip::Class {
            while self.starts_attribute() {
                self.cpp_class_attributes(system)?;
            }
        }
        if (kind == Skip::Alias || kind == Skip::Class) && self.is_name() {
            let (w, n) = self.cpp_word();
            name.put(&w[..n]);
        }
        if kind == Skip::Alias && self.is_name() {
            self.advance(system)?;
            while self.starts_attribute() {
                self.cpp_class_attributes(system)?;
            }
            skippable = self.is(b"=");
        }
        let mut depth = 0u32;
        loop {
            if self.t.kind == Kind::End {
                return Err(self.expected(b"the end of a declaration"));
            }
            if depth == 0 && self.is(b";") {
                self.advance(system)?;
                break;
            }
            if kind == Skip::Typedef && depth == 0 && self.is_name() {
                let (w, n) = self.cpp_word();
                *name = Line::new();
                name.put(&w[..n]);
            }
            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                if kind == Skip::Class && depth == 0 && self.is(b"{") {
                    skippable = true;
                }
                depth += 1;
            } else if self.is(b"[[") {
                depth += 2;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = depth.saturating_sub(1);
            }
            self.advance(system)?;
        }
        Ok(skippable)
    }

    fn cpp_skip_rest(
        &mut self,
        system: &mut System,
        function: bool,
        name: &mut Line,
    ) -> Result<Rest, Error> {
        let mut last = Line::new();
        let mut operator = false;
        let mut named = false;
        let mut variable = false;
        let mut angles = 0i32;
        let mut depth = 0u32;
        let mut op_state = 0u8;
        let mut symbol = Line::new();
        let mut templated = false;
        let mut this_templated = false;
        let mut before = Line::new();
        let mut prev_name = false;
        let mut prev_colon = false;
        let mut member_definition = false;
        let mut last_qualified = false;
        loop {
            if function && depth == 0 && !named && angles == 0 && self.starts_attribute() {
                self.cpp_class_attributes(system)?;
                continue;
            }
            match op_state {
                1 => {
                    symbol.put(self.text());
                    op_state = if self.is(b"(") || self.is(b"[") { 2 } else { 3 };
                }
                2 => {
                    symbol.put(self.text());
                    op_state = 3;
                }
                3 if self.is(b"(") => {
                    op_state = 4;
                    this_templated = false;
                }
                4 if depth == 1 && (self.is(b",") || self.is(b")")) => {
                    templated = templated || this_templated;
                    this_templated = false;
                    if self.is(b")") {
                        op_state = 5;
                    }
                }
                4 if self.is(b"<") => {
                    if depth == 1
                        && (self.cpp.class_template(before.get()) != NONE
                            || self.cpp_is_poisoned(before.get())
                            || self
                                .cpp
                                .is_left_out(false, self.cpp.namespace, before.get()))
                    {
                        this_templated = true;
                    }
                }
                4 if self.is_name() => {
                    let (w, n) = self.cpp_word();
                    before = Line::new();
                    before.put(&w[..n]);
                }
                _ => {}
            }
            if function && depth == 0 && !named {
                if self.is(b"<") && prev_name {
                    angles += 1;
                } else if self.is(b"<") {
                } else if self.is(b">") && angles > 0 {
                    angles -= 1;
                } else if self.is(b">>") && angles > 0 {
                    angles = (angles - 2).max(0);
                } else if angles > 0 {
                } else if self.cpp_is(b"operator") {
                    operator = true;
                    op_state = 1;
                    member_definition = prev_colon;
                } else if self.is(b"(") {
                    named = true;
                    name.put(last.get());
                    member_definition |= last_qualified;
                } else if self.is(b"=") || self.is(b"{") || self.is(b";") {
                    named = true;
                    variable = true;
                    name.put(last.get());
                } else if self.is_name() {
                    let (w, n) = self.cpp_word();
                    last = Line::new();
                    last.put(&w[..n]);
                    last_qualified = prev_colon;
                }
            }
            prev_name = self.is_name() || self.is(b">");
            prev_colon = self.is(b":");
            if self.t.kind == Kind::End {
                return Err(self.expected(b"the end of a declaration"));
            }
            if depth == 0 && self.is(b";") {
                self.advance(system)?;
                break;
            }
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"]]") {
                depth = depth.saturating_sub(2);
            } else if self.is(b")") || self.is(b"]") {
                depth = depth.saturating_sub(1);
            } else if self.is(b"}") {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    self.advance(system)?;
                    if self.is(b"&&") || self.is(b"||") || self.is(b"(") {
                        continue;
                    }
                    if self.is(b";") {
                        self.advance(system)?;
                    }
                    break;
                }
            }
            self.advance(system)?;
        }
        if function && operator && member_definition && op_state == 5 {
            *name = Line::new();
            return Ok(Rest::Function);
        }
        if function && !operator && member_definition && named && !variable {
            *name = Line::new();
            return Ok(Rest::Function);
        }
        if function && operator && op_state == 5 && symbol.get().first() == Some(&b'"') {
            *name = Line::new();
            name.put(b"operator\"\"");
            return Ok(Rest::Function);
        }
        if function && operator && op_state == 5 && templated && symbol.length > 0 {
            *name = Line::new();
            name.put(b"operator");
            name.put(symbol.get());
            return Ok(Rest::Function);
        }
        let rest = if !function || operator || name.length == 0 {
            Rest::Other
        } else if variable {
            Rest::Variable
        } else if named {
            Rest::Function
        } else {
            Rest::Other
        };
        if rest == Rest::Other {
            *name = Line::new();
        }
        Ok(rest)
    }

    fn cpp_skip_template(
        &mut self,
        system: &mut System,
        name: &mut Line,
        class: &mut Line,
        body: &mut (u32, u32, u32, u32),
        function: &mut bool,
    ) -> Result<bool, Error> {
        self.advance(system)?;
        let mut explicit = false;
        if self.is(b"<") {
            self.advance(system)?;
            explicit = self.is(b">");
            let mut angles = 1i32;
            let mut parens = 0i32;
            while angles > 0 {
                if self.t.kind == Kind::End {
                    return Err(self.expected(b"the end of a template header"));
                }
                if self.is(b"(") {
                    parens += 1;
                } else if self.is(b")") {
                    parens -= 1;
                } else if parens == 0 && self.is(b"<") {
                    angles += 1;
                } else if parens == 0 && self.is(b">") {
                    angles -= 1;
                } else if parens == 0 && self.is(b">>") {
                    angles -= 2;
                }
                self.advance(system)?;
            }
        }
        let mut skippable = false;
        if self.cpp_is(b"requires") {
            self.advance(system)?;
            let mut depth = 0u32;
            let mut angles = 0i32;
            let mut operand = true;
            let mut after_name = false;
            let mut in_req_expr = false;
            loop {
                if self.t.kind == Kind::End {
                    return Err(self.expected(b"the end of a template declaration"));
                }
                if depth == 0 && angles == 0 && !operand {
                    if self.is(b"&&") || self.is(b"||") {
                        operand = true;
                        after_name = false;
                        in_req_expr = false;
                        self.advance(system)?;
                        continue;
                    }
                    let goes_on = self.is(b"::")
                        || (after_name && (self.is(b"<") || self.is(b"(")))
                        || (in_req_expr && self.is(b"{"));
                    if !goes_on {
                        break;
                    }
                }
                if depth == 0 && angles == 0 && self.cpp_is(b"requires") {
                    in_req_expr = true;
                    operand = true;
                    after_name = false;
                    self.advance(system)?;
                    continue;
                }
                if self.is(b"[[") {
                    depth += 2;
                } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                    if depth == 0 && self.is(b"{") {
                        in_req_expr = false;
                    }
                    depth += 1;
                } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && angles == 0 {
                        operand = false;
                    }
                } else if depth == 0 && self.is(b"<") && after_name {
                    angles += 1;
                } else if depth == 0 && angles > 0 && self.is(b">") {
                    angles -= 1;
                    if angles == 0 {
                        operand = false;
                    }
                } else if depth == 0 && angles > 0 && self.is(b">>") {
                    angles = (angles - 2).max(0);
                    if angles == 0 {
                        operand = false;
                    }
                } else if depth == 0 && angles == 0 && self.is(b"::") {
                    operand = true;
                } else if depth == 0
                    && angles == 0
                    && (self.is_name() || self.t.kind == Kind::Number)
                {
                    operand = false;
                }
                after_name = self.is_name() || self.is(b">");
                self.advance(system)?;
            }
        }
        if !explicit && (self.cpp_is(b"using") || self.cpp_is(b"concept")) {
            skippable = true;
            self.advance(system)?;
            if self.is_name() {
                let (w, n) = self.cpp_word();
                name.put(&w[..n]);
            }
        } else if self.cpp_is(b"class")
            || self.is_keyword(Keyword::Struct)
            || self.is_keyword(Keyword::Union)
        {
            self.advance(system)?;
            while self.starts_attribute() {
                self.cpp_class_attributes(system)?;
            }
            if self.is_name() {
                let (w, n) = self.cpp_word();
                class.put(&w[..n]);
                self.advance(system)?;
                skippable = !explicit && !self.is(b"<");
                if self.is(b"<") {
                    let mut angles = 0i32;
                    let mut parens = 0i32;
                    loop {
                        if self.t.kind == Kind::End {
                            return Err(self.expected(b"the end of a specialisation's arguments"));
                        }
                        if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                            parens += 1;
                        } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                            parens -= 1;
                        } else if parens == 0 && self.is(b"<") {
                            angles += 1;
                        } else if parens == 0 && self.is(b">") {
                            angles -= 1;
                        } else if parens == 0 && self.is(b">>") {
                            angles -= 2;
                        }
                        if angles <= 0 {
                            *body = (self.t.file, self.t.line, 1, self.t.column);
                            self.advance(system)?;
                            break;
                        }
                        self.advance(system)?;
                    }
                }
            }
        }
        let probe = !skippable
            && class.length == 0
            && !self.cpp_is(b"class")
            && !self.is_keyword(Keyword::Struct)
            && !self.is_keyword(Keyword::Union)
            && !self.cpp_is(b"using")
            && !self.cpp_is(b"concept");
        let rest = self.cpp_skip_rest(system, probe, name)?;
        if explicit {
            *function = false;
            return Ok(skippable || rest == Rest::Variable);
        }
        *function = rest == Rest::Function;
        Ok(skippable || rest != Rest::Other)
    }

    pub(crate) fn cpp_specialised_name(
        &mut self,
        system: &mut System,
        name: &mut Name,
    ) -> Result<(), Error> {
        self.cpp.specialising = false;
        let class = self.cpp.class_template(&name.text[..name.length]);
        if class != NONE && self.is(b"<") {
            self.cpp.special_member = class;
            self.qualified_declarator(system, name)?;
            if !self.cpp.qualified.found {
                return Err(self.expected(b"`::` and a member of the class template's instance"));
            }
            self.cpp.qualified.explicit = true;
            return Ok(());
        }
        let t = self.cpp.template(&name.text[..name.length]);
        if t == NONE {
            return Err(Error::at(
                b"X006",
                &name.token,
                &[
                    b"explicit specialisation of `",
                    &name.text[..name.length],
                    b"`, which is not a function template",
                ],
            ));
        }
        if !self.is(b"<") {
            return Err(self.cpp_not_covered(
                b"explicit specialisations that deduce their template arguments (write `f<int>`)",
            ));
        }
        let start = self.cpp_record(system)?;
        let made = self.function_instance(system, t, &name.token, false);
        self.cpp.special_pattern = self.cpp_range(start);
        let (row, new) = made?;
        if !new {
            return Err(Error::at(
                b"X006",
                &name.token,
                &[
                    b"explicit specialisation of `",
                    &name.text[..name.length],
                    b"` after its instance was used or specialised",
                ],
            ));
        }
        self.cpp.instance = row;
        Ok(())
    }

    fn cpp_static_redefinition(&mut self, system: &mut System) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let mut depth = 0i32;
        let mut angles = 0i32;
        let mut qualified = false;
        let mut plain = true;
        loop {
            if self.t.kind == Kind::End {
                plain = false;
                break;
            }
            if depth == 0 && angles <= 0 && self.is(b";") {
                break;
            }
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"]]") {
                depth = (depth - 2).max(0);
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                if depth == 0 && angles <= 0 {
                    plain = false;
                    break;
                }
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = (depth - 1).max(0);
            } else if depth == 0 && self.is(b"<") {
                angles += 1;
            } else if depth == 0 && self.is(b">") {
                angles -= 1;
            } else if depth == 0 && self.is(b">>") {
                angles -= 2;
            } else if depth == 0 && angles <= 0 && self.is(b"=") {
                plain = false;
                break;
            } else if depth == 0 && angles <= 0 && self.is(b":") {
                qualified = true;
            }
            self.advance(system)?;
        }
        if plain && qualified {
            self.cpp_stop();
            self.advance(system)?;
            return Ok(true);
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(false)
    }

    fn cpp_string_nttp(
        &mut self,
        system: &mut System,
        r: Range,
        _row: usize,
    ) -> Result<Option<Line>, Error> {
        if r.start >= r.end {
            return Ok(None);
        }
        let saved = self.cpp_keep_spelling();
        let mut at = r.start;
        let mut out = Line::new();
        let mut ok = false;
        let (t0, next0) = self.cpp_load(system, at)?;
        if t0.kind == Kind::StringLiteral {
            out.put(b"\"");
            let mut cur = t0;
            at = next0;
            loop {
                let s = &self.pp.text[..cur.length];
                if s.len() >= 2 && s[0] == b'"' && s[s.len() - 1] == b'"' {
                    out.put(&s[1..s.len() - 1]);
                }
                if at >= r.end {
                    ok = true;
                    break;
                }
                let (tn, nextn) = self.cpp_load(system, at)?;
                if tn.kind != Kind::StringLiteral {
                    break;
                }
                cur = tn;
                at = nextn;
            }
            out.put(b"\"");
        } else if t0.kind == Kind::Identifier && next0 >= r.end {
            let s = &self.pp.text[..t0.length];
            if s == b"__PRETTY_FUNCTION__" || s == b"__FUNCTION__" || s == b"__func__" {
                out.put(b"\"");
                if self.cpp.method != NONE {
                    let m = self.cpp.member_at(self.cpp.method);
                    out.put(m.name());
                } else {
                    out.put(b"fn");
                }
                out.put(b"\"");
                ok = true;
            }
        }
        self.cpp_restore_spelling(&saved);
        if !ok {
            return Ok(None);
        }
        if out.overflow {
            return Err(self.cpp_long());
        }
        Ok(Some(out))
    }

    fn cpp_symbol_nttp(&mut self, system: &mut System, r: Range) -> Result<Option<Line>, Error> {
        if r.start >= r.end {
            return Ok(None);
        }
        let saved = self.cpp_keep_spelling();
        let mut at = r.start;
        let mut out = Line::new();
        let mut ok = false;
        let (mut t0, mut next0) = self.cpp_load(system, at)?;
        if t0.kind == Kind::Punctuator && &self.pp.text[..t0.length] == b"&" && next0 < r.end {
            at = next0;
            let (t1, next1) = self.cpp_load(system, at)?;
            t0 = t1;
            next0 = next1;
        }
        if t0.kind == Kind::Identifier && next0 >= r.end {
            out.put(&self.pp.text[..t0.length]);
            ok = true;
        }
        self.cpp_restore_spelling(&saved);
        if !ok {
            return Ok(None);
        }
        if out.overflow {
            return Err(self.cpp_long());
        }
        Ok(Some(out))
    }

    pub(crate) fn cpp_template_or_skip(&mut self, system: &mut System) -> Result<(), Error> {
        self.cpp_declaration_or_skip(system, Skip::Template)
    }

    pub(crate) fn cpp_value_type(
        &mut self,
        system: &mut System,
        t: usize,
        i: usize,
        args: &[u8],
        ty: &mut Line,
    ) -> Result<(), Error> {
        let tp = self.cpp.template_at(t);
        let of = tp.value_of[i];
        if of != NONE {
            let mut l = Lisp::new();
            if let Some(first) = l.read(args) {
                let mut a = first;
                let mut k = 0;
                while a != NIL && k < of {
                    a = l.next(a);
                    k += 1;
                }
                if a != NIL {
                    ty.put(l.bytes(a));
                    return Ok(());
                }
            }
        }
        self.cpp_get(system, tp.value_types[i], ty)
    }

    fn cpp_variable_specialisation(
        &mut self,
        system: &mut System,
        tp: &Template,
    ) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let m = self.mark();
        let mut s = Specifiers::new(m);
        let parsed = self.declaration_specifiers(system, &mut s);
        if parsed.is_err() || !self.is_name() {
            self.out.truncate(m);
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, self.cpp.instance)?;
            return Ok(false);
        }
        let mut ty_line = Line::new();
        self.cpp_copy(system, s.type_start, s.end, &mut ty_line)?;
        self.out.truncate(m);
        let (w, n) = self.cpp_word();
        let primary = self.cpp.variable_template(&w[..n]);
        if primary == NONE {
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, self.cpp.instance)?;
            return Ok(false);
        }
        self.advance(system)?;
        if !self.is(b"<") {
            let r = self.cpp_range(start);
            self.cpp_replay(system, r.start, r.end, self.cpp.instance)?;
            return Ok(false);
        }
        self.cpp_stop();
        let mut pat = Line::new();
        self.cpp.arguments_of = primary;
        self.template_arguments(system, super::state::PARAMETERS, &mut pat)?;
        if self.is(b"=") {
            self.advance(system)?;
        } else if !self.is(b"{") {
            return Err(self.expected(b"`=` or `{`"));
        }
        let first = self.cpp_record(system)?;
        self.cpp_skip_until(system, b";", b";")?;
        let init = self.cpp_range(first);
        self.expect(system, b";")?;
        let mut stp = Template::new(tp.token, self.cpp.namespace);
        keep(&mut stp.name, &mut stp.length, &w[..n]);
        stp.variable = true;
        stp.primary = primary;
        if !keep(&mut stp.pattern, &mut stp.pattern_length, pat.get()) {
            return Err(self.cpp_long());
        }
        stp.signature = self.cpp_put(system, ty_line.get())?;
        stp.tokens = init;
        if self.cpp.push_template(&stp).is_none() {
            return Err(Error::at(
                b"R010",
                &tp.token,
                &[b"too many templates (TEMPLATES)"],
            ));
        }
        Ok(true)
    }

    fn dependent_member_and(
        &mut self,
        system: &mut System,
        depth: usize,
    ) -> Result<Option<Line>, Error> {
        let mut left = match self.dependent_member_unary(system, depth)? {
            Some(l) => l,
            None => return Ok(None),
        };
        while self.is(b"&&") {
            self.advance(system)?;
            let right = match self.dependent_member_unary(system, depth)? {
                Some(r) => r,
                None => return Ok(None),
            };
            left = member_logic(MEMBER_AND_HEAD, &left, Some(&right));
        }
        Ok(Some(left))
    }

    fn dependent_member_or(
        &mut self,
        system: &mut System,
        depth: usize,
    ) -> Result<Option<Line>, Error> {
        let mut left = match self.dependent_member_and(system, depth)? {
            Some(l) => l,
            None => return Ok(None),
        };
        while self.is(b"||") {
            self.advance(system)?;
            let right = match self.dependent_member_and(system, depth)? {
                Some(r) => r,
                None => return Ok(None),
            };
            left = member_logic(MEMBER_OR_HEAD, &left, Some(&right));
        }
        Ok(Some(left))
    }

    fn dependent_member_primary(&mut self, system: &mut System) -> Result<Option<Line>, Error> {
        if !(self.is_name() || self.t.kind == Kind::TypedefName) {
            return Ok(None);
        }
        let at = self.t;
        let t = self.cpp.class_template(self.text());
        if t == NONE {
            return Ok(None);
        }
        self.advance(system)?;
        if !self.is(b"<") {
            return Ok(None);
        }
        let mut args = Line::new();
        self.cpp.arguments_of = t;
        self.template_arguments(system, PARAMETERS, &mut args)?;
        if !self.cpp.generic && !self.dependent_arguments(system, args.get())? {
            return Ok(None);
        }
        self.expect(system, b":")?;
        self.expect(system, b":")?;
        if !self.is_name() {
            return Err(self.expected(b"a member's name after `::`"));
        }
        let (w, n) = self.cpp_word();
        self.advance(system)?;
        let tp = self.cpp.template_at(t);
        let mut form = Line::new();
        form.put(MEMBER_VALUE_HEAD);
        form.put(INSTANCE_HEAD);
        if tp.owner != NONE {
            form.put(self.cpp.class_at(tp.owner).lisp());
            form.put(b".");
            form.put(tp.name());
        } else {
            self.cpp_put_item(tp.namespace, tp.name(), &mut form);
        }
        form.put(b" ");
        form.put(args.get());
        form.put(b") ");
        form.put(&w[..n]);
        form.put(b")");
        if form.overflow || args.overflow {
            return Err(Error::at(
                b"R010",
                &at,
                &[b"a template argument is too long"],
            ));
        }
        Ok(Some(form))
    }

    fn dependent_member_unary(
        &mut self,
        system: &mut System,
        depth: usize,
    ) -> Result<Option<Line>, Error> {
        if depth > 16 {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"a template argument nested too deeply"],
            ));
        }
        if self.is(b"!") {
            self.advance(system)?;
            return Ok(match self.dependent_member_unary(system, depth + 1)? {
                Some(a) => Some(member_logic(MEMBER_NOT_HEAD, &a, None)),
                None => None,
            });
        }
        if self.is(b"(") {
            self.advance(system)?;
            let inner = self.dependent_member_or(system, depth + 1)?;
            if inner.is_some() {
                self.expect(system, b")")?;
            }
            return Ok(inner);
        }
        self.dependent_member_primary(system)
    }

    fn dependent_member_value(
        &mut self,
        system: &mut System,
        t: usize,
        i: usize,
        r: Range,
        row: usize,
        types: &mut Line,
    ) -> Result<bool, Error> {
        let floor = self.cpp_bounded(system, r, row)?;
        let read = self.dependent_member_value_read(system);
        let ok = match read {
            Ok(Some(_)) => true,
            _ => false,
        };
        let end = self.cpp_bounded_end(system, floor, ok, b"a template argument");
        let form = match read? {
            Some(f) => f,
            None => return Ok(false),
        };
        end?;
        let mut ty = Line::new();
        let mut args = Line::new();
        args.put(types.get());
        self.cpp_value_type(system, t, i, args.get(), &mut ty)?;
        if types.length > 0 {
            types.put(b" ");
        }
        types.put(b"(the ");
        types.put(ty.get());
        types.put(b" ");
        types.put(form.get());
        types.put(b")");
        Ok(true)
    }

    fn dependent_member_value_read(&mut self, system: &mut System) -> Result<Option<Line>, Error> {
        self.dependent_member_or(system, 0)
    }

    fn find_member_template_arity(&self, receiver: usize, name: &[u8], arg_count: usize) -> usize {
        let h = super::state::name_hash(name);
        let mut class = receiver;
        let mut steps = 0usize;
        while class != NONE && steps < super::state::CLASSES {
            let cls16 = if class < super::state::NO_U16 as usize {
                class as u16
            } else {
                super::state::NO_U16
            };
            let mut i = 0;
            let mut deducing_match = NONE;
            while i < self.cpp.member_count {
                if i < super::state::HASH_CAP
                    && (self.cpp.member_class[i] != cls16 || self.cpp.member_hashes[i] != h)
                {
                    i += 1;
                    continue;
                }
                let m = self.cpp.member_at(i);
                if m.class == class && m.instance == NONE && m.template != NONE && m.name() == name
                {
                    let tp = self.cpp.template_at(m.template);
                    if m.explicit_this {
                        if tp.count == arg_count + 1
                            || (tp.pack != NONE && arg_count + 1 >= tp.pack)
                        {
                            return i;
                        }
                        if tp.count == arg_count && deducing_match == NONE {
                            deducing_match = i;
                        }
                    } else if tp.count == arg_count || (tp.pack != NONE && arg_count >= tp.pack) {
                        return i;
                    }
                }
                i += 1;
            }
            if deducing_match != NONE {
                return deducing_match;
            }
            let cl = self.cpp.class_at(class);
            let mut b = 1;
            while b < cl.base_count {
                let sub = cl.bases[b];
                if sub != NONE {
                    let found = self.find_member_template_arity(sub, name, arg_count);
                    if found != NONE {
                        return found;
                    }
                }
                b += 1;
            }
            class = cl.base;
            steps += 1;
        }
        NONE
    }

    pub(crate) fn function_instance(
        &mut self,
        system: &mut System,
        t: usize,
        use_token: &Token,
        queue: bool,
    ) -> Result<(usize, bool), Error> {
        let tp = self.cpp.template_at(t);
        let mut types = Line::new();
        self.cpp.arguments_of = t;
        let count = self.template_arguments(system, tp.count, &mut types)?;
        self.function_instance_of(system, t, use_token, queue, count, &types)
    }

    pub(crate) fn function_instance_of(
        &mut self,
        system: &mut System,
        t: usize,
        use_token: &Token,
        queue: bool,
        count: usize,
        types: &Line,
    ) -> Result<(usize, bool), Error> {
        let tp = self.cpp.template_at(t);
        let mut filled = Line::new();
        filled.put(types.get());
        if count < tp.count && tp.pack == NONE {
            let row = self.cpp_defaults(system, t, count, &mut filled, use_token)?;
            if self.cpp.instance_count == row + 1 {
                self.cpp.instance_count = row;
            }
        } else if count != tp.count {
            return Err(Error::at(
                b"X006",
                use_token,
                &[b"wrong number of template arguments"],
            ));
        }
        if filled.overflow {
            return Err(self.cpp_long());
        }
        let types = &filled;
        let t = self.cpp_constrained_choice(system, t, types, use_token)?;
        let tp = self.cpp.template_at(t);
        let mut sig = Line::new();
        self.cpp_get(system, tp.signature, &mut sig)?;
        let mut l = Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = super::classes::fn_parameters(&l, form);
        let result = if params == NIL { NIL } else { l.next(params) };
        let mut args = Lisp::new();
        let first = match args.read(types.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let mut g = Mangler::new();
        let named = if tp.mangle_with != NONE {
            self.cpp.template_at(tp.mangle_with)
        } else {
            tp
        };
        if tp.expanded_from != NONE {
            g.pack = self.cpp.template_at(tp.expanded_from).pack;
            g.pack_elements = named.arity;
            g.pack_empty = tp.arity == 0;
        }
        let mut i = 0;
        while i < named.count {
            let mut spelled = [0u8; 64];
            let k = self
                .pp
                .spelling(system, named.parameters[i], &mut spelled)?;
            g.parameter(&spelled[..if k < 64 { k } else { 64 }]);
            i += 1;
        }
        let mut other = Line::new();
        let mut m = Lisp::new();
        let (ml, mparams, mresult) = if tp.mangle_with != NONE {
            self.cpp_get(system, named.signature, &mut other)?;
            let f = match m.read(other.get()) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            };
            let ps = super::classes::fn_parameters(&m, f);
            let r = if ps == NIL { NIL } else { m.next(ps) };
            (&m, ps, r)
        } else {
            (&l, params, result)
        };
        let typedefs = self.cpp.typedefs();
        if tp.owner != NONE {
            g.member_instance(
                self.cpp.class_at(tp.owner).lisp(),
                &tp.name[..tp.length],
                false,
                false,
                0,
                &args,
                first,
                ml,
                mparams,
                mresult,
                &typedefs,
            );
        } else {
            g.instance(
                tp.namespace,
                &tp.name[..tp.length],
                &args,
                first,
                ml,
                mparams,
                mresult,
                &typedefs,
            );
        }
        if g.unknown || g.out.overflow {
            return Err(Error::at(
                b"X005",
                use_token,
                &[
                    b"a template argument cannot be mangled in the covered C++ subset (",
                    filled.get(),
                    b")",
                ],
            ));
        }
        let mangled = g.out.get();
        i = 0;
        while i < self.cpp.instance_count {
            let it = self.cpp.instance_at(i);
            if it.class == NONE && &it.mangled[..it.mangled_length] == mangled {
                return Ok((i, false));
            }
            i += 1;
        }
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                use_token,
                &[b"too many template instances"],
            ));
        }
        let mut it = Instance::new(t, *use_token);
        it.done = !queue;
        keep(&mut it.mangled, &mut it.mangled_length, mangled);
        let row = match self.cpp.push_instance(&it) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    &it.token,
                    &[b"too many template instances"],
                ));
            }
        };
        if !queue {
            return Ok((row, true));
        }
        self.bind_types(system, row, types.get(), 0, use_token)?;
        let mut generic = Line::new();
        self.instance_signature(system, l.bytes(form), &tp, &args, first, &mut generic)?;
        if generic.overflow {
            return Err(self.cpp_long());
        }
        let mut resolved = Line::new();
        resolve_typeof_params(generic.get(), &mut resolved);
        if resolved.overflow {
            return Err(self.cpp_long());
        }
        let mut signature = Line::new();
        self.realise(system, resolved.get(), &mut signature, use_token)?;
        self.cpp_member_types(&mut signature);
        let mut declare = Line::new();
        declare.put(b"(declare ");
        declare.put(self.cpp.instance_at(row).mangled());
        declare.put(b" ");
        self.cpp_instance_name(
            tp.namespace,
            &tp.name[..tp.length],
            signature.get(),
            &mut declare,
        );
        declare.put(b"\n");
        if signature.overflow || declare.overflow {
            return Err(self.cpp_long());
        }
        let mut copies = 0u32;
        let mut dl = Lisp::new();
        if let Some(dform) = dl.read(declare.get()) {
            let dparams = super::choose::first_vector(&dl, dform);
            let mut lease = Line::new();
            copies = self.by_value_leases(&dl, dparams, &mut lease);
            if lease.overflow {
                return Err(self.cpp_long());
            }
            if copies != 0 {
                declare.clear();
                declare.put(lease.get());
                if !declare.get().ends_with(b"\n") {
                    declare.put(b"\n");
                }
            }
        }
        if row < super::state::HASH_CAP {
            self.cpp.instance_copies[row] = copies;
        }
        self.hoisted.add(system, declare.get())?;
        let result = self.cpp_keep_result(system, declare.get())?;
        let sig_kept = self.cpp_put(system, declare.get())?;
        let mut ir = self.cpp.instance_at(row);
        ir.result = result;
        ir.signature = sig_kept;
        self.cpp.set_instance(row, &ir);
        let is_auto = super::declarations::find(declare.get(), b"__auto_type").is_some();
        let is_always_inline = !self.cpp.trial && !self.cpp.sfinae && tp.always_inline;
        if !self.cpp.generic
            && !self.cpp.dependent
            && tp.defined
            && (is_auto || is_always_inline)
        {
            self.hoist_function_instance(system, row, !is_auto)?;
        }
        Ok((row, true))
    }

    fn hoist_function_instance(
        &mut self,
        system: &mut System,
        row: usize,
        retry_on_err: bool,
    ) -> Result<(), Error> {
        if self.cpp.instance_at(row).done {
            return Ok(());
        }
        self.cpp.set_instance_done(row, true);
        let kept = self.cpp_suspend();
        let ns = self.cpp.namespace;
        let class = self.cpp.class;
        let method = self.cpp.method;
        let _member_typedef = self.cpp.member_typedef;
        let _making = self.cpp.making;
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
        let floor_vars = self.cpp.variable_floor;
        let saved_typedef_floor = self.cpp.typedef_floor;
        let saved_using_floor = self.cpp.using_floor;
        let (saved_marks, saved_scope_depth, saved_undo) = self.scope.save_marks();
        let saved_plain = self.cpp.plain;
        let saved_eval_spec = self.cpp.evaluation.specifier;
        let saved_full_count = self.cpp.full_count;
        let saved_temp_count = self.cpp.temp_count;
        let saved_conditional = self.cpp.conditional;
        let saved_block_count = self.cpp.block_count;
        let saved_copying = self.cpp.copying;
        let saved_c_linkage = self.cpp.c_linkage;
        let it = self.cpp.instance_at(row);
        let tp = self.cpp.template_at(it.template);
        self.cpp.namespace = tp.namespace;
        self.cpp.class = tp.owner;
        self.cpp.method = NONE;
        self.cpp.instance = row;
        self.cpp.variable_floor = variables;
        self.cpp.typedef_floor = self.cpp.typedef_count;
        self.cpp.using_floor = self.cpp.using_count;
        self.scope.depth = 0;
        self.cpp.plain = true;
        self.cpp.evaluation.specifier = 0;
        self.cpp.direct = false;
        self.cpp.direct_full = false;
        self.cpp.conditional = 0;
        self.cpp.copying = false;
        self.cpp.c_linkage = false;
        let m = self.mark();
        let resume = self.cpp_resume_point(system)?;
        self.hold += 1;
        let res = match self.cpp_bounded(system, tp.tokens, row) {
            Ok(floor) => {
                let r = self.external_declaration(system);
                let _ = self.cpp_bounded_end(
                    system,
                    floor,
                    r.is_ok(),
                    b"a deduced-return function template instance",
                );
                r
            }
            Err(e) => Err(e),
        };
        if res.is_err() {
            let _ = self.cpp_back_to(system, &resume);
        }
        self.hold -= 1;
        let _ = self
            .scope
            .restore_marks(system, &saved_marks, saved_scope_depth, saved_undo);
        self.cpp.plain = saved_plain;
        self.cpp.evaluation.specifier = saved_eval_spec;
        self.cpp.full_count = saved_full_count;
        self.cpp.temp_count = saved_temp_count;
        self.cpp.conditional = saved_conditional;
        self.cpp.block_count = saved_block_count;
        self.cpp.copying = saved_copying;
        self.cpp.c_linkage = saved_c_linkage;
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
        self.cpp.variable_count = variables;
        self.cpp.variable_floor = floor_vars;
        self.cpp.typedef_floor = saved_typedef_floor;
        self.cpp.using_floor = saved_using_floor;
        self.cpp.c_linkage = saved_c_linkage;
        self.cpp_resume(kept);
        if res.is_ok() {
            self.hoist(system, m)?;
        } else {
            self.out.truncate(m);
            if retry_on_err || !self.cpp_in_header(&it.token) {
                self.cpp.set_instance_done(row, false);
            }
        }
        Ok(())
    }

    fn instance_origin(
        &mut self,
        system: &mut System,
        it: &Instance,
        tp: &Template,
    ) -> Result<(), Error> {
        let instance_file = self.pp.origins.file_id(it.token.file);
        let template_file = self.pp.origins.file_id(tp.token.file);
        self.pp.origins.swap_stage();
        let written = self.write_instance_origin(system, it, tp, instance_file, template_file);
        self.pp.origins.swap_stage();
        written
    }

    fn instantiate(&mut self, system: &mut System, i: usize) -> Result<(), Error> {
        let it = self.cpp.instance_at(i);
        let tp = self.cpp.template_at(it.template);
        self.instance_origin(system, &it, &tp)?;
        if tp.owner != NONE && it.bindings[0] != NONE {
            let b0 = self.cpp.binding_at(it.bindings[0]);
            let mut want = Line::new();
            self.canonical_types(b0.lisp(), &mut want, 0);
            let want_b = if want.length > 0 {
                want.get()
            } else {
                b0.lisp()
            };
            let mut matched_sp = NONE;
            let mut si = 0usize;
            while si < self.cpp.template_count {
                let sp = self.cpp.template_at(si);
                if sp.specialises == it.template && !sp.tokens.is_empty() && sp.pattern_length > 0 {
                    let mut pcanon = Line::new();
                    self.canonical_types(sp.pattern(), &mut pcanon, 0);
                    let pat_b = if pcanon.length > 0 {
                        pcanon.get()
                    } else {
                        sp.pattern()
                    };
                    if pat_b == want_b || sp.pattern() == b0.lisp() {
                        matched_sp = si;
                        break;
                    }
                }
                si += 1;
            }
            if matched_sp != NONE {
                let sp = self.cpp.template_at(matched_sp);
                let saved_scope = self.scope.suspend(system)?;
                let outer = self.cpp.instance;
                let here = self.cpp.namespace;
                let here_class = self.cpp.class;
                let prev_result = self.cpp.result;
                self.cpp.instance = i;
                self.cpp.namespace = tp.namespace;
                self.cpp.class = sp.owner;
                self.cpp.result = sp.signature;
                if let Err(e) = self.cpp_replay(system, sp.tokens.start, sp.tokens.end, i) {
                    self.cpp.result = prev_result;
                    self.cpp.namespace = here;
                    self.cpp.class = here_class;
                    self.cpp.instance = outer;
                    let _ = self.scope.resume(system, saved_scope);
                    return Err(e);
                }
                self.hold += 1;
                let mut depth = 0u32;
                while self.t.kind != Kind::End && !(depth == 0 && self.is(b"{")) {
                    if self.is(b"(") || self.is(b"[") {
                        depth += 1;
                    } else if self.is(b")") || self.is(b"]") {
                        depth = depth.saturating_sub(1);
                    }
                    if let Err(e) = self.advance(system) {
                        self.hold -= 1;
                        self.cpp.result = prev_result;
                        self.cpp.namespace = here;
                        self.cpp.class = here_class;
                        self.cpp.instance = outer;
                        let _ = self.scope.resume(system, saved_scope);
                        return Err(e);
                    }
                }
                let result = if self.is(b"{") {
                    let mut hdr = Line::new();
                    hdr.put(b"(defn ");
                    hdr.put(it.mangled());
                    hdr.put(b" {:private true} [] ");
                    self.cpp_get(system, sp.signature, &mut hdr)?;
                    hdr.put(b" ");
                    self.cpp_write_line(system, &hdr)?;
                    let r = self.compound_statement(system);
                    if r.is_ok() {
                        self.write(system, b")\n")
                    } else {
                        r
                    }
                } else {
                    Ok(())
                };
                self.hold -= 1;
                self.cpp.result = prev_result;
                self.cpp.namespace = here;
                self.cpp.class = here_class;
                self.cpp.instance = outer;
                self.scope.resume(system, saved_scope)?;
                result?;
                return self.flush(system);
            }
        }
        let saved_scope = self.scope.suspend(system)?;
        let outer = self.cpp.instance;
        self.cpp.instance = i;
        let here = self.cpp.namespace;
        let here_class = self.cpp.class;
        let saved_c_linkage = self.cpp.c_linkage;
        self.cpp.namespace = tp.namespace;
        self.cpp.class = tp.owner;
        self.cpp.c_linkage = false;
        if let Err(e) = self.cpp_replay(system, tp.tokens.start, tp.tokens.end, i) {
            self.cpp.c_linkage = saved_c_linkage;
            self.cpp.namespace = here;
            self.cpp.class = here_class;
            self.cpp.instance = outer;
            let _ = self.scope.resume(system, saved_scope);
            return Err(e);
        }
        self.hold += 1;
        let was_plain = self.cpp.plain;
        if !self.cpp_in_header(&it.token) {
            self.cpp.plain = true;
        }
        let result = self.external_declaration(system);
        self.cpp.plain = was_plain;
        self.hold -= 1;
        self.cpp.c_linkage = saved_c_linkage;
        self.cpp.namespace = here;
        self.cpp.class = here_class;
        self.cpp.instance = outer;
        self.scope.resume(system, saved_scope)?;
        result?;
        self.flush(system)
    }

    fn member_instance(&mut self, system: &mut System, m: usize) -> Result<(), Error> {
        let c = self.cpp.member_at(m).class;
        let here = self.cpp.namespace;
        self.cpp.namespace = self.cpp.class_at(c).namespace;
        self.hold += 1;
        let result = self.method_definition(system, m);
        self.hold -= 1;
        self.cpp.namespace = here;
        result?;
        self.flush(system)
    }

    #[allow(dead_code)]
    pub(crate) fn save_declaration(
        &mut self,
        system: &mut System,
    ) -> Result<(Range, Token), Error> {
        let (r, t, _) = self.save_declaration_body(system)?;
        Ok((r, t))
    }

    pub(crate) fn save_declaration_body(
        &mut self,
        system: &mut System,
    ) -> Result<(Range, Token, bool), Error> {
        let start = self.cpp_record(system)?;
        let mut depth = 0u32;
        let (last, defined) = loop {
            if self.t.kind == Kind::End {
                self.cpp_stop();
                return Err(self.expected(b"the end of the template"));
            }
            let t = self.t;
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"]]") {
                depth = depth.saturating_sub(2);
            } else if self.is(b"{") || self.is(b"(") || self.is(b"[") {
                depth += 1;
            } else if (self.is(b")") || self.is(b"]")) && depth > 0 {
                depth -= 1;
            } else if self.is(b"}") && depth > 0 {
                depth -= 1;
                if depth == 0 {
                    self.advance(system)?;
                    break (t, true);
                }
            } else if self.is(b";") && depth == 0 {
                self.advance(system)?;
                break (t, false);
            }
            self.advance(system)?;
        };
        Ok((self.cpp_range(start), last, defined))
    }

    fn template_arguments_inner(
        &mut self,
        system: &mut System,
        limit: usize,
        types: &mut Line,
    ) -> Result<usize, Error> {
        let t = self.cpp.arguments_of;
        self.cpp.arguments_of = NONE;
        let (values, pack, template_params) = if t == NONE {
            (0, NONE, 0u32)
        } else {
            let tp = self.cpp.template_at(t);
            (tp.values, tp.pack, tp.template_params)
        };
        self.advance(system)?;
        let mut count = 0;
        if self.is(b">") {
            self.close_angle(system)?;
            return Ok(0);
        }
        loop {
            if count == limit {
                return Err(self.expected(b"`>`"));
            }
            if count < 32 && template_params & (1 << count) != 0 {
                let mut tname = Line::new();
                while self.is_name() {
                    let (w, n) = self.cpp_word();
                    self.advance(system)?;
                    if self.is(b":") {
                        self.advance(system)?;
                        self.expect(system, b":")?;
                        continue;
                    }
                    tname.put(&w[..n]);
                    break;
                }
                if count > 0 {
                    types.put(b" ");
                }
                types.put(tname.get());
                count += 1;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
                continue;
            }
            let is_value = (count < 32 && values & (1 << count) != 0)
                || (pack != NONE && count >= pack && pack < 32 && values & (1 << pack) != 0);
            if is_value {
                let a0 = self.mark();
                let r = self.default_argument(system)?;
                let mut pack_ident = [0u8; NAME];
                let mut pack_len = 0usize;
                if self.cpp.in_pattern && r.start < r.end {
                    let saved = self.cpp_keep_spelling();
                    let (t0, n1) = self.cpp_load(system, r.start)?;
                    if (t0.kind == Kind::Identifier || t0.kind == Kind::TypedefName)
                        && t0.length <= NAME
                        && n1 < r.end
                    {
                        let l0 = t0.length;
                        pack_ident[..l0].copy_from_slice(&self.pp.text[..l0]);
                        let (t1, n2) = self.cpp_load(system, n1)?;
                        if t1.kind == Kind::Punctuator
                            && &self.pp.text[..t1.length] == b"..."
                            && n2 >= r.end
                        {
                            pack_len = l0;
                        }
                    }
                    self.cpp_restore_spelling(&saved);
                }
                if pack_len > 0 {
                    self.out.truncate(a0);
                    if count > 0 {
                        types.put(b" ");
                    }
                    types.put(b"(pack ");
                    types.put(&pack_ident[..pack_len]);
                    types.put(b")");
                } else {
                    let pi = if pack != NONE && count > pack {
                        pack
                    } else {
                        count
                    };
                    let vres = self.value_argument(system, t, pi, r, NONE, types);
                    self.out.truncate(a0);
                    vres?;
                }
                count += 1;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
                continue;
            }
            let a0 = self.mark();
            let prev_ips = self.cpp.in_param_spec;
            self.cpp.in_param_spec = true;
            let tn_res = self.type_name(system);
            self.cpp.in_param_spec = prev_ips;
            tn_res?;
            let a1 = self.mark();
            if count > 0 {
                types.put(b" ");
            }
            if self.cpp.in_pattern && self.is(b"...") {
                self.advance(system)?;
                types.put(b"(pack ");
                self.cpp_copy(system, a0, a1, types)?;
                types.put(b")");
            } else {
                self.cpp_copy(system, a0, a1, types)?;
            }
            self.out.truncate(a0);
            count += 1;
            if !self.is(b",") {
                break;
            }
            self.advance(system)?;
        }
        self.close_angle(system)?;
        Ok(count)
    }

    pub(crate) fn template_count_full(&self) -> bool {
        self.cpp.template_count == TEMPLATES
    }

    fn template_parameter_name(&mut self, system: &mut System, i: usize) -> Result<u32, Error> {
        if (self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName)
            && !self.cpp_is(b"class")
            && !self.cpp_is(b"typename")
        {
            let (w, n) = self.cpp_word();
            let name = self.pp.intern(system, &w[..n])?;
            self.advance(system)?;
            return Ok(name);
        }
        if !(self.is(b",") || self.is(b">") || self.is(b"=")) {
            return Err(self.expected(b"a template parameter name"));
        }
        let mut made = [0u8; 40];
        let prefix = b"__cap_unnamed_";
        made[..prefix.len()].copy_from_slice(prefix);
        let mut d = [0u8; 20];
        let n = cap_common::text::number::decimal(i as u64, &mut d);
        made[prefix.len()..prefix.len() + n].copy_from_slice(&d[..n]);
        self.pp.intern(system, &made[..prefix.len() + n])
    }

    fn template_signature(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<(u64, Name), Error> {
        self.declaration_specifiers(system, s)?;
        let c = self.mark();
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - c;
        let mut name = Name::new();
        self.declarator(system, c, n, &mut name)?;
        Ok((c, name))
    }

    pub(crate) fn template_type_name(
        &mut self,
        system: &mut System,
        tp: &mut Template,
    ) -> Result<(), Error> {
        if tp.pack != NONE {
            tp.pack_after = true;
        }
        if self.is(b"...") {
            if tp.pack == NONE {
                tp.pack = tp.count;
            }
            if tp.count < 16 {
                tp.pack_mask |= 1 << tp.count;
            }
            self.advance(system)?;
        }
        if tp.count == PARAMETERS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many template parameters"],
            ));
        }
        tp.parameters[tp.count] = self.template_parameter_name(system, tp.count)?;
        tp.count += 1;
        if self.is(b"=") {
            self.advance(system)?;
            tp.defaults[tp.count - 1] = self.default_argument(system)?;
        }
        Ok(())
    }

    pub(crate) fn value_argument(
        &mut self,
        system: &mut System,
        t: usize,
        i: usize,
        r: Range,
        row: usize,
        types: &mut Line,
    ) -> Result<(), Error> {
        let at = self.t;
        if let Some(lit) = self.cpp_string_nttp(system, r, row)? {
            let mut ty = Line::new();
            let mut args = Line::new();
            args.put(types.get());
            self.cpp_value_type(system, t, i, args.get(), &mut ty)?;
            if types.length > 0 {
                types.put(b" ");
            }
            types.put(b"(the ");
            types.put(ty.get());
            types.put(b" ");
            types.put(lit.get());
            types.put(b")");
            return Ok(());
        }
        {
            let mut ty = Line::new();
            let mut args = Line::new();
            args.put(types.get());
            self.cpp_value_type(system, t, i, args.get(), &mut ty)?;
            let mut canon = Line::new();
            self.canonical_types(ty.get(), &mut canon, 0);
            let mut ts = canon.get();
            while ts.starts_with(b"(const ") && ts.ends_with(b")") {
                ts = &ts[7..ts.len() - 1];
            }
            let vc = self.cpp.class(ts);
            if vc != NONE
                && !ts.ends_with(b"DebugLevelTemplateArgument")
                && !ts.ends_with(b"PermissionSet")
                && let Some(cs) = self.cpp_eval_struct_in(system, vc, r, row)?
            {
                if types.length > 0 {
                    types.put(b" ");
                }
                types.put(b"(the ");
                types.put(ts);
                types.put(b" (struct");
                let mut fi = 0usize;
                while fi < cs.count {
                    types.put(b" ");
                    let mut d = [0u8; 48];
                    let dn = cap_common::text::number::signed_wide(cs.fields[fi].v, &mut d);
                    types.put(&d[..dn]);
                    fi += 1;
                }
                types.put(b"))");
                return Ok(());
            }
        }
        if !self.cpp.dependent && !self.cpp.generic {
            let mut ty = Line::new();
            let mut args = Line::new();
            args.put(types.get());
            self.cpp_value_type(system, t, i, args.get(), &mut ty)?;
            if (ty.get() == b"auto"
                || ty.get().starts_with(b"(ptr ")
                || ty.get().starts_with(b"(fn "))
                && let Some(sym) = self.cpp_fn_template_nttp(system, r, row)?
            {
                if types.length > 0 {
                    types.put(b" ");
                }
                types.put(b"(the ");
                types.put(ty.get());
                types.put(b" ");
                types.put(sym.get());
                types.put(b")");
                return Ok(());
            }
        }
        let v = match self.cpp_evaluate_in(system, r, row)? {
            Some(v) => v,
            None if (self.cpp.dependent || self.cpp.generic)
                && self.value_parameter_named(system, t, i, r, types)? =>
            {
                return Ok(());
            }
            None if (self.cpp.dependent || self.cpp.generic)
                && self.dependent_member_value(system, t, i, r, row, types)? =>
            {
                return Ok(());
            }
            None if self.cpp.generic || self.cpp.dependent => {
                if types.length > 0 {
                    types.put(b" ");
                }
                types.put(b"(the auto _)");
                return Ok(());
            }
            None => {
                if let Some(sym) = self.cpp_symbol_nttp(system, r)? {
                    let mut ty = Line::new();
                    let mut args = Line::new();
                    args.put(types.get());
                    self.cpp_value_type(system, t, i, args.get(), &mut ty)?;
                    if ty.get() == b"auto"
                        || ty.get().starts_with(b"(ptr ")
                        || ty.get().starts_with(b"(fn ")
                    {
                        if types.length > 0 {
                            types.put(b" ");
                        }
                        types.put(b"(the ");
                        types.put(ty.get());
                        types.put(b" ");
                        types.put(sym.get());
                        types.put(b")");
                        return Ok(());
                    }
                }
                return Err(Error::at(
                    b"X005",
                    &at,
                    &[b"a non-type template argument the parse pass cannot evaluate is not in the covered C++ subset (specification section 11.4)"],
                ));
            }
        };
        let mut ty = Line::new();
        let mut args = Line::new();
        args.put(types.get());
        self.cpp_value_type(system, t, i, args.get(), &mut ty)?;
        if ty.get() == b"auto" {
            ty = Line::new();
            ty.put(match (v.bits, v.signed) {
                (1, _) => b"bool" as &[u8],
                (8, true) => b"i8",
                (8, false) => b"u8",
                (16, true) => b"i16",
                (16, false) => b"u16",
                (64, true) => b"i64",
                (64, false) => b"u64",
                (_, false) => b"u32",
                _ => b"i32",
            });
        }
        let mut value = self.cpp_value_in(system, v, ty.get())?;
        if ty.get().ends_with(b"DebugLevelTemplateArgument") && v.bits == 1 {
            value = if value == 0 { 4 } else { 0 };
        }
        if types.length > 0 {
            types.put(b" ");
        }
        types.put(b"(the ");
        types.put(ty.get());
        types.put(b" ");
        let mut digits = [0u8; 48];
        let k = cap_common::text::number::signed_wide(value, &mut digits);
        types.put(&digits[..k]);
        types.put(b")");
        Ok(())
    }

    fn value_parameter(&mut self, system: &mut System, tp: &mut Template) -> Result<(), Error> {
        if tp.pack != NONE {
            tp.pack_after = true;
        }
        if tp.count == PARAMETERS {
            return Err(Error::at(
                b"R010",
                &self.t,
                &[b"too many template parameters"],
            ));
        }
        let mut ty = Line::new();
        let of = self.cpp_earlier_parameter(system, tp)?;
        if self.is_keyword(Keyword::Auto) || self.is_keyword(Keyword::AutoType) {
            ty.put(b"auto");
            self.advance(system)?;
        } else if of != NONE {
            let (w, n) = self.cpp_word();
            ty.put(&w[..n]);
            self.advance(system)?;
        } else {
            let mut ctad_nttp = false;
            if self.t.kind == Kind::TypedefName {
                let ct = self.cpp.class_template(self.text());
                if ct != NONE {
                    let start = self.cpp_record(system)?;
                    self.advance(system)?;
                    if !self.is(b"<") {
                        self.cpp_stop();
                        let ctp = self.cpp.template_at(ct);
                        self.cpp_put_item(ctp.namespace, ctp.name(), &mut ty);
                        ctad_nttp = true;
                    } else {
                        let r = self.cpp_range(start);
                        self.cpp_replay(system, r.start, r.end, NONE)?;
                    }
                }
            }
            if !ctad_nttp {
                let a0 = self.mark();
                self.scope.enter(&self.t)?;
                let mut pi = 0;
                while pi < tp.count {
                    if tp.values & (1 << pi) == 0 {
                        self.scope.bind(system, tp.parameters[pi], true)?;
                    }
                    pi += 1;
                }
                let prev_generic = self.cpp.generic;
                let prev_declaring = self.cpp.declaring;
                let prev_declaring_count = self.cpp.declaring_count;
                self.cpp.generic = true;
                self.cpp.declaring = tp.parameters;
                self.cpp.declaring_count = tp.count;
                let r = self.type_name(system);
                self.cpp.generic = prev_generic;
                self.cpp.declaring = prev_declaring;
                self.cpp.declaring_count = prev_declaring_count;
                self.scope.leave(system)?;
                r?;
                let a1 = self.mark();
                self.cpp_copy(system, a0, a1, &mut ty)?;
                self.out.truncate(a0);
            }
        }
        if self.is(b"...") {
            if tp.pack == NONE {
                tp.pack = tp.count;
            }
            if tp.count < 16 {
                tp.pack_mask |= 1 << tp.count;
            }
            self.advance(system)?;
        }
        tp.value_of[tp.count] = of;
        if ty.overflow {
            return Err(self.cpp_long());
        }
        tp.values |= 1 << tp.count;
        tp.value_types[tp.count] = self.cpp_put(system, ty.get())?;
        tp.parameters[tp.count] = self.template_parameter_name(system, tp.count)?;
        tp.count += 1;
        if self.is(b"=") {
            self.advance(system)?;
            tp.defaults[tp.count - 1] = self.default_argument(system)?;
        }
        Ok(())
    }

    fn value_parameter_named(
        &mut self,
        system: &mut System,
        t: usize,
        i: usize,
        r: Range,
        types: &mut Line,
    ) -> Result<bool, Error> {
        let (token, next) = self.cpp_load_kept(system, r.start)?;
        if next < r.end || !(token.kind == Kind::Identifier || token.kind == Kind::TypedefName) {
            return Ok(false);
        }
        let mut name = Line::new();
        let kept = self.cpp_keep_spelling();
        let _ = self.cpp_load(system, r.start)?;
        name.put(&self.pp.text[..token.length]);
        self.cpp_restore_spelling(&kept);
        let id = self.pp.intern(system, name.get())?;
        let declaring = self.cpp.generic && self.cpp_declaring_name(id);
        if !declaring && self.dependent_parameter(system, name.get())? == NONE {
            return Ok(false);
        }
        let mut ty = Line::new();
        let mut args = Line::new();
        args.put(types.get());
        self.cpp_value_type(system, t, i, args.get(), &mut ty)?;
        if types.length > 0 {
            types.put(b" ");
        }
        types.put(b"(the ");
        types.put(ty.get());
        types.put(b" ");
        types.put(name.get());
        types.put(b")");
        Ok(true)
    }

    fn write_instance_origin(
        &mut self,
        system: &mut System,
        it: &Instance,
        tp: &Template,
        instance_file: u64,
        template_file: u64,
    ) -> Result<(), Error> {
        if let Some(w) = &mut self.pp.origins.writer {
            let unit = self.pp.origins.unit;
            let u = it.token;
            let parent = Origin::new(
                0,
                Source::Span,
                0,
                instance_file,
                u.offset,
                u.offset + u.length as u64,
            );
            let p = match w.origin(system, unit, parent, b"") {
                Ok(p) => p,
                Err(e) => return Err(Error::facts(e)),
            };
            let d = tp.token;
            let o = Origin::new(0, Source::Template, p, template_file, d.offset, tp.end);
            if let Err(e) = w.origin(system, unit, o, &it.mangled[..it.mangled_length]) {
                return Err(Error::facts(e));
            }
        }
        Ok(())
    }
}

impl Parser {
    pub(crate) fn cpp_member_types(&self, line: &mut Line) {
        const HEAD: &[u8] = b"(member-type ";
        loop {
            let text = line.get();
            let at = match super::declarations::find(text, HEAD) {
                Some(at) => at,
                None => return,
            };
            let mut start = at;
            let mut k = at + HEAD.len();
            while k < text.len() && text[k] != b')' {
                if text[k..].starts_with(HEAD) {
                    start = k;
                }
                k += 1;
            }
            let inner = &text[start + HEAD.len()..k];
            let mut space = 0;
            while space < inner.len() && inner[space] != b' ' {
                space += 1;
            }
            if space == inner.len() {
                return;
            }
            let c = self.cpp.class(&inner[..space]);
            let member_name = &inner[space + 1..];
            let i = if c == NONE {
                NONE
            } else {
                self.cpp.member_typedef_of(c, member_name)
            };
            let nested = if c != NONE && i == NONE {
                self.cpp.nested_class_visible(c, member_name)
            } else {
                NONE
            };
            let nested_enum = if c != NONE && i == NONE && nested == NONE {
                let mut ftag = NONE;
                let mut cur_c = c;
                let mut steps = 0usize;
                while cur_c != NONE && steps < 16 && ftag == NONE {
                    let mut ti = 0usize;
                    while ti < self.cpp.tag_count {
                        if self.cpp.tags[ti].1 == b"enum."
                            && self.cpp.tag_classes[ti] == cur_c
                            && &self.cpp.tags[ti].0[..self.cpp.tags[ti].2] == member_name
                        {
                            ftag = ti;
                            break;
                        }
                        ti += 1;
                    }
                    cur_c = self.cpp.class_at(cur_c).base;
                    steps += 1;
                }
                ftag
            } else {
                NONE
            };
            if c != NONE && member_name == b"type" {
                let c_row = self.cpp.class_at(c);
                let clisp = c_row.lisp();
                if clisp.starts_with(b"std.__1.add_pointer<")
                    || clisp.starts_with(b"std.add_pointer<")
                {
                    let mut ap_inst = NONE;
                    let mut ii = 0usize;
                    while ii < self.cpp.instance_count {
                        if self.cpp.instance_at(ii).class == c {
                            ap_inst = ii;
                            break;
                        }
                        ii += 1;
                    }
                    if ap_inst != NONE {
                        let inst = self.cpp.instance_at(ap_inst);
                        if inst.bindings[0] != NONE {
                            let b0 = self.cpp.binding_at(inst.bindings[0]);
                            let mut inner = b0.lisp();
                            if inner.starts_with(b"(lease read ") && inner.ends_with(b")") {
                                inner = &inner[12..inner.len() - 1];
                            } else if inner.starts_with(b"(lease write ") && inner.ends_with(b")") {
                                inner = &inner[13..inner.len() - 1];
                            } else if inner.starts_with(b"(rref ") && inner.ends_with(b")") {
                                inner = &inner[6..inner.len() - 1];
                            }
                            let mut replaced = Line::new();
                            replaced.put(&text[..start]);
                            replaced.put(b"(ptr ");
                            replaced.put(inner);
                            replaced.put(b")");
                            replaced.put(&text[k + 1..]);
                            *line = replaced;
                            continue;
                        }
                    }
                }
            }
            if i == NONE && nested == NONE && nested_enum == NONE {
                if c != NONE && member_name == b"type" {
                    let c_row = self.cpp.class_at(c);
                    let clisp = c_row.lisp();
                    if clisp.starts_with(b"std.__1.tuple_element<")
                        || clisp.starts_with(b"std.tuple_element<")
                        || clisp.starts_with(b"std.__1.variant_alternative<")
                        || clisp.starts_with(b"std.variant_alternative<")
                    {
                        let mut te_inst = NONE;
                        let mut ii = 0usize;
                        while ii < self.cpp.instance_count {
                            if self.cpp.instance_at(ii).class == c {
                                te_inst = ii;
                                break;
                            }
                            ii += 1;
                        }
                        if te_inst != NONE {
                            let inst = self.cpp.instance_at(te_inst);
                            if inst.bindings[0] != NONE && inst.bindings[1] != NONE {
                                let b0 = self.cpp.binding_at(inst.bindings[0]);
                                let mut s0 = b0.lisp();
                                while s0.starts_with(b"(the ") && s0.ends_with(b")") {
                                    let mut sp = 5usize;
                                    let mut depth = 0u32;
                                    while sp < s0.len() - 1 {
                                        let ch = s0[sp];
                                        if ch == b'(' {
                                            depth += 1;
                                        } else if ch == b')' && depth > 0 {
                                            depth -= 1;
                                        } else if ch == b' ' && depth == 0 {
                                            break;
                                        }
                                        sp += 1;
                                    }
                                    if sp + 1 >= s0.len() {
                                        break;
                                    }
                                    s0 = &s0[sp + 1..s0.len() - 1];
                                }
                                let mut idx = 0usize;
                                let mut ok_idx = !s0.is_empty();
                                let mut di = 0usize;
                                while di < s0.len() {
                                    if s0[di].is_ascii_digit() {
                                        idx = idx * 10 + (s0[di] - b'0') as usize;
                                    } else {
                                        ok_idx = false;
                                        break;
                                    }
                                    di += 1;
                                }
                                let b1 = self.cpp.binding_at(inst.bindings[1]);
                                let mut s1 = b1.lisp();
                                if s1.starts_with(b"(const ") && s1.ends_with(b")") {
                                    s1 = &s1[7..s1.len() - 1];
                                }
                                let cc = self.cpp.class(s1);
                                let is_container = s1.starts_with(b"std.__1.tuple<")
                                    || s1.starts_with(b"std.tuple<")
                                    || s1.starts_with(b"std.__1.pair<")
                                    || s1.starts_with(b"std.pair<")
                                    || s1.starts_with(b"std.__1.array<")
                                    || s1.starts_with(b"std.array<")
                                    || s1.starts_with(b"std.__1.variant<")
                                    || s1.starts_with(b"std.variant<");
                                if ok_idx && cc != NONE && is_container {
                                    let mut cinst_row = NONE;
                                    let mut ci = 0usize;
                                    while ci < self.cpp.instance_count {
                                        if self.cpp.instance_at(ci).class == cc {
                                            cinst_row = ci;
                                            break;
                                        }
                                        ci += 1;
                                    }
                                    if cinst_row != NONE {
                                        let cinst = self.cpp.instance_at(cinst_row);
                                        let elem_idx = if s1.starts_with(b"std.__1.array<")
                                            || s1.starts_with(b"std.array<")
                                        {
                                            0
                                        } else {
                                            idx
                                        };
                                        if elem_idx < super::state::PARAMETERS
                                            && cinst.bindings[elem_idx] != NONE
                                        {
                                            let eb = self.cpp.binding_at(cinst.bindings[elem_idx]);
                                            let mut replaced = Line::new();
                                            replaced.put(&text[..start]);
                                            replaced.put(eb.lisp());
                                            replaced.put(&text[k + 1..]);
                                            *line = replaced;
                                            continue;
                                        }
                                    }
                                } else if ok_idx
                                    && 1 + idx < super::state::PARAMETERS
                                    && inst.bindings[1 + idx] != NONE
                                {
                                    let eb = self.cpp.binding_at(inst.bindings[1 + idx]);
                                    let mut replaced = Line::new();
                                    replaced.put(&text[..start]);
                                    replaced.put(eb.lisp());
                                    replaced.put(&text[k + 1..]);
                                    *line = replaced;
                                    continue;
                                }
                            }
                        }
                    }
                }
                return;
            }
            let mut replaced = Line::new();
            replaced.put(&text[..start]);
            if i != NONE {
                let mut t = [0u8; super::state::TYPE];
                let n = self.cpp.typedef_type(i, &mut t);
                replaced.put(&t[..n]);
            } else if nested != NONE {
                let nk = self.cpp.class_at(nested);
                replaced.put(nk.lisp());
            } else {
                self.cpp_tag_lisp(nested_enum, &mut replaced);
            }
            replaced.put(&text[k + 1..]);
            *line = replaced;
        }
    }

    pub(crate) fn instance_signature(
        &mut self,
        system: &mut System,
        sig: &[u8],
        tp: &Template,
        args: &Lisp,
        first: usize,
        out: &mut Line,
    ) -> Result<(), Error> {
        let mut names = [[0u8; 64]; PARAMETERS];
        let mut lengths = [0usize; PARAMETERS];
        let mut i = 0;
        while i < tp.count {
            let k = self.pp.spelling(system, tp.parameters[i], &mut names[i])?;
            lengths[i] = if k < 64 { k } else { 64 };
            i += 1;
        }
        let mut at = if sig.len() >= 4 && &sig[..4] == b"(fn " {
            4
        } else {
            0
        };
        while at < sig.len() {
            if delimiter(sig[at]) {
                out.put(&sig[at..at + 1]);
                at += 1;
                continue;
            }
            let start = at;
            while at < sig.len() && !delimiter(sig[at]) {
                at += 1;
            }
            let atom = &sig[start..at];
            let mut replaced = false;
            let mut a = first;
            i = 0;
            while i < tp.count && a != NIL {
                if atom == &names[i][..lengths[i]] {
                    let ab = args.bytes(a);
                    if at < sig.len()
                        && sig[at] == b')'
                        && ab.starts_with(b"(the ")
                        && ab.ends_with(b")")
                        && is_inside_the(out.get())
                    {
                        out.put(unwrap_the_value(ab));
                    } else {
                        out.put(ab);
                    }
                    replaced = true;
                    break;
                }
                a = args.next(a);
                i += 1;
            }
            if !replaced {
                out.put(atom);
            }
        }
        self.cpp_member_types(out);
        Ok(())
    }
}

impl Parser {
    pub fn template_id(
        &mut self,
        system: &mut System,
        t: usize,
        at: &Token,
    ) -> Result<usize, Error> {
        let tp = self.cpp.template_at(t);
        let mut given = Line::new();
        self.cpp.arguments_of = t;
        let limit = if tp.pack != NONE {
            PARAMETERS
        } else {
            tp.count
        };
        let count = self.template_arguments(system, limit, &mut given)?;
        if given.overflow {
            return Err(self.cpp_long());
        }
        let target = if tp.pack != NONE && self.cpp.specialisation(t, 0) == NONE {
            let arity = count.saturating_sub(tp.pack);
            self.cpp_class_pack_row(system, t, arity, at)?
        } else {
            t
        };
        self.instance_for(system, target, given.get(), at)
    }

    pub(crate) fn bind(
        &mut self,
        system: &mut System,
        lisp: &[u8],
        at: &Token,
    ) -> Result<usize, Error> {
        let h = super::state::name_hash(lisp);
        let mut i = 0;
        while i < self.cpp.binding_count {
            if i < super::state::HASH_CAP && self.cpp.binding_hashes[i] != h {
                i += 1;
                continue;
            }
            if self.cpp.binding_at(i).lisp() == lisp {
                return Ok(i);
            }
            i += 1;
        }
        if self.cpp.binding_count == BINDINGS {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many distinct template arguments (BINDINGS)"],
            ));
        }
        let b = self.cpp.binding_count;
        let mut row = Binding {
            name: 0,
            lisp: [0; TYPE],
            length: 0,
        };
        if !keep(&mut row.lisp, &mut row.length, lisp) {
            return Err(Error::at(
                b"R010",
                at,
                &[b"a template argument's type is too long (TYPE)"],
            ));
        }
        let mut spelled = [0u8; 32];
        let n = super::tokens::bound_spelling(b, &mut spelled);
        row.name = self.pp.intern(system, &spelled[..n])?;
        let b = match self.cpp.push_binding(&row) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many distinct template arguments (BINDINGS)"],
                ));
            }
        };
        Ok(b)
    }

    pub(crate) fn bind_types(
        &mut self,
        system: &mut System,
        row: usize,
        types: &[u8],
        from: usize,
        at: &Token,
    ) -> Result<(), Error> {
        if types.is_empty() {
            return Ok(());
        }
        let mut args = Lisp::new();
        let mut a = match args.read(types) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let mut i = 0;
        while a != NIL && i < PARAMETERS {
            if i >= from {
                let b = self.bind(system, args.bytes(a), at)?;
                self.cpp.set_instance_binding(row, i, b);
            }
            a = args.next(a);
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn bodiless_rest(
        &mut self,
        system: &mut System,
        tp: &Template,
        what: &[u8],
        line: &mut Line,
    ) -> Result<(), Error> {
        line.put(b", :uncovered \"");
        line.put(what);
        line.put(b"\"} [");
        let mut i = 0;
        while i < tp.count {
            if i > 0 {
                line.put(b" ");
            }
            let value = tp.values & (1 << i) != 0;
            line.put(if value {
                b"(value " as &[u8]
            } else {
                b"(typename "
            });
            let mut spelled = [0u8; NAME];
            let k = self.pp.spelling(system, tp.parameters[i], &mut spelled)?;
            line.put(&spelled[..if k < NAME { k } else { NAME }]);
            if value {
                line.put(b" ");
                let mut ty = Line::new();
                self.cpp_get(system, tp.value_types[i], &mut ty)?;
                line.put(ty.get());
            }
            if i == tp.pack {
                line.put(b" {:pack true}");
            }
            line.put(b")");
            i += 1;
        }
        line.put(b"])\n");
        Ok(())
    }

    pub(crate) fn cpp_bound_type(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        let b = self.cpp.bound(self.text());
        if b == NONE {
            return Ok(false);
        }
        let binding = self.cpp.binding_at(b);
        let tok_start = self.cpp_record(system)?;
        self.advance(system)?;
        if self.is(b"<") {
            let bname = binding.lisp();
            let mut t_found = NONE;
            let mut ti = 0usize;
            while ti < self.cpp.template_count {
                let tp = self.cpp.template_at(ti);
                if (tp.class || tp.alias)
                    && tp.owner == NONE
                    && tp.primary == NONE
                    && tp.name() == bname
                {
                    t_found = ti;
                    if tp.defined {
                        break;
                    }
                }
                ti += 1;
            }
            let r = self.cpp_range(tok_start);
            if t_found != NONE {
                self.cpp_replay(system, r.start, r.end, NONE)?;
                return self.cpp_template_type_member(system, s, t_found);
            }
        } else {
            self.cpp_stop();
        }
        self.write(system, binding.lisp())?;
        s.written = true;
        if self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            if self.cpp_is(b"template") {
                self.advance(system)?;
            }
            if !self.is_name() {
                return Err(self.expected(b"a member type name after `::`"));
            }
            let (mw, mn) = self.cpp_word();
            let c = {
                let bc = self.cpp.bound_class(b);
                if bc != NONE {
                    bc
                } else {
                    self.cpp_class_of_type(binding.lisp())
                }
            };
            let td = if c != NONE {
                self.cpp.member_typedef_of(c, &mw[..mn])
            } else {
                NONE
            };
            let nested = if c != NONE && td == NONE {
                self.cpp.nested_class_visible(c, &mw[..mn])
            } else {
                NONE
            };
            let mct = if c != NONE && td == NONE && nested == NONE {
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
                let end = self.mark();
                let blen = binding.lisp().len() as u64;
                if end >= blen {
                    self.out.truncate(end - blen);
                }
                return self.cpp_template_type_member(system, s, mct);
            }
            if td != NONE || nested != NONE {
                let end = self.mark();
                let blen = binding.lisp().len() as u64;
                if end >= blen {
                    self.out.truncate(end - blen);
                }
                if td != NONE {
                    let mut tbuf = [0u8; TYPE];
                    let tn = self.cpp.typedef_type(td, &mut tbuf);
                    self.write(system, &tbuf[..tn])?;
                } else {
                    let nk = self.cpp.class_at(nested);
                    self.write(system, nk.lisp())?;
                }
            } else {
                let end = self.mark();
                let blen = binding.lisp().len() as u64;
                if end >= blen {
                    self.wrap(system, end - blen, b"(member-type ")?;
                    self.write(system, b" ")?;
                    self.write(system, &mw[..mn])?;
                    self.write(system, b")")?;
                }
            }
            self.advance(system)?;
        }
        Ok(true)
    }

    fn cpp_complete_pending(
        &mut self,
        system: &mut System,
        t: usize,
        c: usize,
        at: &Token,
    ) -> Result<(), Error> {
        let k = self.cpp.class_at(c);
        if k.complete || k.template != t || self.cpp.making == c || self.cpp.is_instantiating(c) {
            return Ok(());
        }
        let row = self.cpp.instance_of(c);
        if row == NONE {
            return Ok(());
        }
        let mut args = Line::new();
        args.put(&k.args[..k.args_length]);
        let chosen = self.choose_specialisation(system, t, row, args.get(), at)?;
        if !self.cpp.template_at(chosen).defined {
            return Ok(());
        }
        self.instantiate_class(system, row)
    }

    pub(crate) fn cpp_complete_pending_class(
        &mut self,
        system: &mut System,
        c: usize,
        at: &Token,
    ) -> Result<(), Error> {
        if c == NONE || self.cpp.in_pattern || self.cpp.generic || self.cpp.dependent {
            return Ok(());
        }
        let k = self.cpp.class_at(c);
        if k.complete || k.template == NONE {
            return Ok(());
        }
        self.cpp_complete_pending(system, k.template, c, at)
    }

    pub(crate) fn cpp_default_between(
        &mut self,
        system: &mut System,
        t: usize,
        i: usize,
        types: &mut Line,
        at: &Token,
    ) -> Result<(), Error> {
        let row = self.cpp_default_row(system, t, types, at)?;
        self.cpp_default_in(system, row, i, types, at)
    }

    fn cpp_default_in(
        &mut self,
        system: &mut System,
        row: usize,
        i: usize,
        types: &mut Line,
        at: &Token,
    ) -> Result<(), Error> {
        let t = self.cpp.instance_at(row).template;
        let tp = self.cpp.template_at(t);
        let outer_ns = self.cpp.namespace;
        let outer_class = self.cpp.class;
        self.cpp.namespace = tp.namespace;
        if tp.owner != NONE {
            self.cpp.class = tp.owner;
        }
        let res = if tp.values & (1 << i) != 0 {
            self.value_argument(system, t, i, tp.defaults[i], row, types)
        } else {
            self.default_type(system, row, tp.defaults[i], types)
        };
        self.cpp.namespace = outer_ns;
        self.cpp.class = outer_class;
        res?;
        self.bind_types(system, row, types.get(), i, at)
    }

    fn cpp_default_row(
        &mut self,
        system: &mut System,
        t: usize,
        types: &Line,
        at: &Token,
    ) -> Result<usize, Error> {
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        let row = match self.cpp.push_instance(&Instance::new(t, *at)) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        self.bind_types(system, row, types.get(), 0, at)?;
        Ok(row)
    }

    pub(crate) fn cpp_defaults(
        &mut self,
        system: &mut System,
        t: usize,
        count: usize,
        types: &mut Line,
        at: &Token,
    ) -> Result<usize, Error> {
        let tp = self.cpp.template_at(t);
        let mut i = count;
        while i < tp.count {
            if tp.defaults[i].is_empty() {
                return Err(Error::at(
                    b"X006",
                    at,
                    &[b"too few template arguments for `", tp.name(), b"`"],
                ));
            }
            i += 1;
        }
        let row = self.cpp_default_row(system, t, types, at)?;
        i = count;
        while i < tp.count {
            self.cpp_default_in(system, row, i, types, at)?;
            i += 1;
        }
        Ok(row)
    }

    pub(crate) fn cpp_generic_or_text(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
        line: &Line,
    ) -> Result<bool, Error> {
        let out = self.mark();
        let hoisted = self.hoisted.length();
        let resume = self.cpp_resume_point(system)?;
        let (fulls, temps) = (self.cpp.full_count, self.cpp.temp_count);
        let (direct, arguments) = (self.cpp.direct, self.cpp.arguments);
        self.cpp_write_line(system, line)?;
        match self.generic_form(system, tp, t) {
            Ok(()) => {
                self.write(system, b")\n")?;
                Ok(true)
            }
            Err(e) if e.code == b"X005" || e.code == b"X006" || e.code == b"R010" => {
                let n = e.detail_length.min(self.cpp.uncovered.len());
                let mut k = 0;
                while k < n {
                    let b = e.detail[k];
                    self.cpp.uncovered[k] = if b == b'"' || b == b'\\' { b'\'' } else { b };
                    k += 1;
                }
                self.cpp.uncovered_length = n;
                self.out.truncate(out);
                self.hoisted.truncate(hoisted);
                self.cpp.full_count = fulls;
                self.cpp.temp_count = temps;
                self.cpp.direct = direct;
                self.cpp.arguments = arguments;
                self.cpp_back_to(system, &resume)?;
                Ok(false)
            }
            Err(e) => Err(e),
        }
    }

    pub(crate) fn cpp_resume(&mut self, kept: (bool, u32, u64)) {
        self.cpp.recording = kept.0;
        self.cpp.record_depth = kept.1;
        self.cpp.last = kept.2;
        if kept.0 {
            self.cpp.saved = self.cpp.count;
        }
    }

    fn cpp_spell(&mut self, system: &mut System, r: Range, lines: bool) -> Result<(), Error> {
        let kept = self.cpp_keep_spelling();
        let mut buf = [0u8; SPELLED + 1];
        let mut n = 0;
        let mut any = false;
        let mut at = r.start;
        let mut result = Ok(());
        while at < r.end {
            let (t, next) = self.cpp_load(system, at)?;
            at = next;
            let k = t.length;
            if k > SPELLED {
                result = Err(Error::at(
                    b"R010",
                    &t,
                    &[b"a token too long for a template's generic form"],
                ));
                break;
            }
            if any && ((lines && t.first) || n + k + 1 > SPELLED) {
                self.write(system, b" ")?;
                self.string(system, &buf[..n])?;
                n = 0;
            }
            if n > 0 && t.space {
                buf[n] = b' ';
                n += 1;
            }
            buf[n..n + k].copy_from_slice(&self.pp.text[..k]);
            n += k;
            any = true;
        }
        self.cpp_restore_spelling(&kept);
        result?;
        self.write(system, b" ")?;
        self.string(system, &buf[..n])
    }

    pub(crate) fn cpp_suspend(&mut self) -> (bool, u32, u64) {
        let kept = (self.cpp.recording, self.cpp.record_depth, self.cpp.last);
        self.cpp.recording = false;
        self.cpp.record_depth = 0;
        kept
    }

    pub(crate) fn cpp_template_type(
        &mut self,
        system: &mut System,
        s: &mut crate::parse::specifiers::Specifiers,
        t: usize,
    ) -> Result<bool, Error> {
        let at = self.t;
        let before = self.mark();
        self.advance(system)?;
        if self.cpp.template_at(t).alias {
            return self.alias_type(system, s, t, &at);
        }
        if self.cpp.generic {
            return self.generic_template_type(system, s, t, &at, before);
        }
        if self.cpp.dependent && self.is(b"<") {
            let mut types = Line::new();
            self.cpp.arguments_of = t;
            self.template_arguments(system, PARAMETERS, &mut types)?;
            if types.overflow {
                return Err(self.cpp_long());
            }
            let tp = self.cpp.template_at(t);
            let owner = self.cpp.generic_owner;
            if owner != NONE && self.cpp.class_at(owner).template == t {
                let k = self.cpp.class_at(owner);
                self.write(system, k.lisp())?;
                s.written = true;
                self.cpp_class_qualifier(system, before, owner, NONE)?;
                return Ok(true);
            }
            if self.dependent_arguments(system, types.get())? {
                let mut line = Line::new();
                line.put(INSTANCE_HEAD);
                if tp.owner != NONE {
                    line.put(self.cpp.class_at(tp.owner).lisp());
                    line.put(b".");
                    line.put(tp.name());
                } else {
                    self.cpp_put_item(tp.namespace, tp.name(), &mut line);
                }
                line.put(b" ");
                line.put(types.get());
                line.put(b")");
                self.cpp_write_line(system, &line)?;
                s.written = true;
                return Ok(true);
            }
            let c = self.instance_for(system, t, types.get(), &at)?;
            let k = self.cpp.class_at(c);
            self.write(system, k.lisp())?;
            s.written = true;
            return Ok(true);
        }
        let c = if self.is(b"<") {
            self.template_id(system, t, &at)?
        } else {
            let mut k = self.cpp.enclosing_template_class(self.cpp.class, t);
            if k == NONE
                && self.cpp.qualified.found
                && self.cpp.qualified.class != NONE
                && self.cpp.class_at(self.cpp.qualified.class).template == t
            {
                k = self.cpp.qualified.class;
            }
            if k == NONE {
                if self.cpp_ctad(system, s, t, &at)? {
                    return Ok(true);
                }
                return Err(Error::at(
                    b"X006",
                    &at,
                    &[b"could not deduce template arguments for class template"],
                ));
            }
            k
        };
        let k = self.cpp.class_at(c);
        self.write(system, k.lisp())?;
        s.written = true;
        self.cpp_class_qualifier(system, before, c, NONE)?;
        Ok(true)
    }

    pub(crate) fn default_read(
        &mut self,
        system: &mut System,
        row: usize,
        r: Range,
        types: &mut Line,
    ) -> Result<(), Error> {
        let floor = self.cpp_bounded(system, r, row)?;
        let a0 = self.mark();
        let read = self.type_name(system);
        let end = self.cpp_bounded_end(system, floor, read.is_ok(), b"a default template argument");
        read?;
        end?;
        let a1 = self.mark();
        if types.length > 0 {
            types.put(b" ");
        }
        self.cpp_copy(system, a0, a1, types)?;
        self.out.truncate(a0);
        Ok(())
    }

    fn default_type(
        &mut self,
        system: &mut System,
        row: usize,
        r: Range,
        types: &mut Line,
    ) -> Result<(), Error> {
        let before = self.t;
        let kept = self.cpp_suspend();
        let result = self.default_read(system, row, r, types);
        self.cpp_resume(kept);
        result?;
        if !(before.kind == Kind::End && self.t.kind == Kind::End)
            && (self.t.offset != before.offset || self.t.file != before.file)
        {
            return Err(Error::at(
                b"X005",
                &before,
                &[b"a default template argument that is not one type name"],
            ));
        }
        Ok(())
    }

    pub(crate) fn generic_template_type(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
        t: usize,
        at: &Token,
        before: u64,
    ) -> Result<bool, Error> {
        if !self.is(b"<") {
            let enc = self.cpp.enclosing_template_class(self.cpp.class, t);
            if enc != NONE {
                let k = self.cpp.class_at(enc);
                self.write(system, k.lisp())?;
                s.written = true;
                self.cpp_class_qualifier(system, before, enc, NONE)?;
                return Ok(true);
            }
            if self.cpp.qualified.found && self.cpp.qualified.template == t {
                let tp = self.cpp.template_at(t);
                self.write(system, tp.name())?;
                s.written = true;
                return Ok(true);
            }
            return Err(Error::at(
                b"X005",
                at,
                &[b"a class template's name without its arguments (class template argument deduction) is not in the covered C++ subset"],
            ));
        }
        let mut types = Line::new();
        self.cpp.arguments_of = t;
        let count = self.template_arguments(system, PARAMETERS, &mut types)?;
        s.written = true;
        if self.is(b":")
            && self.cpp_top_level()
            && self.cpp.declaring_count > 0
            && !self.cpp.member_of_type
        {
            let row = self.qualifier_row(system, t, types.get(), at)?;
            self.cpp_class_qualifier(system, before, NONE, row)?;
            return Ok(true);
        }
        let tp = self.cpp.template_at(t);
        if count < tp.count {
            let row = self.cpp_defaults(system, t, count, &mut types, at)?;
            if self.cpp.instance_count == row + 1 {
                self.cpp.instance_count -= 1;
            }
        } else if tp.pack == NONE && count > tp.count {
            return Err(Error::at(
                b"X006",
                at,
                &[b"too many template arguments for `", tp.name(), b"`"],
            ));
        }
        let mut line = Line::new();
        line.put(INSTANCE_HEAD);
        if tp.owner != NONE {
            line.put(self.cpp.class_at(tp.owner).lisp());
            line.put(b".");
            line.put(tp.name());
        } else {
            self.cpp_put_item(tp.namespace, tp.name(), &mut line);
        }
        line.put(b" ");
        line.put(types.get());
        line.put(b")");
        if line.overflow || types.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())?;
        Ok(true)
    }

    pub(crate) fn instance_body(
        &mut self,
        system: &mut System,
        tp: &Template,
        row: usize,
    ) -> Result<(), Error> {
        let saved_scope = self.scope.suspend(system)?;
        if let Err(e) = self.cpp_replay(system, tp.tokens.start, tp.tokens.end, row) {
            let _ = self.scope.resume(system, saved_scope);
            return Err(e);
        }
        let result = self.class_specifier(system);
        self.scope.resume(system, saved_scope)?;
        result
    }

    pub(crate) fn instance_class(
        &mut self,
        t: usize,
        name: &[u8],
        types: &[u8],
        row: usize,
        at: &Token,
    ) -> Result<usize, Error> {
        if self.cpp.class_count == CLASSES {
            return Err(Error::at(b"R010", at, &[b"too many classes (CLASSES)"]));
        }
        let tp = self.cpp.template_at(t);
        let _c = self.cpp.class_count;
        let mut k = Class::new();
        keep(&mut k.name, &mut k.length, tp.name());
        k.namespace = tp.namespace;
        k.template = t;
        k.outer = tp.owner;
        if !keep(&mut k.lisp, &mut k.lisp_length, name)
            || !keep(&mut k.args, &mut k.args_length, types)
        {
            return Err(Error::at(
                b"R010",
                at,
                &[b"a class instance's name is too long"],
            ));
        }
        let c = match self.cpp.push_class(&k) {
            Some(i) => i,
            None => return Err(Error::at(b"R010", at, &[b"too many classes (CLASSES)"])),
        };
        if tp.owner != NONE && c < super::state::HASH_CAP {
            self.cpp.class_enclosing[c] = super::state::idx_u16(tp.owner);
        }
        let mut it = self.cpp.instance_at(row);
        it.class = c;
        keep(&mut it.mangled, &mut it.mangled_length, name);
        self.cpp.set_instance(row, &it);
        Ok(c)
    }

    pub(crate) fn instance_for(
        &mut self,
        system: &mut System,
        t: usize,
        given: &[u8],
        at: &Token,
    ) -> Result<usize, Error> {
        let mut tp = self.cpp.template_at(t);
        let mut types = Line::new();
        types.put(given);
        let mut count = 0usize;
        if !given.is_empty() {
            let mut l = Lisp::new();
            let mut a = match l.read(given) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            };
            while a != NIL {
                count += 1;
                a = l.next(a);
            }
        }
        let has_specs = self.cpp.specialisation(t, 0) != NONE;
        let t = if tp.pack != NONE && !has_specs {
            let arity = count.saturating_sub(tp.pack);
            let row = self.cpp_class_pack_row(system, t, arity, at)?;
            tp = self.cpp.template_at(row);
            row
        } else {
            t
        };
        if tp.pack == NONE && count > tp.count {
            return Err(Error::at(
                b"X006",
                at,
                &[b"too many template arguments for `", tp.name(), b"`"],
            ));
        }
        let row = if tp.pack != NONE {
            if self.cpp.instance_count == INSTANCES {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
            let init_inst = Instance::new(t, *at);

            match self.cpp.push_instance(&init_inst) {
                Some(i) => i,
                None => {
                    return Err(Error::at(
                        b"R010",
                        at,
                        &[b"too many template instances (INSTANCES)"],
                    ));
                }
            }
        } else {
            self.cpp_defaults(system, t, count, &mut types, at)?
        };
        if types.overflow {
            return Err(self.cpp_long());
        }
        let mut name = Line::new();
        self.instance_name(t, types.get(), &mut name, at)?;
        let found = self.cpp.class(name.get());
        if found != NONE {
            if self.cpp.instance_count == row + 1 {
                self.cpp.instance_count -= 1;
            }
            if !self.cpp.in_pattern {
                self.cpp_complete_pending(system, t, found, at)?;
            }
            return Ok(found);
        }
        let mut chosen = self.choose_specialisation(system, t, row, types.get(), at)?;
        if chosen == t
            && self.cpp.template_at(t).refused
            && !self.cpp.template_at(t).defined
            && !self.cpp.generic
            && !self.cpp.dependent
        {
            let tp = self.cpp.template_at(t);
            return Err(Error::at(
                b"X005",
                at,
                &[
                    b"an instance of `",
                    tp.name(),
                    b"`, one of whose specialisations was left out as not covered (W017), is not in the covered C++ subset",
                ],
            ));
        }
        if chosen == t && self.cpp.template_at(t).pack != NONE {
            let arity = count.saturating_sub(self.cpp.template_at(t).pack);
            let expanded = self.cpp_class_pack_row(system, t, arity, at)?;
            let mut inst = self.cpp.instance_at(row);
            inst.template = expanded;
            self.cpp.set_instance(row, &inst);
            self.bind_types(system, row, types.get(), 0, at)?;
            chosen = expanded;
        }
        if !self.cpp.template_at(chosen).defined {
            let c = self.instance_class(t, name.get(), types.get(), row, at)?;
            if !self.cpp.generic && !self.cpp.dependent {
                self.cpp.set_class_forward(c, true);
                self.cpp.forwards += 1;
            }
            return Ok(c);
        }
        let c = self.instance_class(t, name.get(), types.get(), row, at)?;
        self.instantiate_class(system, row)?;
        Ok(c)
    }

    fn instance_name(
        &mut self,
        t: usize,
        types: &[u8],
        name: &mut Line,
        at: &Token,
    ) -> Result<(), Error> {
        let tp = self.cpp.template_at(t);
        if tp.owner != NONE {
            name.put(self.cpp.class_at(tp.owner).lisp());
            name.put(b".");
            name.put(tp.name());
        } else {
            self.cpp_put_item(tp.namespace, tp.name(), name);
        }
        name.put(b"<");
        if !types.is_empty() {
            let mut args = Lisp::new();
            let first = match args.read(types) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            };
            let mut g = Mangler::new();
            let typedefs = self.cpp.typedefs();
            let mut a = first;
            while a != NIL {
                g.plain_type(&args, a, &typedefs);
                a = args.next(a);
            }
            if g.unknown {
                return Err(Error::at(
                    b"X005",
                    at,
                    &[
                        b"a template argument cannot be mangled in the covered C++ subset (",
                        types,
                        b")",
                    ],
                ));
            }
            if g.out.overflow || name.length + g.out.length + 1 > 200 {
                let h: u64 = g.out.hash;
                let mut hex = [0u8; 17];
                hex[0] = b'H';
                let digits = b"0123456789abcdef";
                let mut i = 0usize;
                while i < 16 {
                    let shift = (15 - i) * 4;
                    hex[1 + i] = digits[((h >> shift) & 0xf) as usize];
                    i += 1;
                }
                name.put(&hex);
            } else {
                name.put(g.out.get());
            }
        }
        name.put(b">");
        if name.overflow {
            return Err(self.cpp_long());
        }
        Ok(())
    }

    fn instantiate_class(&mut self, system: &mut System, row: usize) -> Result<(), Error> {
        let it = self.cpp.instance_at(row);
        let tp = self.cpp.template_at(it.template);
        self.instance_origin(system, &it, &tp)?;
        let kept = self.cpp_suspend();
        let class = self.cpp.class;
        let method = self.cpp.method;
        let member_typedef = self.cpp.member_typedef;
        let making = self.cpp.making;
        let function_depth = self.cpp.function_depth;
        let result_type = self.cpp.result;
        let operand = self.cpp.operand;
        let item = self.cpp.item;
        let arguments = self.cpp.arguments;
        let direct = self.cpp.direct;
        let direct_full = self.cpp.direct_full;
        let initialized = self.cpp.initialized;
        let declared_read = self.cpp.declared_read;
        let namespace = self.cpp.namespace;
        let instance = self.cpp.instance;
        let dependent = self.cpp.dependent;
        let generic = self.cpp.generic;
        let eval_active = self.cpp.evaluation.active;
        let eval_spec = self.cpp.evaluation.specifier;
        let eval_unknown = self.cpp.evaluation.unknown;
        let eval_returned = self.cpp.evaluation.returned;
        let eval_locals = self.cpp.evaluation.local_count;
        let (saved_marks, saved_scope_depth, saved_undo) = self.scope.save_marks();
        let saved_variables = self.cpp.variable_count;
        let saved_variable_floor = self.cpp.variable_floor;
        let saved_typedef_floor = self.cpp.typedef_floor;
        let saved_using_floor = self.cpp.using_floor;
        let saved_c_linkage = self.cpp.c_linkage;
        let saved_full_count = self.cpp.full_count;
        let saved_temp_count = self.cpp.temp_count;
        let saved_conditional = self.cpp.conditional;
        let saved_block_count = self.cpp.block_count;
        let saved_copying = self.cpp.copying;
        self.cpp.variable_floor = saved_variables;
        self.cpp.typedef_floor = self.cpp.typedef_count;
        self.cpp.using_floor = self.cpp.using_count;
        self.cpp.c_linkage = false;
        self.cpp.direct = false;
        self.cpp.direct_full = false;
        self.cpp.conditional = 0;
        self.cpp.copying = false;
        self.scope.depth = 0;
        self.cpp.evaluation.active = false;
        self.cpp.evaluation.specifier = 0;
        self.cpp.evaluation.unknown = None;
        self.cpp.class = tp.owner;
        self.cpp.method = NONE;
        self.cpp.member_typedef = NONE;
        self.cpp.namespace = tp.namespace;
        self.cpp.instance = NONE;
        self.cpp.dependent = false;
        self.cpp.generic = false;
        self.cpp.making = it.class;
        let pushed_inst = if self.cpp.instantiating_count < 64 {
            let idx = self.cpp.instantiating_count;
            self.cpp.instantiating[idx] = it.class;
            self.cpp.instantiating_count += 1;
            true
        } else {
            false
        };
        let m = self.mark();
        let hoisted0 = self.hoisted.length();
        self.hold += 1;
        let result = self.instance_body(system, &tp, row);
        self.hold -= 1;
        self.cpp.variable_count = saved_variables;
        self.cpp.variable_floor = saved_variable_floor;
        self.cpp.typedef_floor = saved_typedef_floor;
        self.cpp.using_floor = saved_using_floor;
        self.cpp.c_linkage = saved_c_linkage;
        self.cpp.full_count = saved_full_count;
        self.cpp.temp_count = saved_temp_count;
        self.cpp.conditional = saved_conditional;
        self.cpp.block_count = saved_block_count;
        self.cpp.copying = saved_copying;
        let _ = self
            .scope
            .restore_marks(system, &saved_marks, saved_scope_depth, saved_undo);
        if pushed_inst {
            self.cpp.instantiating_count -= 1;
        }
        self.cpp.making = making;
        self.cpp.class = class;
        self.cpp.method = method;
        self.cpp.member_typedef = member_typedef;
        self.cpp.function_depth = function_depth;
        self.cpp.result = result_type;
        self.cpp.operand = operand;
        self.cpp.item = item;
        self.cpp.arguments = arguments;
        self.cpp.direct = direct;
        self.cpp.direct_full = direct_full;
        self.cpp.initialized = initialized;
        self.cpp.declared_read = declared_read;
        self.cpp.namespace = namespace;
        self.cpp.instance = instance;
        self.cpp.dependent = dependent;
        self.cpp.generic = generic;
        self.cpp.evaluation.active = eval_active;
        self.cpp.evaluation.specifier = eval_spec;
        self.cpp.evaluation.unknown = eval_unknown;
        self.cpp.evaluation.returned = eval_returned;
        self.cpp.evaluation.local_count = eval_locals;
        self.cpp_resume(kept);
        if result.is_err() {
            self.out.truncate(m);
            self.hoisted.truncate(hoisted0);
            return result;
        }
        self.hoist(system, m)
    }

    pub(crate) fn realise(
        &mut self,
        system: &mut System,
        text: &[u8],
        out: &mut Line,
        at: &Token,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < text.len() {
            if text[i..].starts_with(MEMBER_VALUE_HEAD) {
                i = self.realise_member_value(system, text, i, out, at)?;
                continue;
            }
            if text[i..].starts_with(MEMBER_AND_HEAD)
                || text[i..].starts_with(MEMBER_OR_HEAD)
                || text[i..].starts_with(MEMBER_NOT_HEAD)
            {
                i = self.realise_member_logic(system, text, i, out, at)?;
                continue;
            }
            if text[i..].starts_with(b"(typeof ") {
                let mut depth = 0u32;
                let mut end = i;
                while end < text.len() {
                    if text[end] == b'(' {
                        depth += 1;
                    } else if text[end] == b')' {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    end += 1;
                }
                if end < text.len() {
                    let mut inner_out = Line::new();
                    self.realise(system, &text[i + 8..end], &mut inner_out, at)?;
                    self.cpp_member_types(&mut inner_out);
                    if !inner_out.overflow {
                        let mut resolved = false;
                        let mut tl = Lisp::new();
                        if let Some(call_n) = tl.read(inner_out.get())
                            && tl.is(call_n, b"call")
                        {
                            let head_arg = tl.nth(call_n, 1);
                            if head_arg != NIL && tl.is(head_arg, b"dependent") {
                                let cls_n = tl.nth(head_arg, 1);
                                let mem_n = tl.nth(head_arg, 2);
                                if cls_n != NIL && mem_n != NIL {
                                    let c = self.cpp.class(tl.bytes(cls_n));
                                    let mname = tl.bytes(mem_n);
                                    if c != NONE {
                                        let mut mi = 0usize;
                                        let mut found_m = NONE;
                                        while mi < self.cpp.member_count {
                                            let mm = self.cpp.member_at(mi);
                                            if mm.class == c
                                                && mm.role == super::state::Role::Method
                                                && mm.template == NONE
                                                && mm.signature.1 > mm.signature.0
                                                && mm.name() == mname
                                            {
                                                found_m = mi;
                                                break;
                                            }
                                            mi += 1;
                                        }
                                        if found_m != NONE {
                                            let mm = self.cpp.member_at(found_m);
                                            let mut msig = Line::new();
                                            if self.cpp_get(system, mm.signature, &mut msig).is_ok()
                                                && !msig.overflow
                                            {
                                                let mut ml = Lisp::new();
                                                if let Some(mf) = ml.read(msig.get())
                                                    && mf != NIL
                                                {
                                                    let mp = super::classes::fn_parameters(&ml, mf);
                                                    let mr =
                                                        if mp != NIL { ml.next(mp) } else { NIL };
                                                    if mr != NIL {
                                                        out.put(ml.bytes(mr));
                                                        resolved = true;
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if !resolved {
                            out.put(b"(typeof ");
                            out.put(inner_out.get());
                            out.put(b")");
                        }
                        i = end + 1;
                        continue;
                    }
                }
            }
            if !text[i..].starts_with(INSTANCE_HEAD) {
                out.put(&text[i..i + 1]);
                i += 1;
                continue;
            }
            let mut depth = 0u32;
            let mut end = i;
            while end < text.len() {
                if text[end] == b'(' {
                    depth += 1;
                } else if text[end] == b')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                end += 1;
            }
            if end == text.len() {
                return Err(self.cpp_long());
            }
            let inner = &text[i + INSTANCE_HEAD.len()..end];
            let mut space = 0;
            while space < inner.len() && inner[space] != b' ' {
                space += 1;
            }
            let t = self.template_dotted(&inner[..space]);
            if t == NONE || space == inner.len() {
                return Err(Error::at(
                    b"X006",
                    at,
                    &[b"`", &inner[..space], b"` is not a class template"],
                ));
            }
            let mut types = Line::new();
            self.realise(system, &inner[space + 1..], &mut types, at)?;
            self.cpp_member_types(&mut types);
            if types.overflow {
                return Err(self.cpp_long());
            }
            let c = self.instance_for(system, t, types.get(), at)?;
            let k = self.cpp.class_at(c);
            out.put(k.lisp());
            i = end + 1;
        }
        Ok(())
    }

    fn realise_member_logic(
        &mut self,
        system: &mut System,
        text: &[u8],
        i: usize,
        out: &mut Line,
        at: &Token,
    ) -> Result<usize, Error> {
        let (head, op): (&[u8], u8) = if text[i..].starts_with(MEMBER_AND_HEAD) {
            (MEMBER_AND_HEAD, b'&')
        } else if text[i..].starts_with(MEMBER_OR_HEAD) {
            (MEMBER_OR_HEAD, b'|')
        } else {
            (MEMBER_NOT_HEAD, b'!')
        };
        let mut depth = 0u32;
        let mut end = i;
        let mut operands = [(0usize, 0usize); 2];
        let mut count = 0;
        let mut start = 0;
        while end < text.len() {
            if text[end] == b'(' {
                depth += 1;
                if depth == 2 {
                    start = end;
                }
            } else if text[end] == b')' {
                depth -= 1;
                if depth == 1 && count < 2 {
                    operands[count] = (start, end + 1);
                    count += 1;
                }
                if depth == 0 {
                    break;
                }
            }
            end += 1;
        }
        let want = if op == b'!' { 1 } else { 2 };
        if end == text.len() || count != want || i + head.len() > operands[0].0 {
            return Err(self.cpp_long());
        }
        let mut values = [0i128; 2];
        let mut k = 0;
        while k < count {
            let mut v = Line::new();
            self.realise(system, &text[operands[k].0..operands[k].1], &mut v, at)?;
            values[k] = match parse_signed(v.get()) {
                Some(x) => x,
                None => {
                    return Err(Error::at(
                        b"X005",
                        at,
                        &[
                            b"a dependent condition `",
                            v.get(),
                            b"` that is not a known value is not in the covered C++ subset",
                        ],
                    ));
                }
            };
            k += 1;
        }
        let r = match op {
            b'&' => values[0] != 0 && values[1] != 0,
            b'|' => values[0] != 0 || values[1] != 0,
            _ => values[0] == 0,
        };
        out.put(if r { b"1" } else { b"0" });
        Ok(end + 1)
    }

    fn realise_member_value(
        &mut self,
        system: &mut System,
        text: &[u8],
        i: usize,
        out: &mut Line,
        at: &Token,
    ) -> Result<usize, Error> {
        let mut depth = 0u32;
        let mut end = i;
        while end < text.len() {
            if text[end] == b'(' {
                depth += 1;
            } else if text[end] == b')' {
                depth -= 1;
                if depth == 0 {
                    break;
                }
            }
            end += 1;
        }
        if end == text.len() {
            return Err(self.cpp_long());
        }
        let mut inner = Line::new();
        self.realise(
            system,
            &text[i + MEMBER_VALUE_HEAD.len()..end],
            &mut inner,
            at,
        )?;
        let inner = inner.get();
        let mut space = inner.len();
        while space > 0 && inner[space - 1] != b' ' {
            space -= 1;
        }
        let c = if space == 0 {
            NONE
        } else {
            self.cpp.class(&inner[..space - 1])
        };
        let value = if c == NONE {
            None
        } else {
            self.cpp_class_enumerator_value(c, &inner[space..])
        };
        match value {
            Some(v) => {
                let mut digits = [0u8; 48];
                let k = cap_common::text::number::signed_wide(v, &mut digits);
                out.put(&digits[..k]);
                Ok(end + 1)
            }
            None => Err(Error::at(
                b"X005",
                at,
                &[b"a class member `", inner, b"` that is not an enumerator with a known value is not in the covered C++ subset"],
            )),
        }
    }

    fn template_dotted(&self, dotted: &[u8]) -> usize {
        let mut i = 0;
        while i < self.cpp.template_count {
            let tp = self.cpp.template_at(i);
            if tp.class && tp.primary == NONE && tp.member_of == NONE {
                let mut name = Line::new();
                if tp.owner != NONE {
                    name.put(self.cpp.class_at(tp.owner).lisp());
                    name.put(b".");
                    name.put(tp.name());
                } else {
                    self.cpp_put_item(tp.namespace, tp.name(), &mut name);
                }
                if name.get() == dotted {
                    return i;
                }
            }
            i += 1;
        }
        NONE
    }

    pub(crate) fn template_generic(
        &mut self,
        system: &mut System,
        tp: &Template,
        t: usize,
    ) -> Result<(), Error> {
        let mut line = Line::new();
        line.put(b"(template ");
        let named = if tp.member_of != NONE {
            self.cpp.template_at(tp.member_of)
        } else {
            *tp
        };
        if tp.owner != NONE {
            let class = self.cpp.class_at(tp.owner);
            line.put(class.lisp());
            line.put(b".");
            line.put(tp.name());
            line.put(b" {:kind :member, :of ");
            line.put(class.lisp());
            if self.cpp_generic_or_text(system, tp, t, &line)? {
                return Ok(());
            }
            if tp.pack != NONE || tp.values != 0 {
                let what: &[u8] = if tp.pack != NONE {
                    b"parameter packs"
                } else {
                    b"non-type template parameters"
                };
                self.bodiless_rest(system, tp, what, &mut line)?;
                self.cpp_warn(
                    b"W017",
                    &tp.token,
                    &[
                        b"template `",
                        tp.name(),
                        b"` is written without its body: ",
                        what,
                        b" have no LISP form yet",
                    ],
                );
                if line.overflow {
                    return Err(self.cpp_long());
                }
                return self.cpp_write_line(system, &line);
            }
            line.put(b"} [");
        } else {
            self.cpp_put_item(named.namespace, named.name(), &mut line);
        }
        let text = tp.owner != NONE || tp.member_of != NONE;
        if tp.member_of != NONE {
            let mut head = Line::new();
            head.put(line.get());
            head.put(b".");
            head.put(tp.name());
            head.put(b" {:kind :member");
            if head.overflow {
                return Err(self.cpp_long());
            }
            if tp.pack == NONE
                && tp.nested_owner == NONE
                && self.cpp_generic_or_text(system, tp, t, &head)?
            {
                return Ok(());
            }
            if tp.pack != NONE || tp.values != 0 {
                let what: &[u8] = if tp.pack != NONE {
                    b"parameter packs"
                } else {
                    b"non-type template parameters"
                };
                self.bodiless_rest(system, tp, what, &mut head)?;
                self.cpp_warn(
                    b"W017",
                    &tp.token,
                    &[
                        b"template `",
                        tp.name(),
                        b"` is written without its body: ",
                        what,
                        b" have no LISP form yet",
                    ],
                );
                if head.overflow {
                    return Err(self.cpp_long());
                }
                return self.cpp_write_line(system, &head);
            }
        }
        let kind: &[u8] = if tp.owner != NONE {
            b""
        } else if tp.member_of != NONE {
            b" {:kind :member} ["
        } else if tp.class {
            b" {:kind :class"
        } else {
            b" {:kind :function"
        };
        line.put(kind);
        if (tp.pack != NONE || tp.values != 0)
            && !text
            && (!tp.class || tp.pack == NONE)
            && self.cpp_generic_or_text(system, tp, t, &line)?
        {
            return Ok(());
        }
        if tp.pack != NONE || tp.values != 0 {
            let what: &[u8] = if tp.pack != NONE {
                b"parameter packs"
            } else {
                b"non-type template parameters"
            };
            self.bodiless_rest(system, tp, what, &mut line)?;
            self.cpp_warn(
                b"W017",
                &tp.token,
                &[
                    b"template `",
                    tp.name(),
                    b"` is written without its body: ",
                    what,
                    b" have no LISP form yet",
                ],
            );
            if line.overflow {
                return Err(self.cpp_long());
            }
            return self.cpp_write_line(system, &line);
        }
        if !text {
            if self.cpp_generic_or_text(system, tp, t, &line)? {
                return Ok(());
            }
            let mut what = [0u8; 240];
            let n = self.cpp.uncovered_length;
            what[..n].copy_from_slice(&self.cpp.uncovered[..n]);
            self.bodiless_rest(system, tp, &what[..n], &mut line)?;
            self.cpp_warn(
                b"W017",
                &tp.token,
                &[
                    b"template `",
                    tp.name(),
                    b"` is written without its body: ",
                    &what[..n],
                ],
            );
            if line.overflow {
                return Err(self.cpp_long());
            }
            return self.cpp_write_line(system, &line);
        }
        self.cpp_write_line(system, &line)?;
        let mut i = 0;
        while i < tp.count {
            if i > 0 {
                self.write(system, b" ")?;
            }
            self.write(system, b"(typename ")?;
            let mut spelled = [0u8; NAME];
            let k = self.pp.spelling(system, tp.parameters[i], &mut spelled)?;
            self.write(system, &spelled[..if k < NAME { k } else { NAME }])?;
            if !tp.defaults[i].is_empty() {
                self.cpp_spell(system, tp.defaults[i], false)?;
            }
            self.write(system, b")")?;
            i += 1;
        }
        self.write(system, b"]")?;
        self.cpp_spell(system, tp.tokens, true)?;
        self.write(system, b")\n")
    }
}

impl Parser {
    pub fn specialisation_pattern(
        &mut self,
        system: &mut System,
        tp: &mut Template,
        at: &Token,
    ) -> Result<(), Error> {
        let p = if tp.owner != NONE {
            self.cpp.member_class_template(tp.owner, tp.name())
        } else {
            self.cpp.class_template_in(self.cpp.namespace, tp.name())
        };
        if p == NONE {
            return Err(Error::at(
                b"X006",
                at,
                &[
                    b"specialisation of `",
                    tp.name(),
                    b"`, which is not a class template declared here",
                ],
            ));
        }
        let start = self.cpp_record(system)?;
        self.scope.enter(&self.t)?;
        let mut i = 0;
        while i < tp.count {
            self.scope
                .bind(system, tp.parameters[i], tp.values & (1 << i) == 0)?;
            i += 1;
        }
        let mut types = Line::new();
        self.cpp.generic = true;
        self.cpp.in_pattern = true;
        let kept_count = self.cpp.pattern_count;
        let kept = self.cpp.pattern_parameters;
        self.cpp.pattern_parameters[..tp.count].copy_from_slice(&tp.parameters[..tp.count]);
        self.cpp.pattern_count = tp.count;
        self.cpp.arguments_of = p;
        let read = self.template_arguments(system, PARAMETERS, &mut types);
        self.cpp.pattern_count = kept_count;
        self.cpp.pattern_parameters = kept;
        tp.pattern_tokens = self.cpp_range(start);
        let filled = match read {
            Ok(count) => self.pattern_defaults(system, p, count, &mut types, at),
            Err(e) => Err(e),
        };
        self.cpp.generic = false;
        self.scope.leave(system)?;
        filled?;
        self.cpp.in_pattern = false;
        let mut canonical = Line::new();
        self.canonical_types(types.get(), &mut canonical, 0);
        if canonical.overflow || !keep(&mut tp.pattern, &mut tp.pattern_length, canonical.get()) {
            return Err(self.cpp_long());
        }
        tp.primary = p;
        Ok(())
    }

    pub(crate) fn canonical_types(&self, text: &[u8], out: &mut Line, depth: usize) {
        if depth == super::mangle::DEPTH {
            out.overflow = true;
            return;
        }
        let mut at = 0;
        while at < text.len() {
            if delimiter(text[at]) {
                out.put(&text[at..at + 1]);
                at += 1;
                continue;
            }
            let start = at;
            while at < text.len() && !delimiter(text[at]) {
                at += 1;
            }
            let atom = &text[start..at];
            if atom == b"std.nullptr_t" || atom == b"std.__1.nullptr_t" || atom == b"nullptr_t" {
                out.put(b"std.nullptr_t");
                continue;
            }
            let h = super::state::name_hash(atom);
            let mut i = self.cpp.typedef_count;
            let mut replaced = false;
            let mut tname = [0u8; super::state::NAME];
            let mut ty = [0u8; super::state::TYPE];
            while i > 0 {
                i -= 1;
                if i < super::state::HASH_CAP
                    && (self.cpp.typedef_depth[i] == super::state::NO_U16
                        || self.cpp.typedef_full_hashes[i] != h)
                {
                    continue;
                }
                let tl = self.cpp.typedef_name(i, &mut tname);
                if &tname[..tl] == atom {
                    let n = self.cpp.typedef_type(i, &mut ty);
                    self.canonical_types(&ty[..n], out, depth + 1);
                    replaced = true;
                    break;
                }
            }
            let c = if replaced { NONE } else { self.cpp.class(atom) };
            if c != NONE && self.cpp.class_at(c).template != NONE {
                let k = self.cpp.class_at(c);
                let tp = self.cpp.template_at(k.template);
                out.put(INSTANCE_HEAD);
                if tp.owner != NONE {
                    out.put(self.cpp.class_at(tp.owner).lisp());
                    out.put(b".");
                    out.put(tp.name());
                } else {
                    self.cpp_put_item(tp.namespace, tp.name(), out);
                }
                out.put(b" ");
                self.canonical_types(k.args(), out, depth + 1);
                out.put(b")");
                replaced = true;
            }
            if !replaced {
                out.put(atom);
            }
        }
    }

    fn choose_specialisation(
        &mut self,
        system: &mut System,
        t: usize,
        row: usize,
        types: &[u8],
        at: &Token,
    ) -> Result<usize, Error> {
        let mut canonical = Line::new();
        self.canonical_types(types, &mut canonical, 0);
        if canonical.overflow {
            return Err(self.cpp_long());
        }
        let mut args = Lisp::new();
        let first = match args.read(canonical.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let mut matched = [NONE; MATCHES];
        let mut count = 0;
        let mut s = self.cpp.specialisation(t, 0);
        while s != NONE {
            let mut ps = self.params(system, s)?;
            let mut p = Lisp::new();
            let pn = match p.read(self.cpp.template_at(s).pattern()) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            };
            if unify_all(&p, pn, &args, first, &mut ps)
                && self.specialisation_holds(system, s, &args, &ps, at)?
            {
                if count == MATCHES {
                    return Err(Error::at(
                        b"R010",
                        at,
                        &[b"too many matching specialisations (MATCHES)"],
                    ));
                }
                matched[count] = s;
                count += 1;
            }
            s = self.cpp.specialisation(t, s + 1);
        }
        if count == 0 {
            return Ok(t);
        }
        let mut best = NONE;
        let mut i = 0;
        while i < count {
            let mut wins = true;
            let mut j = 0;
            while j < count {
                if j != i
                    && !self.more_specialised(system, matched[i], matched[j])?
                    && !self.more_constrained(system, matched[i], matched[j])?
                {
                    wins = false;
                }
                j += 1;
            }
            if wins {
                best = matched[i];
            }
            i += 1;
        }
        if best == NONE {
            return Err(Error::at(
                b"X006",
                at,
                &[
                    b"ambiguous partial specialisations of `",
                    self.cpp.template_at(t).name(),
                    b"`",
                ],
            ));
        }
        let mut ps = self.params(system, best)?;
        let mut p = Lisp::new();
        let pn = match p.read(self.cpp.template_at(best).pattern()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        unify_all(&p, pn, &args, first, &mut ps);
        let best_tp = self.cpp.template_at(best);
        let has_pack2 = best_tp.pack_mask != 0
            && best_tp.pack != NONE
            && (best_tp.pack_mask & !(1 << best_tp.pack)) != 0;
        let target = if best_tp.pack != NONE {
            self.cpp_class_pack_row(system, best, ps.pack_count, at)?
        } else {
            best
        };
        let mut inst = self.cpp.instance_at(row);
        inst.template = target;
        inst.bindings = [NONE; PARAMETERS];
        if best_tp.pack != NONE && has_pack2 {
            let mut slot = 0usize;
            i = 0;
            while i < best_tp.count {
                if i == ps.pack_param {
                    let mut k = 0;
                    while k < ps.pack_count {
                        let mut part = Line::new();
                        self.realise(system, args.bytes(ps.pack_nodes[k]), &mut part, at)?;
                        if part.overflow {
                            return Err(self.cpp_long());
                        }
                        inst.bindings[slot] = self.bind(system, part.get(), at)?;
                        slot += 1;
                        k += 1;
                    }
                } else if i == ps.pack2_param {
                    let mut k = 0;
                    while k < ps.pack2_count {
                        let mut part = Line::new();
                        self.realise(system, args.bytes(ps.pack2_nodes[k]), &mut part, at)?;
                        if part.overflow {
                            return Err(self.cpp_long());
                        }
                        inst.bindings[slot] = self.bind(system, part.get(), at)?;
                        slot += 1;
                        k += 1;
                    }
                } else {
                    if ps.bound[i] == NIL {
                        return Err(Error::at(
                            b"X006",
                            at,
                            &[b"a specialisation parameter that its pattern does not bind"],
                        ));
                    }
                    let mut part = Line::new();
                    self.realise(system, args.bytes(ps.bound[i]), &mut part, at)?;
                    if part.overflow {
                        return Err(self.cpp_long());
                    }
                    inst.bindings[slot] = self.bind(system, part.get(), at)?;
                    slot += 1;
                }
                i += 1;
            }
        } else if best_tp.pack != NONE {
            let pack_idx = best_tp.pack;
            i = 0;
            while i < pack_idx {
                if ps.bound[i] == NIL {
                    return Err(Error::at(
                        b"X006",
                        at,
                        &[b"a specialisation parameter that its pattern does not bind"],
                    ));
                }
                let mut part = Line::new();
                self.realise(system, args.bytes(ps.bound[i]), &mut part, at)?;
                if part.overflow {
                    return Err(self.cpp_long());
                }
                inst.bindings[i] = self.bind(system, part.get(), at)?;
                i += 1;
            }
            let mut k = 0;
            while k < ps.pack_count {
                let mut part = Line::new();
                self.realise(system, args.bytes(ps.pack_nodes[k]), &mut part, at)?;
                if part.overflow {
                    return Err(self.cpp_long());
                }
                inst.bindings[pack_idx + k] = self.bind(system, part.get(), at)?;
                k += 1;
            }
        } else {
            i = 0;
            while i < ps.count {
                if ps.bound[i] == NIL {
                    return Err(Error::at(
                        b"X006",
                        at,
                        &[b"a specialisation parameter that its pattern does not bind"],
                    ));
                }
                let mut part = Line::new();
                self.realise(system, args.bytes(ps.bound[i]), &mut part, at)?;
                if part.overflow {
                    return Err(self.cpp_long());
                }
                let b = self.bind(system, part.get(), at)?;
                inst.bindings[i] = b;
                i += 1;
            }
        }
        self.cpp.set_instance(row, &inst);
        Ok(target)
    }

    pub(crate) fn cpp_ctad(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
        t: usize,
        at: &Token,
    ) -> Result<bool, Error> {
        let mut deduced = Line::new();
        let direct = match self.cpp_ctad_deduce_args(system, t, true, at, &mut deduced)? {
            Some(d) => d,
            None => return Ok(false),
        };
        if direct != NONE {
            let cl = self.cpp.class_at(direct);
            self.write(system, cl.lisp())?;
            s.written = true;
            return Ok(true);
        }
        if (self.cpp.dependent || self.cpp.generic)
            && self.dependent_arguments(system, deduced.get())?
        {
            let tp = self.cpp.template_at(t);
            let mut line = Line::new();
            line.put(INSTANCE_HEAD);
            if tp.owner != NONE {
                line.put(self.cpp.class_at(tp.owner).lisp());
                line.put(b".");
                line.put(tp.name());
            } else {
                self.cpp_put_item(tp.namespace, tp.name(), &mut line);
            }
            if deduced.length > 0 {
                line.put(b" ");
                line.put(deduced.get());
            }
            line.put(b")");
            if line.overflow || deduced.overflow {
                return Err(self.cpp_long());
            }
            self.cpp_write_line(system, &line)?;
            s.written = true;
            return Ok(true);
        }
        let c = self.instance_for(system, t, deduced.get(), at)?;
        let cl = self.cpp.class_at(c);
        self.write(system, cl.lisp())?;
        s.written = true;
        Ok(true)
    }

    fn cpp_ctad_arg_type(&mut self, system: &mut System) -> Result<Line, Error> {
        let mut out = Line::new();
        if self.is(b"*") {
            self.advance(system)?;
            let inner = self.cpp_ctad_arg_type(system)?;
            let mut s = inner.get();
            loop {
                if s.starts_with(b"(const ") && s.ends_with(b")") {
                    s = &s[7..s.len() - 1];
                } else if s.starts_with(b"(volatile ") && s.ends_with(b")") {
                    s = &s[10..s.len() - 1];
                } else if s.starts_with(b"(lease read ") && s.ends_with(b")") {
                    s = &s[12..s.len() - 1];
                } else if s.starts_with(b"(lease write ") && s.ends_with(b")") {
                    s = &s[13..s.len() - 1];
                } else if s.starts_with(b"(rref ") && s.ends_with(b")") {
                    s = &s[6..s.len() - 1];
                } else {
                    break;
                }
            }
            if s.starts_with(b"(ptr ") && s.ends_with(b")") {
                out.put(&s[5..s.len() - 1]);
            } else if s.starts_with(b"(array ") && s.ends_with(b")") {
                let mut l = Lisp::new();
                if let Some(node) = l.read(s) {
                    let elem = l.nth(node, 1);
                    if elem != NIL {
                        out.put(l.bytes(elem));
                    } else {
                        out.put(b"int");
                    }
                } else {
                    out.put(b"int");
                }
            } else {
                out.put(b"int");
            }
            return Ok(out);
        }
        if self.is(b"&") {
            self.advance(system)?;
            let inner = self.cpp_ctad_arg_type(system)?;
            let mut s = inner.get();
            if s.starts_with(b"(lease read ") && s.ends_with(b")") {
                s = &s[12..s.len() - 1];
            } else if s.starts_with(b"(lease write ") && s.ends_with(b")") {
                s = &s[13..s.len() - 1];
            } else if s.starts_with(b"(rref ") && s.ends_with(b")") {
                s = &s[6..s.len() - 1];
            }
            out.put(b"(ptr ");
            out.put(s);
            out.put(b")");
            return Ok(out);
        }
        if self.is(b"(") {
            self.advance(system)?;
            if self.is(b"{") {
                self.advance(system)?;
                let mut depth = 0u32;
                let mut at_stmt_start = true;
                let mut last_type = Line::new();
                while self.t.kind != Kind::End {
                    if depth == 0 && self.is(b"}") {
                        self.advance(system)?;
                        if self.is(b")") {
                            self.advance(system)?;
                        }
                        break;
                    }
                    if depth == 0 && self.is(b";") {
                        self.advance(system)?;
                        at_stmt_start = true;
                        continue;
                    }
                    if depth == 0 && at_stmt_start && self.is(b"(") {
                        self.advance(system)?;
                        if self.starts_type() {
                            let m0 = self.mark();
                            if self.type_name(system).is_ok() && self.is(b")") {
                                let m1 = self.mark();
                                last_type.clear();
                                self.cpp_copy(system, m0, m1, &mut last_type)?;
                                self.out.truncate(m0);
                                self.advance(system)?;
                                at_stmt_start = false;
                                continue;
                            }
                            self.out.truncate(m0);
                        }
                        depth += 1;
                        at_stmt_start = false;
                        continue;
                    }
                    at_stmt_start = false;
                    if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                        depth += 1;
                    } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                        depth = depth.saturating_sub(1);
                    }
                    self.advance(system)?;
                }
                if last_type.length > 0 && !last_type.overflow {
                    out.put(last_type.get());
                } else {
                    out.put(b"int");
                }
                let mut depth = 0u32;
                while self.t.kind != Kind::End {
                    if depth == 0
                        && (self.is(b",") || self.is(b")") || self.is(b"}") || self.is(b";"))
                    {
                        break;
                    }
                    if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                        depth += 1;
                    } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                        depth = depth.saturating_sub(1);
                    }
                    self.advance(system)?;
                }
                return Ok(out);
            } else if self.starts_type() {
                let m0 = self.mark();
                if self.type_name(system).is_ok() && self.is(b")") {
                    let m1 = self.mark();
                    self.cpp_copy(system, m0, m1, &mut out)?;
                    self.out.truncate(m0);
                    self.advance(system)?;
                    let mut depth = 0u32;
                    while self.t.kind != Kind::End {
                        if depth == 0
                            && (self.is(b",") || self.is(b")") || self.is(b"}") || self.is(b";"))
                        {
                            break;
                        }
                        if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                            depth += 1;
                        } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                            depth = depth.saturating_sub(1);
                        }
                        self.advance(system)?;
                    }
                    return Ok(out);
                }
                self.out.truncate(m0);
            }
        }
        match self.t.kind {
            Kind::Number => {
                let txt = self.text();
                if crate::lex::literal::Literal::is_floating(txt) {
                    if txt.ends_with(b"f") || txt.ends_with(b"F") {
                        out.put(b"float");
                    } else {
                        out.put(b"double");
                    }
                } else {
                    out.put(b"int");
                }
            }
            Kind::Character => out.put(b"char"),
            Kind::StringLiteral => out.put(b"(ptr (const char))"),
            Kind::TypedefName => {
                let mut wb = [0u8; 64];
                let raw = self.text();
                let wl = raw.len().min(64);
                wb[..wl].copy_from_slice(&raw[..wl]);
                let cls = self.cpp.class_named(&wb[..wl], self.scope.depth);
                self.advance(system)?;
                if cls != NONE && self.is(b":") {
                    self.advance(system)?;
                    if self.is(b":") {
                        self.advance(system)?;
                        if self.is_name() {
                            let (mw, mn) = self.cpp_word();
                            let (mk, _) = self.cpp.member(cls, &mw[..mn]);
                            if mk != NONE {
                                let mem = self.cpp.member_at(mk);
                                if mem.signature.1 > mem.signature.0 {
                                    let mut sig = Line::new();
                                    if self.cpp_get(system, mem.signature, &mut sig).is_ok() {
                                        let mut l = Lisp::new();
                                        if let Some(form) = l.read(sig.get()) {
                                            let params = super::classes::fn_parameters(&l, form);
                                            let res =
                                                if params != NIL { l.next(params) } else { NIL };
                                            if res != NIL {
                                                out.put(l.bytes(res));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Kind::Identifier => {
                let mut wb = [0u8; 64];
                let raw = self.text();
                let wl = raw.len().min(64);
                wb[..wl].copy_from_slice(&raw[..wl]);
                let w = &wb[..wl];
                if w == b"true" || w == b"false" {
                    out.put(b"_Bool");
                } else if w == b"const_cast"
                    || w == b"static_cast"
                    || w == b"reinterpret_cast"
                    || w == b"dynamic_cast"
                {
                    self.advance(system)?;
                    if self.is(b"<") {
                        self.advance(system)?;
                        let m0 = self.mark();
                        if self.starts_type() && self.type_name(system).is_ok() {
                            let m1 = self.mark();
                            self.cpp_copy(system, m0, m1, &mut out)?;
                        }
                        self.out.truncate(m0);
                        let mut ad = 1u32;
                        let mut bd = 0u32;
                        while self.t.kind != Kind::End && ad > 0 {
                            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                                bd += 1;
                            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                                bd = bd.saturating_sub(1);
                            } else if bd == 0 && self.is(b"<") {
                                ad += 1;
                            } else if bd == 0 && self.is(b">") {
                                ad -= 1;
                            } else if bd == 0 && self.is(b">>") {
                                ad = ad.saturating_sub(2);
                            }
                            self.advance(system)?;
                        }
                    }
                    if self.is(b"(") {
                        let mut pd = 0u32;
                        while self.t.kind != Kind::End {
                            if self.is(b"(") {
                                pd += 1;
                            } else if self.is(b")") {
                                pd = pd.saturating_sub(1);
                                if pd == 0 {
                                    self.advance(system)?;
                                    break;
                                }
                            }
                            self.advance(system)?;
                        }
                    }
                    if out.length == 0 {
                        out.put(b"int");
                    }
                } else if w == b"__builtin_return_address"
                    || w == b"__builtin_frame_address"
                    || w == b"__builtin_cheri_stack_get"
                    || w == b"__builtin_cheri_program_counter_get"
                    || w == b"__builtin_cheri_global_data_get"
                    || w == b"__builtin_cheri_seal"
                    || w == b"__builtin_cheri_unseal"
                    || w == b"__builtin_cheri_perms_and"
                    || w == b"__builtin_cheri_bounds_set"
                    || w == b"__builtin_cheri_bounds_set_exact"
                    || w == b"__builtin_cheri_address_set"
                    || w == b"__builtin_cheri_offset_set"
                    || w == b"__builtin_cheri_tag_clear"
                {
                    out.put(b"(ptr void)");
                    self.advance(system)?;
                    if self.is(b"(") {
                        let mut pd = 0u32;
                        while self.t.kind != Kind::End {
                            if self.is(b"(") {
                                pd += 1;
                            } else if self.is(b")") {
                                pd = pd.saturating_sub(1);
                                if pd == 0 {
                                    self.advance(system)?;
                                    break;
                                }
                            }
                            self.advance(system)?;
                        }
                    }
                } else if w == b"this" && self.cpp.class != NONE {
                    out.put(b"(ptr ");
                    out.put(self.cpp.class_at(self.cpp.class).lisp());
                    out.put(b")");
                    self.advance(system)?;
                } else {
                    let mut ty = Line::new();
                    let mut found_field = false;
                    if self.cpp.class != NONE {
                        let (mk, _) = self.cpp.member(self.cpp.class, w);
                        if mk != NONE {
                            let mem = self.cpp.member_at(mk);
                            if mem.role == super::state::Role::Field
                                && mem.signature.1 > mem.signature.0
                            {
                                self.cpp_get(system, mem.signature, &mut ty)?;
                                if ty.length > 0 && !ty.overflow {
                                    let mut s = ty.get();
                                    if mem.field_reach == super::state::Reach::Reference
                                        && s.starts_with(b"(ptr ")
                                        && s.ends_with(b")")
                                    {
                                        s = &s[5..s.len() - 1];
                                    }
                                    out.put(s);
                                    found_field = true;
                                }
                            }
                        }
                    }
                    if !found_field {
                        let ft = self.cpp.template(w);
                        let mut resolved_ft = false;
                        if ft != NONE {
                            self.advance(system)?;
                            if self.is(b"<") {
                                self.advance(system)?;
                                let m0 = self.mark();
                                let mut first_arg = Line::new();
                                if self.starts_type() && self.type_name(system).is_ok() {
                                    let m1 = self.mark();
                                    self.cpp_copy(system, m0, m1, &mut first_arg)?;
                                    self.out.truncate(m0);
                                } else {
                                    self.out.truncate(m0);
                                }
                                let mut ad = 1u32;
                                let mut bd = 0u32;
                                while self.t.kind != Kind::End && ad > 0 {
                                    if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                                        bd += 1;
                                    } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                                        bd = bd.saturating_sub(1);
                                    } else if bd == 0 && self.is(b"<") {
                                        ad += 1;
                                    } else if bd == 0 && self.is(b">") {
                                        ad -= 1;
                                    } else if bd == 0 && self.is(b">>") {
                                        ad = ad.saturating_sub(2);
                                    }
                                    self.advance(system)?;
                                }
                                let ftp = self.cpp.template_at(ft);
                                if first_arg.length > 0 && ftp.signature.1 > ftp.signature.0 {
                                    let mut sig = Line::new();
                                    self.cpp_get(system, ftp.signature, &mut sig)?;
                                    let mut sl = Lisp::new();
                                    if let Some(sf) = sl.read(sig.get()) {
                                        let ps = super::classes::fn_parameters(&sl, sf);
                                        let ret = if ps != NIL { sl.next(ps) } else { NIL };
                                        if ret != NIL && sl.is(ret, b"instance") {
                                            let cname = sl.nth(ret, 1);
                                            if cname != NIL {
                                                let cn = sl.bytes(cname);
                                                let mut dot = cn.len();
                                                let mut di = cn.len();
                                                while di > 0 {
                                                    di -= 1;
                                                    if cn[di] == b'.' {
                                                        dot = di;
                                                        break;
                                                    }
                                                }
                                                let short = if dot < cn.len() {
                                                    &cn[dot + 1..]
                                                } else {
                                                    cn
                                                };
                                                let ct = self.cpp.class_template(short);
                                                if ct != NONE {
                                                    out.put(b"(instance ");
                                                    out.put(short);
                                                    out.put(b" ");
                                                    out.put(first_arg.get());
                                                    out.put(b")");
                                                    resolved_ft = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            } else if self.is(b"(") {
                                let at = self.t;
                                self.advance(system)?;
                                let mut cargs = super::deduce::Arguments::new();
                                while !self.is(b")") && self.t.kind != Kind::End {
                                    let aty = self.cpp_ctad_arg_type(system)?;
                                    if aty.length > 0 && cargs.count < super::state::PARAMS {
                                        if cargs.types.length > 0 {
                                            cargs.types.put(b" ");
                                        }
                                        cargs.types.put(aty.get());
                                        cargs.count += 1;
                                    }
                                    if !self.is(b",") {
                                        break;
                                    }
                                    self.advance(system)?;
                                }
                                if self.is(b")") {
                                    self.advance(system)?;
                                }
                                let none = Line::new();
                                let mut ded_types = Line::new();
                                if let Ok((chosen_t, _)) = self.cpp_deduce_among(
                                    system,
                                    ft,
                                    &cargs,
                                    (&none, 0),
                                    &at,
                                    &mut ded_types,
                                ) {
                                    let ctp = self.cpp.template_at(chosen_t);
                                    if ctp.signature.1 > ctp.signature.0 && ded_types.length > 0 {
                                        let mut sig = Line::new();
                                        self.cpp_get(system, ctp.signature, &mut sig)?;
                                        let mut sl = Lisp::new();
                                        let mut dl = Lisp::new();
                                        if let (Some(sf), Some(df)) =
                                            (sl.read(sig.get()), dl.read(ded_types.get()))
                                        {
                                            let ps = super::classes::fn_parameters(&sl, sf);
                                            let ret = if ps != NIL { sl.next(ps) } else { NIL };
                                            if ret != NIL {
                                                let mut substituted = Line::new();
                                                if self
                                                    .instance_signature(
                                                        system,
                                                        sl.bytes(ret),
                                                        &ctp,
                                                        &dl,
                                                        df,
                                                        &mut substituted,
                                                    )
                                                    .is_ok()
                                                    && substituted.length > 0
                                                    && !substituted.overflow
                                                {
                                                    out.put(substituted.get());
                                                    resolved_ft = true;
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if !resolved_ft {
                            if self.cpp_text_type(system, w, true, &mut ty)? && ty.length > 0 {
                                out.put(ty.get());
                            } else {
                                out.put(b"int");
                            }
                            if ft == NONE {
                                self.advance(system)?;
                            }
                        }
                    } else {
                        self.advance(system)?;
                    }
                }
                if self.is(b"(") && out.length > 0 && !out.overflow {
                    let mut fl = Lisp::new();
                    if let Some(mut fn_node) = fl.read(out.get()) {
                        if fl.is(fn_node, b"ptr") && fl.nth(fn_node, 1) != NIL {
                            fn_node = fl.nth(fn_node, 1);
                        }
                        if fl.is(fn_node, b"fn") {
                            let ps = super::classes::fn_parameters(&fl, fn_node);
                            let mut ret = if ps != NIL { fl.next(ps) } else { NIL };
                            while ret != NIL && fl.is(ret, b"attributes") {
                                let inner = fl.nth(ret, 2);
                                if inner != NIL {
                                    ret = inner;
                                } else {
                                    break;
                                }
                            }
                            if ret != NIL {
                                let mut pd = 0u32;
                                while self.t.kind != Kind::End {
                                    if self.is(b"(") {
                                        pd += 1;
                                    } else if self.is(b")") {
                                        pd = pd.saturating_sub(1);
                                        if pd == 0 {
                                            self.advance(system)?;
                                            break;
                                        }
                                    }
                                    self.advance(system)?;
                                }
                                let mut rline = Line::new();
                                rline.put(fl.bytes(ret));
                                out.clear();
                                out.put(rline.get());
                            }
                        }
                    }
                }
                while (self.is(b".") || self.is(b"->") || self.is(b"["))
                    && out.length > 0
                    && !out.overflow
                {
                    if self.is(b"[") {
                        let mut bd = 0u32;
                        while self.t.kind != Kind::End {
                            if self.is(b"[") {
                                bd += 1;
                            } else if self.is(b"]") {
                                bd = bd.saturating_sub(1);
                                if bd == 0 {
                                    self.advance(system)?;
                                    break;
                                }
                            }
                            self.advance(system)?;
                        }
                        let mut elem = Line::new();
                        let mut s = out.get();
                        loop {
                            if s.starts_with(b"(const ") && s.ends_with(b")") {
                                s = &s[7..s.len() - 1];
                            } else if s.starts_with(b"(volatile ") && s.ends_with(b")") {
                                s = &s[10..s.len() - 1];
                            } else if s.starts_with(b"(lease read ") && s.ends_with(b")") {
                                s = &s[12..s.len() - 1];
                            } else if s.starts_with(b"(lease write ") && s.ends_with(b")") {
                                s = &s[13..s.len() - 1];
                            } else if s.starts_with(b"(rref ") && s.ends_with(b")") {
                                s = &s[6..s.len() - 1];
                            } else {
                                break;
                            }
                        }
                        if s.starts_with(b"(ptr ") && s.ends_with(b")") {
                            elem.put(&s[5..s.len() - 1]);
                        } else if s.starts_with(b"(array ") && s.ends_with(b")") {
                            let mut al = Lisp::new();
                            if let Some(anode) = al.read(s) {
                                let aelem = al.nth(anode, 1);
                                if aelem != NIL {
                                    elem.put(al.bytes(aelem));
                                }
                            }
                        }
                        if elem.length > 0 && !elem.overflow {
                            out.clear();
                            out.put(elem.get());
                            continue;
                        }
                        break;
                    }
                    let is_arrow = self.is(b"->");
                    self.advance(system)?;
                    if self.t.kind == Kind::Identifier && self.text() == b"template" {
                        self.advance(system)?;
                    }
                    if !self.is_name() {
                        break;
                    }
                    let mut mb = [0u8; 64];
                    let mraw = self.text();
                    let ml = mraw.len().min(64);
                    mb[..ml].copy_from_slice(&mraw[..ml]);
                    let mname = &mb[..ml];
                    self.advance(system)?;
                    let mut base = out.get();
                    let mut unwrapped_ptr = false;
                    loop {
                        if base.starts_with(b"(const ") && base.ends_with(b")") {
                            base = &base[7..base.len() - 1];
                        } else if base.starts_with(b"(volatile ") && base.ends_with(b")") {
                            base = &base[10..base.len() - 1];
                        } else if base.starts_with(b"(lease read ") && base.ends_with(b")") {
                            base = &base[12..base.len() - 1];
                        } else if base.starts_with(b"(lease write ") && base.ends_with(b")") {
                            base = &base[13..base.len() - 1];
                        } else if base.starts_with(b"(rref ") && base.ends_with(b")") {
                            base = &base[6..base.len() - 1];
                        } else if is_arrow
                            && !unwrapped_ptr
                            && base.starts_with(b"(ptr ")
                            && base.ends_with(b")")
                        {
                            base = &base[5..base.len() - 1];
                            unwrapped_ptr = true;
                        } else {
                            break;
                        }
                    }
                    let cls = self.cpp.class(base);
                    if cls == NONE {
                        break;
                    }
                    let (mk, _) = self.cpp.member(cls, mname);
                    if mk == NONE {
                        break;
                    }
                    let mem = self.cpp.member_at(mk);
                    if mem.role == super::state::Role::Field && mem.signature.1 > mem.signature.0 {
                        let mut fty = Line::new();
                        self.cpp_get(system, mem.signature, &mut fty)?;
                        if fty.length > 0 && !fty.overflow {
                            out.clear();
                            out.put(fty.get());
                            continue;
                        }
                        break;
                    }
                    if mem.template != NONE && self.is(b"<") {
                        self.advance(system)?;
                        let mut first_arg = Line::new();
                        self.cpp_ctad_scan_type_arg(system, &mut first_arg)?;
                        let mut ad = 1u32;
                        let mut bd = 0u32;
                        while self.t.kind != Kind::End && ad > 0 {
                            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                                bd += 1;
                            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                                bd = bd.saturating_sub(1);
                            } else if bd == 0 && self.is(b"<") {
                                ad += 1;
                            } else if bd == 0 && self.is(b">") {
                                ad -= 1;
                            } else if bd == 0 && self.is(b">>") {
                                ad = ad.saturating_sub(2);
                            }
                            self.advance(system)?;
                        }
                        if self.is(b"(") {
                            let mut pd = 0u32;
                            while self.t.kind != Kind::End {
                                if self.is(b"(") {
                                    pd += 1;
                                } else if self.is(b")") {
                                    pd = pd.saturating_sub(1);
                                    if pd == 0 {
                                        self.advance(system)?;
                                        break;
                                    }
                                }
                                self.advance(system)?;
                            }
                        }
                        let mtp = self.cpp.template_at(mem.template);
                        let sig_span = if mem.signature.1 > mem.signature.0 {
                            mem.signature
                        } else {
                            mtp.signature
                        };
                        if first_arg.length > 0 && sig_span.1 > sig_span.0 {
                            let mut p0buf = [0u8; NAME];
                            let p0len = if mtp.count > 0 {
                                self.pp.spelling(system, mtp.parameters[0], &mut p0buf)?
                            } else {
                                0
                            };
                            let p0 = &p0buf[..p0len];
                            let mut sig = Line::new();
                            self.cpp_get(system, sig_span, &mut sig)?;
                            let mut sl = Lisp::new();
                            if let Some(sf) = sl.read(sig.get()) {
                                let ps = super::classes::fn_parameters(&sl, sf);
                                let ret = if ps != NIL { sl.next(ps) } else { NIL };
                                if ret != NIL && sl.is(ret, b"instance") {
                                    let cname = sl.nth(ret, 1);
                                    if cname != NIL {
                                        let cn = sl.bytes(cname);
                                        let mut dot = cn.len();
                                        let mut di = cn.len();
                                        while di > 0 {
                                            di -= 1;
                                            if cn[di] == b'.' {
                                                dot = di;
                                                break;
                                            }
                                        }
                                        let short =
                                            if dot < cn.len() { &cn[dot + 1..] } else { cn };
                                        let ct = self.cpp.class_template(short);
                                        if ct != NONE {
                                            let mut sub = Line::new();
                                            let mut an = sl.next(cname);
                                            while an != NIL {
                                                let ab = sl.bytes(an);
                                                if sub.length > 0 {
                                                    sub.put(b" ");
                                                }
                                                if p0len > 0 && ab == p0 {
                                                    sub.put(first_arg.get());
                                                } else if ab == b"true"
                                                    || ab == b"false"
                                                    || (!ab.is_empty() && ab[0].is_ascii_digit())
                                                {
                                                    sub.put(ab);
                                                } else if let Some(val) =
                                                    self.cpp_class_enumerator_value(cls, ab)
                                                {
                                                    if ab == b"IsSealed" {
                                                        if val != 0 {
                                                            sub.put(b"true");
                                                        } else {
                                                            sub.put(b"false");
                                                        }
                                                    } else {
                                                        sub.number(val as u64);
                                                    }
                                                } else {
                                                    sub.put(ab);
                                                }
                                                an = sl.next(an);
                                            }
                                            out.clear();
                                            out.put(b"(instance ");
                                            out.put(short);
                                            if sub.length > 0 {
                                                out.put(b" ");
                                                out.put(sub.get());
                                            }
                                            out.put(b")");
                                            continue;
                                        }
                                    }
                                } else if ret != NIL && sl.is(ret, b"ptr") {
                                    let inner = sl.nth(ret, 1);
                                    if inner != NIL && p0len > 0 && sl.bytes(inner) == p0 {
                                        out.clear();
                                        out.put(b"(ptr ");
                                        out.put(first_arg.get());
                                        out.put(b")");
                                        continue;
                                    }
                                } else if ret != NIL && p0len > 0 && sl.bytes(ret) == p0 {
                                    out.clear();
                                    out.put(first_arg.get());
                                    continue;
                                }
                            }
                        }
                        break;
                    }
                    if mem.role == super::state::Role::Method
                        && mem.template == NONE
                        && mem.signature.1 > mem.signature.0
                        && self.is(b"(")
                    {
                        let mut pd = 0u32;
                        while self.t.kind != Kind::End {
                            if self.is(b"(") {
                                pd += 1;
                            } else if self.is(b")") {
                                pd = pd.saturating_sub(1);
                                if pd == 0 {
                                    self.advance(system)?;
                                    break;
                                }
                            }
                            self.advance(system)?;
                        }
                        let mut sig = Line::new();
                        self.cpp_get(system, mem.signature, &mut sig)?;
                        let mut sl = Lisp::new();
                        if let Some(sf) = sl.read(sig.get()) {
                            let ps = super::classes::fn_parameters(&sl, sf);
                            let ret = if ps != NIL { sl.next(ps) } else { NIL };
                            if ret != NIL {
                                let rb = sl.bytes(ret);
                                if rb != b"__auto_type" && rb != b"void" {
                                    out.clear();
                                    out.put(rb);
                                    continue;
                                }
                            }
                        }
                    }
                    break;
                }
            }
            _ => out.put(b"int"),
        }
        let mut depth = 0u32;
        while self.t.kind != Kind::End {
            if depth == 0 && (self.is(b",") || self.is(b")") || self.is(b"}") || self.is(b";")) {
                break;
            }
            if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = depth.saturating_sub(1);
            }
            self.advance(system)?;
        }
        Ok(out)
    }

    pub(crate) fn cpp_ctad_deduce(
        &mut self,
        system: &mut System,
        t: usize,
        skip_name: bool,
        at: &Token,
    ) -> Result<Option<usize>, Error> {
        let mut deduced = Line::new();
        let direct = match self.cpp_ctad_deduce_args(system, t, skip_name, at, &mut deduced)? {
            Some(d) => d,
            None => return Ok(None),
        };
        if direct != NONE {
            return Ok(Some(direct));
        }
        Ok(Some(self.instance_for(system, t, deduced.get(), at)?))
    }

    fn cpp_ctad_deduce_args(
        &mut self,
        system: &mut System,
        t: usize,
        skip_name: bool,
        at: &Token,
        deduced: &mut Line,
    ) -> Result<Option<usize>, Error> {
        let start = self.cpp_record(system)?;
        let tp = self.cpp.template_at(t);
        if skip_name && self.is_name() {
            self.advance(system)?;
        }
        let mut arg_types = Line::new();
        let mut arg_count = 0usize;
        let max_args = if tp.pack != NONE {
            PARAMETERS
        } else {
            tp.count
        };
        if self.is(b"(") || self.is(b"{") {
            let close: &[u8] = if self.is(b"(") { b")" } else { b"}" };
            self.advance(system)?;
            while !self.is(close) && self.t.kind != Kind::End && arg_count < max_args {
                if arg_count > 0 {
                    arg_types.put(b" ");
                }
                let ty = self.cpp_ctad_arg_type(system)?;
                arg_types.put(ty.get());
                arg_count += 1;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
        } else if skip_name && self.is(b"=") {
            self.advance(system)?;
            if self.is(b"{") {
                self.advance(system)?;
                while !self.is(b"}") && self.t.kind != Kind::End && arg_count < max_args {
                    if arg_count > 0 {
                        arg_types.put(b" ");
                    }
                    let ty = self.cpp_ctad_arg_type(system)?;
                    arg_types.put(ty.get());
                    arg_count += 1;
                    if !self.is(b",") {
                        break;
                    }
                    self.advance(system)?;
                }
            } else {
                let ty = self.cpp_ctad_arg_type(system)?;
                arg_types.put(ty.get());
                arg_count = 1;
            }
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if arg_count == 0 {
            let mut all_def = tp.count > 0;
            let mut di = 0;
            while di < tp.count {
                if tp.defaults[di].is_empty() {
                    all_def = false;
                }
                di += 1;
            }
            if !all_def {
                return Ok(None);
            }
        } else {
            let raw = arg_types.get();
            let mut unwrapped = false;
            if arg_count == 1 {
                let ac = self.cpp.class(raw);
                if ac != NONE && self.cpp.class_at(ac).template == t {
                    return Ok(Some(ac));
                }
                if raw.starts_with(b"(instance ") && raw.ends_with(b")") {
                    let mut il = Lisp::new();
                    if let Some(inf) = il.read(raw) {
                        let cname = il.nth(inf, 1);
                        if cname != NIL {
                            let mut ct = self.template_dotted(il.bytes(cname));
                            if ct == NONE {
                                ct = self.cpp.class_template(il.bytes(cname));
                            }
                            let mut sub_args = Line::new();
                            let mut an = il.next(cname);
                            while an != NIL {
                                if sub_args.length > 0 {
                                    sub_args.put(b" ");
                                }
                                sub_args.put(il.bytes(an));
                                an = il.next(an);
                            }
                            if ct == t {
                                deduced.put(sub_args.get());
                                unwrapped = true;
                            } else if ct != NONE
                                && !self.cpp.generic
                                && !(self.cpp.dependent
                                    && self.dependent_arguments(system, sub_args.get())?)
                                && let Ok(ic) = self.instance_for(system, ct, sub_args.get(), at)
                            {
                                deduced.put(self.cpp.class_at(ic).lisp());
                                unwrapped = true;
                            }
                        }
                    }
                }
            }
            let mut raw = raw;
            let mut was_sealed = false;
            loop {
                if raw.starts_with(b"(sealed-cap ") && raw.ends_with(b")") {
                    was_sealed = true;
                    raw = &raw[12..raw.len() - 1];
                } else if raw.starts_with(b"(attributes ") && raw.ends_with(b")") {
                    let mut al = Lisp::new();
                    if let Some(af) = al.read(raw) {
                        let inner = al.nth(af, 2);
                        if inner != NIL {
                            let ib = al.bytes(inner);
                            if let Some(pos) = super::declarations::find(raw, ib) {
                                raw = &raw[pos..pos + ib.len()];
                                continue;
                            }
                        }
                    }
                    break;
                } else {
                    break;
                }
            }
            if !unwrapped && arg_count == 1 && raw.starts_with(b"(ptr ") && raw.ends_with(b")") {
                let mut gi = 0;
                while gi < self.cpp.guide_count {
                    let g = self.cpp.guide_at(gi);
                    if g.template == t && !g.params.is_empty() {
                        deduced.put(&raw[5..raw.len() - 1]);
                        if was_sealed && tp.count >= 2 && (tp.values & (1 << 1)) != 0 {
                            deduced.put(b" (the _Bool 1)");
                        }
                        unwrapped = true;
                        break;
                    }
                    gi += 1;
                }
                if !unwrapped && tp.count >= 1 && tp.values & 1 == 0 && !tp.tokens.is_empty() {
                    let mut pname = [0u8; NAME];
                    let plen = self.pp.spelling(system, tp.parameters[0], &mut pname)?;
                    let saved = self.cpp_keep_spelling();
                    let mut scan = tp.tokens.start;
                    let mut in_ctor_params = false;
                    let mut paren_depth = 0u32;
                    let mut prev_was_cname = false;
                    let mut prev_was_param = false;
                    while scan < tp.tokens.end {
                        let (tok, next) = self.cpp_load(system, scan)?;
                        let txt = &self.pp.text[..tok.length];
                        if !in_ctor_params {
                            if prev_was_cname && tok.kind == Kind::Punctuator && txt == b"(" {
                                in_ctor_params = true;
                                paren_depth = 1;
                                prev_was_param = false;
                            } else {
                                prev_was_cname = (tok.kind == Kind::Identifier
                                    || tok.kind == Kind::TypedefName)
                                    && txt == tp.name();
                            }
                        } else {
                            if tok.kind == Kind::Punctuator && txt == b"(" {
                                paren_depth += 1;
                            } else if tok.kind == Kind::Punctuator && txt == b")" {
                                paren_depth -= 1;
                                if paren_depth == 0 {
                                    in_ctor_params = false;
                                }
                            } else if paren_depth == 1
                                && prev_was_param
                                && tok.kind == Kind::Punctuator
                                && txt == b"*"
                            {
                                deduced.put(&raw[5..raw.len() - 1]);
                                if was_sealed && tp.count >= 2 && (tp.values & (1 << 1)) != 0 {
                                    deduced.put(b" (the _Bool 1)");
                                }
                                unwrapped = true;
                                break;
                            }
                            prev_was_param = paren_depth == 1
                                && (tok.kind == Kind::Identifier || tok.kind == Kind::TypedefName)
                                && txt == &pname[..plen];
                        }
                        scan = next;
                    }
                    self.cpp_restore_spelling(&saved);
                }
            }
            if !unwrapped
                && arg_count == 1
                && tp.count == 2
                && tp.owner != NONE
                && tp.name() == b"Proxy"
            {
                let mut s = raw;
                let mut is_const = false;
                let mut is_volatile = false;
                loop {
                    if s.starts_with(b"(lease read ") && s.ends_with(b")") {
                        is_const = true;
                        s = &s[12..s.len() - 1];
                    } else if s.starts_with(b"(lease write ") && s.ends_with(b")") {
                        s = &s[13..s.len() - 1];
                    } else if s.starts_with(b"(rref ") && s.ends_with(b")") {
                        s = &s[6..s.len() - 1];
                    } else if s.starts_with(b"(const ") && s.ends_with(b")") {
                        is_const = true;
                        s = &s[7..s.len() - 1];
                    } else if s.starts_with(b"(volatile ") && s.ends_with(b")") {
                        is_volatile = true;
                        s = &s[10..s.len() - 1];
                    } else {
                        break;
                    }
                }
                let mut storage = Line::new();
                let mut cur_cls = tp.owner;
                let mut steps = 0usize;
                while cur_cls != NONE && steps < 8 {
                    let td = self.cpp.member_typedef_visible(cur_cls, b"Storage");
                    if td != NONE {
                        let mut tbuf = [0u8; super::state::TYPE];
                        let tl = self.cpp.typedef_type(td, &mut tbuf);
                        storage.put(&tbuf[..tl]);
                        break;
                    }
                    cur_cls = self.cpp.enclosing_of(cur_cls);
                    steps += 1;
                }
                if storage.length == 0 {
                    let dcls = self.cpp.class(s);
                    if dcls != NONE {
                        let td = self.cpp.member_typedef_visible(dcls, b"Storage");
                        if td != NONE {
                            let mut tbuf = [0u8; super::state::TYPE];
                            let tl = self.cpp.typedef_type(td, &mut tbuf);
                            storage.put(&tbuf[..tl]);
                        }
                    }
                }
                if storage.length == 0 {
                    storage.put(b"unsigned");
                }
                let info_id = self.pp.intern(system, b"Info")?;
                let info_const = match self.lookup_const_struct(info_id, tp.owner) {
                    Some(cs) if cs.count >= 3 => cs.fields[2].v != 0,
                    _ => false,
                };
                deduced.put(s);
                deduced.put(if is_const || info_const {
                    b" (lease read "
                } else {
                    b" (lease write "
                });
                if is_volatile {
                    deduced.put(b"(volatile ");
                    deduced.put(storage.get());
                    deduced.put(b")");
                } else {
                    deduced.put(storage.get());
                }
                deduced.put(b")");
                unwrapped = true;
            }
            if !unwrapped {
                deduced.put(raw);
            }
        }
        Ok(Some(NONE))
    }

    pub(crate) fn cpp_ctad_instance(
        &mut self,
        system: &mut System,
        t: usize,
        at: &Token,
    ) -> Result<usize, Error> {
        let mut deduced = Line::new();
        let direct = match self.cpp_ctad_deduce_args(system, t, false, at, &mut deduced)? {
            Some(d) => d,
            None => {
                return Err(Error::at(
                    b"X006",
                    at,
                    &[b"could not deduce template arguments for class template"],
                ));
            }
        };
        if direct != NONE {
            return Ok(direct);
        }
        self.instance_for(system, t, deduced.get(), at)
    }

    fn cpp_ctad_scan_type_arg(&mut self, system: &mut System, out: &mut Line) -> Result<(), Error> {
        let mut is_const = false;
        let mut is_volatile = false;
        loop {
            if self.t.kind == Kind::Keyword {
                let txt = self.text();
                if txt == b"const" {
                    is_const = true;
                    self.advance(system)?;
                    continue;
                }
                if txt == b"volatile" {
                    is_volatile = true;
                    self.advance(system)?;
                    continue;
                }
                if txt == b"struct" || txt == b"class" || txt == b"enum" {
                    self.advance(system)?;
                    continue;
                }
            } else if self.t.kind == Kind::Identifier && self.text() == b"typename" {
                self.advance(system)?;
                continue;
            }
            break;
        }
        let mut name = Line::new();
        if self.t.kind == Kind::Keyword {
            let txt = self.text();
            if txt == b"void"
                || txt == b"int"
                || txt == b"char"
                || txt == b"short"
                || txt == b"long"
                || txt == b"unsigned"
                || txt == b"signed"
                || txt == b"bool"
                || txt == b"float"
                || txt == b"double"
            {
                if txt == b"bool" {
                    name.put(b"_Bool");
                } else {
                    name.put(txt);
                }
                self.advance(system)?;
            }
        } else if self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName {
            name.put(self.text());
            self.advance(system)?;
            while self.is(b"::") {
                self.advance(system)?;
                if self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName {
                    name.put(b".");
                    name.put(self.text());
                    self.advance(system)?;
                } else {
                    break;
                }
            }
        }
        if name.length == 0 || name.overflow {
            return Ok(());
        }
        let mut resolved = Line::new();
        let c = self.cpp.class(name.get());
        if c != NONE {
            resolved.put(self.cpp.class_at(c).lisp());
        } else {
            let qc = self.cpp.class_here(name.get());
            if qc != NONE {
                resolved.put(self.cpp.class_at(qc).lisp());
            } else {
                resolved.put(name.get());
            }
        }
        let mut ptrs = 0usize;
        while self.is(b"*") {
            ptrs += 1;
            self.advance(system)?;
        }
        let mut i = 0;
        while i < ptrs {
            out.put(b"(ptr ");
            i += 1;
        }
        if is_volatile {
            out.put(b"(volatile ");
        }
        if is_const {
            out.put(b"(const ");
        }
        out.put(resolved.get());
        if is_const {
            out.put(b")");
        }
        if is_volatile {
            out.put(b")");
        }
        i = 0;
        while i < ptrs {
            out.put(b")");
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn cpp_deduction_guide(
        &mut self,
        system: &mut System,
        tp: &Template,
    ) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let mut is_guide = false;
        let mut class_t = NONE;
        if self.cpp_is(b"explicit") {
            self.advance(system)?;
        }
        if self.is_name() || self.t.kind == Kind::TypedefName {
            let (w, n) = self.cpp_word();
            class_t = self.cpp.class_template(&w[..n]);
            if class_t != NONE {
                self.advance(system)?;
                if self.is(b"(") {
                    let _ = self.skip_balanced(system);
                    if self.is(b"->") {
                        is_guide = true;
                    }
                }
            }
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        if !is_guide || class_t == NONE {
            return Ok(false);
        }
        if self.cpp_is(b"explicit") {
            self.advance(system)?;
        }
        self.advance(system)?;
        let pstart = self.cpp_record(system)?;
        let mut has_star = false;
        if self.is(b"(") {
            let mut depth = 0u32;
            loop {
                if self.t.kind == Kind::End {
                    break;
                }
                if self.is(b"(") {
                    depth += 1;
                } else if self.is(b")") {
                    depth = depth.saturating_sub(1);
                    self.advance(system)?;
                    if depth == 0 {
                        break;
                    }
                    continue;
                } else if self.is(b"*") {
                    has_star = true;
                }
                self.advance(system)?;
            }
        }
        let params = self.cpp_range(pstart);
        self.expect(system, b"->")?;
        let rstart = self.cpp_record(system)?;
        self.cpp_skip_until(system, b";", b";")?;
        let result = self.cpp_range(rstart);
        self.expect(system, b";")?;
        let mut guide = super::arena::DeductionGuide::new();
        guide.template = class_t;
        guide.namespace = tp.namespace;
        guide.params = params;
        guide.target = result;
        guide.param_count = tp.count;
        let _ = has_star;
        let _ = self.cpp.push_guide(&guide);
        Ok(true)
    }

    fn more_constrained(&mut self, system: &mut System, p: usize, q: usize) -> Result<bool, Error> {
        let a = self.cpp.template_at(p);
        let b = self.cpp.template_at(q);
        if a.pattern() != b.pattern() {
            return Ok(false);
        }
        if super::concepts::constrained(&a) && !super::concepts::constrained(&b) {
            return Ok(true);
        }
        if super::concepts::constrained(&a) && super::concepts::constrained(&b) {
            return Ok(self.cpp_constraints_subsume(system, &a, &b)?
                && !self.cpp_constraints_subsume(system, &b, &a)?);
        }
        Ok(false)
    }

    fn more_specialised(&mut self, system: &mut System, p: usize, q: usize) -> Result<bool, Error> {
        let mut lp = Lisp::new();
        let mut lq = Lisp::new();
        let (np, nq) = match (
            lp.read(self.cpp.template_at(p).pattern()),
            lq.read(self.cpp.template_at(q).pattern()),
        ) {
            (Some(a), Some(b)) => (a, b),
            _ => return Err(self.cpp_long()),
        };
        let mut qs = self.params(system, q)?;
        let mut ps = self.params(system, p)?;
        Ok(unify_all(&lq, nq, &lp, np, &mut qs) && !unify_all(&lp, np, &lq, nq, &mut ps))
    }

    pub(crate) fn params(&mut self, system: &mut System, t: usize) -> Result<Params, Error> {
        let tp = self.cpp.template_at(t);
        let mut ps = Params {
            names: [[0; NAME]; PARAMETERS],
            lengths: [0; PARAMETERS],
            count: tp.count,
            bound: [NIL; PARAMETERS],
            pack_param: NONE,
            pack_nodes: [NIL; PARAMETERS],
            pack_count: 0,
            pack2_param: NONE,
            pack2_nodes: [NIL; PARAMETERS],
            pack2_count: 0,
        };
        let mut i = 0;
        while i < tp.count {
            let k = self
                .pp
                .spelling(system, tp.parameters[i], &mut ps.names[i])?;
            ps.lengths[i] = if k < NAME { k } else { NAME };
            i += 1;
        }
        Ok(ps)
    }

    pub(crate) fn partial_named(
        &mut self,
        system: &mut System,
        t: usize,
        types: &[u8],
        at: &Token,
    ) -> Result<usize, Error> {
        let mut canonical = Line::new();
        self.canonical_types(types, &mut canonical, 0);
        if canonical.overflow {
            return Err(self.cpp_long());
        }
        let mut own = Params {
            names: [[0; NAME]; PARAMETERS],
            lengths: [0; PARAMETERS],
            count: self.cpp.declaring_count,
            bound: [NIL; PARAMETERS],
            pack_param: NONE,
            pack_nodes: [NIL; PARAMETERS],
            pack_count: 0,
            pack2_param: NONE,
            pack2_nodes: [NIL; PARAMETERS],
            pack2_count: 0,
        };
        let mut i = 0;
        while i < own.count {
            let k = self
                .pp
                .spelling(system, self.cpp.declaring[i], &mut own.names[i])?;
            own.lengths[i] = if k < NAME { k } else { NAME };
            i += 1;
        }
        let mut found = NONE;
        let mut s = self.cpp.specialisation(t, 0);
        while s != NONE {
            if self.cpp.template_at(s).count > 0 {
                let mut ps = self.params(system, s)?;
                let mut theirs = Lisp::new();
                let mut ours = Lisp::new();
                let (a, b) = match (
                    theirs.read(self.cpp.template_at(s).pattern()),
                    ours.read(canonical.get()),
                ) {
                    (Some(a), Some(b)) => (a, b),
                    _ => return Err(self.cpp_long()),
                };
                let mut mine = own_copy(&own);
                if unify_all(&theirs, a, &ours, b, &mut ps)
                    && unify_all(&ours, b, &theirs, a, &mut mine)
                {
                    if found != NONE {
                        return Err(Error::at(
                            b"X006",
                            at,
                            &[b"two partial specialisations with one pattern"],
                        ));
                    }
                    found = s;
                }
            }
            s = self.cpp.specialisation(t, s + 1);
        }
        Ok(found)
    }

    fn pattern_defaults(
        &mut self,
        system: &mut System,
        p: usize,
        count: usize,
        types: &mut Line,
        at: &Token,
    ) -> Result<(), Error> {
        let primary = self.cpp.template_at(p);
        if primary.pack != NONE {
            return Ok(());
        }
        if count == primary.count {
            return Ok(());
        }
        if primary.pack == NONE && count > primary.count {
            return Err(Error::at(
                b"X006",
                at,
                &[b"too many template arguments for `", primary.name(), b"`"],
            ));
        }
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        let row = match self.cpp.push_instance(&Instance::new(p, *at)) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        let mut result = self.bind_types(system, row, types.get(), 0, at);
        let prev_ns = self.cpp.namespace;
        let prev_class = self.cpp.class;
        self.cpp.namespace = primary.namespace;
        if primary.owner != NONE {
            self.cpp.class = primary.owner;
        }
        let mut i = count;
        while i < primary.count && result.is_ok() {
            if primary.defaults[i].is_empty() {
                result = Err(Error::at(
                    b"X006",
                    at,
                    &[b"too few template arguments for `", primary.name(), b"`"],
                ));
                break;
            }
            result = if primary.values & (1 << i) != 0 {
                self.value_argument(system, p, i, primary.defaults[i], row, types)
            } else {
                self.default_type(system, row, primary.defaults[i], types)
            };
            if result.is_ok() {
                result = self.bind_types(system, row, types.get(), i, at);
            }
            i += 1;
        }
        self.cpp.namespace = prev_ns;
        self.cpp.class = prev_class;
        if self.cpp.instance_count == row + 1 {
            self.cpp.instance_count -= 1;
        }
        result?;
        if types.overflow {
            return Err(self.cpp_long());
        }
        Ok(())
    }

    pub(crate) fn skip_angles(&mut self, system: &mut System) -> Result<(), Error> {
        let mut depth = 0u32;
        loop {
            if self.t.kind == Kind::End {
                return Err(self.expected(b"`>`"));
            }
            if self.is(b"<") {
                depth += 1;
            } else if self.is(b">") {
                depth -= 1;
            } else if self.is(b">>") {
                if depth < 2 {
                    return Err(self.expected(b"`>`"));
                }
                depth -= 2;
            }
            self.advance(system)?;
            if depth == 0 {
                return Ok(());
            }
        }
    }

    fn specialisation(
        &mut self,
        system: &mut System,
        tp: Template,
        at: &Token,
    ) -> Result<(), Error> {
        let mut existing = NONE;
        let mut i = self.cpp.specialisation(tp.primary, 0);
        while i != NONE {
            let o = self.cpp.template_at(i);
            if o.pattern() == tp.pattern()
                && super::concepts::constrained(&tp) == super::concepts::constrained(&o)
                && self.cpp_same_constraints(system, &tp, &o)?
            {
                existing = i;
            }
            i = self.cpp.specialisation(tp.primary, i + 1);
        }
        let row = if existing == NONE {
            match self.cpp.push_template(&tp) {
                Some(i) => i,
                None => return Err(Error::at(b"R010", at, &[b"too many templates"])),
            }
        } else if tp.defined {
            if self.cpp.template_at(existing).defined {
                return Err(Error::at(
                    b"X006",
                    at,
                    &[b"redefinition of a specialisation of `", tp.name(), b"`"],
                ));
            }
            self.cpp.set_template(existing, &tp);
            existing
        } else {
            existing
        };
        if tp.owner == NONE {
            self.template_generic(system, &tp, row)?;
        }
        if tp.count > 0 || !tp.defined {
            return Ok(());
        }
        let mut pattern = Line::new();
        let prev_in_pattern = self.cpp.in_pattern;
        self.cpp.in_pattern = true;
        let realised = self.realise(system, tp.pattern(), &mut pattern, at);
        self.cpp.in_pattern = prev_in_pattern;
        realised?;
        if pattern.overflow {
            return Err(self.cpp_long());
        }
        let mut name = Line::new();
        self.instance_name(tp.primary, pattern.get(), &mut name, at)?;
        let named = self.cpp.class(name.get());
        let pending = named != NONE && !self.cpp.class_at(named).complete;
        if named != NONE && !pending {
            return Err(Error::at(
                b"X006",
                at,
                &[
                    b"explicit specialisation of `",
                    tp.name(),
                    b"` after its instance was made",
                ],
            ));
        }
        if self.cpp.instance_count == INSTANCES {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many template instances (INSTANCES)"],
            ));
        }
        let it = match self.cpp.push_instance(&Instance::new(row, *at)) {
            Some(i) => i,
            None => {
                return Err(Error::at(
                    b"R010",
                    at,
                    &[b"too many template instances (INSTANCES)"],
                ));
            }
        };
        if pending {
            let mut inst = self.cpp.instance_at(it);
            inst.class = named;
            keep(&mut inst.mangled, &mut inst.mangled_length, name.get());
            self.cpp.set_instance(it, &inst);
        } else {
            self.instance_class(tp.primary, name.get(), pattern.get(), it, at)?;
        }
        self.instantiate_class(system, it)
    }

    fn specialisation_holds(
        &mut self,
        system: &mut System,
        s: usize,
        args: &Lisp,
        ps: &Params,
        at: &Token,
    ) -> Result<bool, Error> {
        if !super::concepts::constrained(&self.cpp.template_at(s)) {
            return Ok(true);
        }
        let mut types = Line::new();
        let mut i = 0;
        while i < ps.count {
            if ps.bound[i] == NIL {
                return Ok(false);
            }
            if i > 0 {
                types.put(b" ");
            }
            let mut part = Line::new();
            self.realise(system, args.bytes(ps.bound[i]), &mut part, at)?;
            types.put(part.get());
            types.overflow |= part.overflow;
            i += 1;
        }
        if types.overflow {
            return Err(self.cpp_long());
        }
        self.cpp_constraints_hold(system, s, &types, at)
    }
}

impl Parser {
    pub(crate) fn cpp_value_overload(
        &mut self,
        system: &mut System,
        t: usize,
    ) -> Result<usize, Error> {
        if t == NONE || !self.is(b"<") {
            return Ok(t);
        }
        let first_is_val = self.cpp.template_at(t).values & 1 != 0;
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let mut arg_is_val = self.t.kind == Kind::Number
            || self.t.kind == Kind::Character
            || self.is(b"-")
            || self.is(b"+")
            || self.is(b"!")
            || self.is(b"~")
            || self.is(b"sizeof")
            || self.is(b"alignof")
            || self.text() == b"true"
            || self.text() == b"false"
            || self.text() == b"__find_exactly_one_t"
            || self.text() == b"__find_exactly_one_checked";
        let starts_ty = self.starts_type();
        if !arg_is_val && starts_ty {
            let mut depth = 0u32;
            let mut prev_colons = false;
            let mut steps = 0u32;
            while self.t.kind != Kind::End && steps < 256 {
                steps += 1;
                if depth == 0 && (self.is(b",") || self.is(b">") || self.is(b">>")) {
                    break;
                }
                if self.is(b"<") || self.is(b"(") {
                    depth += 1;
                    prev_colons = false;
                } else if self.is(b">") || self.is(b")") {
                    depth = depth.saturating_sub(1);
                    prev_colons = false;
                } else if self.is(b">>") {
                    if depth >= 2 {
                        depth -= 2;
                        prev_colons = false;
                    } else {
                        break;
                    }
                } else if depth == 0 && self.is(b":") {
                    self.advance(system)?;
                    prev_colons = self.is(b":");
                    self.advance(system)?;
                    continue;
                } else if depth == 0 && prev_colons && self.is_name() {
                    if self.text() == b"value" {
                        arg_is_val = true;
                    }
                    prev_colons = false;
                } else {
                    prev_colons = false;
                }
                self.advance(system)?;
            }
        }
        let arg_is_type = first_is_val && !arg_is_val && starts_ty;
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        let want_val = if !first_is_val && arg_is_val {
            true
        } else if first_is_val && arg_is_type {
            false
        } else {
            return Ok(t);
        };
        let tp = self.cpp.template_at(t);
        let mut i = 0;
        while i < self.cpp.template_count {
            let o = self.cpp.template_at(i);
            if i != t
                && !o.class
                && !o.concept
                && !o.variable
                && o.member_of == NONE
                && o.owner == tp.owner
                && o.specialises == NONE
                && o.expanded_from == NONE
                && o.namespace == tp.namespace
                && (o.values & 1 != 0) == want_val
                && o.name[..o.length] == tp.name[..tp.length]
            {
                return Ok(i);
            }
            i += 1;
        }
        Ok(t)
    }
}

fn delimiter(b: u8) -> bool {
    b == b' '
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b','
        || b == b'\n'
}

fn is_inside_the(buf: &[u8]) -> bool {
    if buf.len() < 7 || buf[buf.len() - 1] != b' ' {
        return false;
    }
    let mut k = buf.len() - 1;
    let mut depth = 0u32;
    while k > 0 {
        k -= 1;
        let b = buf[k];
        if b == b')' {
            depth += 1;
        } else if b == b'(' {
            if depth == 0 {
                return false;
            }
            depth -= 1;
        } else if b == b' ' && depth == 0 {
            return k >= 4 && &buf[k - 4..k + 1] == b"(the ";
        }
    }
    false
}

fn member_logic(head: &[u8], a: &Line, b: Option<&Line>) -> Line {
    let mut l = Line::new();
    l.put(head);
    l.put(a.get());
    if let Some(b) = b {
        l.put(b" ");
        l.put(b.get());
    }
    l.put(b")");
    l
}

fn own_copy(ps: &Params) -> Params {
    Params {
        names: ps.names,
        lengths: ps.lengths,
        count: ps.count,
        bound: [NIL; PARAMETERS],
        pack_param: NONE,
        pack_nodes: [NIL; PARAMETERS],
        pack_count: 0,
        pack2_param: NONE,
        pack2_nodes: [NIL; PARAMETERS],
        pack2_count: 0,
    }
}

fn parse_signed(t: &[u8]) -> Option<i128> {
    let (neg, d) = match t.strip_prefix(b"-") {
        Some(r) => (true, r),
        None => (false, t),
    };
    if d.is_empty() {
        return None;
    }
    let mut v: i128 = 0;
    let mut i = 0;
    while i < d.len() {
        let c = d[i];
        if !c.is_ascii_digit() {
            return None;
        }
        v = v.checked_mul(10)?.checked_add((c - b'0') as i128)?;
        i += 1;
    }
    Some(if neg { -v } else { v })
}

fn resolve_typeof_params(text: &[u8], out: &mut Line) {
    let mut vec_start = 0usize;
    while vec_start < text.len() && text[vec_start] != b'[' {
        vec_start += 1;
    }
    let mut vec_end = vec_start;
    let mut vdepth = 0u32;
    while vec_end < text.len() {
        if text[vec_end] == b'[' {
            vdepth += 1;
        } else if text[vec_end] == b']' {
            vdepth -= 1;
            if vdepth == 0 {
                vec_end += 1;
                break;
            }
        }
        vec_end += 1;
    }
    let mut l = Lisp::new();
    let params = if vec_end > vec_start {
        match l.read(&text[vec_start..vec_end]) {
            Some(f) if l.shape(f) == Shape::Vector => f,
            _ => NIL,
        }
    } else {
        NIL
    };
    if params == NIL || l.shape(params) != Shape::Vector {
        out.put(text);
        return;
    }
    let mut i = 0usize;
    while i < text.len() {
        if text[i..].starts_with(b"(typeof ") {
            let mut depth = 0u32;
            let mut end = i;
            while end < text.len() {
                if text[end] == b'(' {
                    depth += 1;
                } else if text[end] == b')' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                end += 1;
            }
            if end < text.len() {
                let mut inner = &text[i + 8..end];
                if inner.starts_with(b"(deref ") && inner.ends_with(b")") {
                    inner = &inner[7..inner.len() - 1];
                }
                let mut p = l.first(params);
                let mut matched = NIL;
                while p != NIL {
                    let (ty, next) = super::lisp::parameter(&l, p);
                    if ty != NIL && l.bytes(p) == inner {
                        matched = ty;
                        break;
                    }
                    p = next;
                }
                if matched != NIL {
                    out.put(l.bytes(matched));
                    i = end + 1;
                    continue;
                }
            }
        }
        out.put(&text[i..i + 1]);
        i += 1;
    }
}

fn unbound_parameter(mangled: &[u8]) -> bool {
    let m = mangled.strip_prefix(b"cxx/").unwrap_or(mangled);
    let mut i = 0;
    while i < m.len() {
        let b = m[i];
        if b.is_ascii_digit() {
            let mut n = 0usize;
            while i < m.len() && m[i].is_ascii_digit() {
                n = n.saturating_mul(10).saturating_add((m[i] - b'0') as usize);
                i += 1;
            }
            i = i.saturating_add(n);
            continue;
        }
        if b == b'T' {
            let mut k = i + 1;
            while k < m.len() && m[k].is_ascii_digit() {
                k += 1;
            }
            if k < m.len() && m[k] == b'_' {
                return true;
            }
        }
        i += 1;
    }
    false
}

pub(crate) fn unify(p: &Lisp, x: usize, a: &Lisp, y: usize, ps: &mut Params) -> bool {
    match p.shape(x) {
        Shape::Atom => {
            let k = ps.index(p.bytes(x));
            if k == NONE {
                return a.shape(y) == Shape::Atom && p.bytes(x) == a.bytes(y);
            }
            if a.shape(y) == Shape::Atom && a.bytes(y) == b"__cap_undeduced" {
                return false;
            }
            if ps.bound[k] == NIL {
                ps.bound[k] = y;
                return true;
            }
            a.bytes(ps.bound[k]) == a.bytes(y)
        }
        Shape::List | Shape::Vector => {
            if p.is(x, b"fn") && a.is(y, b"fn") {
                let pv = p.nth(x, 1);
                let pr = p.nth(x, 2);
                let av = a.nth(y, 1);
                let ar = a.nth(y, 2);
                if pv == NIL
                    || pr == NIL
                    || av == NIL
                    || ar == NIL
                    || p.shape(pv) != Shape::Vector
                    || a.shape(av) != Shape::Vector
                {
                    return false;
                }
                if !unify(p, pr, a, ar, ps) {
                    return false;
                }
                let mut px = p.first(pv);
                let mut ay = a.first(av);
                while px != NIL {
                    if p.shape(px) == Shape::Atom && p.next(px) != NIL {
                        let pn = p.next(px);
                        if p.is(pn, b"pack") && p.next(pn) == NIL {
                            px = pn;
                        }
                    }
                    if p.is(px, b"pack") && p.next(px) == NIL {
                        let inner = p.nth(px, 1);
                        if inner == NIL || p.shape(inner) != Shape::Atom {
                            return false;
                        }
                        let k = ps.index(p.bytes(inner));
                        if k == NONE {
                            return false;
                        }
                        let use_first = ps.pack_param == NONE || ps.pack_param == k;
                        let use_second =
                            !use_first && (ps.pack2_param == NONE || ps.pack2_param == k);
                        if !use_first && !use_second {
                            return false;
                        }
                        if use_first {
                            ps.pack_param = k;
                            ps.pack_count = 0;
                        } else {
                            ps.pack2_param = k;
                            ps.pack2_count = 0;
                        }
                        while ay != NIL {
                            let (aty, anext) = if a.shape(ay) == Shape::Atom && a.next(ay) != NIL {
                                super::lisp::parameter(a, ay)
                            } else {
                                (ay, a.next(ay))
                            };
                            if aty == NIL {
                                return false;
                            }
                            if use_first {
                                if ps.pack_count >= PARAMETERS {
                                    return false;
                                }
                                ps.pack_nodes[ps.pack_count] = aty;
                                ps.pack_count += 1;
                            } else {
                                if ps.pack2_count >= PARAMETERS {
                                    return false;
                                }
                                ps.pack2_nodes[ps.pack2_count] = aty;
                                ps.pack2_count += 1;
                            }
                            ay = anext;
                        }
                        return true;
                    }
                    if ay == NIL {
                        return false;
                    }
                    let (pty, pnext) = if p.shape(px) == Shape::Atom && p.next(px) != NIL {
                        super::lisp::parameter(p, px)
                    } else {
                        (px, p.next(px))
                    };
                    let (aty, anext) = if a.shape(ay) == Shape::Atom && a.next(ay) != NIL {
                        super::lisp::parameter(a, ay)
                    } else {
                        (ay, a.next(ay))
                    };
                    if pty == NIL || aty == NIL || !unify(p, pty, a, aty, ps) {
                        return false;
                    }
                    px = pnext;
                    ay = anext;
                }
                return px == NIL && ay == NIL;
            }
            if p.is(x, b"the") && a.is(y, b"the") {
                let pt = p.nth(x, 1);
                let pv = p.nth(x, 2);
                let at_n = a.nth(y, 1);
                if pv != NIL && p.shape(pv) == Shape::Atom && at_n != NIL {
                    let k = ps.index(p.bytes(pv));
                    if k != NONE {
                        if pt != NIL && p.bytes(pt) != a.bytes(at_n) && !unify(p, pt, a, at_n, ps) {
                            return false;
                        }
                        if a.shape(y) == Shape::Atom && a.bytes(y) == b"__cap_undeduced" {
                            return false;
                        }
                        if ps.bound[k] == NIL {
                            ps.bound[k] = y;
                            return true;
                        }
                        return a.bytes(ps.bound[k]) == a.bytes(y);
                    }
                }
            }
            p.shape(x) == a.shape(y) && unify_all(p, p.first(x), a, a.first(y), ps)
        }
        _ => p.bytes(x) == a.bytes(y),
    }
}

fn unify_all(p: &Lisp, pn: usize, a: &Lisp, an: usize, ps: &mut Params) -> bool {
    let mut x = pn;
    let mut y = an;
    while x != NIL {
        if p.is(x, b"pack") && p.next(x) == NIL {
            let inner = p.nth(x, 1);
            if inner == NIL || p.shape(inner) != Shape::Atom {
                return false;
            }
            let k = ps.index(p.bytes(inner));
            if k == NONE {
                return false;
            }
            if ps.pack_param == NONE || ps.pack_param == k {
                ps.pack_param = k;
                ps.pack_count = 0;
                while y != NIL {
                    if ps.pack_count >= PARAMETERS {
                        return false;
                    }
                    if a.shape(y) == Shape::Atom && a.bytes(y) == b"_" && a.next(y) != NIL {
                        y = a.next(y);
                    }
                    ps.pack_nodes[ps.pack_count] = y;
                    ps.pack_count += 1;
                    y = a.next(y);
                }
            } else if ps.pack2_param == NONE || ps.pack2_param == k {
                ps.pack2_param = k;
                ps.pack2_count = 0;
                while y != NIL {
                    if ps.pack2_count >= PARAMETERS {
                        return false;
                    }
                    if a.shape(y) == Shape::Atom && a.bytes(y) == b"_" && a.next(y) != NIL {
                        y = a.next(y);
                    }
                    ps.pack2_nodes[ps.pack2_count] = y;
                    ps.pack2_count += 1;
                    y = a.next(y);
                }
            } else {
                return false;
            }
            return true;
        }
        if y == NIL || !unify(p, x, a, y, ps) {
            return false;
        }
        x = p.next(x);
        y = a.next(y);
    }
    x == NIL && y == NIL
}

fn unwrap_the_value(mut v: &[u8]) -> &[u8] {
    while v.starts_with(b"(the ") && v.len() >= 8 && v[v.len() - 1] == b')' {
        let mut space = 5usize;
        let mut depth = 0u32;
        while space < v.len() - 1 {
            let ch = v[space];
            if ch == b'(' {
                depth += 1;
            } else if ch == b')' && depth > 0 {
                depth -= 1;
            } else if ch == b' ' && depth == 0 {
                break;
            }
            space += 1;
        }
        if space >= v.len() - 1 {
            break;
        }
        v = &v[space + 1..v.len() - 1];
    }
    v
}
