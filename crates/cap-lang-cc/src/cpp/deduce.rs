// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::token::Token;
use crate::parse::parser::Parser;

use super::lisp::{Lisp, NIL, Shape, parameter};
use super::state::{NONE, PARAMS, Reach};
use super::support::Line;
use super::templates::{Params, unify};

const ARITHMETIC: [(&[u8], u32, bool, u32); 19] = [
    (b"bool", 0, true, 8),
    (b"_Bool", 0, true, 8),
    (b"char", 1, true, 8),
    (b"signed-char", 1, false, 8),
    (b"unsigned-char", 1, true, 8),
    (b"short", 2, false, 16),
    (b"unsigned-short", 2, true, 16),
    (b"int", 3, false, 32),
    (b"unsigned", 3, true, 32),
    (b"long", 4, false, 32),
    (b"unsigned-long", 4, true, 32),
    (b"long-long", 5, false, 64),
    (b"unsigned-long-long", 5, true, 64),
    (b"float", 10, false, 32),
    (b"double", 11, false, 64),
    (b"wchar_t", 3, false, 32),
    (b"char8_t", 1, true, 8),
    (b"char16_t", 2, true, 16),
    (b"char32_t", 3, true, 32),
];

const BINARY: [&[u8]; 11] = [
    b"add", b"sub", b"mul", b"div", b"rem", b"and", b"or", b"xor", b"bit-and", b"bit-or",
    b"bit-xor",
];

const COMPARISONS: [&[u8]; 8] = [
    b"lt",
    b"gt",
    b"le",
    b"ge",
    b"eq",
    b"ne",
    b"and-then",
    b"or-else",
];

const FLOATING: u32 = 10;
const INT: usize = 7;
pub(crate) const NOT_ARITHMETIC: usize = usize::MAX;

const RVALUES: [&[u8]; 8] = [
    b"the",
    b"cast",
    b"cast.trap",
    b"make",
    b"move",
    b"borrow-mut",
    b"call",
    b"addr-of",
];

const UNARY: [&[u8]; 6] = [b"neg", b"pos", b"not", b"bit-not", b"shl", b"shr"];
const WRITTEN_DEPTH: usize = 16;

pub(crate) struct Arguments {
    pub count: usize,
    pub starts: [u64; PARAMS],
    pub ends: [u64; PARAMS],
    pub types: Line,
    pub rvalues: u32,
}

impl Arguments {
    pub fn new() -> Arguments {
        Arguments {
            count: 0,
            starts: [0; PARAMS],
            ends: [0; PARAMS],
            types: Line::new(),
            rvalues: 0,
        }
    }
}

impl Parser {
    fn atom_type(
        &mut self,
        system: &mut System,
        word: &[u8],
        out: &mut Line,
    ) -> Result<bool, Error> {
        if word.is_empty() {
            return Ok(false);
        }
        if word == b"true" || word == b"false" {
            out.put(b"_Bool");
            return Ok(true);
        }
        let digits = if word[0] == b'-' { &word[1..] } else { word };
        if !digits.is_empty() && digits[0].is_ascii_digit() {
            out.put(literal_type(digits));
            return Ok(true);
        }
        if word == b"this" {
            if self.cpp.method == NONE || self.cpp.class == NONE {
                return Ok(false);
            }
            out.put(b"(ptr ");
            let cl = self.cpp.class_at(self.cpp.class);
            out.put(cl.lisp());
            out.put(b")");
            return Ok(true);
        }
        let mut i = 0;
        while i < self.cpp.temp_count {
            let tmp = self.cpp.temps[i];
            let mut name = Line::new();
            name.put(if tmp.copy {
                super::temporaries::COPY
            } else {
                super::temporaries::TEMPORARY
            });
            name.number(tmp.number);
            if name.get() == word && tmp.class != NONE {
                let cl = self.cpp.class_at(tmp.class);
                out.put(cl.lisp());
                return Ok(true);
            }
            i += 1;
        }
        let index = self.pp.intern(system, word)?;
        let mut v = self.cpp.variable(index, self.scope.depth);
        if v == NONE && word.starts_with(b"__cap_static_") {
            let mut vi = self.cpp.variable_count;
            while vi > 0 {
                vi -= 1;
                let var = self.cpp.variables[vi];
                if var.static_symbol.1 > var.static_symbol.0 {
                    let mut sym = Line::new();
                    self.cpp_get(system, var.static_symbol, &mut sym)?;
                    if sym.get() == word {
                        v = vi;
                        break;
                    }
                }
            }
        }
        if v == NONE && word.starts_with(b"cxx/_Z") {
            let mut ei = self.cpp.class_enumerator_count;
            while ei > 0 {
                ei -= 1;
                let e = self.cpp.class_enum_at(ei);
                if e.symbol.1 > e.symbol.0 && e.ty.1 > e.ty.0 {
                    let mut sym = Line::new();
                    self.cpp_get(system, e.symbol, &mut sym)?;
                    if sym.get() == word {
                        let mut ty = Line::new();
                        self.cpp_get(system, e.ty, &mut ty)?;
                        out.put(ty.get());
                        return Ok(true);
                    }
                }
            }
            let mut vi = self.cpp.variable_count;
            while vi > 0 {
                vi -= 1;
                let var = self.cpp.variables[vi];
                if var.depth != 0 {
                    continue;
                }
                let mut sp = [0u8; 64];
                let sn = self.pp.spelling(system, var.name, &mut sp)?;
                let mut sym = Line::new();
                self.cpp_put_variable(var.namespace, &sp[..sn.min(64)], &mut sym);
                if sym.get() == word {
                    v = vi;
                    break;
                }
            }
        }
        if v == NONE {
            let mut dot = word.len();
            while dot > 0 {
                dot -= 1;
                if word[dot] == b'.' {
                    let prefix = &word[..dot];
                    let suffix = &word[dot + 1..];
                    let mut ti = 0;
                    while ti < self.cpp.tag_count {
                        if self.cpp.tag_scoped[ti] {
                            let mut lisp = Line::new();
                            self.cpp_tag_lisp(ti, &mut lisp);
                            if lisp.get() == prefix {
                                out.put(prefix);
                                return Ok(true);
                            }
                        }
                        ti += 1;
                    }
                    let mut ni = 0;
                    while ni < self.cpp.namespace_count {
                        if self.cpp.enumerator(ni, suffix) {
                            let mut item = Line::new();
                            self.cpp_put_item(ni, suffix, &mut item);
                            if item.get() == word {
                                out.put(b"int");
                                return Ok(true);
                            }
                        }
                        ni += 1;
                    }
                    break;
                }
            }
            if self.cpp.enumerator(super::state::GLOBAL, word) {
                out.put(b"int");
                return Ok(true);
            }
            let mut fi = self.cpp.function_count;
            while fi > 0 {
                fi -= 1;
                let f = self.cpp.function_at(fi);
                if f.name() == word || f.mangled() == word {
                    if f.signature.1 > f.signature.0 {
                        let mut sig = Line::new();
                        self.cpp_get(system, f.signature, &mut sig)?;
                        if !sig.overflow && sig.length > 0 {
                            let mut fl = Lisp::new();
                            if let Some(form) = fl.read(sig.get()) {
                                if fl.is(form, b"fn") {
                                    out.put(b"(ptr ");
                                    out.put(sig.get());
                                    out.put(b")");
                                    return Ok(true);
                                }
                                let params = super::declarations::parameters_of(&fl, form);
                                let ret = if params != NIL { fl.next(params) } else { NIL };
                                if params != NIL && ret != NIL {
                                    out.put(b"(ptr (fn ");
                                    out.put(fl.bytes(params));
                                    out.put(b" ");
                                    out.put(fl.bytes(ret));
                                    out.put(b"))");
                                    return Ok(true);
                                }
                            }
                        }
                    }
                    out.put(b"(ptr void)");
                    return Ok(true);
                }
            }
            if let Some(csig) = self.cpp.c_fn_sig(word) {
                let mut sig = Line::new();
                self.cpp_get(system, csig, &mut sig)?;
                if !sig.overflow && sig.length > 0 {
                    let mut fl = Lisp::new();
                    if let Some(form) = fl.read(sig.get()) {
                        let params = super::declarations::parameters_of(&fl, form);
                        let ret = if params != NIL { fl.next(params) } else { NIL };
                        if params != NIL && ret != NIL {
                            out.put(b"(ptr (fn ");
                            out.put(fl.bytes(params));
                            out.put(b" ");
                            out.put(fl.bytes(ret));
                            out.put(b"))");
                            return Ok(true);
                        }
                    }
                }
                out.put(b"(ptr void)");
                return Ok(true);
            }
            return Ok(false);
        }
        let var = self.cpp.variables[v];
        if var.ty.1 > var.ty.0 {
            let mut vty = Line::new();
            self.cpp_get(system, var.ty, &mut vty)?;
            let vb = vty.get();
            if !vty.overflow
                && !vb.is_empty()
                && super::declarations::find(vb, b"__auto_type").is_none()
                && (super::declarations::find(vb, b"(volatile ").is_some()
                    || super::declarations::find(vb, b"(const ").is_some()
                    || super::declarations::find(vb, b"(lease read ").is_some()
                    || vb.starts_with(b"(rref "))
            {
                out.put(vb);
                return Ok(true);
            }
        }
        if var.class != NONE
            && (var.reach != Reach::Array || var.ty.1 <= var.ty.0)
            && (var.reach != Reach::Pointer || var.ty.1 <= var.ty.0)
        {
            if var.reach == Reach::Reference {
                out.put(b"(lease write ");
                let cl = self.cpp.class_at(var.class);
                out.put(cl.lisp());
                out.put(b")");
            } else {
                self.class_reach_type(var.class, var.reach, out);
            }
            return Ok(true);
        }
        if var.ty.1 <= var.ty.0 {
            return Ok(false);
        }
        self.cpp_get(system, var.ty, out)?;
        Ok(true)
    }

    fn call_result(
        &mut self,
        system: &mut System,
        name: &[u8],
        out: &mut Line,
    ) -> Result<bool, Error> {
        let mut i = 0;
        while i < self.cpp.function_count {
            let f = self.cpp.function_at(i);
            if f.mangled() == name && f.result.1 > f.result.0 {
                self.cpp_get(system, f.result, out)?;
                return Ok(true);
            }
            i += 1;
        }
        if let Some(r) = self.cpp.c_fn_result(name) {
            let mut raw = Line::new();
            self.cpp_get(system, r, &mut raw)?;
            let mut rl = Lisp::new();
            if let Some(mut rn) = rl.read(raw.get()) {
                while rn != NIL && rl.is(rn, b"attributes") && rl.nth(rn, 2) != NIL {
                    rn = rl.nth(rn, 2);
                }
                if rn != NIL {
                    out.put(rl.bytes(rn));
                    return Ok(true);
                }
            }
            out.put(raw.get());
            return Ok(true);
        }
        i = 0;
        while i < self.cpp.instance_count {
            let it = self.cpp.instance_at(i);
            if &it.mangled[..it.mangled_length] == name && it.result.1 > it.result.0 {
                self.cpp_get(system, it.result, out)?;
                return Ok(true);
            }
            i += 1;
        }
        i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if m.mangled() == name
                && m.role != super::state::Role::Field
                && m.signature.1 > m.signature.0
            {
                let mut sig = Line::new();
                self.cpp_get(system, m.signature, &mut sig)?;
                let mut t = Lisp::new();
                let form = match t.read(sig.get()) {
                    Some(v) => v,
                    None => return Ok(false),
                };
                let params = super::classes::fn_parameters(&t, form);
                let mut r = if params == NIL { NIL } else { t.next(params) };
                if r != NIL && t.is(r, b"attributes") && t.nth(r, 2) != NIL {
                    r = t.nth(r, 2);
                }
                if r == NIL {
                    return Ok(false);
                }
                if t.bytes(r) == b"__auto_type"
                    && !m.written
                    && m.body.1 > m.body.0
                    && !self.cpp.dependent
                {
                    let h0 = self.hoisted.length();
                    let w0 = self.cpp.written_log_count;
                    self.cpp.mark_member_written(i);
                    let ok = self.write_closure(system, m.class, i).is_ok();
                    if !ok {
                        let mut wj = self.cpp.written_log_count;
                        while wj > w0 {
                            wj -= 1;
                            let mi = self.cpp.written_members[wj] as usize;
                            let mut m_reset = self.cpp.member_at(mi);
                            m_reset.written = false;
                            self.cpp.set_member(mi, &m_reset);
                        }
                        self.cpp.written_log_count = w0;
                        self.hoisted.truncate(h0);
                    }
                    if ok {
                        let m2 = self.cpp.member_at(i);
                        let mut sig2 = Line::new();
                        self.cpp_get(system, m2.signature, &mut sig2)?;
                        let mut t2 = Lisp::new();
                        if let Some(form2) = t2.read(sig2.get()) {
                            let params2 = super::classes::fn_parameters(&t2, form2);
                            let mut r2 = if params2 == NIL {
                                NIL
                            } else {
                                t2.next(params2)
                            };
                            if r2 != NIL && t2.is(r2, b"attributes") && t2.nth(r2, 2) != NIL {
                                r2 = t2.nth(r2, 2);
                            }
                            if r2 != NIL {
                                out.put(t2.bytes(r2));
                                return Ok(true);
                            }
                        }
                    }
                }
                out.put(t.bytes(r));
                return Ok(true);
            }
            i += 1;
        }
        Ok(false)
    }

    fn class_reach_type(&self, c: usize, reach: Reach, out: &mut Line) {
        let cl = self.cpp.class_at(c);
        let name = cl.lisp();
        match reach {
            Reach::Pointer | Reach::Array => {
                out.put(b"(ptr ");
                out.put(name);
                out.put(b")");
            }
            Reach::Own => {
                out.put(b"(own ");
                out.put(name);
                out.put(b")");
            }
            _ => out.put(name),
        }
    }

    pub(crate) fn class_through(&self, text: &[u8]) -> usize {
        let mut buf = Line::new();
        buf.put(text);
        let mut depth = 0usize;
        while depth < 8 {
            let mut t = Lisp::new();
            let mut x = match t.read(buf.get()) {
                Some(x) => x,
                None => return NONE,
            };
            loop {
                let unwrap = (t.is(x, b"const")
                    || t.is(x, b"volatile")
                    || t.is(x, b"ptr")
                    || t.is(x, b"own")
                    || t.is(x, b"rref"))
                    && t.nth(x, 1) != NIL;
                if unwrap {
                    x = t.nth(x, 1);
                } else if t.is(x, b"lease") && t.nth(x, 2) != NIL {
                    x = t.nth(x, 2);
                } else {
                    break;
                }
            }
            let atom = t.bytes(x);
            let c = self.cpp.class(atom);
            if c != NONE {
                return c;
            }
            let h = super::state::name_hash(atom);
            let mut i = self.cpp.typedef_count;
            let mut tname = [0u8; super::state::NAME];
            let mut ty = [0u8; super::state::TYPE];
            let mut found = false;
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
                    buf.clear();
                    buf.put(&ty[..n]);
                    found = true;
                    break;
                }
            }
            if !found {
                return NONE;
            }
            depth += 1;
        }
        NONE
    }

    fn converted(&self, x: &[u8], y: &[u8], out: &mut Line) -> Result<bool, Error> {
        let mut cx = Line::new();
        let mut cy = Line::new();
        self.canonical_types(x, &mut cx, 0);
        self.canonical_types(y, &mut cy, 0);
        let a = arithmetic(cx.get());
        let b = arithmetic(cy.get());
        if a == NOT_ARITHMETIC || b == NOT_ARITHMETIC {
            return Ok(false);
        }
        let (a, b) = (promote(a), promote(b));
        let (_, ra, ua, _) = ARITHMETIC[a];
        let (_, rb, ub, _) = ARITHMETIC[b];
        let k = if ra >= FLOATING || rb >= FLOATING || ua == ub {
            if ra >= rb { a } else { b }
        } else {
            let (u, s) = if ua { (a, b) } else { (b, a) };
            let (_, ru, _, _) = ARITHMETIC[u];
            let (_, rs, _, _) = ARITHMETIC[s];
            let (wu, ws) = (self.width(u), self.width(s));
            if ru >= rs {
                u
            } else if ws > wu {
                s
            } else {
                unsigned_of(s)
            }
        };
        out.put(ARITHMETIC[k].0);
        Ok(true)
    }

    pub(crate) fn cpp_argument_type(
        &mut self,
        system: &mut System,
        start: u64,
        out: &mut Line,
    ) -> Result<(), Error> {
        self.cpp_expression_type(system, start, false, out)
    }

    pub(crate) fn cpp_deduce(
        &mut self,
        system: &mut System,
        ps: &mut Params,
        sig: &[u8],
        args: &Arguments,
        given: (&Line, usize),
        t: usize,
        at: &Token,
        types: &mut Line,
    ) -> Result<usize, Error> {
        let mut l = Lisp::new();
        let form = match l.read(sig) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = super::classes::fn_parameters(&l, form);
        let mut text = Line::new();
        text.put(given.0.get());
        let mut canon_args = Line::new();
        if args.count > 0 {
            self.resolve_typedefs_only(args.types.get(), &mut canon_args, 0);
            if text.length > 0 {
                text.put(b" ");
            }
            text.put(canon_args.get());
        }
        let mut expanded_text = Line::new();
        let mut exp_map = [NONE; super::state::PARAMS];
        let mut exp_count = 0usize;
        if args.count > 0 {
            let mut tmp = Lisp::new();
            if let Some(mut tn) = tmp.read(canon_args.get()) {
                let mut ai = 0usize;
                while tn != NIL && ai < super::state::PARAMS {
                    let mut inner = tn;
                    let mut is_ptr = false;
                    let mut is_const_ptr = false;
                    if tmp.is(inner, b"ptr") && tmp.nth(inner, 1) != NIL {
                        is_ptr = true;
                        inner = tmp.nth(inner, 1);
                        if tmp.is(inner, b"const") && tmp.nth(inner, 1) != NIL {
                            is_const_ptr = true;
                            inner = tmp.nth(inner, 1);
                        }
                    } else if tmp.is(inner, b"const") && tmp.nth(inner, 1) != NIL {
                        inner = tmp.nth(inner, 1);
                    }
                    if tmp.shape(inner) == Shape::Atom {
                        let c = self.cpp.class(tmp.bytes(inner));
                        if c != NONE {
                            let ck = self.cpp.class_at(c);
                            if ck.template != NONE && ck.args_length > 0 {
                                let ctp = self.cpp.template_at(ck.template);
                                if expanded_text.length > 0 {
                                    expanded_text.put(b" ");
                                }
                                if is_ptr {
                                    expanded_text.put(b"(ptr ");
                                    if is_const_ptr {
                                        expanded_text.put(b"(const ");
                                    }
                                }
                                expanded_text.put(b"(instance ");
                                self.cpp_put_item(ctp.namespace, ctp.name(), &mut expanded_text);
                                expanded_text.put(b" ");
                                self.resolve_typedefs_only(ck.args(), &mut expanded_text, 0);
                                expanded_text.put(b")");
                                if is_ptr {
                                    if is_const_ptr {
                                        expanded_text.put(b")");
                                    }
                                    expanded_text.put(b")");
                                }
                                exp_map[ai] = exp_count;
                                exp_count += 1;
                            }
                        }
                    } else if tmp.is(inner, b"array") && tmp.nth(inner, 1) != NIL {
                        let elem = tmp.nth(inner, 1);
                        if expanded_text.length > 0 {
                            expanded_text.put(b" ");
                        }
                        expanded_text.put(b"(ptr ");
                        expanded_text.put(tmp.bytes(elem));
                        expanded_text.put(b")");
                        exp_map[ai] = exp_count;
                        exp_count += 1;
                    }
                    tn = tmp.next(tn);
                    ai += 1;
                }
            }
        }
        if expanded_text.length > 0 {
            if text.length > 0 {
                text.put(b" ");
            }
            text.put(expanded_text.get());
        }
        if text.overflow || canon_args.overflow || expanded_text.overflow {
            return Err(self.cpp_long());
        }
        let mut a = Lisp::new();
        let mut y = if args.count == 0 && given.1 == 0 {
            NIL
        } else {
            match a.read(text.get()) {
                Some(f) => f,
                None => return Err(self.cpp_long()),
            }
        };
        let mut exp_nodes = [NIL; super::state::PARAMS];
        if exp_count > 0 {
            let mut cur = y;
            let mut skip = given.1 + args.count;
            while cur != NIL && skip > 0 {
                cur = a.next(cur);
                skip -= 1;
            }
            let mut ei = 0usize;
            while cur != NIL && ei < exp_count && ei < super::state::PARAMS {
                exp_nodes[ei] = cur;
                cur = a.next(cur);
                ei += 1;
            }
        }
        let mut g = 0;
        while g < given.1 && y != NIL && g < ps.count {
            ps.bound[g] = y;
            y = a.next(y);
            g += 1;
        }
        let mut p = if params == NIL { NIL } else { l.first(params) };
        let mut arg_idx = 0usize;
        while p != NIL && y != NIL && arg_idx < args.count {
            let (ty, next) = parameter(&l, p);
            if ty == NIL {
                return Err(self.cpp_long());
            }
            let _ = args.rvalues;
            let mut x = ty;
            let mut keep_const = false;
            let mut by_value = true;
            if l.is(ty, b"lease") && l.nth(ty, 2) != NIL {
                keep_const = l.bytes(l.nth(ty, 1)) == b"write";
                by_value = false;
                x = l.nth(ty, 2);
            } else if l.is(ty, b"rref") && l.nth(ty, 1) != NIL {
                by_value = false;
                x = l.nth(ty, 1);
            }
            let mut arg = y;
            loop {
                if a.nth(arg, 1) != NIL
                    && ((!keep_const && a.is(arg, b"const"))
                        || (by_value && a.is(arg, b"volatile"))
                        || (a.is(arg, b"sealed-cap") && !p_has_sealed(&l, x)))
                {
                    arg = a.nth(arg, 1);
                } else {
                    break;
                }
            }
            let use_array_decay = by_value
                && a.is(arg, b"array")
                && arg_idx < super::state::PARAMS
                && exp_map[arg_idx] != NONE
                && exp_nodes[exp_map[arg_idx]] != NIL;
            let mut matched = if use_array_decay {
                unify_call(&l, x, &a, exp_nodes[exp_map[arg_idx]], ps)
            } else {
                unify_call(&l, x, &a, arg, ps)
            };
            if !matched && arg_idx < super::state::PARAMS && exp_map[arg_idx] != NONE {
                let en = exp_nodes[exp_map[arg_idx]];
                if en != NIL {
                    matched = unify_call(&l, x, &a, en, ps);
                }
            }
            if !matched {
                let mut rx = Line::new();
                self.resolve_typedefs_except(l.bytes(x), ps, &mut rx, 0);
                let mut ra = Line::new();
                self.resolve_typedefs_inner(a.bytes(arg), None, &mut ra, 0);
                let x_changed = !rx.overflow && rx.get() != l.bytes(x);
                let a_changed = !ra.overflow && ra.get() != a.bytes(arg);
                if x_changed {
                    let mut rl = Lisp::new();
                    if let Some(rn) = rl.read(rx.get()) {
                        matched = unify_call(&rl, rn, &a, arg, ps);
                        if !matched && a_changed {
                            let mut ral = Lisp::new();
                            if let Some(ran) = ral.read(ra.get()) {
                                matched = unify_call(&rl, rn, &ral, ran, ps);
                            }
                        }
                        if !matched && arg_idx < super::state::PARAMS && exp_map[arg_idx] != NONE {
                            let en = exp_nodes[exp_map[arg_idx]];
                            if en != NIL {
                                matched = unify_call(&rl, rn, &a, en, ps);
                            }
                        }
                    }
                }
                if !matched && a_changed {
                    let mut ral = Lisp::new();
                    if let Some(ran) = ral.read(ra.get()) {
                        matched = unify_call(&l, x, &ral, ran, ps);
                    }
                }
            }
            if !matched {
                let defaulted_non_deduced = t != NONE
                    && (l.is(x, b"member-type") || l.is(x, b"instance"))
                    && mentions_unbound_param(&l, x, ps)
                    && !mentions_undefaulted_param(&l, x, ps, &self.cpp.template_at(t));
                let non_deduced_ok = defaulted_non_deduced
                    || (!mentions_unbound_param(&l, x, ps) && {
                        let scalar = l.shape(x) == Shape::Atom
                            && a.shape(arg) == Shape::Atom
                            && self.cpp.class(l.bytes(x)) == NONE
                            && self.cpp.class(a.bytes(arg)) == NONE;
                        let derived = if l.shape(x) == Shape::Atom && a.shape(arg) == Shape::Atom {
                            let pc = self.cpp.class(l.bytes(x));
                            let ac = self.cpp.class(a.bytes(arg));
                            pc != NONE && ac != NONE && self.base_steps(ac, pc) > 0
                        } else if l.is(x, b"ptr") && a.is(arg, b"ptr") {
                            let mut pe = l.nth(x, 1);
                            if pe != NIL && l.is(pe, b"const") && l.nth(pe, 1) != NIL {
                                pe = l.nth(pe, 1);
                            }
                            let mut ae = a.nth(arg, 1);
                            if ae != NIL && a.is(ae, b"const") && a.nth(ae, 1) != NIL {
                                ae = a.nth(ae, 1);
                            }
                            let pc = if pe != NIL && l.shape(pe) == Shape::Atom {
                                self.cpp.class(l.bytes(pe))
                            } else {
                                NONE
                            };
                            let ac = if ae != NIL && a.shape(ae) == Shape::Atom {
                                self.cpp.class(a.bytes(ae))
                            } else {
                                NONE
                            };
                            pc != NONE && ac != NONE && self.base_steps(ac, pc) > 0
                        } else {
                            false
                        };
                        let conv_ok = if !scalar && !derived && l.is(ty, b"ptr") {
                            let ac = if a.shape(y) == Shape::Atom {
                                self.cpp.class(a.bytes(y))
                            } else {
                                NONE
                            };
                            if ac != NONE {
                                let mut has_ptr_conv = false;
                                let mut cur = ac;
                                let mut steps = 0usize;
                                while cur != NONE && steps < 8 && !has_ptr_conv {
                                    let mut mi = 0usize;
                                    while mi < self.cpp.member_count {
                                        let mem = self.cpp.member_at(mi);
                                        if mem.class == cur
                                            && mem.role == super::state::Role::Method
                                            && !mem.explicit_
                                            && mem.template == NONE
                                            && mem.name().starts_with(b"operator ")
                                        {
                                            let mut msig = Line::new();
                                            self.cpp_get(system, mem.signature, &mut msig)?;
                                            let mut ml = Lisp::new();
                                            if let Some(mf) = ml.read(msig.get()) {
                                                let mps = super::classes::fn_parameters(&ml, mf);
                                                let mres =
                                                    if mps != NIL { ml.next(mps) } else { NIL };
                                                if mres != NIL && ml.is(mres, b"ptr") {
                                                    has_ptr_conv = true;
                                                    break;
                                                }
                                            }
                                        }
                                        mi += 1;
                                    }
                                    cur = self.cpp.class_at(cur).base;
                                    steps += 1;
                                }
                                has_ptr_conv
                            } else {
                                false
                            }
                        } else if !scalar && !derived {
                            let mut from_c = Line::new();
                            self.canonical_types(a.bytes(arg), &mut from_c, 0);
                            let mut to_c = Line::new();
                            self.canonical_types(l.bytes(x), &mut to_c, 0);
                            !from_c.overflow
                                && !to_c.overflow
                                && self.converts(system, from_c.get(), to_c.get())? == Some(true)
                        } else {
                            false
                        };
                        scalar || derived || conv_ok
                    });
                if !non_deduced_ok {
                    return Err(Error::at(
                        b"X006",
                        at,
                        &[
                            b"an argument of type `",
                            a.bytes(y),
                            b"` does not match parameter type `",
                            l.bytes(ty),
                            b"`",
                        ],
                    ));
                }
            }
            p = next;
            y = a.next(y);
            arg_idx += 1;
        }
        while p != NIL && arg_idx >= args.count {
            let (ty, next) = parameter(&l, p);
            if ty == NIL || super::choose::default_of(&l, l.next(ty)) == NIL {
                break;
            }
            p = next;
        }
        if arg_idx < args.count && !(p != NIL && l.bytes(p) == b"...") {
            return Err(Error::at(
                b"X006",
                at,
                &[b"too many arguments for function template"],
            ));
        }
        if p != NIL && l.bytes(p) != b"..." && (t == NONE || self.cpp.template_at(t).pack == NONE) {
            return Err(Error::at(
                b"X006",
                at,
                &[b"too few arguments for function template"],
            ));
        }
        let _ = (p, y);
        let mut i = 0;
        while i < ps.count {
            let mut rest = i;
            while ps.bound[i] == NIL
                && t != NONE
                && rest < ps.count
                && ps.bound[rest] == NIL
                && !self.cpp.template_at(t).defaults[rest].is_empty()
            {
                rest += 1;
            }
            if ps.bound[i] == NIL && rest == ps.count {
                break;
            }
            if ps.bound[i] == NIL && t != NONE && !self.cpp.template_at(t).defaults[i].is_empty() {
                self.cpp_default_between(system, t, i, types, at)?;
                i += 1;
                continue;
            }
            if ps.bound[i] == NIL {
                return Err(Error::at(
                    b"X005",
                    at,
                    &[
                        b"template parameter `",
                        &ps.names[i][..ps.lengths[i]],
                        b"` is not deduced from the arguments: write the template arguments",
                    ],
                ));
            }
            if i > 0 {
                types.put(b" ");
            }
            types.put(a.bytes(ps.bound[i]));
            i += 1;
        }
        if types.overflow {
            return Err(self.cpp_long());
        }
        Ok(i)
    }

    pub(crate) fn cpp_deduced_call(
        &mut self,
        system: &mut System,
        t: usize,
        m: u64,
        at: &Token,
        given: (&Line, usize),
    ) -> Result<(), Error> {
        self.out.truncate(m);
        let args = self.cpp_read_arguments(system)?;
        let t = if self.cpp.template_at(t).pack != NONE {
            if let Some(arity) = self.cpp_pack_arity_from_args(system, t, &args, at)? {
                self.pack_row_of(system, t, arity, at)?
            } else {
                self.cpp_pack_row(system, t, args.count, at)?
            }
        } else {
            t
        };
        let mut types = Line::new();
        let (t, count) = self.cpp_deduce_among(system, t, &args, given, at, &mut types)?;
        let tp = self.cpp.template_at(t);
        let (row, _) = self.function_instance_of(system, t, at, true, count, &types)?;
        let it = self.cpp.instance_at(row);
        let sig_kept = if it.signature.1 > it.signature.0 {
            it.signature
        } else {
            tp.signature
        };
        let mut sig_line = Line::new();
        self.cpp_get(system, sig_kept, &mut sig_line)?;
        let mut sl = Lisp::new();
        let mut al = Lisp::new();
        let sform = sl.read(sig_line.get()).unwrap_or(NIL);
        let sparams = super::choose::first_vector(&sl, sform);
        let mut aform_line = Line::new();
        aform_line.put(b"[");
        aform_line.put(args.types.get());
        aform_line.put(b"]");
        let aform = al.read(aform_line.get()).unwrap_or(NIL);
        let mut ptypes = [NIL; super::state::PARAMS];
        let mut atypes = [NIL; super::state::PARAMS];
        let mut pcur = if sparams != NIL {
            sl.first(sparams)
        } else {
            NIL
        };
        let mut pi = 0usize;
        while pcur != NIL && pi < super::state::PARAMS {
            let (pty, pnext) = parameter(&sl, pcur);
            if pty == NIL {
                break;
            }
            ptypes[pi] = pty;
            pi += 1;
            pcur = pnext;
        }
        let mut acur = if aform != NIL { al.first(aform) } else { NIL };
        let mut ai = 0usize;
        while acur != NIL && ai < super::state::PARAMS {
            atypes[ai] = acur;
            ai += 1;
            acur = al.next(acur);
        }
        let row_copies = if row < super::state::HASH_CAP {
            self.cpp.instance_copies[row]
        } else {
            0
        };
        let mut idx = args.count;
        while idx > 0 {
            idx -= 1;
            let mut end_at = args.ends[idx];
            if idx < super::state::PARAMS && ptypes[idx] != NIL && atypes[idx] != NIL {
                let mark_before = self.mark();
                if sl.is(ptypes[idx], b"ptr") && al.shape(atypes[idx]) == Shape::Atom {
                    let ac = self.cpp.class(al.bytes(atypes[idx]));
                    if ac != NONE {
                        let _ = self.cpp_implicit_pointer_conversion(
                            system,
                            ac,
                            args.starts[idx],
                            args.ends[idx],
                        )?;
                    }
                } else {
                    let mut p_inner = ptypes[idx];
                    if sl.is(p_inner, b"lease") && sl.nth(p_inner, 2) != NIL {
                        p_inner = sl.nth(p_inner, 2);
                    } else if sl.is(p_inner, b"rref") && sl.nth(p_inner, 1) != NIL {
                        p_inner = sl.nth(p_inner, 1);
                    }
                    while (sl.is(p_inner, b"const") || sl.is(p_inner, b"volatile"))
                        && sl.nth(p_inner, 1) != NIL
                    {
                        p_inner = sl.nth(p_inner, 1);
                    }
                    let pc = if sl.shape(p_inner) == Shape::Atom {
                        self.cpp.class(sl.bytes(p_inner))
                    } else {
                        NONE
                    };
                    if pc != NONE {
                        let _ = self.cpp_construct_from_span(
                            system,
                            pc,
                            args.starts[idx],
                            args.ends[idx],
                            false,
                        )?;
                    }
                }
                end_at += self.mark() - mark_before;
            }
            if idx < 32 && row_copies & (1 << idx) != 0 {
                let mut pc = NONE;
                if idx < super::state::PARAMS
                    && ptypes[idx] != NIL
                    && sl.is(ptypes[idx], b"lease")
                {
                    let inner = sl.nth(ptypes[idx], 2);
                    if inner != NIL && sl.shape(inner) == Shape::Atom {
                        pc = self.cpp.class(sl.bytes(inner));
                    }
                }
                if pc != NONE {
                    self.cpp_copy_argument_span(system, args.starts[idx], end_at, pc)?;
                }
            } else if idx < 32 && tp.references & (1 << idx) != 0 {
                self.out.insert(system, end_at, b")")?;
                let head: &[u8] = if tp.reads & (1 << idx) != 0 {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                };
                self.out.insert(system, args.starts[idx], head)?;
            }
        }
        let mut head = Line::new();
        head.put(b"(call ");
        head.put(&it.mangled[..it.mangled_length]);
        if head.overflow {
            return Err(self.cpp_long());
        }
        self.wrap(system, m, head.get())?;
        let defaults = self.cpp_defaults_after(system, sig_kept, args.count)?;
        self.write(system, b")")?;
        self.cpp_mark_defaults(system, m, defaults)?;
        self.cpp.operand.at = u64::MAX;
        self.cpp_kept_lease_result(system, m, it.result)
    }

    pub(crate) fn cpp_expression_type(
        &mut self,
        system: &mut System,
        start: u64,
        keep_lease: bool,
        out: &mut Line,
    ) -> Result<(), Error> {
        let end = self.mark();
        let o = self.cpp.operand;
        if o.at == start
            && o.end == end
            && o.class != NONE
            && o.reach != Reach::Array
            && o.reach != Reach::Pointer
        {
            let reach = if o.reach == Reach::Reference && !keep_lease {
                Reach::Value
            } else {
                o.reach
            };
            self.class_reach_type(o.class, reach, out);
            return Ok(());
        }
        let mut text = Line::new();
        self.cpp_copy(system, start, end, &mut text)?;
        if !text.overflow && self.cpp_text_type(system, text.get(), keep_lease, out)? {
            return Ok(());
        }
        let mut head = [0u8; 512];
        let n = ((end - start) as usize).min(512);
        self.out.copy(system, start, &mut head[..n])?;
        if n > 6 && &head[..6] == b"(cast " {
            let mut i = 6usize;
            let mut depth = 0u32;
            while i < n {
                let b = head[i];
                if b == b'(' || b == b'[' || b == b'{' {
                    depth += 1;
                } else if b == b')' || b == b']' || b == b'}' {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        i += 1;
                        break;
                    }
                } else if b == b' ' && depth == 0 {
                    break;
                }
                i += 1;
            }
            if depth == 0 && i > 6 {
                out.put(&head[6..i]);
                return Ok(());
            }
        }
        if n > 7
            && &head[..6] == b"(begin"
            && (head[6] == b' ' || head[6] == b'\n' || head[6] == b'\t')
        {
            let mut pos = 7usize;
            while pos < n {
                while pos < n && (head[pos] == b' ' || head[pos] == b'\n' || head[pos] == b'\t') {
                    pos += 1;
                }
                if pos + 5 <= n && &head[pos..pos + 5] == b"(loc " {
                    let mut ld = 0u32;
                    while pos < n {
                        if head[pos] == b'(' {
                            ld += 1;
                        } else if head[pos] == b')' {
                            ld = ld.saturating_sub(1);
                            if ld == 0 {
                                pos += 1;
                                break;
                            }
                        }
                        pos += 1;
                    }
                    continue;
                }
                break;
            }
            if pos + 7 < n && &head[pos..pos + 7] == b"(local " {
                let mut i = pos + 7;
                while i < n && head[i] != b' ' && head[i] != b')' {
                    i += 1;
                }
                while i < n && head[i] == b' ' {
                    i += 1;
                }
                if i < n && head[i] == b'{' {
                    let mut md = 0u32;
                    while i < n {
                        if head[i] == b'{' {
                            md += 1;
                        } else if head[i] == b'}' {
                            md = md.saturating_sub(1);
                            if md == 0 {
                                i += 1;
                                break;
                            }
                        }
                        i += 1;
                    }
                    while i < n && head[i] == b' ' {
                        i += 1;
                    }
                }
                let ty_start = i;
                let mut depth = 0u32;
                while i < n {
                    let b = head[i];
                    if b == b'(' || b == b'[' || b == b'{' {
                        depth += 1;
                    } else if b == b')' || b == b']' || b == b'}' {
                        if depth == 0 {
                            break;
                        }
                        depth -= 1;
                        if depth == 0 {
                            i += 1;
                            break;
                        }
                    } else if b == b' ' && depth == 0 {
                        break;
                    }
                    i += 1;
                }
                if depth == 0 && i > ty_start {
                    out.put(&head[ty_start..i]);
                    return Ok(());
                }
            }
        }
        if o.at == start && o.end == end && o.class != NONE && o.reach == Reach::Pointer {
            self.class_reach_type(o.class, o.reach, out);
            return Ok(());
        }
        Err(self.not_deducible(text.get()))
    }

    pub(crate) fn cpp_is_rvalue(&mut self, system: &mut System, start: u64) -> Result<bool, Error> {
        let end = self.mark();
        let mut text = Line::new();
        self.cpp_copy(system, start, end, &mut text)?;
        let t = text.get();
        if t.is_empty() {
            return Ok(false);
        }
        if t[0] == b'"' || t[0].is_ascii_digit() || t == b"true" || t == b"false" {
            return Ok(true);
        }
        let temporary: &[u8] = b"(deref (begin (call ";
        if starts_with(t, temporary) {
            return Ok(true);
        }
        if t[0] != b'(' {
            return Ok(false);
        }
        let mut stop = 1;
        while stop < t.len() && t[stop] != b' ' && t[stop] != b')' {
            stop += 1;
        }
        let head = &t[1..stop];
        Ok(listed(&RVALUES, head)
            || listed(&COMPARISONS, head)
            || listed(&UNARY, head)
            || listed(&BINARY, head))
    }

    pub(crate) fn cpp_lease_arguments(
        &mut self,
        system: &mut System,
        args: &Arguments,
        refs: u32,
        reads: u32,
    ) -> Result<(), Error> {
        let mut i = args.count;
        while i > 0 {
            i -= 1;
            if i < 32 && refs & (1 << i) != 0 {
                self.out.insert(system, args.ends[i], b")")?;
                let head: &[u8] = if reads & (1 << i) != 0 {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                };
                self.out.insert(system, args.starts[i], head)?;
            }
        }
        Ok(())
    }

    fn cpp_pack_arity_from_args(
        &mut self,
        system: &mut System,
        t: usize,
        args: &Arguments,
        at: &Token,
    ) -> Result<Option<usize>, Error> {
        let tp = self.cpp.template_at(t);
        if tp.pack == NONE || args.count == 0 {
            return Ok(None);
        }
        let mut psp = [0u8; super::state::NAME];
        let pn = self.pp.spelling(system, tp.parameters[tp.pack], &mut psp)?;
        let raw_pack = &psp[..pn.min(super::state::NAME)];
        let mut probe_pack = [0u8; super::state::NAME];
        let (sig_range, pack_name): ((u64, u64), &[u8]) = if tp.signature.0 != tp.signature.1 {
            (tp.signature, raw_pack)
        } else {
            let probe = self.pack_row_of(system, t, 1, at)?;
            let ptp = self.cpp.template_at(probe);
            if ptp.signature.0 == ptp.signature.1 {
                return Ok(None);
            }
            let pl = super::packs::element_name(raw_pack, 0, &mut probe_pack);
            (ptp.signature, &probe_pack[..pl])
        };
        let mut sig = Line::new();
        self.cpp_get(system, sig_range, &mut sig)?;
        let mut l = Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Ok(None),
        };
        let params = super::classes::fn_parameters(&l, form);
        if params == NIL {
            return Ok(None);
        }
        let mut canon = Line::new();
        self.resolve_typedefs_only(args.types.get(), &mut canon, 0);
        let mut a = Lisp::new();
        let mut y = match a.read(canon.get()) {
            Some(f) => f,
            None => return Ok(None),
        };
        let mut p = l.first(params);
        while p != NIL && y != NIL {
            let (ty, next) = parameter(&l, p);
            if ty == NIL {
                break;
            }
            let mut px = ty;
            loop {
                if l.is(px, b"lease") && l.nth(px, 2) != NIL {
                    px = l.nth(px, 2);
                } else if (l.is(px, b"rref")
                    || l.is(px, b"ptr")
                    || l.is(px, b"const")
                    || l.is(px, b"volatile"))
                    && l.nth(px, 1) != NIL
                {
                    px = l.nth(px, 1);
                } else {
                    break;
                }
            }
            if l.is(px, b"instance") {
                let mut child = l.nth(px, 2);
                let mut fixed = 0usize;
                let mut has_pack = false;
                while child != NIL {
                    if l.shape(child) == Shape::Atom && l.bytes(child) == pack_name {
                        has_pack = true;
                        break;
                    }
                    fixed += 1;
                    child = l.next(child);
                }
                if has_pack {
                    let mut ay = y;
                    loop {
                        if a.is(ay, b"lease") && a.nth(ay, 2) != NIL {
                            ay = a.nth(ay, 2);
                        } else if (a.is(ay, b"rref")
                            || a.is(ay, b"ptr")
                            || a.is(ay, b"const")
                            || a.is(ay, b"volatile"))
                            && a.nth(ay, 1) != NIL
                        {
                            ay = a.nth(ay, 1);
                        } else {
                            break;
                        }
                    }
                    if a.shape(ay) == Shape::Atom {
                        let c = self.cpp.class(a.bytes(ay));
                        if c != NONE {
                            let ck = self.cpp.class_at(c);
                            if ck.template != NONE && ck.args_length > 0 {
                                let mut ca = Lisp::new();
                                if let Some(mut cn) = ca.read(ck.args()) {
                                    let mut total = 0usize;
                                    while cn != NIL {
                                        total += 1;
                                        cn = ca.next(cn);
                                    }
                                    if total >= fixed {
                                        return Ok(Some(total - fixed));
                                    }
                                }
                            }
                        }
                    }
                }
            }
            p = next;
            y = a.next(y);
        }
        Ok(None)
    }

    pub(crate) fn cpp_read_arguments(&mut self, system: &mut System) -> Result<Arguments, Error> {
        self.expect(system, b"(")?;
        let mut args = Arguments {
            count: 0,
            starts: [0; PARAMS],
            ends: [0; PARAMS],
            types: Line::new(),
            rvalues: 0,
        };
        while !self.is(b")") {
            if args.count > 0 {
                self.expect(system, b",")?;
            }
            if args.count == PARAMS {
                return Err(Error::at(
                    b"R010",
                    &self.t,
                    &[b"too many arguments to deduce from (PARAMS)"],
                ));
            }
            self.write(system, b" ")?;
            let start = self.mark();
            self.assignment_expression(system)?;
            if args.count > 0 {
                args.types.put(b" ");
            }
            if self
                .cpp_argument_type(system, start, &mut args.types)
                .is_err()
            {
                args.types.put(b"__cap_undeduced");
            }
            if args.count < 32 && self.cpp_is_rvalue(system, start)? {
                args.rvalues |= 1 << args.count;
            }
            args.starts[args.count] = start;
            args.ends[args.count] = self.mark();
            args.count += 1;
        }
        self.expect(system, b")")?;
        if args.types.overflow {
            return Err(self.cpp_long());
        }
        Ok(args)
    }

    pub(crate) fn cpp_text_type(
        &mut self,
        system: &mut System,
        text: &[u8],
        keep_lease: bool,
        out: &mut Line,
    ) -> Result<bool, Error> {
        let mut l = Lisp::new();
        let node = match l.read(text) {
            Some(n) => n,
            None => return Ok(false),
        };
        let mut ty = Line::new();
        if !self.written_type(system, &l, node, &mut ty, 0)? || ty.overflow {
            return Ok(false);
        }
        if keep_lease {
            out.put(ty.get());
            return Ok(true);
        }
        let mut t = Lisp::new();
        let n = match t.read(ty.get()) {
            Some(n) => n,
            None => return Ok(false),
        };
        put_referred(&t, n, out);
        Ok(true)
    }

    fn field_type(
        &mut self,
        system: &mut System,
        l: &Lisp,
        obj: usize,
        f: usize,
        out: &mut Line,
        depth: usize,
    ) -> Result<bool, Error> {
        if f == NIL || l.shape(f) != Shape::Atom {
            return Ok(false);
        }
        let mut o = Line::new();
        if !self.written_type(system, l, obj, &mut o, depth + 1)? {
            return Ok(false);
        }
        let mut obj_const = false;
        let mut obj_volatile = false;
        let mut os = o.get();
        loop {
            if os.starts_with(b"(lease read ") && os.ends_with(b")") {
                obj_const = true;
                os = &os[12..os.len() - 1];
            } else if os.starts_with(b"(lease write ") && os.ends_with(b")") {
                os = &os[13..os.len() - 1];
            } else if os.starts_with(b"(rref ") && os.ends_with(b")") {
                os = &os[6..os.len() - 1];
            } else if os.starts_with(b"(const ") && os.ends_with(b")") {
                obj_const = true;
                os = &os[7..os.len() - 1];
            } else if os.starts_with(b"(volatile ") && os.ends_with(b")") {
                obj_volatile = true;
                os = &os[10..os.len() - 1];
            } else {
                break;
            }
        }
        let mut c = self.class_through(o.get());
        if c == NONE {
            let mut k = Line::new();
            self.canonical_types(o.get(), &mut k, 0);
            c = self.class_through(k.get());
        }
        if c == NONE {
            return Ok(false);
        }
        let fname = l.bytes(f);
        if fname == b"__base" {
            let b = self.cpp.class_at(c).base;
            if b != NONE {
                if obj_const {
                    out.put(b"(const ");
                }
                if obj_volatile {
                    out.put(b"(volatile ");
                }
                out.put(self.cpp.class_at(b).lisp());
                if obj_volatile {
                    out.put(b")");
                }
                if obj_const {
                    out.put(b")");
                }
                return Ok(true);
            }
        } else if fname.len() > 7 && &fname[..7] == b"__base_" {
            let mut bi = 0usize;
            let mut j = 7usize;
            let mut ok = true;
            while j < fname.len() {
                if fname[j].is_ascii_digit() {
                    bi = bi * 10 + (fname[j] - b'0') as usize;
                } else {
                    ok = false;
                    break;
                }
                j += 1;
            }
            let cl = self.cpp.class_at(c);
            if ok && bi < cl.base_count && cl.bases[bi] != NONE {
                if obj_const {
                    out.put(b"(const ");
                }
                if obj_volatile {
                    out.put(b"(volatile ");
                }
                out.put(self.cpp.class_at(cl.bases[bi]).lisp());
                if obj_volatile {
                    out.put(b")");
                }
                if obj_const {
                    out.put(b")");
                }
                return Ok(true);
            }
        }
        let (k, _) = self.cpp.member(c, fname);
        if k == NONE {
            return Ok(false);
        }
        let member = self.cpp.member_at(k);
        if member.role != super::state::Role::Field {
            return Ok(false);
        }
        let mut ft = Line::new();
        if member.field_class != NONE
            && member.capture != b'&'
            && member.field_reach != Reach::Reference
            && member.field_reach != Reach::Array
        {
            self.class_reach_type(member.field_class, member.field_reach, &mut ft);
        } else {
            self.cpp_get(system, member.signature, &mut ft)?;
        }
        let fb = ft.get();
        let is_ref = member.field_reach == Reach::Reference || fb.starts_with(b"(lease ");
        let add_const = obj_const && !member.mutable_ && !is_ref && !fb.starts_with(b"(const ");
        let add_volatile = obj_volatile && !is_ref && !fb.starts_with(b"(volatile ");
        if add_const {
            out.put(b"(const ");
        }
        if add_volatile {
            out.put(b"(volatile ");
        }
        out.put(fb);
        if add_volatile {
            out.put(b")");
        }
        if add_const {
            out.put(b")");
        }
        Ok(true)
    }

    fn not_deducible(&self, written: &[u8]) -> Error {
        Error::at(
            b"X005",
            &self.t,
            &[
                b"deducing a template argument from the argument `",
                written,
                b"` is not in the covered C++ subset: name a local, or write the template arguments",
            ],
        )
    }

    fn pointer_call_result(
        &mut self,
        system: &mut System,
        name: &[u8],
        out: &mut Line,
    ) -> Result<bool, Error> {
        let mut ty = Line::new();
        if !self.atom_type(system, name, &mut ty)? {
            return Ok(false);
        }
        let mut c = Line::new();
        self.canonical_types(ty.get(), &mut c, 0);
        let mut t = Lisp::new();
        let mut x = match t.read(c.get()) {
            Some(x) => x,
            None => return Ok(false),
        };
        if t.is(x, b"ptr") {
            x = t.nth(x, 1);
        }
        if !t.is(x, b"fn") {
            return Ok(false);
        }
        let params = super::classes::fn_parameters(&t, x);
        let r = if params == NIL { NIL } else { t.next(params) };
        if r == NIL {
            return Ok(false);
        }
        out.put(t.bytes(r));
        Ok(true)
    }

    fn promoted(&self, ty: &[u8], out: &mut Line) -> Result<bool, Error> {
        let mut c = Line::new();
        self.canonical_types(ty, &mut c, 0);
        let k = arithmetic(c.get());
        if k == NOT_ARITHMETIC {
            return Ok(false);
        }
        out.put(ARITHMETIC[promote(k)].0);
        Ok(true)
    }

    fn resolve_typedefs_except(&self, text: &[u8], ps: &Params, out: &mut Line, depth: usize) {
        self.resolve_typedefs_inner(text, Some(ps), out, depth);
    }

    fn resolve_typedefs_inner(
        &self,
        text: &[u8],
        skip: Option<&Params>,
        out: &mut Line,
        depth: usize,
    ) {
        if depth >= super::mangle::DEPTH {
            out.overflow = true;
            return;
        }
        let mut at = 0;
        while at < text.len() {
            let b = text[at];
            if b == b' '
                || b == b'('
                || b == b')'
                || b == b'['
                || b == b']'
                || b == b'{'
                || b == b'}'
                || b == b','
                || b == b'\n'
            {
                out.put(&text[at..at + 1]);
                at += 1;
                continue;
            }
            let start = at;
            while at < text.len() {
                let c = text[at];
                if c == b' '
                    || c == b'('
                    || c == b')'
                    || c == b'['
                    || c == b']'
                    || c == b'{'
                    || c == b'}'
                    || c == b','
                    || c == b'\n'
                {
                    break;
                }
                at += 1;
            }
            let atom = &text[start..at];
            let is_param = match skip {
                Some(ps) => ps.index(atom) != NONE,
                None => false,
            };
            let td = if is_param {
                NONE
            } else {
                let g = self.cpp.typedef_by_full_name(atom);
                if g != NONE {
                    g
                } else if self.cpp.class != NONE {
                    self.cpp.member_typedef_visible(self.cpp.class, atom)
                } else {
                    NONE
                }
            };
            if td != NONE {
                let mut ty = [0u8; super::state::TYPE];
                let n = self.cpp.typedef_type(td, &mut ty);
                self.resolve_typedefs_inner(&ty[..n], skip, out, depth + 1);
            } else {
                out.put(atom);
            }
        }
    }

    fn resolve_typedefs_only(&self, text: &[u8], out: &mut Line, depth: usize) {
        self.resolve_typedefs_inner(text, None, out, depth);
    }

    fn width(&self, k: usize) -> u32 {
        let (name, _, _, bits) = ARITHMETIC[k];
        if self.long64 && (name == b"long" || name == b"unsigned-long") {
            64
        } else {
            bits
        }
    }

    pub(crate) fn written_type(
        &mut self,
        system: &mut System,
        l: &Lisp,
        n: usize,
        out: &mut Line,
        depth: usize,
    ) -> Result<bool, Error> {
        if n == NIL || depth == WRITTEN_DEPTH {
            return Ok(false);
        }
        if l.shape(n) == Shape::Text {
            out.put(b"(ptr (const char))");
            return Ok(true);
        }
        if l.shape(n) == Shape::Atom {
            return self.atom_type(system, l.bytes(n), out);
        }
        if l.shape(n) != Shape::List {
            return Ok(false);
        }
        let head = l.first(n);
        if head == NIL || l.shape(head) != Shape::Atom {
            return Ok(false);
        }
        let a = l.nth(n, 1);
        let b = l.nth(n, 2);
        match l.bytes(head) {
            b"cast" if l.bytes(n) == b"(cast (ptr void) (the int 0))" => {
                out.put(b"std.nullptr_t");
                Ok(true)
            }
            b"the" | b"cast" | b"cast.trap" | b"make" | b"compound-literal" | b"zero-init" => {
                if a == NIL {
                    return Ok(false);
                }
                out.put(l.bytes(a));
                Ok(true)
            }
            b"pre-inc" | b"pre-dec" | b"post-inc" | b"post-dec" => {
                self.written_type(system, l, a, out, depth + 1)
            }
            b"begin" => {
                let mut last = a;
                while last != NIL && l.next(last) != NIL {
                    last = l.next(last);
                }
                if self.written_type(system, l, last, out, depth + 1)? {
                    return Ok(true);
                }
                if last != NIL && l.shape(last) == Shape::Atom {
                    let lname = l.bytes(last);
                    let mut c = a;
                    while c != NIL && c != last {
                        if l.is(c, b"local")
                            && l.nth(c, 1) != NIL
                            && l.bytes(l.nth(c, 1)) == lname
                            && l.nth(c, 2) != NIL
                        {
                            let mut ty_idx = 2usize;
                            if l.shape(l.nth(c, ty_idx)) == Shape::Map && l.nth(c, 3) != NIL {
                                ty_idx = 3;
                            }
                            out.put(l.bytes(l.nth(c, ty_idx)));
                            return Ok(true);
                        }
                        c = l.next(c);
                    }
                }
                if a != NIL && l.is(a, b"local") && l.nth(a, 2) != NIL {
                    let is_addr = last != NIL && l.is(last, b"addr-of");
                    if is_addr {
                        out.put(b"(ptr ");
                        out.put(l.bytes(l.nth(a, 2)));
                        out.put(b")");
                    } else {
                        out.put(l.bytes(l.nth(a, 2)));
                    }
                    return Ok(true);
                }
                if a != NIL && l.is(a, b"call") {
                    let mut callee = l.nth(a, 1);
                    if callee != NIL && l.is(callee, b"overload") {
                        callee = l.nth(callee, 2);
                    }
                    if callee != NIL && l.shape(callee) == Shape::Atom {
                        let cname = l.bytes(callee);
                        let mut mi = self.cpp.member_count;
                        while mi > 0 {
                            mi -= 1;
                            let mem = self.cpp.member_at(mi);
                            if mem.role == super::state::Role::Constructor && mem.mangled() == cname
                            {
                                out.put(b"(ptr ");
                                out.put(self.cpp.class_at(mem.class).lisp());
                                out.put(b")");
                                return Ok(true);
                            }
                        }
                    }
                }
                Ok(false)
            }
            b"index" => {
                let mut inner = Line::new();
                if !self.written_type(system, l, a, &mut inner, depth + 1)? {
                    return Ok(false);
                }
                let mut t = Lisp::new();
                if let Some(mut x) = t.read(inner.get()) {
                    if t.is(x, b"lease") && t.nth(x, 2) != NIL {
                        x = t.nth(x, 2);
                    }
                    if (t.is(x, b"const") || t.is(x, b"volatile") || t.is(x, b"sealed-cap"))
                        && t.nth(x, 1) != NIL
                    {
                        x = t.nth(x, 1);
                    }
                    if (t.is(x, b"array") || t.is(x, b"ptr") || t.is(x, b"own"))
                        && t.nth(x, 1) != NIL
                    {
                        out.put(t.bytes(t.nth(x, 1)));
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            b"deref" => {
                let mut inner = Line::new();
                if !self.written_type(system, l, a, &mut inner, depth + 1)? {
                    return Ok(false);
                }
                let mut t = Lisp::new();
                let mut matched = false;
                if let Some(x) = t.read(inner.get()) {
                    if (t.is(x, b"ptr") || t.is(x, b"own") || t.is(x, b"rref"))
                        && t.nth(x, 1) != NIL
                    {
                        out.put(t.bytes(t.nth(x, 1)));
                        matched = true;
                    } else if t.is(x, b"lease") && t.nth(x, 2) != NIL {
                        put_referred(&t, x, out);
                        matched = true;
                    } else if t.is(x, b"array") {
                        out.put(t.bytes(x));
                        matched = true;
                    }
                }
                if !matched {
                    let mut c = Line::new();
                    self.canonical_types(inner.get(), &mut c, 0);
                    let mut t2 = Lisp::new();
                    let x = match t2.read(c.get()) {
                        Some(x) => x,
                        None => return Ok(false),
                    };
                    if (t2.is(x, b"ptr") || t2.is(x, b"own") || t2.is(x, b"rref"))
                        && t2.nth(x, 1) != NIL
                    {
                        out.put(t2.bytes(t2.nth(x, 1)));
                    } else if t2.is(x, b"lease") && t2.nth(x, 2) != NIL {
                        put_referred(&t2, x, out);
                    } else {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            b"addr-of" | b"borrow" | b"borrow-mut" => {
                let mut inner = Line::new();
                if !self.written_type(system, l, a, &mut inner, depth + 1)? {
                    return Ok(false);
                }
                let mut t = Lisp::new();
                let x = match t.read(inner.get()) {
                    Some(x) => x,
                    None => return Ok(false),
                };
                if l.bytes(head) == b"addr-of" {
                    out.put(b"(ptr ");
                    put_referred(&t, x, out);
                    out.put(b")");
                } else {
                    out.put(if l.bytes(head) == b"borrow" {
                        b"(lease read "
                    } else {
                        b"(lease write "
                    });
                    put_referred(&t, x, out);
                    out.put(b")");
                }
                Ok(true)
            }
            b"move" => self.written_type(system, l, a, out, depth + 1),
            b"if" => {
                let then_node = l.nth(n, 2);
                let else_node = l.nth(n, 3);
                if then_node != NIL
                    && l.bytes(then_node) == b"(cast (ptr void) (the int 0))"
                    && else_node != NIL
                {
                    self.written_type(system, l, else_node, out, depth + 1)
                } else if else_node != NIL
                    && l.bytes(else_node) == b"(cast (ptr void) (the int 0))"
                    && then_node != NIL
                {
                    self.written_type(system, l, then_node, out, depth + 1)
                } else if then_node != NIL {
                    let saved_len = out.length;
                    if self.written_type(system, l, then_node, out, depth + 1)? {
                        let mut tb = &out.bytes[saved_len..out.length];
                        while tb.starts_with(b"(const ") && tb.ends_with(b")") {
                            tb = &tb[7..tb.len() - 1];
                        }
                        if else_node != NIL
                            && (tb == b"std.__1.nullopt_t"
                                || tb == b"std.nullopt_t"
                                || tb.ends_with(b".nullopt_t"))
                        {
                            out.length = saved_len;
                            self.written_type(system, l, else_node, out, depth + 1)
                        } else {
                            Ok(true)
                        }
                    } else if else_node != NIL {
                        out.length = saved_len;
                        self.written_type(system, l, else_node, out, depth + 1)
                    } else {
                        Ok(false)
                    }
                } else if else_node != NIL {
                    self.written_type(system, l, else_node, out, depth + 1)
                } else {
                    Ok(false)
                }
            }
            b"field" => self.field_type(system, l, a, b, out, depth),
            b"call" => {
                if a == NIL {
                    return Ok(false);
                }
                if l.is(a, b"overload") {
                    let cand = l.nth(a, 2);
                    if cand != NIL && l.shape(cand) == Shape::Atom {
                        return self.call_result(system, l.bytes(cand), out);
                    }
                    return Ok(false);
                }
                if l.shape(a) != Shape::Atom {
                    return Ok(false);
                }
                let callee = l.bytes(a);
                if self.call_result(system, callee, out)? {
                    return Ok(true);
                }
                if self.pointer_call_result(system, callee, out)? {
                    return Ok(true);
                }
                match callee {
                    b"__builtin_cheri_address_set"
                    | b"__builtin_cheri_offset_increment"
                    | b"__builtin_cheri_offset_set"
                    | b"__builtin_cheri_bounds_set"
                    | b"__builtin_cheri_bounds_set_exact"
                    | b"__builtin_cheri_perms_and"
                    | b"__builtin_cheri_tag_clear"
                    | b"__builtin_cheri_seal"
                    | b"__builtin_cheri_unseal"
                    | b"__builtin_cheri_conditional_seal"
                    | b"__builtin_cheri_cap_from_pointer"
                    | b"__builtin_cheri_cap_build"
                    | b"__builtin_cheri_cap_type_copy"
                    | b"__builtin_align_up"
                    | b"__builtin_align_down" => {
                        if b != NIL && self.written_type(system, l, b, out, depth + 1)? {
                            return Ok(true);
                        }
                        out.put(b"(ptr void)");
                        Ok(true)
                    }
                    b"__builtin_cheri_global_data_get"
                    | b"__builtin_cheri_program_counter_get"
                    | b"__builtin_cheri_stack_get"
                    | b"__builtin_return_address" => {
                        out.put(b"(ptr void)");
                        Ok(true)
                    }
                    b"__builtin_cheri_address_get"
                    | b"__builtin_cheri_base_get"
                    | b"__builtin_cheri_length_get"
                    | b"__builtin_cheri_offset_get"
                    | b"__builtin_cheri_top_get"
                    | b"__builtin_cheri_perms_get"
                    | b"__builtin_cheri_type_get"
                    | b"__builtin_cheri_representable_alignment_mask"
                    | b"__builtin_cheri_round_representable_length" => {
                        out.put(b"unsigned");
                        Ok(true)
                    }
                    b"__builtin_cheri_tag_get"
                    | b"__builtin_cheri_equal_exact"
                    | b"__builtin_cheri_subset_test"
                    | b"__builtin_is_aligned" => {
                        out.put(b"_Bool");
                        Ok(true)
                    }
                    _ => Ok(false),
                }
            }
            b"pretty-function" => {
                out.put(b"(ptr (const char))");
                Ok(true)
            }
            b"sizeof" | b"alignof" | b"offsetof" => {
                out.put(if self.long64 {
                    b"unsigned-long"
                } else {
                    b"unsigned"
                });
                Ok(true)
            }
            b"spaceship" => {
                if self.cpp.class(b"std.__1.strong_ordering") != NONE {
                    out.put(b"std.__1.strong_ordering");
                } else {
                    out.put(b"std.strong_ordering");
                }
                Ok(true)
            }
            h if listed(&COMPARISONS, h) => {
                out.put(b"_Bool");
                Ok(true)
            }
            h if listed(&UNARY, h) => {
                let mut x = Line::new();
                if !self.written_type(system, l, a, &mut x, depth + 1)? {
                    return Ok(false);
                }
                if self.promoted(x.get(), out)? {
                    Ok(true)
                } else {
                    out.put(x.get());
                    Ok(true)
                }
            }
            h if listed(&BINARY, h) => {
                let mut x = Line::new();
                let mut y = Line::new();
                let mut hx = self.written_type(system, l, a, &mut x, depth + 1)?;
                let mut hy = self.written_type(system, l, b, &mut y, depth + 1)?;
                if hx && super::lambdas::contains(x.get(), b"__auto_") {
                    hx = false;
                }
                if hy && super::lambdas::contains(y.get(), b"__auto_") {
                    hy = false;
                }
                if !hx && !hy {
                    return Ok(false);
                }
                if !hx {
                    out.put(y.get());
                    return Ok(true);
                }
                if !hy {
                    out.put(x.get());
                    return Ok(true);
                }
                let px = starts_with(x.get(), b"(ptr ");
                let py = starts_with(y.get(), b"(ptr ");
                let additive = l.bytes(head) == b"add" || l.bytes(head) == b"sub";
                if additive && px && !py {
                    out.put(x.get());
                    return Ok(true);
                }
                if l.bytes(head) == b"add" && py && !px {
                    out.put(y.get());
                    return Ok(true);
                }
                if px || py {
                    return Ok(false);
                }
                if self.converted(x.get(), y.get(), out)? {
                    Ok(true)
                } else {
                    out.put(x.get());
                    Ok(true)
                }
            }
            _ => self.pointer_call_result(system, l.bytes(head), out),
        }
    }
}

impl Parser {
    pub(crate) fn cpp_deduce_among(
        &mut self,
        system: &mut System,
        t: usize,
        args: &Arguments,
        given: (&Line, usize),
        at: &Token,
        types: &mut Line,
    ) -> Result<(usize, usize), Error> {
        let tp = self.cpp.template_at(t);
        let mut error = None;
        let mut chosen = (NONE, 0);
        let mut kept = Line::new();
        let mut others = 0;
        let mut i = t;
        loop {
            let o = self.cpp.template_at(i);
            let same_group = !o.class
                && !o.concept
                && !o.variable
                && o.specialises == NONE
                && o.member_of == NONE
                && o.owner == tp.owner
                && o.namespace == tp.namespace
                && (given.1 == 0 || (o.values & 1) == (tp.values & 1))
                && o.name() == tp.name();
            let candidate_idx =
                if i == t || (same_group && o.pack == NONE && o.expanded_from == NONE) {
                    Some(i)
                } else if same_group && o.pack != NONE && i != tp.expanded_from {
                    let exp = match self.cpp_pack_arity_from_args(system, i, args, at) {
                        Ok(Some(arity)) => self.pack_row_of(system, i, arity, at),
                        _ => self.cpp_pack_row(system, i, args.count, at),
                    };
                    exp.ok()
                } else {
                    None
                };
            if let Some(cand) = candidate_idx {
                let resume = self.cpp_resume_point(system)?;
                let snap = self.cpp_snapshot();
                let out_mark = self.mark();
                let hoisted_mark = self.hoisted.length();
                let scope_depth = self.scope.depth;
                let prev_sfinae = self.cpp.sfinae;
                self.cpp.sfinae = true;
                let mut found = Line::new();
                let mut ded = self.cpp_deduce_one(system, cand, args, given, at, &mut found);
                if let Ok(count) = ded {
                    let ctp = self.cpp.template_at(cand);
                    if count < ctp.count && ctp.pack == NONE {
                        match self.cpp_defaults(system, cand, count, &mut found, at) {
                            Ok(drow) => {
                                if self.cpp.instance_count == drow + 1 {
                                    self.cpp.instance_count = drow;
                                } else {
                                    let mut dit = self.cpp.instance_at(drow);
                                    dit.done = true;
                                    self.cpp.set_instance(drow, &dit);
                                }
                                ded = Ok(ctp.count);
                            }
                            Err(e) => {
                                ded = Err(e);
                            }
                        }
                    }
                }
                if ded.is_ok() {
                    let ctp = self.cpp.template_at(cand);
                    if ctp.signature.1 > ctp.signature.0 {
                        let mut raw_sig = Line::new();
                        if self.cpp_get(system, ctp.signature, &mut raw_sig).is_ok()
                            && super::declarations::find(raw_sig.get(), b"(member-type ").is_some()
                        {
                            let mut al = Lisp::new();
                            if let Some(afirst) = al.read(found.get()) {
                                let mut sub_sig = Line::new();
                                if self
                                    .instance_signature(
                                        system,
                                        raw_sig.get(),
                                        &ctp,
                                        &al,
                                        afirst,
                                        &mut sub_sig,
                                    )
                                    .is_ok()
                                {
                                    let mut real_sig = Line::new();
                                    match self.realise(system, sub_sig.get(), &mut real_sig, at) {
                                        Ok(()) => {
                                            self.cpp_member_types(&mut real_sig);
                                            if super::declarations::find(
                                                real_sig.get(),
                                                b"(member-type ",
                                            )
                                            .is_some()
                                            {
                                                ded = Err(Error::at(
                                                    b"X006",
                                                    at,
                                                    &[b"SFINAE: member type does not exist in substituted signature"],
                                                ));
                                            }
                                        }
                                        Err(e) => {
                                            ded = Err(e);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                self.cpp.sfinae = prev_sfinae;
                match ded {
                    Ok(count) => {
                        if chosen.0 == NONE {
                            chosen = (cand, count);
                            kept.put(found.get());
                        } else if !self.cpp.template_at(chosen.0).defined
                            && self.cpp.template_at(cand).defined
                        {
                            chosen = (cand, count);
                            kept.clear();
                            kept.put(found.get());
                        } else if self.cpp.template_at(chosen.0).defined
                            && !self.cpp.template_at(cand).defined
                        {
                        } else if !self.cpp_same_signature(system, chosen.0, cand)?
                            && self.cpp_holds_if_constrained(system, cand, &found, at)?
                        {
                            if !self.cpp_holds_if_constrained(system, chosen.0, &kept, at)? {
                                chosen = (cand, count);
                                kept.clear();
                                kept.put(found.get());
                            } else {
                                let ti = self.cpp.template_at(cand);
                                let tc = self.cpp.template_at(chosen.0);
                                let i_sub = self.cpp_constraints_subsume(system, &ti, &tc)?;
                                let c_sub = self.cpp_constraints_subsume(system, &tc, &ti)?;
                                if i_sub && !c_sub {
                                    chosen = (cand, count);
                                    kept.clear();
                                    kept.put(found.get());
                                } else if !c_sub {
                                    let mut sig_i = Line::new();
                                    let mut sig_c = Line::new();
                                    let _ = self.cpp_get(system, ti.signature, &mut sig_i);
                                    let _ = self.cpp_get(system, tc.signature, &mut sig_c);
                                    let i_rref =
                                        super::declarations::find(sig_i.get(), b"(rref ").is_some();
                                    let c_rref =
                                        super::declarations::find(sig_c.get(), b"(rref ").is_some();
                                    let i_const = ti.reads & 1 != 0;
                                    let c_const = tc.reads & 1 != 0;
                                    let arg_rval = args.rvalues & 1 != 0;
                                    let rank_i = if i_rref == arg_rval { 0u8 } else { 2 }
                                        + if i_const { 1 } else { 0 };
                                    let rank_c = if c_rref == arg_rval { 0u8 } else { 2 }
                                        + if c_const { 1 } else { 0 };
                                    if rank_i < rank_c {
                                        chosen = (cand, count);
                                        kept.clear();
                                        kept.put(found.get());
                                    } else if rank_c < rank_i {
                                    } else {
                                        let i_arr =
                                            super::declarations::find(sig_i.get(), b"(array ")
                                                .is_some();
                                        let c_arr =
                                            super::declarations::find(sig_c.get(), b"(array ")
                                                .is_some();
                                        if i_arr && !c_arr {
                                            chosen = (cand, count);
                                            kept.clear();
                                            kept.put(found.get());
                                        } else if c_arr && !i_arr {
                                        } else {
                                            let exact_i = exact_nondep_matches(sig_i.get(), args);
                                            let exact_c = exact_nondep_matches(sig_c.get(), args);
                                            if exact_i > exact_c {
                                                chosen = (cand, count);
                                                kept.clear();
                                                kept.put(found.get());
                                            } else if exact_c > exact_i {
                                            } else if ti.count < tc.count {
                                                chosen = (cand, count);
                                                kept.clear();
                                                kept.put(found.get());
                                            } else if tc.count < ti.count {
                                            } else {
                                                others += 1;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Err(e) if e.code() == b"X005" || e.code() == b"X006" => {
                        self.cpp_restore(system, &snap)?;
                        self.out.truncate(out_mark);
                        self.hoisted.truncate(hoisted_mark);
                        while self.scope.depth > scope_depth {
                            let _ = self.scope.leave(system);
                        }
                        self.cpp_back_to(system, &resume)?;
                        if i == t {
                            error = Some(e);
                        }
                    }
                    Err(e) => {
                        self.cpp_restore(system, &snap)?;
                        self.out.truncate(out_mark);
                        self.hoisted.truncate(hoisted_mark);
                        while self.scope.depth > scope_depth {
                            let _ = self.scope.leave(system);
                        }
                        self.cpp_back_to(system, &resume)?;
                        return Err(e);
                    }
                }
            }
            i = if i == t { 0 } else { i + 1 };
            if i == t {
                i += 1;
            }
            if i >= self.cpp.template_count {
                break;
            }
        }
        if chosen.0 == NONE {
            return Err(match error {
                Some(e) => e,
                None => Error::at(b"X006", at, &[b"no function template deduces"]),
            });
        }
        let _ = others;
        types.clear();
        types.put(kept.get());
        Ok(chosen)
    }

    fn cpp_deduce_one(
        &mut self,
        system: &mut System,
        t: usize,
        args: &Arguments,
        given: (&Line, usize),
        at: &Token,
        types: &mut Line,
    ) -> Result<usize, Error> {
        let tp = self.cpp.template_at(t);
        if given.1 > tp.count {
            return Err(Error::at(b"X006", at, &[b"too many template arguments"]));
        }
        let mut sig = Line::new();
        self.cpp_get(system, tp.signature, &mut sig)?;
        let mut ps = self.params(system, t)?;
        self.cpp_deduce(system, &mut ps, sig.get(), args, given, t, at, types)
    }

    pub(crate) fn cpp_holds_if_constrained(
        &mut self,
        system: &mut System,
        t: usize,
        types: &Line,
        at: &Token,
    ) -> Result<bool, Error> {
        let tp = self.cpp.template_at(t);
        if !super::concepts::constrained(&tp) {
            return Ok(true);
        }
        self.cpp_constraints_hold(system, t, types, at)
    }

    pub(crate) fn cpp_same_signature(
        &mut self,
        system: &mut System,
        a: usize,
        b: usize,
    ) -> Result<bool, Error> {
        let mut x = Line::new();
        let mut y = Line::new();
        self.cpp_get(system, self.cpp.template_at(a).signature, &mut x)?;
        self.cpp_get(system, self.cpp.template_at(b).signature, &mut y)?;
        if x.length > 0 && y.length > 0 {
            let mut lx = Lisp::new();
            let mut ly = Lisp::new();
            if let (Some(fx), Some(fy)) = (lx.read(x.get()), ly.read(y.get()))
                && fx != NIL
                && fy != NIL
            {
                let px = super::choose::first_vector(&lx, fx);
                let py = super::choose::first_vector(&ly, fy);
                if px != NIL && py != NIL {
                    return Ok(lx.bytes(px) == ly.bytes(py));
                }
            }
        }
        Ok(x.get() == y.get())
    }
}

pub(crate) fn arithmetic(mut ty: &[u8]) -> usize {
    loop {
        if ty.starts_with(b"(const ") && ty.ends_with(b")") {
            ty = &ty[7..ty.len() - 1];
        } else if ty.starts_with(b"(volatile ") && ty.ends_with(b")") {
            ty = &ty[10..ty.len() - 1];
        } else {
            break;
        }
    }
    let mut i = 0;
    while i < ARITHMETIC.len() {
        if ARITHMETIC[i].0 == ty {
            return i;
        }
        i += 1;
    }
    NOT_ARITHMETIC
}

fn contains_point(word: &[u8]) -> bool {
    let hex = word.len() > 1 && (word[1] == b'x' || word[1] == b'X');
    let mut i = 0;
    while i < word.len() {
        if word[i] == b'.' || (!hex && (word[i] == b'e' || word[i] == b'E')) {
            return true;
        }
        i += 1;
    }
    false
}

fn exact_nondep_matches(sig: &[u8], args: &Arguments) -> usize {
    let mut sl = Lisp::new();
    let sn = match sl.read(sig) {
        Some(n) => n,
        None => return 0,
    };
    let mut al = Lisp::new();
    let mut wrapped = Line::new();
    wrapped.put(b"(");
    wrapped.put(args.types.get());
    wrapped.put(b")");
    let an = match al.read(wrapped.get()) {
        Some(n) => n,
        None => return 0,
    };
    let params = sl.nth(sn, 1);
    if params == NIL || sl.shape(params) != Shape::Vector {
        return 0;
    }
    let mut p = sl.first(params);
    let mut a = al.first(an);
    let mut exact = 0usize;
    while p != NIL && a != NIL {
        let (pt, next_p) = parameter(&sl, p);
        if pt != NIL {
            let mut pb = sl.bytes(pt);
            if pb.starts_with(b"(const ") && pb.ends_with(b")") {
                pb = &pb[7..pb.len() - 1];
            }
            let mut ab = al.bytes(a);
            if ab.starts_with(b"(const ") && ab.ends_with(b")") {
                ab = &ab[7..ab.len() - 1];
            }
            if pb == ab {
                exact += 1;
            }
        }
        p = next_p;
        a = al.next(a);
    }
    exact
}

fn listed(list: &[&[u8]], word: &[u8]) -> bool {
    let mut i = 0;
    while i < list.len() {
        if list[i] == word {
            return true;
        }
        i += 1;
    }
    false
}

fn literal_type(word: &[u8]) -> &'static [u8] {
    let mut unsigned = false;
    let mut longs = 0;
    let mut i = word.len();
    while i > 0 {
        let c = word[i - 1];
        if c == b'u' || c == b'U' {
            unsigned = true;
        } else if c == b'l' || c == b'L' {
            longs += 1;
        } else {
            break;
        }
        i -= 1;
    }
    if contains_point(word) {
        return b"double";
    }
    match (unsigned, longs) {
        (false, 0) => b"int",
        (true, 0) => b"unsigned",
        (false, 1) => b"long",
        (true, 1) => b"unsigned-long",
        (false, _) => b"long-long",
        (true, _) => b"unsigned-long-long",
    }
}

#[allow(dead_code)]
fn mentions_param(l: &Lisp, n: usize, ps: &Params) -> bool {
    if n == NIL {
        return false;
    }
    if l.shape(n) == Shape::Atom {
        return ps.index(l.bytes(n)) != NONE;
    }
    let mut c = l.first(n);
    while c != NIL {
        if mentions_param(l, c, ps) {
            return true;
        }
        c = l.next(c);
    }
    false
}

fn mentions_unbound_param(l: &Lisp, n: usize, ps: &Params) -> bool {
    if n == NIL {
        return false;
    }
    if l.shape(n) == Shape::Atom {
        let k = ps.index(l.bytes(n));
        return k != NONE && ps.bound[k] == NONE;
    }
    let mut c = l.first(n);
    while c != NIL {
        if mentions_unbound_param(l, c, ps) {
            return true;
        }
        c = l.next(c);
    }
    false
}

fn mentions_undefaulted_param(
    l: &Lisp,
    n: usize,
    ps: &Params,
    tp: &super::state::Template,
) -> bool {
    if n == NIL {
        return false;
    }
    if l.shape(n) == Shape::Atom {
        let k = ps.index(l.bytes(n));
        return k != NONE && ps.bound[k] == NONE && (k >= tp.count || tp.defaults[k].is_empty());
    }
    let mut c = l.first(n);
    while c != NIL {
        if mentions_undefaulted_param(l, c, ps, tp) {
            return true;
        }
        c = l.next(c);
    }
    false
}

fn p_has_sealed(l: &Lisp, n: usize) -> bool {
    n != NIL && l.is(n, b"sealed-cap")
}

fn promote(k: usize) -> usize {
    if ARITHMETIC[k].1 < ARITHMETIC[INT].1 {
        INT
    } else {
        k
    }
}

pub(crate) fn promotes(from: usize, to: usize) -> bool {
    if ARITHMETIC[from].1 >= FLOATING {
        return ARITHMETIC[from].1 == FLOATING && ARITHMETIC[to].1 == FLOATING + 1;
    }
    to == INT && ARITHMETIC[from].1 < ARITHMETIC[INT].1
}

fn put_referred(l: &Lisp, n: usize, out: &mut Line) {
    if l.is(n, b"lease") && l.nth(n, 2) != NIL {
        let read = l.bytes(l.nth(n, 1)) == b"read";
        if read {
            out.put(b"(const ");
        }
        out.put(l.bytes(l.nth(n, 2)));
        if read {
            out.put(b")");
        }
    } else if l.is(n, b"rref") && l.nth(n, 1) != NIL {
        put_referred(l, l.nth(n, 1), out);
    } else {
        out.put(l.bytes(n));
    }
}

pub(crate) fn same_arithmetic(a: usize, b: usize) -> bool {
    a == b || (ARITHMETIC[a].1 == 0 && ARITHMETIC[b].1 == 0)
}

fn starts_with(bytes: &[u8], head: &[u8]) -> bool {
    bytes.len() >= head.len() && &bytes[..head.len()] == head
}

fn unify_call(p: &Lisp, x: usize, a: &Lisp, mut y: usize, ps: &mut Params) -> bool {
    let saved = ps.bound;
    if unify(p, x, a, y, ps) {
        return true;
    }
    ps.bound = saved;
    if !p.is(x, b"sealed-cap") && a.is(y, b"sealed-cap") && a.nth(y, 1) != NIL {
        y = a.nth(y, 1);
        if unify(p, x, a, y, ps) {
            return true;
        }
        ps.bound = saved;
    }
    if p.is(x, b"sealed-cap")
        && p.nth(x, 1) != NIL
        && a.is(y, b"ptr")
        && a.nth(y, 1) != NIL
        && a.bytes(a.nth(y, 1)) == b"void"
    {
        if unify(p, p.nth(x, 1), a, y, ps) {
            return true;
        }
        ps.bound = saved;
    }
    if p.is(x, b"ptr") && a.is(y, b"array") && p.nth(x, 1) != NIL && a.nth(y, 1) != NIL {
        let mut px = p.nth(x, 1);
        let ay = a.nth(y, 1);
        if unify_call(p, px, a, ay, ps) {
            return true;
        }
        ps.bound = saved;
        while (p.is(px, b"const") || p.is(px, b"volatile")) && p.nth(px, 1) != NIL {
            px = p.nth(px, 1);
        }
        if unify_call(p, px, a, ay, ps) {
            return true;
        }
        ps.bound = saved;
    }
    if p.is(x, b"ptr") && a.is(y, b"ptr") && p.nth(x, 1) != NIL && a.nth(y, 1) != NIL {
        let mut px = p.nth(x, 1);
        let mut ay = a.nth(y, 1);
        let mut stripped = false;
        while (p.is(px, b"const") || p.is(px, b"volatile")) && p.nth(px, 1) != NIL {
            px = p.nth(px, 1);
            stripped = true;
        }
        if stripped {
            if unify_call(p, px, a, ay, ps) {
                return true;
            }
            ps.bound = saved;
            while (a.is(ay, b"const") || a.is(ay, b"volatile")) && a.nth(ay, 1) != NIL {
                ay = a.nth(ay, 1);
            }
            if unify_call(p, px, a, ay, ps) {
                return true;
            }
            ps.bound = saved;
        }
    }
    if (p.is(x, b"const") || p.is(x, b"volatile") || p.is(x, b"rref")) && p.nth(x, 1) != NIL {
        if unify_call(p, p.nth(x, 1), a, y, ps) {
            return true;
        }
        ps.bound = saved;
    }
    false
}

fn unsigned_of(k: usize) -> usize {
    if k + 1 < ARITHMETIC.len() && ARITHMETIC[k + 1].1 == ARITHMETIC[k].1 {
        k + 1
    } else {
        k
    }
}
