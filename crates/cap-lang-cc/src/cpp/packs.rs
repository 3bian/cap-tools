// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::kind::Kind;
use crate::lex::token::Token;
use crate::parse::parser::Parser;

use super::state::{NAME, NONE, PARAMETERS, Range};

const EXPAND: &[u8] = b"__cap_expand";
const FOLD_LEFT: &[u8] = b"__cap_fold_left_";
const FOLD_RIGHT: &[u8] = b"__cap_fold_right_";
const NESTING: usize = 64;
const PACK_INDEX: &[u8] = b"__cap_pack_index";
const PACK_PARAMETER: &[u8] = b"__cap_pack";
const SIZEOF_PACK: &[u8] = b"__cap_sizeof_pack";
const VALUE_PACKS: usize = 4;

struct Pack {
    arity: usize,
    is_class: bool,
    generic: bool,
    parameters_from: u64,
    name: [u8; NAME],
    length: usize,
    second_name: [u8; NAME],
    second_length: usize,
    values: [[u8; NAME]; VALUE_PACKS],
    value_lengths: [usize; VALUE_PACKS],
    value_count: usize,
    local_templates: [[u8; NAME]; 32],
    local_template_lengths: [usize; 32],
    local_template_count: usize,
    like: Token,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Open,
    Close,
    Comma,
    Dots,
    Operator,
    Angle,
    Shift,
    Other,
}

impl Parser {
    pub(crate) fn cpp_class_pack_row(
        &mut self,
        system: &mut System,
        t: usize,
        arity: usize,
        at: &Token,
    ) -> Result<usize, Error> {
        self.pack_row_of(system, t, arity, at)
    }

    pub(crate) fn cpp_pack_generic(
        &mut self,
        system: &mut System,
        tp: &super::state::Template,
    ) -> Result<Range, Error> {
        let mut p = self.pack_of(system, tp, 0, &tp.token)?;
        p.generic = true;
        let kept = self.cpp_keep_spelling();
        let from = self.pack_parameters_from(system, tp.tokens);
        self.cpp_restore_spelling(&kept);
        p.parameters_from = from?;
        self.pack_copy_kept(system, &mut p, tp.tokens)
    }

    pub(crate) fn cpp_pack_parameter(&mut self, system: &mut System) -> Result<bool, Error> {
        if !self.cpp.dependent || self.t.kind != Kind::Identifier || self.text() != PACK_PARAMETER {
            return Ok(false);
        }
        self.advance(system)?;
        Ok(true)
    }

    pub(crate) fn cpp_pack_primary(&mut self, system: &mut System) -> Result<bool, Error> {
        if !self.cpp.dependent
            || self.t.kind != Kind::Identifier
            || !self.text().starts_with(b"__cap_")
        {
            return Ok(false);
        }
        let mut head = [0u8; 24];
        let mut n = 0;
        let w = self.text();
        if w == SIZEOF_PACK {
            self.advance(system)?;
            self.expect(system, b"(")?;
            self.write(system, b"(sizeof-pack ")?;
            if !self.is_name() {
                return Err(self.expected(b"a pack's name after `sizeof...(`"));
            }
            let b = self.cpp.bound(self.text());
            if b != NONE {
                let mut line = super::support::Line::new();
                let bind = self.cpp.binding_at(b);
                line.put(bind.lisp());
                self.cpp_write_line(system, &line)?;
            } else {
                self.write_token(system)?;
            }
            self.advance(system)?;
            self.expect(system, b")")?;
            self.write(system, b")")?;
            return Ok(true);
        }
        if w == PACK_INDEX {
            self.advance(system)?;
            self.expect(system, b"(")?;
            self.write(system, b"(pack-index ")?;
            self.assignment_expression(system)?;
            self.expect(system, b",")?;
            self.write(system, b" ")?;
            self.assignment_expression(system)?;
            self.expect(system, b")")?;
            self.write(system, b")")?;
            return Ok(true);
        }
        if w == EXPAND {
            let h = b"(expand ";
            head[..h.len()].copy_from_slice(h);
            n = h.len();
        } else {
            let (side, code): (&[u8], &[u8]) = if w.starts_with(FOLD_RIGHT) {
                (b" :right ", &w[FOLD_RIGHT.len()..])
            } else if w.starts_with(FOLD_LEFT) {
                (b" :left ", &w[FOLD_LEFT.len()..])
            } else {
                return Ok(false);
            };
            if super::mangle::operator_spelling(code).is_none() || code.len() > 2 {
                return Ok(false);
            }
            let parts: [&[u8]; 4] = [b"(fold :", code, side, b""];
            let mut k = 0;
            while k < 4 {
                head[n..n + parts[k].len()].copy_from_slice(parts[k]);
                n += parts[k].len();
                k += 1;
            }
        }
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.write(system, &head[..n])?;
        self.assignment_expression(system)?;
        if self.is(b",") {
            self.advance(system)?;
            self.write(system, b" ")?;
            self.assignment_expression(system)?;
        }
        self.expect(system, b")")?;
        self.write(system, b")")?;
        Ok(true)
    }

    pub(crate) fn cpp_pack_row(
        &mut self,
        system: &mut System,
        t: usize,
        given: usize,
        at: &Token,
    ) -> Result<usize, Error> {
        let fixed = self.pack_fixed_parameters(system, t)?;
        if given < fixed {
            return Err(Error::at(
                b"X006",
                at,
                &[b"too few arguments for a variadic function template"],
            ));
        }
        let arity = given - fixed;
        let row = self.pack_row_of(system, t, arity, at)?;
        if arity == 0 && self.cpp.template_at(row).mangle_with == NONE {
            let one = self.pack_row_of(system, t, 1, at)?;
            let mut rtp = self.cpp.template_at(row);
            rtp.mangle_with = one;
            self.cpp.set_template(row, &rtp);
        }
        Ok(row)
    }

    fn pack_collect_local_templates(
        &mut self,
        system: &mut System,
        p: &mut Pack,
        r: Range,
    ) -> Result<(), Error> {
        let mut at = r.start;
        while at < r.end && p.local_template_count < 32 {
            let (tok, next) = self.cpp_load(system, at)?;
            at = next;
            if tok.kind != Kind::Identifier || &self.pp.text[..tok.length] != b"template" {
                continue;
            }
            if at >= r.end {
                break;
            }
            let (lt, n2) = self.cpp_load(system, at)?;
            if lt.kind != Kind::Punctuator || &self.pp.text[..lt.length] != b"<" {
                continue;
            }
            let resume = n2;
            at = n2;
            let mut angles = 1i32;
            let mut parens = 0i32;
            while at < r.end && angles > 0 {
                let (t, nx) = self.cpp_load(system, at)?;
                at = nx;
                if t.kind == Kind::Punctuator {
                    let s = &self.pp.text[..t.length];
                    if s == b"(" || s == b"[" || s == b"{" {
                        parens += 1;
                    } else if s == b")" || s == b"]" || s == b"}" {
                        parens = (parens - 1).max(0);
                    } else if parens == 0 && s == b"<" {
                        angles += 1;
                    } else if parens == 0 && s == b">" {
                        angles -= 1;
                    } else if parens == 0 && s == b">>" {
                        angles -= 2;
                    }
                }
            }
            if at >= r.end {
                at = resume;
                continue;
            }
            let (kw, n3) = self.cpp_load(system, at)?;
            let kws = &self.pp.text[..kw.length];
            let is_type_kw = (kw.kind == Kind::Keyword || kw.kind == Kind::Identifier)
                && (kws == b"struct" || kws == b"class" || kws == b"union" || kws == b"using");
            if !is_type_kw {
                at = resume;
                continue;
            }
            at = n3;
            while at < r.end {
                let (nt, n4) = self.cpp_load(system, at)?;
                let mut nbuf = [0u8; NAME];
                let nl = nt.length.min(NAME);
                nbuf[..nl].copy_from_slice(&self.pp.text[..nl]);
                let nts = &nbuf[..nl];
                if (nt.kind == Kind::Identifier || nt.kind == Kind::TypedefName)
                    && nts == b"__attribute__"
                {
                    at = n4;
                    if at < r.end {
                        let (op, n5) = self.cpp_load(system, at)?;
                        if op.kind == Kind::Punctuator && &self.pp.text[..op.length] == b"(" {
                            at = n5;
                            let mut pd = 1i32;
                            while at < r.end && pd > 0 {
                                let (pt, n6) = self.cpp_load(system, at)?;
                                at = n6;
                                if pt.kind == Kind::Punctuator {
                                    if &self.pp.text[..pt.length] == b"(" {
                                        pd += 1;
                                    } else if &self.pp.text[..pt.length] == b")" {
                                        pd -= 1;
                                    }
                                }
                            }
                            continue;
                        }
                    }
                }
                if (nt.kind == Kind::Identifier || nt.kind == Kind::TypedefName)
                    && nt.length <= NAME
                    && p.local_template_count < 32
                {
                    let mut dup = false;
                    let mut k = 0;
                    while k < p.local_template_count {
                        if &p.local_templates[k][..p.local_template_lengths[k]] == nts {
                            dup = true;
                            break;
                        }
                        k += 1;
                    }
                    if !dup {
                        let idx = p.local_template_count;
                        p.local_templates[idx][..nt.length].copy_from_slice(nts);
                        p.local_template_lengths[idx] = nt.length;
                        p.local_template_count += 1;
                    }
                }
                break;
            }
            at = resume;
        }
        Ok(())
    }

    fn pack_copy(&mut self, system: &mut System, p: &mut Pack, r: Range) -> Result<Range, Error> {
        self.pack_collect_local_templates(system, p, r)?;
        let r = self.pack_split_shifts(system, p, r)?;
        self.pack_values(system, p, r)?;
        let start = self.cpp.tokens()?.length();
        self.pack_run(system, p, r.start, r.end, NONE)?;
        let end = self.cpp.tokens()?.length();
        Ok(Range { start, end })
    }

    fn pack_copy_kept(
        &mut self,
        system: &mut System,
        p: &mut Pack,
        r: Range,
    ) -> Result<Range, Error> {
        let kept = self.cpp_keep_spelling();
        let suspended = self.cpp_suspend();
        let copied = self.pack_copy(system, p, r);
        self.cpp_resume(suspended);
        self.cpp_restore_spelling(&kept);
        copied
    }

    fn pack_fixed_parameters(&mut self, system: &mut System, t: usize) -> Result<usize, Error> {
        let r = self.cpp.template_at(t).tokens;
        let kept = self.cpp_keep_spelling();
        let mut at = r.start;
        let mut depth = 0usize;
        let mut elements = 0usize;
        let mut dots = 0usize;
        let mut started = false;
        let mut empty = true;
        let mut skip_paren = 0usize;
        let mut after_non_decl = false;
        while at < r.end {
            let (tok, next) = self.cpp_load(system, at)?;
            at = next;
            let role = self.pack_role(&tok, false);
            if !started {
                if skip_paren > 0 {
                    if role == Role::Open && self.pp.text[0] == b'(' {
                        skip_paren += 1;
                    } else if role == Role::Close && self.pp.text[0] == b')' {
                        skip_paren -= 1;
                    }
                    continue;
                }
                if role == Role::Open && self.pp.text[0] == b'(' {
                    if after_non_decl {
                        skip_paren = 1;
                        after_non_decl = false;
                        continue;
                    }
                    started = true;
                    depth = 1;
                    continue;
                }
                let w = &self.pp.text[..tok.length];
                after_non_decl = w == b"__attribute__"
                    || w == b"alignas"
                    || w == b"decltype"
                    || w == b"__declspec"
                    || w == b"noexcept";
                continue;
            }
            match role {
                Role::Open => depth += 1,
                Role::Close => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                Role::Comma if depth == 1 => elements += 1,
                Role::Dots if depth == 1 => dots += 1,
                _ => {}
            }
            empty = false;
        }
        self.cpp_restore_spelling(&kept);
        let all = if empty { 0 } else { elements + 1 };
        Ok(all - if dots > 0 { 1 } else { 0 })
    }

    fn pack_fold(
        &mut self,
        system: &mut System,
        p: &mut Pack,
        at: [u64; 4],
        element: usize,
    ) -> Result<bool, Error> {
        let [from, dots, before, close] = at;
        let (_, after) = self.cpp_load(system, dots)?;
        let left_unary = dots == from;
        let right_unary = after == close;
        let op_at = if left_unary { after } else { before };
        let (op, op_end) = self.cpp_load(system, op_at)?;
        let mut spelled = [0u8; 4];
        let n = if op.length <= 4 { op.length } else { 4 };
        spelled[..n].copy_from_slice(&self.pp.text[..n]);
        let op_text = &spelled[..n];
        let mut pattern = (from, before);
        let mut init = (close, close);
        let mut right = right_unary;
        if left_unary {
            pattern = (op_end, close);
        } else if !right_unary {
            let (second, second_end) = self.cpp_load(system, after)?;
            if self.pp.text[..second.length] != *op_text {
                return Err(Error::at(
                    b"X006",
                    &second,
                    &[b"a binary fold's two operators differ"],
                ));
            }
            right = self.pack_mentions(system, p, from, before)?;
            if !right {
                pattern = (second_end, close);
                init = (from, before);
            } else {
                init = (second_end, close);
            }
        }
        if !self.pack_mentions(system, p, pattern.0, pattern.1)? {
            return Ok(false);
        }
        let binary = init.0 < init.1;
        if p.generic {
            let code = match super::mangle::operator_code(op_text) {
                Some(c) if c.len() == 2 => c,
                _ => {
                    return Err(Error::at(b"X006", &op, &[b"a fold over this operator"]));
                }
            };
            let side = if right { FOLD_RIGHT } else { FOLD_LEFT };
            self.cpp_save_word(system, &p.like, side, code)?;
            self.cpp_save_punctuator(system, &p.like, b"(")?;
            self.pack_run(system, p, pattern.0, pattern.1, 0)?;
            if binary {
                self.cpp_save_punctuator(system, &p.like, b",")?;
                self.pack_run(system, p, init.0, init.1, 0)?;
            }
            self.cpp_save_punctuator(system, &p.like, b")")?;
            return Ok(true);
        }
        if p.arity == 0 && !binary {
            let empty: &[u8] = match op_text {
                b"&&" => b"true",
                b"||" => b"false",
                b"," => b"void",
                _ => {
                    return Err(Error::at(
                        b"X005",
                        &op,
                        &[b"an empty fold over this operator is ill-formed"],
                    ));
                }
            };
            let mut t = p.like;
            t.kind = Kind::Keyword;
            self.cpp_save_spelled(system, &mut t, empty)?;
            if empty == b"void" {
                self.cpp_save_punctuator(system, &p.like, b"(")?;
                self.cpp_save_punctuator(system, &p.like, b")")?;
            }
            return Ok(true);
        }
        let terms = p.arity + binary as usize;
        let mut k = 0;
        if !right {
            while k + 1 < terms {
                self.cpp_save_punctuator(system, &p.like, b"(")?;
                k += 1;
            }
            k = 0;
            while k < terms {
                if k > 0 {
                    self.pack_operator(system, &op, op_text)?;
                }
                if binary && k == 0 {
                    self.pack_run(system, p, init.0, init.1, element)?;
                } else {
                    self.pack_run(system, p, pattern.0, pattern.1, k - binary as usize)?;
                }
                if k > 0 {
                    self.cpp_save_punctuator(system, &p.like, b")")?;
                }
                k += 1;
            }
            return Ok(true);
        }
        while k < terms {
            if k > 0 {
                self.pack_operator(system, &op, op_text)?;
                self.cpp_save_punctuator(system, &p.like, b"(")?;
            }
            if k == p.arity {
                self.pack_run(system, p, init.0, init.1, element)?;
            } else {
                self.pack_run(system, p, pattern.0, pattern.1, k)?;
            }
            k += 1;
        }
        k = 1;
        while k < terms {
            self.cpp_save_punctuator(system, &p.like, b")")?;
            k += 1;
        }
        Ok(true)
    }

    fn pack_list(
        &mut self,
        system: &mut System,
        p: &mut Pack,
        from: u64,
        to: u64,
        opener: u8,
        element: usize,
    ) -> Result<u64, Error> {
        let mut starts = [0u64; NESTING];
        let mut ends = [0u64; NESTING];
        let mut dots = [false; NESTING];
        let mut count = 1;
        starts[0] = from;
        let mut stack = [0u8; NESTING];
        let mut depth = 0usize;
        let mut at = from;
        let mut close = to;
        let mut fold = u64::MAX;
        let mut fold_before = u64::MAX;
        let mut previous = Role::Other;
        let mut previous_at = from;
        let mut template_name = false;
        let mut after_sizeof = false;
        while at < to {
            let (tok, next) = self.cpp_load(system, at)?;
            let mut role = self.pack_role(&tok, template_name);
            let sized = after_sizeof;
            after_sizeof = self.pp.text[..tok.length] == *b"sizeof";
            let inner = if depth == 0 { opener } else { stack[depth - 1] };
            if role == Role::Angle {
                role = if inner == b'<' {
                    Role::Close
                } else {
                    Role::Operator
                };
            }
            if role == Role::Shift && inner == b'<' {
                return Err(self.cpp_not_covered(
                    b"a pack expansion inside `<..>` ending in `>>` (write `> >`)",
                ));
            }
            template_name = self.pack_template_name(p, &tok);
            if depth == 0 {
                if role == Role::Close {
                    close = at;
                    break;
                }
                if role == Role::Comma {
                    if count == NESTING {
                        return Err(Error::at(
                            b"R010",
                            &tok,
                            &[b"too many elements in one list"],
                        ));
                    }
                    ends[count - 1] = at;
                    starts[count] = next;
                    count += 1;
                }
                if role == Role::Dots && !sized {
                    let (after, _) = self.cpp_load(system, next)?;
                    let following = self.pack_role(&after, false);
                    let left = at == from && following == Role::Operator;
                    let right = following == Role::Close
                        && (previous == Role::Operator || previous == Role::Comma);
                    let binary = previous == Role::Operator && following == Role::Operator;
                    if opener == b'(' && (left || right || binary) && fold == u64::MAX {
                        fold = at;
                        fold_before = previous_at;
                    } else {
                        dots[count - 1] = true;
                    }
                }
            }
            match role {
                Role::Open => {
                    if depth == NESTING {
                        return Err(Error::at(b"R010", &tok, &[b"brackets nested too deeply"]));
                    }
                    stack[depth] = self.pp.text[0];
                    depth += 1;
                }
                Role::Close => depth -= 1,
                _ => {}
            }
            previous = role;
            previous_at = at;
            at = next;
        }
        if close == to && opener != b':' {
            return Err(self.expected(b"the end of a bracketed list"));
        }
        ends[count - 1] = close;
        if fold != u64::MAX
            && self.pack_fold(system, p, [from, fold, fold_before, close], element)?
        {
            return Ok(close);
        }
        let mut written = false;
        let mut i = 0;
        while i < count {
            let (s, e) = (starts[i], ends[i]);
            if dots[i] && element == NONE && p.generic && self.pack_mentions(system, p, s, e)? {
                if written {
                    self.cpp_save_punctuator(system, &p.like, b",")?;
                }
                if from == p.parameters_from {
                    self.pack_run(system, p, s, e, 0)?;
                    self.cpp_save_word(system, &p.like, PACK_PARAMETER, b"")?;
                } else {
                    self.cpp_save_word(system, &p.like, EXPAND, b"")?;
                    self.cpp_save_punctuator(system, &p.like, b"(")?;
                    self.pack_run(system, p, s, e, 0)?;
                    self.cpp_save_punctuator(system, &p.like, b")")?;
                }
                written = true;
            } else if dots[i] && element == NONE && self.pack_mentions(system, p, s, e)? {
                let mut k = 0;
                while k < p.arity {
                    if written {
                        self.cpp_save_punctuator(system, &p.like, b",")?;
                    }
                    self.pack_run(system, p, s, e, k)?;
                    written = true;
                    k += 1;
                }
            } else if s < e || count > 1 {
                if written {
                    self.cpp_save_punctuator(system, &p.like, b",")?;
                }
                self.pack_run(system, p, s, e, element)?;
                written = true;
            }
            i += 1;
        }
        Ok(close)
    }

    pub(crate) fn pack_member_fixed_params(
        &mut self,
        system: &mut System,
        tokens: Range,
    ) -> Result<usize, Error> {
        let kept = self.cpp_keep_spelling();
        let mut at = tokens.start;
        let mut in_params = false;
        let mut depth = 0u32;
        let mut fixed = 0usize;
        while at < tokens.end {
            let (tok, next) = self.cpp_load(system, at)?;
            let txt = &self.pp.text[..tok.length];
            if !in_params {
                if tok.kind == Kind::Punctuator && txt == b"(" {
                    in_params = true;
                    depth = 1;
                }
            } else {
                if tok.kind == Kind::Punctuator && (txt == b"(" || txt == b"[" || txt == b"<") {
                    depth += 1;
                } else if tok.kind == Kind::Punctuator
                    && (txt == b")" || txt == b"]" || txt == b">")
                {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                } else if depth == 1 && tok.kind == Kind::Punctuator && txt == b"," {
                    fixed += 1;
                } else if depth == 1 && tok.kind == Kind::Punctuator && txt == b"..." {
                    break;
                }
            }
            at = next;
        }
        self.cpp_restore_spelling(&kept);
        Ok(fixed)
    }

    pub(crate) fn pack_member_row_of(
        &mut self,
        system: &mut System,
        k: usize,
        arity: usize,
        at: &Token,
    ) -> Result<usize, Error> {
        let orig_member = self.cpp.member_at(k);
        let t = orig_member.template;
        let c = orig_member.class;
        let mut i = 0;
        while i < self.cpp.template_count {
            let r = self.cpp.template_at(i);
            if r.expanded_from == t && r.arity == arity && r.member != NONE {
                return Ok(r.member);
            }
            i += 1;
        }
        let tp = self.cpp.template_at(t);
        let total_params = tp.pack + arity;
        if total_params > PARAMETERS {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many arguments for a variadic member template (PARAMETERS)"],
            ));
        }
        let mut p = self.pack_of(system, &tp, arity, at)?;
        let mut row = tp;
        row.pack = NONE;
        row.pack_mask = 0;
        row.expanded_from = t;
        row.arity = arity;
        row.mangle_with = NONE;
        row.count = total_params;
        row.values = 0;
        let mut slot = 0usize;
        let mut pi = 0usize;
        while pi < tp.count {
            let is_val = pi < 32 && (tp.values & (1 << pi)) != 0;
            if pi == tp.pack {
                let pname = &p.name[..p.length];
                let mut pk = 0;
                while pk < arity {
                    let mut spelled = [0u8; NAME];
                    let n = element_name(pname, pk, &mut spelled);
                    row.parameters[slot] = self.pp.intern(system, &spelled[..n])?;
                    if is_val && slot < 32 {
                        row.values |= 1 << slot;
                        row.value_types[slot] = tp.value_types[pi];
                        row.value_of[slot] = tp.value_of[pi];
                    }
                    slot += 1;
                    pk += 1;
                }
            } else {
                row.parameters[slot] = tp.parameters[pi];
                if is_val && slot < 32 {
                    row.values |= 1 << slot;
                    row.value_types[slot] = tp.value_types[pi];
                    row.value_of[slot] = tp.value_of[pi];
                }
                slot += 1;
            }
            pi += 1;
        }
        let kept = self.cpp_keep_spelling();
        let saved_ns = self.cpp.namespace;
        let saved_cls = self.cpp.class;
        self.cpp.namespace = tp.namespace;
        self.cpp.class = c;
        let copied = self.pack_copy_kept(system, &mut p, tp.tokens);
        self.cpp.namespace = saved_ns;
        self.cpp.class = saved_cls;
        row.tokens = copied?;
        let kept_state = self.cpp_suspend();
        let (namespace, class, method) = (self.cpp.namespace, self.cpp.class, self.cpp.method);
        let (function_depth, result, qualified) =
            (self.cpp.function_depth, self.cpp.result, self.cpp.qualified);
        let prev_generic = self.cpp.generic;
        let prev_declaring = self.cpp.declaring;
        let prev_declaring_count = self.cpp.declaring_count;
        let saved_out = self.mark();
        let saved_rec = self.cpp.recording;
        let saved_rd = self.cpp.record_depth;
        self.cpp.recording = false;
        self.cpp.record_depth = 0;
        self.cpp.namespace = tp.namespace;
        self.cpp.class = c;
        self.cpp.method = NONE;
        self.cpp.generic = true;
        self.cpp.declaring = row.parameters;
        self.cpp.declaring_count = row.count;
        let saved_scope = self.scope.suspend(system)?;
        self.scope.enter(at)?;
        let mut bi = 0usize;
        while bi < row.count {
            if bi >= 32 || (row.values & (1 << bi)) == 0 {
                self.scope.bind(system, row.parameters[bi], true)?;
            }
            bi += 1;
        }
        let before = self.cpp.member_count;
        let after = self.cpp_keep_current(system)?;
        self.cpp_replay(system, row.tokens.start, row.tokens.end, NONE)?;
        let read = self.member_declaration(system, c);
        self.cpp_resume_at(system, after)?;
        self.scope.leave(system)?;
        self.scope.resume(system, saved_scope)?;
        self.out.truncate(saved_out);
        self.cpp.recording = saved_rec;
        self.cpp.record_depth = saved_rd;
        self.cpp.generic = prev_generic;
        self.cpp.declaring = prev_declaring;
        self.cpp.declaring_count = prev_declaring_count;
        self.cpp.namespace = namespace;
        self.cpp.class = class;
        self.cpp.method = method;
        self.cpp.function_depth = function_depth;
        self.cpp.result = result;
        self.cpp.qualified = qualified;
        self.cpp_resume(kept_state);
        self.cpp_restore_spelling(&kept);
        read?;
        if self.cpp.member_count != before + 1 {
            return Err(self.cpp_not_covered(b"a member template with a parameter pack"));
        }
        row.member = before;
        let r = match self.cpp.push_template(&row) {
            Some(idx) => idx,
            None => return Err(Error::at(b"R010", at, &[b"too many templates (TEMPLATES)"])),
        };
        let mut bm = self.cpp.member_at(before);
        bm.template = r;
        if bm.body.1 <= bm.body.0 {
            let class_tpl = self.cpp.class_at(c).template;
            if class_tpl != NONE {
                let mut oi = 0usize;
                while oi < self.cpp.template_count {
                    let otp = self.cpp.template_at(oi);
                    if otp.member_of == class_tpl
                        && otp.nested_owner != NONE
                        && otp.pack != NONE
                        && otp.defined
                        && otp.name() == orig_member.name()
                    {
                        let mut op = self.pack_of(system, &otp, arity, at)?;
                        let saved_ns2 = self.cpp.namespace;
                        let saved_cls2 = self.cpp.class;
                        self.cpp.namespace = otp.namespace;
                        self.cpp.class = c;
                        let expanded = self.pack_copy_kept(system, &mut op, otp.tokens);
                        self.cpp.namespace = saved_ns2;
                        self.cpp.class = saved_cls2;
                        if let Ok(er) = expanded {
                            let kept2 = self.cpp_keep_spelling();
                            let mut pos = er.start;
                            let mut pd = 0u32;
                            let mut ad = 0u32;
                            let mut body_start = er.end;
                            while pos < er.end {
                                let (tok, next) = self.cpp_load(system, pos)?;
                                if tok.kind == Kind::Punctuator {
                                    let txt = &self.pp.text[..tok.length];
                                    if txt == b"(" || txt == b"[" {
                                        pd += 1;
                                    } else if (txt == b")" || txt == b"]") && pd > 0 {
                                        pd -= 1;
                                    } else if pd == 0 && txt == b"<" {
                                        ad += 1;
                                    } else if pd == 0 && txt == b">" && ad > 0 {
                                        ad -= 1;
                                    } else if pd == 0 && txt == b">>" && ad >= 2 {
                                        ad -= 2;
                                    } else if pd == 0 && ad == 0 && txt == b"{" {
                                        body_start = pos;
                                        break;
                                    }
                                }
                                pos = next;
                            }
                            self.cpp_restore_spelling(&kept2);
                            if body_start < er.end {
                                bm.body = (body_start, er.end);
                                break;
                            }
                        }
                    }
                    oi += 1;
                }
            }
        }
        self.cpp.set_member(before, &bm);
        Ok(before)
    }

    fn pack_mentions(
        &mut self,
        system: &mut System,
        p: &Pack,
        from: u64,
        to: u64,
    ) -> Result<bool, Error> {
        let mut at = from;
        while at < to {
            let (mut tok, next) = self.cpp_load(system, at)?;
            if self.cpp.auto_count > 0 {
                self.cpp_auto_token(&mut tok, at);
            }
            let word = &self.pp.text[..tok.length];
            if word == &p.name[..p.length]
                || (p.second_length > 0 && word == &p.second_name[..p.second_length])
                || self.pack_value(p, word)
            {
                return Ok(true);
            }
            at = next;
        }
        Ok(false)
    }

    fn pack_of(
        &mut self,
        system: &mut System,
        tp: &super::state::Template,
        arity: usize,
        at: &Token,
    ) -> Result<Pack, Error> {
        let mut p = Pack {
            arity,
            is_class: tp.class,
            generic: false,
            parameters_from: u64::MAX,
            name: [0; NAME],
            length: 0,
            second_name: [0; NAME],
            second_length: 0,
            values: [[0; NAME]; VALUE_PACKS],
            value_lengths: [0; VALUE_PACKS],
            value_count: 0,
            local_templates: [[0; NAME]; 32],
            local_template_lengths: [0; 32],
            local_template_count: 0,
            like: *at,
        };
        p.length = self
            .pp
            .spelling(system, tp.parameters[tp.pack], &mut p.name)?;
        if p.length > NAME {
            return Err(self.cpp_long());
        }
        if tp.pack_mask != 0 && tp.pack != NONE {
            let mut j = tp.pack + 1;
            while j < tp.count && j < PARAMETERS {
                if tp.pack_mask & (1 << j) != 0 {
                    p.second_length =
                        self.pp
                            .spelling(system, tp.parameters[j], &mut p.second_name)?;
                    if p.second_length > NAME {
                        return Err(self.cpp_long());
                    }
                    break;
                }
                j += 1;
            }
        }
        Ok(p)
    }

    fn pack_operator(&mut self, system: &mut System, op: &Token, text: &[u8]) -> Result<(), Error> {
        let mut t = *op;
        self.cpp_save_spelled(system, &mut t, text)
    }

    fn pack_parameters_from(&mut self, system: &mut System, r: Range) -> Result<u64, Error> {
        let mut at = r.start;
        while at < r.end {
            let (tok, next) = self.cpp_load(system, at)?;
            if self.pack_role(&tok, false) == Role::Open && self.pp.text[0] == b'(' {
                return Ok(next);
            }
            at = next;
        }
        Ok(r.end)
    }

    fn pack_role(&self, t: &Token, template_name: bool) -> Role {
        if t.kind != Kind::Punctuator {
            return Role::Other;
        }
        match &self.pp.text[..t.length] {
            b"(" | b"[" | b"{" => Role::Open,
            b"<" if template_name => Role::Open,
            b")" | b"]" | b"}" => Role::Close,
            b">" => Role::Angle,
            b">>" => Role::Shift,
            b"," => Role::Comma,
            b"..." => Role::Dots,
            b";" | b"?" | b":" | b"::" | b"." | b"->" => Role::Other,
            _ => Role::Operator,
        }
    }

    pub(crate) fn pack_row_of(
        &mut self,
        system: &mut System,
        t: usize,
        arity: usize,
        at: &Token,
    ) -> Result<usize, Error> {
        let mut i = 0;
        while i < self.cpp.template_count {
            let r = self.cpp.template_at(i);
            if r.expanded_from == t && r.arity == arity {
                return Ok(i);
            }
            i += 1;
        }
        let tp = self.cpp.template_at(t);
        let mut pack2 = NONE;
        if tp.pack_mask != 0 && tp.pack != NONE {
            let mut j = tp.pack + 1;
            while j < tp.count && j < PARAMETERS {
                if tp.pack_mask & (1 << j) != 0 {
                    pack2 = j;
                    break;
                }
                j += 1;
            }
        }
        let total_params = if pack2 != NONE {
            (tp.count - 2) + arity * 2
        } else {
            tp.pack + arity
        };
        if total_params > PARAMETERS {
            return Err(Error::at(
                b"R010",
                at,
                &[b"too many arguments for a variadic function template (PARAMETERS)"],
            ));
        }
        let mut p = self.pack_of(system, &tp, arity, at)?;
        let mut row = tp;
        row.pack = NONE;
        row.pack_mask = 0;
        row.expanded_from = t;
        row.arity = arity;
        row.mangle_with = NONE;
        row.count = total_params;
        row.values = 0;
        let mut slot = 0usize;
        let mut pi = 0usize;
        while pi < tp.count {
            let is_val = pi < 32 && (tp.values & (1 << pi)) != 0;
            if pi == tp.pack || pi == pack2 {
                let pname = if pi == tp.pack {
                    &p.name[..p.length]
                } else {
                    &p.second_name[..p.second_length]
                };
                let mut k = 0;
                while k < arity {
                    let mut spelled = [0u8; NAME];
                    let n = element_name(pname, k, &mut spelled);
                    row.parameters[slot] = self.pp.intern(system, &spelled[..n])?;
                    if is_val && slot < 32 {
                        row.values |= 1 << slot;
                        row.value_types[slot] = tp.value_types[pi];
                        row.value_of[slot] = tp.value_of[pi];
                    }
                    slot += 1;
                    k += 1;
                }
            } else {
                row.parameters[slot] = tp.parameters[pi];
                if is_val && slot < 32 {
                    row.values |= 1 << slot;
                    row.value_types[slot] = tp.value_types[pi];
                    row.value_of[slot] = tp.value_of[pi];
                }
                slot += 1;
            }
            pi += 1;
        }
        let kept = self.cpp_keep_spelling();
        let saved_ns = self.cpp.namespace;
        let saved_cls = self.cpp.class;
        self.cpp.namespace = tp.namespace;
        self.cpp.class = tp.owner;
        let copied = self.pack_copy_kept(system, &mut p, tp.tokens);
        self.cpp.namespace = saved_ns;
        self.cpp.class = saved_cls;
        row.tokens = copied?;
        if !tp.class {
            let kept_state = self.cpp_suspend();
            let (namespace, class, method) = (self.cpp.namespace, self.cpp.class, self.cpp.method);
            let (function_depth, result, qualified) =
                (self.cpp.function_depth, self.cpp.result, self.cpp.qualified);
            self.cpp.namespace = tp.namespace;
            self.cpp.class = tp.owner;
            self.cpp.method = NONE;
            let read = self.cpp_read_signature(system, &mut row);
            self.cpp.namespace = namespace;
            self.cpp.class = class;
            self.cpp.method = method;
            self.cpp.function_depth = function_depth;
            self.cpp.result = result;
            self.cpp.qualified = qualified;
            self.cpp_resume(kept_state);
            let _is_member = read?;
        }
        self.cpp_restore_spelling(&kept);
        let r = match self.cpp.push_template(&row) {
            Some(idx) => idx,
            None => return Err(Error::at(b"R010", at, &[b"too many templates (TEMPLATES)"])),
        };
        Ok(r)
    }

    fn pack_run(
        &mut self,
        system: &mut System,
        p: &mut Pack,
        from: u64,
        to: u64,
        element: usize,
    ) -> Result<(), Error> {
        let mut at = from;
        let mut template_name = false;
        while at < to {
            let (mut tok, next) = self.cpp_load(system, at)?;
            if self.cpp.auto_count > 0 {
                self.cpp_auto_token(&mut tok, at);
            }
            let n = tok.length;
            let role = self.pack_role(&tok, template_name);
            if (tok.kind == Kind::Keyword || tok.kind == Kind::Identifier)
                && self.pp.text[..n] == *b"sizeof"
            {
                let (dots, after) = self.cpp_load(system, next)?;
                if self.pack_role(&dots, false) == Role::Dots {
                    if p.generic {
                        tok.kind = Kind::Identifier;
                        self.cpp_save_spelled(system, &mut tok, SIZEOF_PACK)?;
                    }
                    let mut skip = after;
                    let mut k = 0;
                    while k < 3 && skip < to {
                        let (t, s) = self.cpp_load(system, skip)?;
                        if p.generic {
                            self.cpp_save(system, &t)?;
                        }
                        skip = s;
                        k += 1;
                    }
                    if p.generic {
                        at = skip;
                        template_name = false;
                        continue;
                    }
                    let mut d = [0u8; 20];
                    let m = cap_common::text::number::decimal(p.arity as u64, &mut d);
                    tok.kind = Kind::Number;
                    self.cpp_save_spelled(system, &mut tok, &d[..m])?;
                    at = skip;
                    template_name = false;
                    continue;
                }
                self.cpp_load(system, at)?;
            }
            if role == Role::Dots && element != NONE {
                at = next;
                continue;
            }
            if tok.kind == Kind::Punctuator && &self.pp.text[..n] == b":" {
                let mut is_colon_colon = false;
                if next < to {
                    let (nt, _) = self.cpp_load(system, next)?;
                    if nt.kind == Kind::Punctuator && &self.pp.text[..nt.length] == b":" {
                        is_colon_colon = true;
                    }
                    self.cpp_load(system, at)?;
                }
                if !is_colon_colon {
                    let mut scan = next;
                    let mut pd = 0i32;
                    let mut ad = 0i32;
                    let mut tname = false;
                    let mut saw_dots = false;
                    let mut brace_at = 0u64;
                    while scan < to {
                        let (st, snext) = self.cpp_load(system, scan)?;
                        let sr = self.pack_role(&st, tname);
                        let stxt = &self.pp.text[..st.length];
                        if pd == 0 && ad == 0 {
                            if st.kind == Kind::Punctuator && stxt == b"{" {
                                brace_at = scan;
                                break;
                            }
                            if st.kind == Kind::Punctuator && (stxt == b";" || stxt == b"?") {
                                break;
                            }
                            if sr == Role::Dots {
                                saw_dots = true;
                            }
                        }
                        if st.kind == Kind::Punctuator {
                            if stxt == b"(" || stxt == b"[" || stxt == b"{" {
                                pd += 1;
                            } else if stxt == b")" || stxt == b"]" || stxt == b"}" {
                                pd = (pd - 1).max(0);
                            } else if pd == 0 && sr == Role::Open && stxt == b"<" {
                                ad += 1;
                            } else if pd == 0 && ad > 0 && stxt == b">" {
                                ad -= 1;
                            } else if pd == 0 && ad > 0 && stxt == b">>" {
                                ad = (ad - 2).max(0);
                            }
                        }
                        tname = self.pack_template_name(p, &st);
                        scan = snext;
                    }
                    self.cpp_load(system, at)?;
                    if saw_dots && brace_at > next {
                        self.cpp_save(system, &tok)?;
                        self.pack_list(system, p, next, brace_at, b':', element)?;
                        at = brace_at;
                        template_name = false;
                        continue;
                    }
                }
            }
            if role == Role::Open {
                let opener = self.pp.text[0];
                self.cpp_save(system, &tok)?;
                let close = if opener == b'{' {
                    let mut scan = next;
                    let mut bdepth = 0u32;
                    let mut has_semi = false;
                    let mut brace_close = to;
                    while scan < to {
                        let (st, snext) = self.cpp_load(system, scan)?;
                        if st.kind == Kind::Punctuator {
                            let s = &self.pp.text[..st.length];
                            if s == b"{" {
                                bdepth += 1;
                            } else if s == b"}" {
                                if bdepth == 0 {
                                    brace_close = scan;
                                    break;
                                }
                                bdepth -= 1;
                            } else if bdepth == 0 && s == b";" {
                                has_semi = true;
                            }
                        }
                        scan = snext;
                    }
                    if has_semi && brace_close < to {
                        self.pack_run(system, p, next, brace_close, element)?;
                        brace_close
                    } else {
                        self.pack_list(system, p, next, to, opener, element)?
                    }
                } else {
                    self.pack_list(system, p, next, to, opener, element)?
                };
                let (end, after) = self.cpp_load(system, close)?;
                self.cpp_save(system, &end)?;
                at = after;
                template_name = false;
                continue;
            }
            template_name = self.pack_template_name(p, &tok);
            if tok.kind == Kind::Identifier || tok.kind == Kind::TypedefName {
                let word = &self.pp.text[..n];
                let mut spelled = [0u8; NAME];
                let mut m = 0;
                let is_tpack = word == &p.name[..p.length]
                    || (p.second_length > 0 && word == &p.second_name[..p.second_length]);
                if (is_tpack || self.pack_value(p, word)) && !(p.generic && element != NONE) {
                    if element == NONE {
                        if p.is_class && !is_tpack {
                        } else {
                            return Err(Error::at(
                                b"X005",
                                &tok,
                                &[b"a parameter pack used outside an expansion is not in the covered C++ subset"],
                            ));
                        }
                    } else {
                        let mut w = [0u8; NAME];
                        w[..n].copy_from_slice(word);
                        m = element_name(&w[..n], element, &mut spelled);
                    }
                }
                if m > 0 {
                    tok.kind = Kind::Identifier;
                    self.cpp_save_spelled(system, &mut tok, &spelled[..m])?;
                    at = next;
                    continue;
                }
            }
            self.cpp_save(system, &tok)?;
            at = next;
        }
        Ok(())
    }

    fn pack_split_shifts(
        &mut self,
        system: &mut System,
        p: &Pack,
        r: Range,
    ) -> Result<Range, Error> {
        let mut has_shift = false;
        let mut at = r.start;
        while at < r.end {
            let (tok, next) = self.cpp_load(system, at)?;
            if tok.kind == Kind::Punctuator && &self.pp.text[..tok.length] == b">>" {
                has_shift = true;
                break;
            }
            at = next;
        }
        if !has_shift {
            return Ok(r);
        }
        let start = self.cpp.tokens()?.length();
        let mut stack = [0u8; NESTING];
        let mut depth = 0usize;
        let mut template_name = false;
        at = r.start;
        while at < r.end {
            let (tok, next) = self.cpp_load(system, at)?;
            let role = self.pack_role(&tok, template_name);
            let inner = if depth > 0 { stack[depth - 1] } else { 0 };
            if role == Role::Shift && inner == b'<' {
                self.cpp_save_punctuator(system, &tok, b">")?;
                depth -= 1;
                self.cpp_save_punctuator(system, &tok, b">")?;
                if depth > 0 && stack[depth - 1] == b'<' {
                    depth -= 1;
                }
                template_name = false;
                at = next;
                continue;
            }
            template_name = self.pack_template_name(p, &tok);
            if role == Role::Open {
                if depth < NESTING {
                    stack[depth] = self.pp.text[0];
                    depth += 1;
                }
            } else if role == Role::Close || (role == Role::Angle && inner == b'<') {
                depth = depth.saturating_sub(1);
            }
            self.cpp_save(system, &tok)?;
            at = next;
        }
        let end = self.cpp.tokens()?.length();
        Ok(Range { start, end })
    }

    fn pack_template_name(&self, p: &Pack, t: &Token) -> bool {
        if t.kind != Kind::Identifier && t.kind != Kind::TypedefName {
            return false;
        }
        let word = &self.pp.text[..t.length];
        if word == b"template"
            || word == b"__type_pack_element"
            || word == b"__make_integer_seq"
            || self.cpp.any_template_named(word)
            || self.cpp.is_left_out_any(word)
        {
            return true;
        }
        let mut i = 0;
        while i < p.local_template_count {
            if &p.local_templates[i][..p.local_template_lengths[i]] == word {
                return true;
            }
            i += 1;
        }
        false
    }

    fn pack_value(&self, p: &Pack, word: &[u8]) -> bool {
        let mut k = 0;
        while k < p.value_count {
            if p.values[k][..p.value_lengths[k]] == *word {
                return true;
            }
            k += 1;
        }
        false
    }

    fn pack_values(&mut self, system: &mut System, p: &mut Pack, r: Range) -> Result<(), Error> {
        let mut at = r.start;
        let mut seen = false;
        let mut after_dots = false;
        while at < r.end {
            let prev_at = at;
            let (mut tok, next) = self.cpp_load(system, at)?;
            if self.cpp.auto_count > 0 {
                self.cpp_auto_token(&mut tok, prev_at);
            }
            at = next;
            let n = tok.length;
            if after_dots
                && tok.kind == Kind::Identifier
                && n <= NAME
                && p.value_count < VALUE_PACKS
                && !self.pack_value(p, &self.pp.text[..n])
            {
                let k = p.value_count;
                p.values[k][..n].copy_from_slice(&self.pp.text[..n]);
                p.value_lengths[k] = n;
                p.value_count += 1;
            }
            after_dots = false;
            let role = self.pack_role(&tok, false);
            if role == Role::Comma || role == Role::Open || role == Role::Close {
                seen = false;
            } else if role == Role::Dots {
                after_dots = seen;
            } else if self.pp.text[..n] == p.name[..p.length]
                || (p.second_length > 0 && self.pp.text[..n] == p.second_name[..p.second_length])
            {
                seen = true;
            }
        }
        Ok(())
    }
}

pub(crate) fn element_name(name: &[u8], k: usize, into: &mut [u8; NAME]) -> usize {
    let mut d = [0u8; 20];
    let m = cap_common::text::number::decimal(k as u64, &mut d);
    let n = if name.len() + 2 + m > NAME {
        NAME - 2 - m
    } else {
        name.len()
    };
    into[..n].copy_from_slice(&name[..n]);
    into[n..n + 2].copy_from_slice(b"__");
    into[n + 2..n + 2 + m].copy_from_slice(&d[..m]);
    n + 2 + m
}
