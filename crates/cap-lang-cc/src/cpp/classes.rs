// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::lex::keyword::Keyword;
use crate::lex::kind::Kind;
use crate::lex::token::Token;
use crate::parse::name::Name;
use crate::parse::parser::Parser;
use crate::parse::specifiers::Specifiers;

use super::lisp::{Lisp, NIL, Shape};
use super::mangle::Mangler;
use super::state::{CLASSES, Class, MEMBERS, Member, NAME, NONE, Range, Reach, Role, keep};
use super::support::Line;

pub const INITIALIZES: &[u8] = b" {:initializes true, :counted-by 1}";
pub const ONE: &[u8] = b" {:counted-by 1}";
pub const VTABLE_OBJECT: &[u8] = b"(record vtable-object.";
const SLOTS: usize = 64;

pub(crate) struct Slots {
    pub declared: [usize; SLOTS],
    pub final_: [usize; SLOTS],
    pub owner: [usize; SLOTS],
    pub count: usize,
}

impl Parser {
    pub fn base_clause(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        self.advance(system)?;
        loop {
            let mut is_virtual = false;
            loop {
                if self.cpp_is(b"virtual") {
                    is_virtual = true;
                    self.advance(system)?;
                } else if self.cpp_is(b"public")
                    || self.cpp_is(b"protected")
                    || self.cpp_is(b"private")
                {
                    self.advance(system)?;
                } else {
                    break;
                }
            }
            let (w, n) = self.cpp_word();
            let bound = self.cpp.bound_class(self.cpp.bound(&w[..n]));
            let mut base = if bound != NONE {
                bound
            } else if self.t.kind == Kind::TypedefName {
                self.cpp.class_named(&w[..n], self.scope.depth)
            } else {
                NONE
            };
            if base != NONE && self.cpp.class_at(base).template == NONE {
                self.advance(system)?;
            } else {
                let at = self.t;
                let m = self.mark();
                self.type_name(system)?;
                let e = self.mark();
                let mut text = Line::new();
                self.cpp_copy(system, m, e, &mut text)?;
                self.out.truncate(m);
                base = self.cpp_class_of_type(text.get());
                if base == NONE {
                    return Err(Error::at(
                        b"X006",
                        &at,
                        &[b"expected a defined class, not `", text.get(), b"`"],
                    ));
                }
            }
            if !self.cpp.class_at(base).complete {
                return Err(self.expected(b"a defined class"));
            }
            let mut cl = self.cpp.class_at(c);
            if cl.base_count < super::state::BASES {
                let idx = cl.base_count;
                cl.bases[idx] = base;
                if is_virtual && idx < 8 {
                    cl.virtual_bases |= 1u16 << idx;
                }
                cl.base_count += 1;
                if cl.base == NONE {
                    cl.base = base;
                }
                self.cpp.set_class(c, &cl);
            }
            if !self.is(b",") {
                break;
            }
            self.advance(system)?;
        }
        Ok(())
    }

    pub fn class_specifier(&mut self, system: &mut System) -> Result<(), Error> {
        let in_declaration = self.cpp.class_in_declaration;
        self.cpp.class_in_declaration = false;
        let union = self.is_keyword(Keyword::Union);
        let entry = self.mark();
        if !self.cpp.dependent {
            self.loc(system)?;
        }
        self.advance(system)?;
        let (packed, align) = self.cpp_class_attributes_packed(system)?;
        let unnamed = !self.is_name();
        let mut anon_buf = [0u8; 64];
        let mut anon_len = 0usize;
        let token = self.t;
        let index = if unnamed {
            crate::lex::token::NO_NAME
        } else {
            self.t.name
        };
        let (w, n) = if unnamed {
            let mut l = Line::new();
            l.put(b"__cap_anon_");
            l.number(self.cpp.anon_classes);
            self.cpp.anon_classes += 1;
            let b = l.get();
            anon_len = b.len().min(64);
            anon_buf[..anon_len].copy_from_slice(&b[..anon_len]);
            ([0u8; 64], 0usize)
        } else {
            self.cpp_word()
        };
        let name: &[u8] = if unnamed {
            &anon_buf[..anon_len]
        } else {
            &w[..n]
        };
        let making = self.cpp.making;
        self.cpp.making = NONE;
        let mut c = if making != NONE {
            making
        } else {
            self.cpp.class_here(name)
        };
        let mut redefined = false;
        if making == NONE && c != NONE && self.scope.depth > 0 && self.cpp.class_at(c).complete {
            c = NONE;
        }
        if making == NONE && c == NONE {
            c = self.cpp_class_row(name, &token)?;
        } else if making == NONE && self.cpp.class_at(c).complete {
            redefined = true;
        }
        let mut copied = [0u8; 256];
        let cn = name.len().min(256);
        copied[..cn].copy_from_slice(&name[..cn]);
        if union || unnamed || self.scope.depth > 0 || packed || align > 0 {
            let mut cl = self.cpp.class_at(c);
            if union {
                cl.union = true;
            }
            if unnamed {
                cl.unnamed = true;
            }
            if self.scope.depth > 0 {
                cl.local = true;
            }
            if packed {
                cl.packed = true;
            }
            if align > cl.align {
                cl.align = align;
            }
            self.cpp.set_class(c, &cl);
        }
        if making == NONE && !unnamed {
            self.declare(system, name, index, true)?;
        }
        if !unnamed {
            self.advance(system)?;
        }
        if making != NONE && self.is(b"<") {
            self.skip_angles(system)?;
        }
        if self.cpp_is(b"final") {
            let mut cl = self.cpp.class_at(c);
            cl.final_ = true;
            self.cpp.set_class(c, &cl);
            self.advance(system)?;
        }
        if self.is(b";") {
            self.out.truncate(entry);
            let k = self.cpp.class_at(c);
            if making == NONE
                && !k.complete
                && !k.forward
                && !self.cpp.generic
                && !self.cpp.dependent
            {
                self.cpp.set_class_forward(c, true);
                self.cpp.forwards += 1;
            }
            return self.advance(system);
        }
        if redefined {
            return Err(Error::at(
                b"X006",
                &token,
                &[b"redefinition of class `", &copied[..cn], b"`"],
            ));
        }
        if self.is(b":") {
            self.base_clause(system, c)?;
        }
        let outer = self.cpp.class;
        if c < super::state::HASH_CAP && outer != NONE && outer != c {
            self.cpp.class_enclosing[c] = super::state::idx_u16(outer);
        }
        self.cpp.class = c;
        let opened = self.expect(system, b"{");
        if opened.is_err() {
            self.cpp.class = outer;
            opened?;
        }
        while !self.is(b"}") && self.t.kind != Kind::End {
            let read = self.cpp_member_or_skip(system, c);
            if read.is_err() {
                self.cpp.class = outer;
            }
            read?;
        }
        self.cpp.class = outer;
        self.expect(system, b"}")?;
        if self.starts_attribute() || self.is_keyword(Keyword::Alignas) {
            let (tp, ta) = self.cpp_class_attributes_packed(system)?;
            if tp || ta > 0 {
                let mut cl = self.cpp.class_at(c);
                if tp {
                    cl.packed = true;
                }
                if ta > cl.align {
                    cl.align = ta;
                }
                self.cpp.set_class(c, &cl);
            }
        }
        if in_declaration {
            return self.complete_class(system, c);
        }
        if self.is_name() || self.is(b"*") || self.is(b"&") {
            self.complete_class(system, c)?;
            if self.scope.depth > 0 {
                if self.cpp.generic || self.cpp.dependent {
                    self.out.truncate(entry);
                } else {
                    self.hoist(system, entry)?;
                }
            }
            let mut base_ty = Line::new();
            base_ty.put(self.cpp.class_at(c).lisp());
            let mut first = true;
            loop {
                if !first {
                    self.expect(system, b",")?;
                }
                first = false;
                let dm = self.mark();
                self.write(system, base_ty.get())?;
                let dn = self.mark() - dm;
                let mut dname = Name::new();
                self.declarator(system, dm, dn, &mut dname)?;
                let mut ty = Line::new();
                self.cpp_copy(system, dm, self.mark(), &mut ty)?;
                self.out.truncate(dm);
                if self.cpp.class != NONE && dname.given {
                    let mut tl = Lisp::new();
                    let (vcls, vreach) = match tl.read(ty.get()) {
                        Some(n) => self.cpp_reach(&tl, n),
                        None => (c, Reach::Value),
                    };
                    let mut m = Member::new();
                    m.role = Role::Field;
                    m.field_class = vcls;
                    m.field_reach = vreach;
                    m.signature = self.cpp_put(system, ty.get())?;
                    if self.is(b"=") {
                        self.advance(system)?;
                        let first = self.cpp_record(system)?;
                        self.cpp_skip_until(system, b",", b";")?;
                        let r = self.cpp_range(first);
                        m.body = (r.start, r.end);
                    }
                    self.add_member(self.cpp.class, m, &dname)?;
                    if !self.is(b",") {
                        break;
                    }
                    continue;
                }
                if dname.given {
                    let vname = self.pp.intern(system, dname.spelling())?;
                    self.declare(system, dname.spelling(), vname, false)?;
                    let mut tl = Lisp::new();
                    let (vcls, vreach) = match tl.read(ty.get()) {
                        Some(n) => self.cpp_reach(&tl, n),
                        None => (c, Reach::Value),
                    };
                    let destroy = vreach == Reach::Value
                        && vcls != NONE
                        && self.cpp.class_at(vcls).destructor;
                    let ty_span = self.cpp_put(system, ty.get())?;
                    self.cpp_variable(
                        &dname.token,
                        vname,
                        vcls,
                        vreach,
                        destroy,
                        self.scope.depth,
                        ty_span,
                    )?;
                }
                let mut init = Line::new();
                if self.is(b"=") {
                    self.advance(system)?;
                    let im = self.mark();
                    self.initializer(system)?;
                    self.cpp_copy(system, im, self.mark(), &mut init)?;
                    self.out.truncate(im);
                } else if self.is(b"{") {
                    let im = self.mark();
                    self.initializer(system)?;
                    self.cpp_copy(system, im, self.mark(), &mut init)?;
                    self.out.truncate(im);
                }
                let mut def = Line::new();
                if self.scope.depth > 0 {
                    def.put(b"(local ");
                    def.put(dname.spelling());
                    def.put(b" ");
                    def.put(ty.get());
                    if init.length > 0 {
                        def.put(b" ");
                        def.put(init.get());
                    }
                    def.put(b")");
                } else {
                    def.put(b"(def ");
                    def.put(dname.spelling());
                    def.put(b" ");
                    def.put(ty.get());
                    if init.length > 0 {
                        def.put(b" ");
                        def.put(init.get());
                    }
                    def.put(b")\n");
                }
                self.cpp_write_line(system, &def)?;
                if dname.given && init.length == 0 {
                    self.cpp.initialized = false;
                    if self.scope.depth == 0 {
                        self.cpp_global_constructed(system, &dname)?;
                    } else {
                        self.cpp_constructed(system, &dname)?;
                    }
                }
                if self.scope.depth == 0 {
                    self.flush(system)?;
                }
                if !self.is(b",") {
                    break;
                }
            }
            return self.expect(system, b";");
        }
        self.expect(system, b";")?;
        self.complete_class(system, c)
    }

    pub fn constructor_declaration(
        &mut self,
        system: &mut System,
        c: usize,
        token: Token,
    ) -> Result<(), Error> {
        let is_constexpr = self.cpp.evaluation.specifier != 0;
        self.advance(system)?;
        let cm = self.mark();
        self.write(system, b"(fn [")?;
        if !self.is(b")") {
            self.parameter_type_list(system)?;
        }
        self.write(system, b"] void)")?;
        self.expect(system, b")")?;
        while self.cpp_noexcept(system)? {}
        if self.cpp_is(b"requires") {
            let _ = self.cpp_requires_clause(system)?;
        }
        let mut m = Member::new();
        m.role = Role::Constructor;
        m.constexpr_ = is_constexpr;
        m.signature = self.cpp_keep(system, cm)?;
        self.mangle_member(system, c, &mut m, b"C1", &token)?;
        let declared = self.is(b";");
        if declared {
            self.advance(system)?;
        } else {
            self.saved_body(system, &mut m, true)?;
        }
        let mut name = Name::new();
        name.token = token;
        let k = self.cpp.member_count;
        self.add_member(c, m, &name)?;
        let mut cl = self.cpp.class_at(c);
        if cl.constructor == NONE {
            cl.constructor = k;
            self.cpp.set_class(c, &cl);
        }
        Ok(())
    }

    pub fn constructor_initializers(
        &mut self,
        system: &mut System,
        c: usize,
        parse_list: bool,
    ) -> Result<(), Error> {
        let mut base_args: [(u64, u64); 8] = [(0, 0); 8];
        let mut base_ctors: [usize; 8] = [NONE; 8];
        let mut base_counts: [usize; 8] = [0; 8];
        let mut base_given = [false; 8];
        let mut vbase_cls: [usize; 8] = [NONE; 8];
        let mut vbase_args: [(u64, u64); 8] = [(0, 0); 8];
        let mut vbase_ctors: [usize; 8] = [NONE; 8];
        let mut vbase_counts: [usize; 8] = [0; 8];
        let mut vbase_paths: [[usize; 8]; 8] = [[0; 8]; 8];
        let mut vbase_path_lens: [usize; 8] = [0; 8];
        let mut vbase_count = 0usize;
        let mut fields: [(u64, u64); 64] = [(0, 0); 64];
        let mut field_ctors: [usize; 64] = [NONE; 64];
        let mut field_counts: [usize; 64] = [0; 64];
        let mut given = [false; 64];
        let cl_copy = self.cpp.class_at(c);
        let mut direct_bases: [usize; 8] = [NONE; 8];
        let mut direct_count = 0usize;
        if cl_copy.base_count > 0 {
            let mut bi = 0usize;
            while bi < cl_copy.base_count && bi < 8 {
                direct_bases[bi] = cl_copy.bases[bi];
                bi += 1;
            }
            direct_count = bi;
        } else if cl_copy.base != NONE {
            direct_bases[0] = cl_copy.base;
            direct_count = 1;
        }
        if parse_list && self.is(b":") {
            self.advance(system)?;
            loop {
                let (w, n) = self.cpp_word();
                let token = self.t;
                self.advance(system)?;
                if self.is(b"<") {
                    self.skip_angles(system)?;
                }
                let close: &[u8] = if self.is(b"(") { b")" } else { b"}" };
                if !self.is(b"(") && !self.is(b"{") {
                    return Err(self.expected(b"`(` or `{`"));
                }
                self.advance(system)?;
                let m = self.mark();
                self.cpp.argument_count = 0;
                self.cpp.argument_types.clear();
                if !self.is(close) {
                    self.scope.depth += 1;
                    let r = self.cpp_argument_list(system, close, false);
                    self.scope.depth -= 1;
                    r?;
                }
                self.expect(system, close)?;
                let args = self.cpp_keep(system, m)?;
                if &w[..n] == self.cpp.class_at(c).name() {
                    let mut line = Line::new();
                    line.put(b"\n(call ");
                    let ctor = self.cpp_constructor(c);
                    if ctor != NONE && self.cpp_overloads_differ(system, ctor)? {
                        let found = self.cpp.overloads(ctor);
                        let mut picked = ctor;
                        let mut oi = 0;
                        while oi < found.count {
                            let cand = found.found[oi];
                            if cand != self.cpp.method && !self.cpp_is_copy_constructor(cand) {
                                picked = cand;
                                break;
                            }
                            oi += 1;
                        }
                        self.cpp.mark_member_used(picked);
                        line.put(self.cpp.member_at(picked).mangled());
                    } else {
                        self.constructor_name(system, c, &mut line)?;
                    }
                    line.put(b" this");
                    if args.1 > args.0 {
                        line.put(b" ");
                        self.cpp_get(system, args, &mut line)?;
                    }
                    line.put(b")");
                    return self.write(system, line.get());
                }
                let mt = self.cpp.member_typedef_visible(c, &w[..n]);
                let mt_cls = if mt != NONE {
                    let mut tbuf = [0u8; super::state::TYPE];
                    let tn = self.cpp.typedef_type(mt, &mut tbuf);
                    self.cpp.class(&tbuf[..tn])
                } else {
                    NONE
                };
                let mut matched_bi = NONE;
                let mut bi = 0usize;
                while bi < direct_count {
                    let b = direct_bases[bi];
                    if &w[..n] == self.cpp.class_at(b).name() || (mt_cls != NONE && mt_cls == b) {
                        matched_bi = bi;
                        break;
                    }
                    bi += 1;
                }
                if matched_bi != NONE {
                    let b = direct_bases[matched_bi];
                    let mut final_args = args;
                    let mut picked_ctor = NONE;
                    let arg_n = self.cpp.argument_count;
                    if self.cpp.class_at(b).construct && args.1 > args.0 {
                        let bk = self.cpp_constructor(b);
                        if bk != NONE {
                            let ch = self.cpp_chosen_overload(system, bk)?;
                            if ch != NONE {
                                picked_ctor = ch;
                            }
                        }
                        if picked_ctor == NONE
                            && let Some(ch) =
                                self.cpp_instantiate_constructor(system, b, &token, false)?
                        {
                            picked_ctor = ch;
                        }
                        if picked_ctor != NONE {
                            let pm = self.cpp.member_at(picked_ctor);
                            if pm.references != 0 {
                                let mut raw_text = Line::new();
                                self.cpp_get(system, args, &mut raw_text)?;
                                let mut wrapped = Line::new();
                                super::choose::borrowed(
                                    raw_text.get(),
                                    &self.cpp.argument_bounds,
                                    arg_n,
                                    pm.references,
                                    pm.reads,
                                    &mut wrapped,
                                );
                                if !wrapped.overflow {
                                    final_args = self.cpp_put(system, wrapped.get())?;
                                }
                            }
                        }
                    }
                    base_args[matched_bi] = final_args;
                    base_ctors[matched_bi] = picked_ctor;
                    base_counts[matched_bi] = arg_n;
                    base_given[matched_bi] = true;
                } else {
                    let target_cls = if mt_cls != NONE {
                        mt_cls
                    } else {
                        self.cpp.class(&w[..n])
                    };
                    let mut path = [0usize; 8];
                    let mut plen = 0usize;
                    if target_cls != NONE
                        && self.find_base_path(c, target_cls, &mut path, &mut plen)
                    {
                        let mut final_args = args;
                        let mut picked_ctor = NONE;
                        let arg_n = self.cpp.argument_count;
                        if self.cpp.class_at(target_cls).construct && args.1 > args.0 {
                            let bk = self.cpp_constructor(target_cls);
                            if bk != NONE {
                                let ch = self.cpp_chosen_overload(system, bk)?;
                                if ch != NONE {
                                    picked_ctor = ch;
                                }
                            }
                            if picked_ctor == NONE
                                && let Some(ch) = self.cpp_instantiate_constructor(
                                    system, target_cls, &token, false,
                                )?
                            {
                                picked_ctor = ch;
                            }
                            if picked_ctor != NONE {
                                let pm = self.cpp.member_at(picked_ctor);
                                if pm.references != 0 {
                                    let mut raw_text = Line::new();
                                    self.cpp_get(system, args, &mut raw_text)?;
                                    let mut wrapped = Line::new();
                                    super::choose::borrowed(
                                        raw_text.get(),
                                        &self.cpp.argument_bounds,
                                        arg_n,
                                        pm.references,
                                        pm.reads,
                                        &mut wrapped,
                                    );
                                    if !wrapped.overflow {
                                        final_args = self.cpp_put(system, wrapped.get())?;
                                    }
                                }
                            }
                        }
                        if vbase_count < 8 {
                            vbase_cls[vbase_count] = target_cls;
                            vbase_args[vbase_count] = final_args;
                            vbase_ctors[vbase_count] = picked_ctor;
                            vbase_counts[vbase_count] = arg_n;
                            vbase_paths[vbase_count] = path;
                            vbase_path_lens[vbase_count] = plen;
                            vbase_count += 1;
                        }
                    } else {
                        let f = self.field_number(c, &w[..n]);
                        if f == NONE {
                            return Err(Error::at(
                                b"X006",
                                &token,
                                &[
                                    b"`",
                                    &w[..n],
                                    b"` is not a field or base of `",
                                    self.cpp.class_at(c).name(),
                                    b"`",
                                ],
                            ));
                        }
                        if f >= 64 {
                            return Err(Error::at(
                                b"R010",
                                &token,
                                &[b"too many fields to initialise"],
                            ));
                        }
                        let mut final_args = args;
                        let mut picked_ctor = NONE;
                        let arg_n = self.cpp.argument_count;
                        if args.1 > args.0 {
                            let mut fm_cls = NONE;
                            let mut fi_idx = 0usize;
                            let mut mi_scan = 0usize;
                            while mi_scan < self.cpp.member_count {
                                let ms = self.cpp.member_at(mi_scan);
                                if ms.class == c && ms.role == Role::Field {
                                    if fi_idx == f {
                                        if ms.field_reach == Reach::Value {
                                            fm_cls = ms.field_class;
                                        }
                                        break;
                                    }
                                    fi_idx += 1;
                                }
                                mi_scan += 1;
                            }
                            if fm_cls != NONE && self.cpp.class_at(fm_cls).construct {
                                let fk = self.cpp_constructor(fm_cls);
                                if fk != NONE {
                                    let mut raw_text = Line::new();
                                    self.cpp_get(system, args, &mut raw_text)?;
                                    if arg_n == 1 {
                                        let mut at_canon = Line::new();
                                        let mut at_raw = self.cpp.argument_types.get();
                                        loop {
                                            if at_raw.starts_with(b"(lease read ")
                                                && at_raw.ends_with(b")")
                                            {
                                                at_raw = &at_raw[12..at_raw.len() - 1];
                                            } else if at_raw.starts_with(b"(lease write ")
                                                && at_raw.ends_with(b")")
                                            {
                                                at_raw = &at_raw[13..at_raw.len() - 1];
                                            } else if at_raw.starts_with(b"(rref ")
                                                && at_raw.ends_with(b")")
                                            {
                                                at_raw = &at_raw[6..at_raw.len() - 1];
                                            } else if at_raw.starts_with(b"(const ")
                                                && at_raw.ends_with(b")")
                                            {
                                                at_raw = &at_raw[7..at_raw.len() - 1];
                                            } else {
                                                break;
                                            }
                                        }
                                        self.canonical_types(at_raw, &mut at_canon, 0);
                                        let same_cls = at_canon.get()
                                            == self.cpp.class_at(fm_cls).lisp()
                                            || at_raw == self.cpp.class_at(fm_cls).lisp()
                                            || self.cpp.class_unqualified(at_raw) == fm_cls;
                                        if same_cls {
                                            let is_rval = self
                                                .cpp
                                                .argument_types
                                                .get()
                                                .starts_with(b"(rref ")
                                                || raw_text.get().starts_with(b"(move ")
                                                || raw_text.get().starts_with(b"(deref (call ");
                                            let cands = self.cpp.overloads(fk);
                                            let mut move_k = NONE;
                                            let mut copy_k = NONE;
                                            let mut ci = 0usize;
                                            while ci < cands.count {
                                                let ck = cands.found[ci];
                                                if !self.cpp.member_at(ck).deleted {
                                                    if self.cpp_is_move_constructor(ck) {
                                                        move_k = ck;
                                                    } else if self.cpp_is_copy_constructor(ck) {
                                                        copy_k = ck;
                                                    }
                                                }
                                                ci += 1;
                                            }
                                            if is_rval && move_k != NONE {
                                                picked_ctor = move_k;
                                            } else if copy_k != NONE {
                                                picked_ctor = copy_k;
                                            } else if move_k != NONE {
                                                picked_ctor = move_k;
                                            }
                                        }
                                    }
                                    if picked_ctor == NONE {
                                        let ch = self.cpp_chosen_overload(system, fk)?;
                                        if ch != NONE {
                                            picked_ctor = ch;
                                        }
                                    }
                                    if picked_ctor == NONE
                                        && let Some(ch) = self.cpp_instantiate_constructor(
                                            system, fm_cls, &token, false,
                                        )?
                                    {
                                        picked_ctor = ch;
                                    }
                                    if picked_ctor != NONE {
                                        let pm = self.cpp.member_at(picked_ctor);
                                        if pm.references != 0 {
                                            let mut wrapped = Line::new();
                                            super::choose::borrowed(
                                                raw_text.get(),
                                                &self.cpp.argument_bounds,
                                                arg_n,
                                                pm.references,
                                                pm.reads,
                                                &mut wrapped,
                                            );
                                            if !wrapped.overflow {
                                                final_args = self.cpp_put(system, wrapped.get())?;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        fields[f] = final_args;
                        field_ctors[f] = picked_ctor;
                        field_counts[f] = arg_n;
                        given[f] = true;
                    }
                }
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
        }
        let mut line = Line::new();
        let mut vi = 0usize;
        while vi < vbase_count {
            self.emit_base_ctor_call(
                system,
                c,
                vbase_cls[vi],
                &vbase_paths[vi],
                vbase_path_lens[vi],
                true,
                vbase_args[vi],
                vbase_ctors[vi],
                vbase_counts[vi],
                &mut line,
            )?;
            vi += 1;
        }
        let mut bi = 0usize;
        while bi < direct_count {
            let base = direct_bases[bi];
            if base_given[bi] || self.cpp.class_at(base).construct {
                let dpath = [bi, 0, 0, 0, 0, 0, 0, 0];
                self.emit_base_ctor_call(
                    system,
                    c,
                    base,
                    &dpath,
                    1,
                    base_given[bi],
                    base_args[bi],
                    base_ctors[bi],
                    base_counts[bi],
                    &mut line,
                )?;
            }
            bi += 1;
        }
        if self.cpp.class_at(c).polymorphic {
            self.set_vptr(c, &mut line);
        }
        let c16 = super::state::idx_u16(c);
        let mut i = 0;
        let mut f = 0;
        while i < self.cpp.member_count {
            if i < super::state::HASH_CAP && self.cpp.member_class[i] != c16 {
                i += 1;
                continue;
            }
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field {
                let class_value = m.field_reach == Reach::Value && m.field_class != NONE;
                if class_value && self.cpp.class_at(m.field_class).construct {
                    let field_has_args = f < 64 && given[f] && fields[f].1 > fields[f].0;
                    let mut emitted_field = false;
                    let mut default_sig = (0u64, 0u64);
                    let fk = self.cpp_constructor(m.field_class);
                    let mut has_concrete_ctor = fk == NONE;
                    let mut single_default = None;
                    if fk != NONE {
                        let cands = self.cpp.overloads(fk);
                        let mut ci = 0usize;
                        while ci < cands.count {
                            let cm = self.cpp.member_at(cands.found[ci]);
                            if !cm.deleted && cm.template == NONE {
                                has_concrete_ctor = true;
                                break;
                            }
                            ci += 1;
                        }
                        if !field_has_args && cands.count == 1 {
                            let cm = self.cpp.member_at(fk);
                            if !cm.deleted
                                && cm.template == NONE
                                && !self.cpp_is_copy_constructor(fk)
                            {
                                let mut accepts_zero = true;
                                let mut csig = Line::new();
                                if cm.signature.1 > cm.signature.0
                                    && self.cpp_get(system, cm.signature, &mut csig).is_ok()
                                {
                                    let mut cl = super::lisp::Lisp::new();
                                    if let Some(cf) = cl.read(csig.get()) {
                                        let cp = fn_parameters(&cl, cf);
                                        if cp != super::lisp::NIL {
                                            let mut pp = cl.first(cp);
                                            if pp != super::lisp::NIL && cl.bytes(pp) == b"this" {
                                                pp = super::lisp::parameter(&cl, pp).1;
                                            }
                                            if pp != super::lisp::NIL {
                                                accepts_zero = false;
                                                let (pty, _) = super::lisp::parameter(&cl, pp);
                                                let pmap = if pty != super::lisp::NIL {
                                                    cl.next(pty)
                                                } else {
                                                    super::lisp::NIL
                                                };
                                                if pmap != super::lisp::NIL
                                                    && cl.shape(pmap) == super::lisp::Shape::Map
                                                {
                                                    let mut mk = cl.first(pmap);
                                                    while mk != super::lisp::NIL {
                                                        if cl.bytes(mk) == b":cpp/default" {
                                                            accepts_zero = true;
                                                            break;
                                                        }
                                                        let mv = cl.next(mk);
                                                        mk = if mv != super::lisp::NIL {
                                                            cl.next(mv)
                                                        } else {
                                                            super::lisp::NIL
                                                        };
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                                if accepts_zero {
                                    single_default = Some(fk);
                                }
                            }
                        }
                    }
                    let chosen_default = if !field_has_args && has_concrete_ctor && fk != NONE {
                        if single_default.is_some() {
                            single_default
                        } else {
                            self.cpp_chosen_constructor(system, fk, false)?
                        }
                    } else {
                        None
                    };
                    let has_picked = field_has_args && f < 64 && field_ctors[f] != NONE;
                    if (!has_concrete_ctor && !has_picked)
                        || (!field_has_args && fk != NONE && chosen_default.is_none())
                    {
                        line.put(b"\n(set! (field (deref this) ");
                        line.put(m.name());
                        line.put(b") (zero-init ");
                        line.put(self.cpp.class_at(m.field_class).lisp());
                        line.put(b"))");
                    } else {
                        line.put(b"\n(call ");
                        if field_has_args && f < 64 && field_ctors[f] != NONE {
                            let ch = field_ctors[f];
                            self.cpp.mark_member_used(ch);
                            let cm = self.cpp.member_at(ch);
                            line.put(cm.mangled());
                            default_sig = cm.signature;
                            emitted_field = true;
                        } else if let Some(ch) = chosen_default {
                            self.cpp.mark_member_used(ch);
                            let cm = self.cpp.member_at(ch);
                            line.put(cm.mangled());
                            default_sig = cm.signature;
                            emitted_field = true;
                        }
                        if !emitted_field {
                            self.constructor_name(system, m.field_class, &mut line)?;
                        }
                        line.put(b" (addr-of (field (deref this) ");
                        line.put(m.name());
                        line.put(b"))");
                        if field_has_args {
                            line.put(b" ");
                            self.cpp_get(system, fields[f], &mut line)?;
                            if default_sig.1 > default_sig.0 && f < 64 {
                                let _ = self.cpp_defaults_into(
                                    system,
                                    default_sig,
                                    field_counts[f],
                                    &mut line,
                                )?;
                            }
                        } else if default_sig.1 > default_sig.0 {
                            let _ = self.cpp_defaults_into(system, default_sig, 0, &mut line)?;
                        }
                        line.put(b")");
                    }
                } else if f < 64 && given[f] {
                    line.put(b"\n(set! (field (deref this) ");
                    line.put(m.name());
                    line.put(b") ");
                    if fields[f].1 > fields[f].0 {
                        if m.field_reach == Reach::Reference {
                            line.put(b"(addr-of ");
                            self.cpp_get(system, fields[f], &mut line)?;
                            line.put(b")");
                        } else {
                            self.cpp_get(system, fields[f], &mut line)?;
                        }
                    } else if class_value {
                        line.put(b"(zero-init ");
                        line.put(self.cpp.class_at(m.field_class).lisp());
                        line.put(b")");
                    } else {
                        line.put(b"0");
                    }
                    line.put(b")");
                } else if m.body.1 > m.body.0 {
                    let outer_cls = self.cpp.class;
                    let outer_inst = self.cpp.instance;
                    let cls_inst = m.instance;
                    let kept_rec = if self.cpp.recording {
                        Some(self.cpp_suspend())
                    } else {
                        None
                    };
                    self.cpp.class = c;
                    self.cpp.instance = cls_inst;
                    let dmi_range = super::state::Range {
                        start: m.body.0,
                        end: m.body.1,
                    };
                    let was_end = self.t.kind == Kind::End;
                    let saved_end_tok = self.t;
                    let floor = self.cpp_bounded(system, dmi_range, cls_inst)?;
                    let mine = self.cpp.floor;
                    let m0 = self.mark();
                    let mut expr_line = Line::new();
                    let mut fsig = Line::new();
                    let is_array_dmi = m.signature.1 > m.signature.0
                        && self.cpp_get(system, m.signature, &mut fsig).is_ok()
                        && fsig.get().starts_with(b"(array ");
                    let parsed = if is_array_dmi {
                        let mut ok = true;
                        let mut elems = 0usize;
                        while self.t.kind != Kind::End {
                            let em0 = self.mark();
                            if self.assignment_expression(system).is_err() {
                                ok = false;
                                break;
                            }
                            let em1 = self.mark();
                            expr_line.put(b"\n(set! (index (field (deref this) ");
                            expr_line.put(m.name());
                            expr_line.put(b") ");
                            expr_line.number(elems as u64);
                            expr_line.put(b") ");
                            self.cpp_copy(system, em0, em1, &mut expr_line)?;
                            expr_line.put(b")");
                            elems += 1;
                            if self.is(b",") {
                                self.advance(system)?;
                            } else {
                                break;
                            }
                        }
                        ok && elems > 0 && self.t.kind == Kind::End && self.cpp.frame_count == mine
                    } else {
                        let ok = self.assignment_expression(system).is_ok()
                            && self.t.kind == Kind::End
                            && self.cpp.frame_count == mine;
                        if ok {
                            let m1 = self.mark();
                            self.cpp_copy(system, m0, m1, &mut expr_line)?;
                        }
                        ok
                    };
                    self.out.truncate(m0);
                    self.cpp.floor = floor;
                    if was_end {
                        if self.cpp.frame_count > mine - 2 {
                            self.cpp.frame_count = mine - 2;
                        }
                        self.t = saved_end_tok;
                    } else {
                        self.cpp_abandon(system, mine - 1)?;
                    }
                    if let Some(k) = kept_rec {
                        self.cpp_resume(k);
                    }
                    self.cpp.class = outer_cls;
                    self.cpp.instance = outer_inst;
                    if parsed && expr_line.length > 0 && !expr_line.overflow {
                        if is_array_dmi {
                            line.put(expr_line.get());
                        } else {
                            line.put(b"\n(set! (field (deref this) ");
                            line.put(m.name());
                            line.put(b") ");
                            if m.field_reach == Reach::Reference {
                                line.put(b"(addr-of ");
                                line.put(expr_line.get());
                                line.put(b")");
                            } else {
                                line.put(expr_line.get());
                            }
                            line.put(b")");
                        }
                    }
                } else if m.body.0 == 1 && m.body.1 == 0 {
                    line.put(b"\n(set! (field (deref this) ");
                    line.put(m.name());
                    line.put(b") ");
                    if class_value {
                        line.put(b"(zero-init ");
                        line.put(self.cpp.class_at(m.field_class).lisp());
                        line.put(b")");
                    } else {
                        let mut sig = Line::new();
                        let is_array = m.signature.1 > m.signature.0
                            && self.cpp_get(system, m.signature, &mut sig).is_ok()
                            && sig.get().starts_with(b"(array ");
                        if is_array {
                            line.put(b"(zero-init ");
                            line.put(sig.get());
                            line.put(b")");
                        } else {
                            line.put(b"0");
                        }
                    }
                    line.put(b")");
                }
                f += 1;
            }
            i += 1;
        }
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())
    }

    pub fn conversion_declaration(
        &mut self,
        system: &mut System,
        c: usize,
        virtual_: bool,
    ) -> Result<(), Error> {
        let start = self.cpp_record(system)?;
        self.advance(system)?;
        let range = self.cpp_range(start);
        let mut name = Line::new();
        self.operator_name(system, &mut name)?;
        let word: &[u8] = b"operator ";
        if name.overflow || name.length <= word.len() || &name.get()[..word.len()] != word {
            return Err(self.expected(b"a result type before `operator`"));
        }
        self.cpp.conversion.length = 0;
        self.cpp.conversion.put(name.get());
        self.cpp_replay(system, range.start, range.end, NONE)?;
        let mut s = Specifiers::new(self.mark());
        self.write(system, &name.get()[word.len()..])?;
        s.type_start = s.start;
        s.end = self.mark();
        s.written = true;
        s.any = true;
        self.member_rest(system, c, &s, virtual_)
    }

    pub fn destructor_declaration(
        &mut self,
        system: &mut System,
        c: usize,
        virtual_: bool,
    ) -> Result<(), Error> {
        self.advance(system)?;
        let token = self.t;
        if self.text() != self.cpp.class_at(c).name() {
            return Err(self.expected(b"the class's name after `~`"));
        }
        self.advance(system)?;
        self.expect(system, b"(")?;
        self.expect(system, b")")?;
        let mut m = Member::new();
        m.role = Role::Destructor;
        m.virtual_ = virtual_;
        self.function_tail(system, &mut m)?;
        m.signature = self.cpp_put(system, b"(fn [] void)")?;
        self.mangle_member(system, c, &mut m, b"D1", &token)?;
        if self.is(b";") {
            self.advance(system)?;
        } else {
            self.function_body(system, &mut m)?;
        }
        let mut name = Name::new();
        name.token = token;
        let mut cl = self.cpp.class_at(c);
        cl.user_destructor = true;
        self.cpp.set_class(c, &cl);
        self.add_member(c, m, &name)
    }

    pub fn function_body(&mut self, system: &mut System, m: &mut Member) -> Result<(), Error> {
        self.saved_body(system, m, false)
    }

    pub fn function_tail(&mut self, system: &mut System, m: &mut Member) -> Result<(), Error> {
        if !self.cpp.generic
            && !self.cpp.dependent
            && !self.cpp.trailing.is_empty()
            && self.cpp.class != NONE
        {
            let tr = self.cpp.trailing;
            self.cpp.trailing = Range::new();
            let inst = self.cpp.instance_of(self.cpp.class);
            let saved_method = self.cpp.method;
            if saved_method == NONE && self.cpp.member_count > 0 {
                self.cpp.method = 0;
            }
            let eval_res = self.cpp_evaluate_in(system, tr, inst);
            self.cpp.method = saved_method;
            if let Ok(Some(v)) = eval_res
                && !v.truth()
            {
                m.deleted = true;
            }
        }
        loop {
            if self.is_keyword(Keyword::Const) {
                m.constant = true;
            } else if self.is_keyword(Keyword::Volatile) {
                m.volatile_ = true;
            } else if self.cpp_is(b"final") {
                m.final_ = true;
            } else if self.cpp_is(b"override") {
                m.override_ = true;
            } else if self.cpp_noexcept(system)? {
                m.noexcept_ = true;
                continue;
            } else if self.is(b"&") {
                m.ref_qual = 1;
            } else if self.is(b"&&") {
                m.ref_qual = 2;
            } else if self.cpp_is(b"requires") {
                let r = self.cpp_requires_clause(system)?;
                if self.cpp.generic {
                    self.cpp.trailing = r;
                } else if !self.cpp.dependent && !r.is_empty() && self.cpp.class != NONE {
                    let inst = self.cpp.instance_of(self.cpp.class);
                    let saved_method = self.cpp.method;
                    if saved_method == NONE && self.cpp.member_count > 0 {
                        self.cpp.method = 0;
                    }
                    let eval_res = self.cpp_evaluate_in(system, r, inst);
                    self.cpp.method = saved_method;
                    if let Ok(Some(v)) = eval_res
                        && !v.truth()
                    {
                        m.deleted = true;
                    }
                }
                continue;
            } else if self.starts_attribute() {
                self.cpp_class_attributes(system)?;
                continue;
            } else {
                return Ok(());
            }
            self.advance(system)?;
        }
    }

    pub fn member_declaration(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let saved_eval = self.cpp.evaluation.specifier;
        self.cpp.evaluation.specifier = 0;
        let r = self.member_declaration_inner(system, c);
        self.cpp.evaluation.specifier = saved_eval;
        r
    }

    pub fn member_declarator(
        &mut self,
        system: &mut System,
        c: usize,
        s: &Specifiers,
        virtual_: bool,
    ) -> Result<bool, Error> {
        self.member_declarator_flags(system, c, s, virtual_, false, false, false)
    }

    pub fn member_template(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let token = self.t;
        self.advance(system)?;
        self.expect(system, b"<")?;
        if self.cpp.template_count == super::state::TEMPLATES {
            return Err(Error::at(
                b"R010",
                &token,
                &[b"too many templates (TEMPLATES)"],
            ));
        }
        if self.is(b">") {
            self.advance(system)?;
            let m = self.mark();
            let mut s = crate::parse::specifiers::Specifiers::new(m);
            let prev_ce = self.cpp.evaluation.specifier;
            self.declaration_specifiers(system, &mut s)?;
            self.cpp.evaluation.specifier = prev_ce;
            let mut ty_line = Line::new();
            self.cpp_copy(system, s.type_start, s.end, &mut ty_line)?;
            self.out.truncate(m);
            if !self.is_name() {
                return Err(self.cpp_not_covered(b"explicit specialisations inside a class"));
            }
            let (w, n) = self.cpp_word();
            let primary = self.cpp.class_variable_template(c, &w[..n]);
            if primary == NONE {
                let smt = self.cpp.static_member_template(c, &w[..n]);
                if smt == NONE {
                    return Err(self.cpp_not_covered(b"explicit specialisations inside a class"));
                }
                let decl_start = self.cpp_record(system)?;
                self.advance(system)?;
                if !self.is(b"<") {
                    self.cpp_stop();
                    return Err(self.expected(b"`<`"));
                }
                let mut pat = Line::new();
                self.cpp.arguments_of = smt;
                let pat_start = self.cpp.last;
                let pat_res = self.template_arguments(system, super::state::PARAMETERS, &mut pat);
                let pat_tokens = Range {
                    start: pat_start,
                    end: self.cpp.last,
                };
                if let Err(e) = pat_res {
                    self.cpp_stop();
                    return Err(e);
                }
                if !self.is(b"(") {
                    self.cpp_stop();
                    return Err(self.expected(b"`(`"));
                }
                self.skip_balanced(system)?;
                while !self.is(b"{") && !self.is(b";") && self.t.kind != Kind::End {
                    if self.is(b"(") {
                        self.skip_balanced(system)?;
                    } else {
                        self.advance(system)?;
                    }
                }
                if self.is(b"{") {
                    self.skip_balanced(system)?;
                } else {
                    self.expect(system, b";")?;
                }
                let tokens = self.cpp_range(decl_start);
                let mut stp = super::state::Template::new(token, self.cpp.class_at(c).namespace);
                keep(&mut stp.name, &mut stp.length, &w[..n]);
                stp.owner = c;
                stp.member = NONE;
                stp.specialises = smt;
                stp.pattern_tokens = pat_tokens;
                if !keep(&mut stp.pattern, &mut stp.pattern_length, pat.get()) {
                    return Err(self.cpp_long());
                }
                stp.signature = self.cpp_put(system, ty_line.get())?;
                stp.tokens = tokens;
                if self.cpp.push_template(&stp).is_none() {
                    return Err(Error::at(
                        b"R010",
                        &token,
                        &[b"too many templates (TEMPLATES)"],
                    ));
                }
                return Ok(());
            }
            self.advance(system)?;
            if !self.is(b"<") {
                return Err(self.expected(b"`<`"));
            }
            let mut pat = Line::new();
            self.cpp.arguments_of = primary;
            self.template_arguments(system, super::state::PARAMETERS, &mut pat)?;
            self.expect(system, b"=")?;
            let first = self.cpp_record(system)?;
            self.cpp_skip_until(system, b";", b";")?;
            let init = self.cpp_range(first);
            self.expect(system, b";")?;
            let mut stp = super::state::Template::new(token, self.cpp.class_at(c).namespace);
            keep(&mut stp.name, &mut stp.length, &w[..n]);
            stp.owner = c;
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
                    &token,
                    &[b"too many templates (TEMPLATES)"],
                ));
            }
            return Ok(());
        }
        let mut tp = super::state::Template::new(token, self.cpp.class_at(c).namespace);
        loop {
            self.template_parameter(system, &mut tp)?;
            if !self.is(b",") {
                break;
            }
            self.advance(system)?;
        }
        self.scope.enter(&self.t)?;
        let mut i = 0;
        while i < tp.count {
            self.scope.bind(system, tp.parameters[i], true)?;
            i += 1;
        }
        let closed = self.close_angle(system);
        if closed.is_err() || self.cpp_is(b"template") {
            self.scope.leave(system)?;
            closed?;
            return Err(self.cpp_not_covered(b"member class templates and nested templates"));
        }
        if self.cpp_is(b"requires") {
            match self.cpp_requires_clause(system) {
                Ok(r) => tp.requires = r,
                Err(e) => {
                    self.scope.leave(system)?;
                    return Err(e);
                }
            }
        }
        if self.cpp_is(b"class")
            || self.is_keyword(Keyword::Struct)
            || self.is_keyword(Keyword::Union)
        {
            self.scope.leave(system)?;
            tp.owner = c;
            return self.class_template(system, tp);
        }
        if self.cpp_is(b"using") {
            self.scope.leave(system)?;
            tp.owner = c;
            return self.alias_template(system, tp);
        }
        if self.cpp_deduction_guide(system, &tp)? {
            self.scope.leave(system)?;
            return Ok(());
        }
        if self.is_static_member_template_ahead(system)? {
            self.scope.leave(system)?;
            tp.owner = c;
            tp.member = NONE;
            let _ = self.function_template(system, &mut tp)?;
            if self.cpp.push_template(&tp).is_none() {
                return Err(Error::at(b"R010", &tp.token, &[b"too many templates"]));
            }
            return Ok(());
        }
        if tp.pack != NONE {
            let start = self.cpp_record(system)?;
            let mut mname = Line::new();
            let mut depth = 0u32;
            let mut prev_name = Line::new();
            let mut seen_paren = false;
            let mut in_body = false;
            while self.t.kind != Kind::End {
                if !seen_paren && depth == 0 && self.is(b"(") {
                    let pn = prev_name.get();
                    if pn.is_empty()
                        || pn == b"__attribute__"
                        || pn == b"__declspec"
                        || pn == b"alignas"
                        || pn == b"decltype"
                        || pn == b"noexcept"
                    {
                        prev_name.clear();
                    } else {
                        if mname.length == 0 {
                            mname.put(pn);
                        }
                        seen_paren = true;
                    }
                }
                if self.is(b"(") || self.is(b"[") {
                    depth += 1;
                } else if self.is(b")") || self.is(b"]") {
                    depth = depth.saturating_sub(1);
                } else if self.is(b"{") {
                    if depth == 0 && seen_paren {
                        in_body = true;
                    }
                    depth += 1;
                } else if self.is(b"}") {
                    depth = depth.saturating_sub(1);
                    if depth == 0 && in_body {
                        self.advance(system)?;
                        break;
                    }
                } else if depth == 0 && self.is(b";") {
                    self.advance(system)?;
                    break;
                } else if depth == 0
                    && !seen_paren
                    && (self.t.kind == Kind::Identifier || self.t.kind == Kind::TypedefName)
                {
                    prev_name.clear();
                    prev_name.put(self.text());
                }
                self.advance(system)?;
            }
            tp.tokens = self.cpp_range(start);
            self.scope.leave(system)?;
            if mname.length == 0 {
                return Err(self.cpp_not_covered(b"a member template with a parameter pack"));
            }
            keep(&mut tp.name, &mut tp.length, mname.get());
            tp.owner = c;
            let mut m = Member::new();
            m.role = Role::Method;
            m.signature = self.cpp_put(system, b"(fn [] void)")?;
            let mut name_obj = Name::new();
            name_obj.token = token;
            name_obj.given = true;
            let nlen = mname.length.min(name_obj.text.len());
            name_obj.text[..nlen].copy_from_slice(&mname.get()[..nlen]);
            name_obj.length = nlen;
            self.add_member(c, m, &name_obj)?;
            let mk = self.cpp.member_count - 1;
            tp.member = mk;
            let t = match self.cpp.push_template(&tp) {
                Some(i) => i,
                None => return Err(Error::at(b"R010", &tp.token, &[b"too many templates"])),
            };
            let mut bm = self.cpp.member_at(mk);
            bm.template = t;
            self.cpp.set_member(mk, &bm);
            return Ok(());
        }
        let generic = self.cpp.generic;
        let prev_declaring = self.cpp.declaring;
        let prev_declaring_count = self.cpp.declaring_count;
        self.cpp.generic = true;
        self.cpp.declaring = tp.parameters;
        self.cpp.declaring_count = tp.count;
        let before = self.cpp.member_count;
        let start = self.cpp_record(system)?;
        self.cpp.trailing = Range::new();
        let mut read = Ok(());
        if self.cpp_is(b"requires") {
            match self.cpp_requires_clause(system) {
                Ok(r) => tp.requires = r,
                Err(e) => read = Err(e),
            }
        }
        if read.is_ok() {
            read = self.member_declaration(system, c);
        }
        tp.trailing = self.cpp.trailing;
        self.cpp.trailing = Range::new();
        tp.tokens = self.cpp_range(start);
        self.cpp.generic = generic;
        self.cpp.declaring = prev_declaring;
        self.cpp.declaring_count = prev_declaring_count;
        self.scope.leave(system)?;
        read?;
        let before_autos = tp.count;
        self.cpp_note_autos(system, &mut tp)?;
        if tp.count > before_autos {
            self.cpp.member_count = before;
            let generic2 = self.cpp.generic;
            let prev_declaring2 = self.cpp.declaring;
            let prev_declaring_count2 = self.cpp.declaring_count;
            self.cpp.generic = true;
            self.cpp.declaring = tp.parameters;
            self.cpp.declaring_count = tp.count;
            self.scope.enter(&token)?;
            let mut ai = 0;
            while ai < tp.count {
                self.scope
                    .bind(system, tp.parameters[ai], tp.values & (1 << ai) == 0)?;
                ai += 1;
            }
            let kept_state = self.cpp_suspend();
            let floor = self.cpp_bounded(system, tp.tokens, NONE)?;
            self.cpp.trailing = Range::new();
            let mut read2 = Ok(());
            if self.cpp_is(b"requires") {
                match self.cpp_requires_clause(system) {
                    Ok(r) => tp.requires = r,
                    Err(e) => read2 = Err(e),
                }
            }
            if read2.is_ok() {
                read2 = self.member_declaration(system, c);
            }
            let end2 = self.cpp_bounded_end(
                system,
                floor,
                read2.is_ok(),
                b"a member function template with `auto` parameters",
            );
            self.cpp_resume(kept_state);
            tp.trailing = self.cpp.trailing;
            self.cpp.trailing = Range::new();
            self.cpp.generic = generic2;
            self.cpp.declaring = prev_declaring2;
            self.cpp.declaring_count = prev_declaring_count2;
            self.scope.leave(system)?;
            read2?;
            end2?;
        }
        let role = if self.cpp.member_count == before + 1 {
            self.cpp.member_at(before).role
        } else {
            Role::Field
        };
        if self.cpp.member_count != before + 1
            || (role != Role::Method && role != Role::Constructor)
        {
            return Err(self.cpp_not_covered(
                b"member templates other than member functions (constructors, fields)",
            ));
        }
        if self.cpp.member_at(before).virtual_ {
            return Err(Error::at(
                b"X006",
                &token,
                &[b"a member function template cannot be virtual"],
            ));
        }
        let name = self.cpp.member_at(before);
        let is_ctor = name.role == Role::Constructor;
        keep(&mut tp.name, &mut tp.length, name.name());
        tp.owner = c;
        tp.member = before;
        let mut o = 0;
        while o < self.cpp.template_count {
            let other = self.cpp.template_at(o);
            if other.owner == c
                && other.name() == tp.name()
                && other.count == tp.count
                && !is_ctor
                && !(super::concepts::constrained(&tp) && super::concepts::constrained(&other))
            {
                return Err(Error::at(
                    b"X005",
                    &token,
                    &[
                        b"overloaded member templates (`",
                        tp.name(),
                        b"`) other than by their constraints are not in the covered C++ subset",
                    ],
                ));
            }
            o += 1;
        }
        let t = match self.cpp.push_template(&tp) {
            Some(i) => i,
            None => return Err(Error::at(b"R010", &tp.token, &[b"too many templates"])),
        };
        let mut bm = self.cpp.member_at(before);
        bm.template = t;
        self.cpp.set_member(before, &bm);
        Ok(())
    }

    fn abbreviated_member_template(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let token = self.t;
        if self.cpp.template_count == super::state::TEMPLATES {
            return Err(Error::at(
                b"R010",
                &token,
                &[b"too many templates (TEMPLATES)"],
            ));
        }
        let mut tp = super::state::Template::new(token, self.cpp.class_at(c).namespace);
        let start = self.cpp_record(system)?;
        let mut depth = 0u32;
        loop {
            if self.t.kind == Kind::End {
                self.cpp_stop();
                return Err(self.expected(b"the end of an abbreviated member template"));
            }
            if self.is(b"{") {
                depth += 1;
                self.advance(system)?;
            } else if self.is(b"}") {
                depth = depth.saturating_sub(1);
                self.advance(system)?;
                if depth == 0 && !self.is(b"{") && !self.is(b"&&") && !self.is(b"||") {
                    if self.is(b";") {
                        self.advance(system)?;
                    }
                    break;
                }
            } else if self.is(b";") && depth == 0 {
                self.advance(system)?;
                break;
            } else {
                self.advance(system)?;
            }
        }
        tp.tokens = self.cpp_range(start);
        self.cpp_note_autos(system, &mut tp)?;
        if tp.count == 0 {
            return Err(self.expected(b"an `auto` parameter"));
        }
        let kept = self.cpp_keep_spelling();
        let mut is_static = false;
        let mut scan = tp.tokens.start;
        while scan < tp.tokens.end {
            let (st, sn) = self.cpp_load(system, scan)?;
            let s = &self.pp.text[..st.length];
            if st.kind == Kind::Keyword && s == b"static" {
                is_static = true;
                break;
            }
            if st.kind == Kind::Punctuator && (s == b"(" || s == b"{" || s == b";") {
                break;
            }
            scan = sn;
        }
        self.cpp_restore_spelling(&kept);
        if is_static {
            tp.owner = c;
            tp.member = NONE;
            let kept_state = self.cpp_suspend();
            let read = self.cpp_read_signature(system, &mut tp);
            self.cpp_resume(kept_state);
            let _ = read?;
            if self.cpp.push_template(&tp).is_none() {
                return Err(Error::at(b"R010", &tp.token, &[b"too many templates"]));
            }
            return Ok(());
        }
        let before = self.cpp.member_count;
        let generic = self.cpp.generic;
        self.cpp.generic = true;
        self.scope.enter(&token)?;
        let mut i = 0;
        while i < tp.count {
            self.scope.bind(system, tp.parameters[i], true)?;
            i += 1;
        }
        let kept_state = self.cpp_suspend();
        let floor = self.cpp_bounded(system, tp.tokens, NONE)?;
        self.cpp.trailing = Range::new();
        let read = self.member_declaration(system, c);
        let end = self.cpp_bounded_end(
            system,
            floor,
            read.is_ok(),
            b"an abbreviated member template",
        );
        self.cpp_resume(kept_state);
        tp.trailing = self.cpp.trailing;
        self.cpp.trailing = Range::new();
        self.cpp.generic = generic;
        self.scope.leave(system)?;
        read?;
        end?;
        if self.cpp.member_count != before + 1 {
            return Err(
                self.cpp_not_covered(b"abbreviated member templates other than member functions")
            );
        }
        let name = self.cpp.member_at(before);
        keep(&mut tp.name, &mut tp.length, name.name());
        tp.owner = c;
        tp.member = before;
        let t = match self.cpp.push_template(&tp) {
            Some(i) => i,
            None => return Err(Error::at(b"R010", &tp.token, &[b"too many templates"])),
        };
        let mut bm = self.cpp.member_at(before);
        bm.template = t;
        self.cpp.set_member(before, &bm);
        Ok(())
    }

    pub(crate) fn add_member(&mut self, c: usize, mut m: Member, name: &Name) -> Result<(), Error> {
        if self.cpp.member_count == MEMBERS || name.length > NAME {
            return Err(Error::at(
                b"R010",
                &name.token,
                &[b"too many class members"],
            ));
        }
        if m.role == Role::Field || m.role == Role::Method {
            let (old, steps) = self.cpp.member(c, name.spelling());
            let rival = old != NONE && self.cpp.generic && self.cpp.member_at(old).template != NONE;
            let o = if old == NONE {
                Member::new()
            } else {
                self.cpp.member_at(old)
            };
            let overload = old != NONE && m.role == Role::Method && o.role == Role::Method;
            if old != NONE && steps == 0 && !rival && !overload {
                return Err(Error::at(
                    b"X005",
                    &name.token,
                    &[
                        b"overloaded member functions (`",
                        name.spelling(),
                        b"`) are not in the covered C++ subset (specification section 11.4)",
                    ],
                ));
            }
        }
        m.class = c;
        if name.given {
            keep(&mut m.name, &mut m.length, name.spelling());
        }
        m.token = name.token;
        if self.cpp.push_member(&m).is_none() {
            return Err(Error::at(
                b"R010",
                &name.token,
                &[b"too many class members"],
            ));
        }
        Ok(())
    }

    pub(crate) fn complete_class(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let mut slots = Slots {
            declared: [NONE; SLOTS],
            final_: [NONE; SLOTS],
            owner: [NONE; SLOTS],
            count: 0,
        };
        self.slots(system, c, &mut slots);
        let base = self.cpp.class_at(c).base;
        let mut k = self.cpp.class_at(c);
        k.polymorphic = slots.count > 0;
        k.rtti = k.polymorphic && !self.no_rtti;
        k.slots = slots.count as u32;
        k.vptr = k.polymorphic && (base == NONE || !self.cpp.class_at(base).polymorphic);
        k.destructor = k.user_destructor || (base != NONE && self.cpp.class_at(base).destructor);
        k.construct = k.constructor != NONE
            || k.polymorphic
            || (base != NONE && self.cpp.class_at(base).construct);
        k.copyable = base == NONE || self.cpp.class_at(base).copyable;
        let mut bi = 1usize;
        while bi < k.base_count {
            let sb = k.bases[bi];
            if sb != NONE {
                let sbc = self.cpp.class_at(sb);
                k.destructor = k.destructor || sbc.destructor;
                k.construct = k.construct || sbc.construct;
                k.copyable = k.copyable && sbc.copyable;
            }
            bi += 1;
        }
        let c16 = super::state::idx_u16(c);
        let mut i = 0;
        while i < self.cpp.member_count {
            if i < super::state::HASH_CAP && self.cpp.member_class[i] != c16 {
                i += 1;
                continue;
            }
            let m = self.cpp.member_at(i);
            if m.class == c
                && m.role == Role::Field
                && m.field_reach == Reach::Value
                && m.field_class != NONE
            {
                let f = self.cpp.class_at(m.field_class);
                k.destructor = k.destructor || f.destructor;
                k.construct = k.construct || f.construct;
                k.copyable = k.copyable && f.copyable;
            }
            if m.class == c && m.role == Role::Field && m.body.1 > m.body.0 {
                k.construct = true;
            }
            if m.class == c && m.role == Role::Field && m.field_reach == Reach::Own {
                k.copyable = false;
            }
            i += 1;
        }
        if self.cpp.completed_count < self.cpp.completed_classes.len() {
            let idx = self.cpp.completed_count;
            self.cpp.completed_classes[idx] = super::state::idx_u16(c);
            self.cpp.completed_forward[idx] = k.forward;
            self.cpp.completed_count += 1;
        }
        k.complete = true;
        if k.forward {
            k.forward = false;
            self.cpp.forwards -= 1;
        }
        self.cpp.set_class(c, &k);
        self.self_copies(system, c)?;
        let name = k.lisp();
        let mut line = Line::new();
        if k.polymorphic {
            line.put(b"(declare-record ");
            line.put(name);
            line.put(b")\n");
            let mut rtti_sym = Mangler::new();
            rtti_sym.typeinfo(name, &self.cpp.typedefs());
            line.put(b"(rtti-info ");
            line.put(rtti_sym.out.get());
            line.put(b" {:type ");
            line.put(name);
            line.put(b", :name \"");
            line.put(name);
            line.put(b"\"");
            if k.base_count > 0 {
                line.put(b", :bases [");
                let mut rbi = 0usize;
                while rbi < k.base_count {
                    if rbi > 0 {
                        line.put(b" ");
                    }
                    line.put(self.cpp.class_at(k.bases[rbi]).lisp());
                    rbi += 1;
                }
                line.put(b"]");
            }
            line.put(b"})\n");
            line.put(b"(record vtable.");
            line.put(name);
            line.put(b" [");
            let mut s = 0;
            while s < slots.count {
                if s > 0 {
                    line.put(b", ");
                }
                let d = slots.declared[s];
                self.slot_name(d, &mut line);
                line.put(b" ");
                self.slot_type(system, d, slots.owner[s], &mut line)?;
                if is_destructor_slot(self, d) {
                    line.put(b", __deleting ");
                    self.slot_type(system, d, slots.owner[s], &mut line)?;
                }
                s += 1;
            }
            line.put(b"])\n");
            let mut sbi = 1usize;
            while sbi < k.base_count {
                let sb = k.bases[sbi];
                if sb != NONE && self.cpp.class_at(sb).polymorphic {
                    let sbl = self.cpp.class_at(sb);
                    let mut sslots = Slots {
                        declared: [NONE; SLOTS],
                        final_: [NONE; SLOTS],
                        owner: [NONE; SLOTS],
                        count: 0,
                    };
                    self.slots(system, sb, &mut sslots);
                    line.put(b"(vtable vtable.");
                    line.put(name);
                    line.put(b".");
                    line.put(sbl.lisp());
                    line.put(b" {:base ");
                    line.put(sbl.lisp());
                    line.put(b", :offset-to-top ");
                    line.number(sbi as u64);
                    if k.virtual_bases & (1u16 << sbi) != 0 {
                        line.put(b", :vbase-offsets [");
                        line.number(sbi as u64);
                        line.put(b"]");
                    }
                    line.put(b"} [");
                    let mut sk = 0usize;
                    while sk < sslots.count {
                        if sk > 0 {
                            line.put(b" ");
                        }
                        let sd = sslots.declared[sk];
                        let mut fin = sslots.final_[sk];
                        let mut ck = 0usize;
                        while ck < slots.count {
                            if slots.declared[ck] == sd {
                                fin = slots.final_[ck];
                                break;
                            }
                            ck += 1;
                        }
                        if fin != NONE && self.cpp.member_at(fin).class == c {
                            let mut th = Mangler::new();
                            let fm = self.cpp.member_at(fin);
                            th.thunk((sbi * 8) as u64, fm.mangled());
                            line.put(th.out.get());
                        } else if fin != NONE {
                            line.put(self.cpp.member_at(fin).mangled());
                        } else {
                            self.destructor_name(c, &mut line);
                        }
                        sk += 1;
                    }
                    line.put(b"])\n");
                }
                sbi += 1;
            }
            line.put(VTABLE_OBJECT);
            line.put(name);
            line.put(b" [__offset_to_top (ptr void), __rtti (ptr void), __slots vtable.");
            line.put(name);
            line.put(b"])\n");
        }
        line.put(if k.union { b"(union " } else { b"(record " });
        line.put(name);
        let mut map = Line::new();
        if k.packed {
            map.put(b", :packed 1");
        }
        if k.align > 0 {
            map.put(b", :aligned ");
            map.number(k.align as u64);
        }
        if k.base_count > 1 {
            map.put(b", :bases [");
            let mut bbi = 0usize;
            while bbi < k.base_count {
                if bbi > 0 {
                    map.put(b" ");
                }
                map.put(self.cpp.class_at(k.bases[bbi]).lisp());
                bbi += 1;
            }
            map.put(b"]");
        } else if base != NONE {
            map.put(b", :base ");
            map.put(self.cpp.class_at(base).lisp());
        }
        if k.virtual_bases != 0 {
            map.put(b", :virtual-bases [");
            let mut first_vb = true;
            let mut bbi = 0usize;
            while bbi < k.base_count {
                if k.virtual_bases & (1u16 << bbi) != 0 {
                    if !first_vb {
                        map.put(b" ");
                    }
                    map.put(self.cpp.class_at(k.bases[bbi]).lisp());
                    first_vb = false;
                }
                bbi += 1;
            }
            map.put(b"]");
        }
        if k.destructor {
            map.put(b", :destructor ");
            self.destructor_name(c, &mut map);
        }
        if k.friends.1 > k.friends.0 {
            let mut fr = Line::new();
            self.cpp_get(system, k.friends, &mut fr)?;
            map.put(b", :friends [");
            map.put(fr.get());
            map.put(b"]");
        }
        if k.lambda {
            map.put(b", :cpp/lambda true");
        }
        if map.length > 0 {
            line.put(b" {");
            line.put(&map.get()[2..]);
            line.put(b"}");
        }
        line.put(b" [");
        let mut first = true;
        if k.vptr {
            line.put(b"__vptr (ptr vtable.");
            line.put(name);
            line.put(b")");
            first = false;
        }
        if k.base_count > 0 {
            let mut bbi = 0usize;
            while bbi < k.base_count {
                if !first {
                    line.put(b", ");
                }
                if k.virtual_bases & (1u16 << bbi) != 0 {
                    line.put(b"__vbase_");
                    line.number(bbi as u64);
                } else if bbi == 0 {
                    line.put(b"__base");
                } else {
                    line.put(b"__base_");
                    line.number(bbi as u64);
                }
                line.put(b" ");
                line.put(self.cpp.class_at(k.bases[bbi]).lisp());
                first = false;
                bbi += 1;
            }
        } else if base != NONE {
            if !first {
                line.put(b", ");
            }
            line.put(b"__base ");
            line.put(self.cpp.class_at(base).lisp());
            first = false;
        }
        i = 0;
        while i < self.cpp.member_count {
            if i < super::state::HASH_CAP && self.cpp.member_class[i] != c16 {
                i += 1;
                continue;
            }
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field && !m.defaulted {
                if !first {
                    line.put(b", ");
                }
                line.put(m.name());
                line.put(b" ");
                let mut fsig = Line::new();
                self.cpp_get(system, m.signature, &mut fsig)?;
                let mut fl = Lisp::new();
                if let Some(fnod) = fl.read(fsig.get())
                    && fl.is(fnod, b"lease")
                    && fl.nth(fnod, 2) != NIL
                {
                    line.put(b"(ptr ");
                    line.put(fl.bytes(fl.nth(fnod, 2)));
                    line.put(b")");
                } else {
                    line.put(fsig.get());
                }
                let mut fmeta = Line::new();
                if m.name() == b"_" {
                    fmeta.put(b", :anonymous true");
                }
                if m.capture == b'&' {
                    fmeta.put(b", :cpp/capture :ref");
                } else if m.capture == b'=' {
                    fmeta.put(b", :cpp/capture :copy");
                }
                if m.mutable_ {
                    fmeta.put(b", :mutable true");
                }
                if m.no_unique_address {
                    fmeta.put(b", :no-unique-address true");
                }
                if m.body.1 > m.body.0 && !fsig.get().starts_with(b"(array ") {
                    let outer_cls = self.cpp.class;
                    let outer_inst = self.cpp.instance;
                    let cls_inst = m.instance;
                    let kept_rec = if self.cpp.recording {
                        Some(self.cpp_suspend())
                    } else {
                        None
                    };
                    self.cpp.class = c;
                    self.cpp.instance = cls_inst;
                    let dmi_range = super::state::Range {
                        start: m.body.0,
                        end: m.body.1,
                    };
                    let was_end = self.t.kind == Kind::End;
                    let saved_end_tok = self.t;
                    if let Ok(floor) = self.cpp_bounded(system, dmi_range, cls_inst) {
                        let mine = self.cpp.floor;
                        let m0 = self.mark();
                        let mut dmi_line = Line::new();
                        let ok = self.assignment_expression(system).is_ok()
                            && self.t.kind == Kind::End
                            && self.cpp.frame_count == mine;
                        if ok {
                            let m1 = self.mark();
                            let _ = self.cpp_copy(system, m0, m1, &mut dmi_line);
                        }
                        self.out.truncate(m0);
                        self.cpp.floor = floor;
                        if was_end {
                            if self.cpp.frame_count > mine - 2 {
                                self.cpp.frame_count = mine - 2;
                            }
                            self.t = saved_end_tok;
                        } else {
                            let _ = self.cpp_abandon(system, mine - 1);
                        }
                        if ok && dmi_line.length > 0 && !dmi_line.overflow {
                            fmeta.put(b", :cpp/default ");
                            fmeta.put(dmi_line.get());
                        }
                    }
                    if let Some(kr) = kept_rec {
                        self.cpp_resume(kr);
                    }
                    self.cpp.class = outer_cls;
                    self.cpp.instance = outer_inst;
                }
                if i < super::state::HASH_CAP && self.cpp.member_bits[i] != 0 {
                    let bw = self.cpp.member_bits[i];
                    fmeta.put(b", :bits ");
                    fmeta.number(if bw == 255 { 0 } else { bw as u64 });
                }
                if fmeta.length > 0 {
                    line.put(b" {");
                    line.put(&fmeta.get()[2..]);
                    line.put(b"}");
                }
                first = false;
            }
            i += 1;
        }
        line.put(b"])\n");
        if line.overflow {
            return Err(self.cpp_long());
        }
        if k.lambda && self.hold > 0 {
            self.hoisted.add(system, line.get())?;
        } else {
            self.write(system, line.get())?;
            self.flush(system)?;
        }
        if k.template == NONE || self.cpp.dependent {
            let mut t = 0;
            let mut tname = [0u8; super::state::NAME];
            let mut ty = [0u8; super::state::TYPE];
            while t < self.cpp.typedef_count {
                if t < super::state::HASH_CAP && self.cpp.typedef_class_owner[t] != c16 {
                    t += 1;
                    continue;
                }
                let (_, _, class_owner) = self.cpp.typedef_meta(t);
                if class_owner == c {
                    let mut d = Line::new();
                    d.put(b"(deftype ");
                    let tl = self.cpp.typedef_name(t, &mut tname);
                    d.put(&tname[..tl]);
                    d.put(b" ");
                    let n = self.cpp.typedef_type(t, &mut ty);
                    d.put(&ty[..n]);
                    d.put(b")\n");
                    if d.overflow {
                        return Err(self.cpp_long());
                    }
                    self.write(system, d.get())?;
                }
                t += 1;
            }
            self.flush(system)?;
        }
        if k.template == NONE || self.cpp.dependent {
            let mut t = 0;
            while t < self.cpp.template_count {
                if t < super::state::HASH_CAP && self.cpp.template_owner[t] != c16 {
                    t += 1;
                    continue;
                }
                let tp = self.cpp.template_at(t);
                if tp.owner == c && !tp.class && tp.member != NONE && tp.pack == NONE {
                    self.template_generic(system, &tp, t)?;
                    self.flush(system)?;
                }
                t += 1;
            }
        }
        i = 0;
        while i < self.cpp.member_count {
            if i < super::state::HASH_CAP && self.cpp.member_class[i] != c16 {
                i += 1;
                continue;
            }
            let m = self.cpp.member_at(i);
            if m.class == c
                && m.role != Role::Field
                && !m.pure
                && !m.deleted
                && m.template == NONE
                && m.instance == NONE
                && !k.lambda
            {
                self.method_head(system, i, b"(declare ")?;
                self.write(system, b")\n")?;
                if m.inherited != NONE {
                    let base_m = m.inherited;
                    self.cpp.mark_member_used(base_m);
                    self.cpp.mark_member_written(i);
                    self.method_head(system, i, b"(defn ")?;
                    let mut body = Line::new();
                    body.put(b" (begin (call ");
                    body.put(self.cpp.member_at(base_m).mangled());
                    body.put(b" (addr-of (field (deref this) __base))");
                    let mut sig = Line::new();
                    self.cpp_get(system, m.signature, &mut sig)?;
                    let mut l = Lisp::new();
                    if let Some(form) = l.read(sig.get()) {
                        let params = fn_parameters(&l, form);
                        if params != NIL {
                            let mut p = l.first(params);
                            let mut pi = 0usize;
                            while p != NIL {
                                let ty_n = l.next(p);
                                if ty_n == NIL {
                                    break;
                                }
                                let pn = l.bytes(p);
                                body.put(b" ");
                                if pn == b"_" {
                                    body.put(b"__cap_p");
                                    body.number(pi as u64);
                                } else {
                                    body.put(pn);
                                }
                                pi += 1;
                                p = l.next(ty_n);
                                if p != NIL && l.shape(p) == Shape::Map {
                                    p = l.next(p);
                                }
                            }
                        }
                    }
                    body.put(b")))\n");
                    self.cpp_write_line(system, &body)?;
                }
            }
            i += 1;
        }
        if k.polymorphic && k.base_count > 1 {
            let mut sbi = 1usize;
            while sbi < k.base_count {
                let sb = k.bases[sbi];
                if sb != NONE && self.cpp.class_at(sb).polymorphic {
                    let sbl = self.cpp.class_at(sb);
                    let mut sslots = Slots {
                        declared: [NONE; SLOTS],
                        final_: [NONE; SLOTS],
                        owner: [NONE; SLOTS],
                        count: 0,
                    };
                    self.slots(system, sb, &mut sslots);
                    let mut sk = 0usize;
                    while sk < sslots.count {
                        let sd = sslots.declared[sk];
                        let mut fin = NONE;
                        let mut ck = 0usize;
                        while ck < slots.count {
                            if slots.declared[ck] == sd {
                                fin = slots.final_[ck];
                                break;
                            }
                            ck += 1;
                        }
                        if fin != NONE && self.cpp.member_at(fin).class == c {
                            let fm = self.cpp.member_at(fin);
                            let (params, result) = self.signature(system, fin)?;
                            let mut th = Mangler::new();
                            th.thunk((sbi * 8) as u64, fm.mangled());
                            let mut tline = Line::new();
                            tline.put(b"(defn ");
                            tline.put(th.out.get());
                            tline.put(b" {:thunk true, :this-offset -");
                            tline.number((sbi * 8) as u64);
                            tline.put(b"} [this (ptr ");
                            tline.put(sbl.lisp());
                            tline.put(b")");
                            if params.length > 0 {
                                tline.put(b", ");
                                tline.put(params.get());
                            }
                            tline.put(b"] ");
                            tline.put(result.get());
                            tline.put(b" (call ");
                            tline.put(fm.mangled());
                            tline.put(b" (cast (ptr ");
                            tline.put(name);
                            tline.put(b") this)))\n");
                            if !tline.overflow {
                                self.write(system, tline.get())?;
                            }
                        }
                        sk += 1;
                    }
                }
                sbi += 1;
            }
        }
        let made_constructor = k.construct && k.constructor == NONE;
        let made_destructor = k.destructor && !k.user_destructor;
        if made_constructor {
            line.clear();
            line.put(b"(declare ");
            self.constructor_name(system, c, &mut line)?;
            line.put(b" [this ");
            self.this_type(c, false, &mut line);
            line.put(INITIALIZES);
            line.put(b"] void)\n");
            self.write(system, line.get())?;
        }
        self.made_copies(system, c, false)?;
        if made_destructor {
            line.clear();
            line.put(b"(declare ");
            self.destructor_name(c, &mut line);
            line.put(b" [this ");
            self.this_type(c, false, &mut line);
            line.put(ONE);
            line.put(b"] void)\n");
            self.write(system, line.get())?;
        }
        let header_class = self.cpp_in_header(&self.t);
        let mut emit_vtable = k.polymorphic;
        if emit_vtable && header_class {
            let mut si = 0;
            while si < slots.count {
                let fin = slots.final_[si];
                if fin != NONE {
                    let fm = self.cpp.member_at(fin);
                    if fm.body.1 <= fm.body.0 && !fm.pure && !fm.defaulted {
                        emit_vtable = false;
                        break;
                    }
                }
                si += 1;
            }
        }
        let mut deleting = false;
        if emit_vtable {
            let mut s = 0;
            while s < slots.count {
                deleting = deleting || is_destructor_slot(self, slots.declared[s]);
                s += 1;
            }
        }
        if deleting {
            line.clear();
            line.put(b"(declare ");
            self.deleting_name(c, &mut line);
            line.put(b" [this ");
            self.this_type(c, false, &mut line);
            line.put(ONE);
            line.put(b"] void)\n");
            self.write(system, line.get())?;
        }
        if emit_vtable {
            line.clear();
            line.put(b"(def ^:const ");
            self.vtable_symbol(c, &mut line)?;
            line.put(b" ");
            line.put(&VTABLE_OBJECT[8..]);
            line.put(name);
            line.put(b" (make ");
            line.put(&VTABLE_OBJECT[8..]);
            line.put(name);
            line.put(b" {:__offset_to_top (cast (ptr void) (the int 0)), :__rtti (cast (ptr void) (the int 0)), :__slots (make vtable.");
            line.put(name);
            line.put(b" {");
            let mut s = 0;
            while s < slots.count {
                if s > 0 {
                    line.put(b", ");
                }
                line.put(b":");
                let d = slots.declared[s];
                self.slot_name(d, &mut line);
                line.put(b" ");
                self.slot_entry(system, &slots, s, false, &mut line)?;
                if is_destructor_slot(self, d) {
                    line.put(b", :__deleting ");
                    self.slot_entry(system, &slots, s, true, &mut line)?;
                }
                s += 1;
            }
            line.put(b"})}))\n");
            if line.overflow {
                return Err(self.cpp_long());
            }
            self.write(system, line.get())?;
            self.flush(system)?;
        }
        let instance = k.template != NONE;
        i = 0;
        while i < self.cpp.member_count {
            let m = self.cpp.member_at(i);
            if instance
                && m.class == c
                && !m.pure
                && m.body.1 <= m.body.0
                && (m.virtual_ || m.role == Role::Destructor)
            {
                self.cpp.mark_member_used(i);
            }
            if m.class == c
                && m.role != Role::Field
                && !m.pure
                && m.body.1 > m.body.0
                && m.template == NONE
                && m.instance == NONE
            {
                let nested = self.cpp.class != NONE;
                let external_vtable = header_class && k.polymorphic && !emit_vtable;
                let lazy = instance
                    || header_class
                    || (nested && self.cpp.enclosing_is_instance(self.cpp.class));
                if nested && !self.cpp.dependent {
                    self.cpp.mark_member_deferred(i);
                    if (!lazy || m.virtual_ || m.role == Role::Destructor) && !external_vtable {
                        self.cpp.mark_member_used(i);
                    }
                } else if !self.cpp.dependent
                    && (external_vtable
                        || (lazy && !m.virtual_ && !m.used && m.role != Role::Destructor))
                {
                    self.cpp.mark_member_deferred(i);
                } else {
                    self.cpp.mark_member_written(i);
                    self.method_definition(system, i)?;
                }
            } else if m.class == c
                && m.role != Role::Field
                && m.defaulted
                && !m.deleted
                && !m.pure
                && !m.written
                && m.body.1 <= m.body.0
                && m.template == NONE
                && m.instance == NONE
                && !self.cpp.dependent
            {
                self.cpp.mark_member_written(i);
                self.defaulted_member_definition(system, c, i)?;
            }
            i += 1;
        }
        if made_constructor {
            self.made_constructor(system, c)?;
        }
        if made_destructor {
            self.made_destructor(system, c)?;
        }
        self.made_copies(system, c, true)?;
        if deleting {
            self.deleting_destructor(system, c)?;
        }
        if !self.cpp.dependent && !self.cpp.generic {
            let mut fi = 0usize;
            while fi < self.cpp.pending_friend_count {
                if self.cpp.pending_friends[fi].0 == c {
                    let fr = self.cpp.pending_friends[fi].1;
                    self.cpp.pending_friends[fi].0 = NONE;
                    let snap = self.cpp_snapshot();
                    let hoisted0 = self.hoisted.length();
                    let floor = self.cpp.floor;
                    let outer_class = self.cpp.class;
                    self.cpp.class = NONE;
                    let fm = self.mark();
                    let after = self.cpp_keep_current(system)?;
                    let bound = self.cpp.frame_count + 1;
                    self.cpp_replay(system, fr.0, fr.1, NONE)?;
                    self.cpp.floor = bound;
                    let res = self.external_declaration(system);
                    self.cpp.floor = floor;
                    self.cpp.class = outer_class;
                    self.cpp_resume_at(system, after)?;
                    if res.is_ok() {
                        self.flush(system)?;
                    } else {
                        self.cpp_restore(system, &snap)?;
                        self.out.truncate(fm);
                        self.hoisted.truncate(hoisted0);
                    }
                }
                fi += 1;
            }
        }
        Ok(())
    }

    pub(crate) fn cpp_class_attributes(&mut self, system: &mut System) -> Result<(), Error> {
        let _ = self.cpp_class_attributes_packed(system)?;
        Ok(())
    }

    pub(crate) fn cpp_class_attributes_packed(
        &mut self,
        system: &mut System,
    ) -> Result<(bool, u32), Error> {
        let mut packed = false;
        let mut align: u32 = 0;
        while self.starts_attribute() || self.is_keyword(Keyword::Alignas) {
            let is_alignas = self.is_keyword(Keyword::Alignas);
            let gnu = self.is_keyword(Keyword::Attribute) || is_alignas;
            self.advance(system)?;
            if is_alignas && self.is(b"(") {
                self.advance(system)?;
                let start = self.cpp_record(system)?;
                let mut depth = 1u32;
                while self.t.kind != Kind::End && depth > 0 {
                    if self.is(b"(") {
                        depth += 1;
                    } else if self.is(b")") {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    self.advance(system)?;
                }
                let range = self.cpp_range(start);
                if self.is(b")") {
                    self.advance(system)?;
                }
                if let Some(a) = self.cpp_eval_alignas(system, range, self.cpp.instance)?
                    && a > align
                {
                    align = a;
                }
                continue;
            }
            let mut depth: u32 = if gnu { 0 } else { 2 };
            loop {
                if self.t.kind == Kind::End {
                    return Err(self.expected(b"the end of an attribute"));
                }
                if self.t.kind == Kind::Identifier
                    && (self.text() == b"packed" || self.text() == b"__packed__")
                {
                    packed = true;
                } else if self.t.kind == Kind::Identifier
                    && (self.text() == b"aligned" || self.text() == b"__aligned__")
                {
                    self.advance(system)?;
                    if self.is(b"(") {
                        self.advance(system)?;
                        let start = self.cpp_record(system)?;
                        let mut adepth = 1u32;
                        while self.t.kind != Kind::End && adepth > 0 {
                            if self.is(b"(") {
                                adepth += 1;
                            } else if self.is(b")") {
                                adepth -= 1;
                                if adepth == 0 {
                                    break;
                                }
                            }
                            self.advance(system)?;
                        }
                        let range = self.cpp_range(start);
                        if self.is(b")") {
                            self.advance(system)?;
                        }
                        if let Ok(Some(val)) = self.cpp_evaluate(system, range)
                            && val.v > 0
                            && val.v <= 4096
                            && (val.v & (val.v - 1)) == 0
                        {
                            let a = val.v as u32;
                            if a > align {
                                align = a;
                            }
                        }
                    }
                    if depth == 0 {
                        break;
                    }
                    continue;
                }
                if self.is(b"(") || self.is(b"[") {
                    depth += 1;
                } else if self.is(b"[[") {
                    depth += 2;
                } else if self.is(b")") || self.is(b"]") {
                    depth = depth.saturating_sub(1);
                }
                self.advance(system)?;
                if depth == 0 {
                    break;
                }
            }
        }
        Ok((packed, align))
    }

    fn cpp_class_body_ahead(
        &mut self,
        system: &mut System,
        name: &mut Line,
    ) -> Result<bool, Error> {
        self.advance(system)?;
        self.cpp_class_attributes(system)?;
        if !self.is_name() {
            return Ok(false);
        }
        name.put(self.text());
        self.advance(system)?;
        if self.cpp_is(b"final") {
            self.advance(system)?;
        }
        if self.is(b":") {
            return Ok(true);
        }
        if !self.is(b"{") {
            return Ok(false);
        }
        self.advance(system)?;
        let mut depth = 1usize;
        let mut after_paren = false;
        loop {
            if self.t.kind == Kind::End {
                return Ok(false);
            }
            if self.is(b"{") {
                if after_paren && depth == 1 {
                    return Ok(true);
                }
                depth += 1;
            } else if self.is(b"}") {
                depth -= 1;
                if depth == 0 {
                    return Ok(false);
                }
            } else if depth == 1
                && (self.is(b"~")
                    || self.is_keyword(Keyword::Static)
                    || self.cpp_is(b"operator")
                    || self.cpp_is(b"public")
                    || self.cpp_is(b"private")
                    || self.cpp_is(b"protected")
                    || self.cpp_is(b"virtual")
                    || self.cpp_is(b"friend")
                    || self.cpp_is(b"template")
                    || self.cpp_is(b"using"))
            {
                return Ok(true);
            }
            after_paren = self.is(b")")
                || (after_paren
                    && (self.is_keyword(Keyword::Const)
                        || self.is_keyword(Keyword::Volatile)
                        || self.cpp_is(b"noexcept")
                        || self.cpp_is(b"override")
                        || self.cpp_is(b"final")));
            self.advance(system)?;
        }
    }

    pub(crate) fn cpp_class_elaborated(&mut self, system: &mut System) -> Result<usize, Error> {
        let (w, n) = self.cpp_word();
        let token = self.t;
        let c = self.cpp_class_row(&w[..n], &token)?;
        self.declare(system, &w[..n], token.name, true)?;
        if !self.cpp.generic && !self.cpp.dependent {
            self.cpp.set_class_forward(c, true);
            self.cpp.forwards += 1;
        }
        Ok(c)
    }

    pub(crate) fn cpp_class_in_declaration(
        &mut self,
        system: &mut System,
        s: &mut Specifiers,
    ) -> Result<bool, Error> {
        let mut name = Line::new();
        let start = self.cpp_record(system)?;
        let found = self.cpp_class_body_ahead(system, &mut name);
        let range = self.cpp_range(start);
        self.cpp_replay(system, range.start, range.end, NONE)?;
        if !found? {
            return Ok(false);
        }
        let a0 = self.mark();
        self.cpp.class_in_declaration = true;
        let read = self.class_specifier(system);
        self.cpp.class_in_declaration = false;
        read?;
        if self.cpp.dependent || self.cpp.generic {
            self.out.truncate(a0);
        } else {
            self.hoist(system, a0)?;
        }
        let c = if self.cpp.class != NONE {
            self.cpp.nested_class_visible(self.cpp.class, name.get())
        } else {
            self.cpp.class_named(name.get(), self.scope.depth)
        };
        if c == NONE {
            return Err(self.expected(b"a defined class"));
        }
        let k = self.cpp.class_at(c);
        self.write(system, k.lisp())?;
        s.written = true;
        Ok(true)
    }

    pub(crate) fn cpp_class_of_type(&self, text: &[u8]) -> usize {
        let mut name = [0u8; super::state::TYPE];
        let mut n = text.len().min(name.len());
        name[..n].copy_from_slice(&text[..n]);
        let mut steps = 0;
        while steps < 8 {
            let c = self.cpp.class_unqualified(&name[..n]);
            if c != NONE {
                return c;
            }
            let mut found = NONE;
            let mut i = 0;
            let mut tname = [0u8; super::state::NAME];
            while i < self.cpp.typedef_count {
                let tn = self.cpp.typedef_name(i, &mut tname);
                if tname[..tn] == name[..n] {
                    found = i;
                }
                i += 1;
            }
            if found == NONE {
                return NONE;
            }
            let mut t = [0u8; super::state::TYPE];
            let k = self.cpp.typedef_type(found, &mut t);
            name[..k].copy_from_slice(&t[..k]);
            n = k;
            steps += 1;
        }
        NONE
    }

    pub(crate) fn cpp_class_or_typedef(&self, name: &[u8]) -> usize {
        if self.cpp.class != NONE {
            let td = self.cpp.member_typedef_visible(self.cpp.class, name);
            if td != NONE {
                let mut t = [0u8; super::state::TYPE];
                let k = self.cpp.typedef_type(td, &mut t);
                let c = self.cpp_class_of_type(&t[..k]);
                if c != NONE {
                    return c;
                }
            }
        }
        let c = self.cpp.class_named(name, self.scope.depth);
        if c != NONE {
            return c;
        }
        match self.cpp.type_named(name, self.scope.depth) {
            super::state::Found::Typedef(i) => {
                let mut t = [0u8; super::state::TYPE];
                let k = self.cpp.typedef_type(i, &mut t);
                self.cpp_class_of_type(&t[..k])
            }
            _ => NONE,
        }
    }

    pub(crate) fn cpp_class_row(&mut self, name: &[u8], token: &Token) -> Result<usize, Error> {
        if self.cpp.class_count == CLASSES || name.len() > NAME {
            return Err(Error::at(b"R010", token, &[b"too many classes"]));
        }
        let _c = self.cpp.class_count;
        let mut k = Class::new();
        keep(&mut k.name, &mut k.length, name);
        k.namespace = self.cpp.namespace;
        let mut dotted = Line::new();
        let enclosing = self.cpp.class;
        if enclosing != NONE {
            let outer = self.cpp.class_at(enclosing);
            dotted.put(outer.lisp());
            dotted.put(b".");
            dotted.put(name);
        } else {
            self.cpp_put_item(k.namespace, name, &mut dotted);
        }
        if self.scope.depth > 0
            && self.cpp.instance != NONE
            && !self.cpp.generic
            && !self.cpp.dependent
        {
            dotted.put(b".__cap_i");
            dotted.number(self.cpp.instance as u64);
        }
        if !keep(&mut k.lisp, &mut k.lisp_length, dotted.get()) {
            return Err(Error::at(b"R010", token, &[b"a class name is too long"]));
        }
        let c = match self.cpp.push_class(&k) {
            Some(i) => i,
            None => return Err(Error::at(b"R010", token, &[b"too many classes"])),
        };
        if enclosing != NONE && c < super::state::HASH_CAP {
            self.cpp.class_enclosing[c] = super::state::idx_u16(enclosing);
        }
        Ok(c)
    }

    pub(crate) fn cpp_member_attributes(&mut self, system: &mut System) -> Result<bool, Error> {
        let mut no_unique = false;
        while self.starts_attribute() {
            let gnu = self.is_keyword(Keyword::Attribute);
            self.advance(system)?;
            let mut depth: u32 = if gnu { 0 } else { 2 };
            loop {
                if self.t.kind == Kind::End {
                    return Err(self.expected(b"the end of an attribute"));
                }
                if self.t.kind == Kind::Identifier {
                    let w = self.text();
                    if w == b"no_unique_address" {
                        no_unique = true;
                    } else if w == b"always_inline" || w == b"__always_inline__" {
                        self.cpp.member_always_inline = true;
                    }
                }
                if self.is(b"(") || self.is(b"[") {
                    depth += 1;
                } else if self.is(b"[[") {
                    depth += 2;
                } else if self.is(b")") || self.is(b"]") {
                    depth = depth.saturating_sub(1);
                }
                self.advance(system)?;
                if depth == 0 {
                    break;
                }
            }
        }
        Ok(no_unique)
    }

    fn cpp_member_or_skip(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let first = self.t;
        let start = self.cpp_record(system)?;
        let mut name = Line::new();
        let skippable = self.cpp_skip_member(system, c, &mut name);
        let r = self.cpp_range(start);
        let skippable = skippable? && self.cpp_in_header(&first);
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
        match self.member_declaration(system, c) {
            Ok(()) => {
                self.cpp.floor = floor;
                Ok(())
            }
            Err(e) if skippable && (e.code == b"X005" || e.code == b"X006") => {
                self.cpp_restore(system, &snapshot)?;
                self.out.truncate(out);
                self.hoisted.truncate(hoisted);
                self.cpp.floor = floor;
                self.cpp_resume_at(system, after)?;
                let (existing_m, existing_steps) = self.cpp.member(c, name.get());
                if existing_m == NONE || existing_steps != 0 {
                    self.cpp_leave_out(true, c, name.get())?;
                }
                let n = e.detail_length.min(160);
                let mut what = [0u8; 160];
                what[..n].copy_from_slice(&e.detail[..n]);
                let class = self.cpp.class_at(c);
                self.cpp_warn(
                    b"W017",
                    &first,
                    &[
                        b"a member of `",
                        class.lisp(),
                        b"` is left out: ",
                        &what[..n],
                    ],
                );
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    fn cpp_own_member_type(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let i = self.cpp.member_typedef_of(c, self.text());
        if i != NONE {
            let mut t = [0u8; super::state::TYPE];
            let n = self.cpp.typedef_type(i, &mut t);
            self.write(system, &t[..n])?;
            return self.advance(system);
        }
        let nested = self.cpp.nested_class_visible(c, self.text());
        if nested != NONE {
            let k = self.cpp.class_at(nested);
            self.write(system, k.lisp())?;
            return self.advance(system);
        }
        let tag = self.cpp_class_tag(c);
        if tag == NONE {
            return Err(self.expected(b"a member type of the class after `::`"));
        }
        let mut line = Line::new();
        self.cpp_tag_lisp(tag, &mut line);
        self.cpp_write_line(system, &line)?;
        self.advance(system)
    }

    fn cpp_skip_member(
        &mut self,
        system: &mut System,
        c: usize,
        name: &mut Line,
    ) -> Result<bool, Error> {
        let opening = self.cpp_is(b"template")
            || self.cpp_is(b"using")
            || self.is_keyword(Keyword::Typedef)
            || self.is_keyword(Keyword::Static)
            || self.cpp_is(b"friend");
        let mut function = false;
        let mut pointer = false;
        let mut special = self.is(b"~") || self.cpp_is(b"virtual");
        let mut virtual_ = self.cpp_is(b"virtual");
        let mut deleted = false;
        let mut last = Line::new();
        let mut operator = false;
        let mut saw_eq = false;
        let mut saw_tag = false;
        let mut depth = 0u32;
        let mut leading = true;
        loop {
            if self.t.kind == Kind::End {
                return Err(self.expected(b"the end of a member"));
            }
            if leading
                && self.t.kind == Kind::TypedefName
                && self.text() == self.cpp.class_at(c).name()
            {
                special = true;
            }
            if leading
                && !opening
                && depth == 0
                && !saw_eq
                && !function
                && (self.cpp_is(b"class")
                    || self.is_keyword(Keyword::Struct)
                    || self.is_keyword(Keyword::Union)
                    || self.is_keyword(Keyword::Enum))
            {
                saw_tag = true;
            }
            if depth == 0 && self.is(b";") {
                if name.length == 0 && !operator {
                    name.put(last.get());
                }
                self.advance(system)?;
                break;
            }
            if depth == 0 && name.length == 0 && !operator {
                if self.cpp_is(b"operator") {
                    operator = true;
                    name.put(b"operator");
                } else if self.is(b"(")
                    || self.is(b"=")
                    || self.is(b";")
                    || self.is(b"{")
                    || (!opening && self.is(b":"))
                {
                    name.put(last.get());
                } else if self.is_name() {
                    let (w, n) = self.cpp_word();
                    last = Line::new();
                    last.put(&w[..n]);
                }
            } else if depth == 0 && operator && !self.is(b"(") {
                let (w, n) = self.cpp_word();
                name.put(&w[..n]);
            } else if depth == 0 && operator && self.is(b"(") && name.get() == b"operator" {
                name.put(b"()");
                self.advance(system)?;
                self.advance(system)?;
                operator = false;
                continue;
            }
            if depth == 0 && self.is(b"(") {
                operator = false;
            }
            virtual_ |= self.cpp_is(b"virtual");
            if depth == 0 && self.is(b"=") {
                saw_eq = true;
                self.advance(system)?;
                deleted |= self.cpp_is(b"delete") || self.is_keyword(Keyword::Default);
                leading = false;
                continue;
            }
            if self.is(b"(") || self.is(b"[") || self.is(b"{") || self.is(b"[[") {
                if depth == 0 && self.is(b"(") {
                    self.advance(system)?;
                    if self.is(b"*") || self.is(b"&") || self.is(b"^") {
                        pointer = true;
                    } else {
                        function = true;
                    }
                    depth += 1;
                    leading = false;
                    continue;
                }
                depth += if self.is(b"[[") { 2 } else { 1 };
            } else if self.is(b"]]") {
                depth = depth.saturating_sub(2);
            } else if self.is(b")") || self.is(b"]") {
                depth = depth.saturating_sub(1);
            } else if self.is(b"}") {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    self.advance(system)?;
                    if self.is(b";") {
                        self.advance(system)?;
                        break;
                    }
                    if self.is(b",") || self.is(b"{") || (saw_eq && self.is(b"(")) || saw_tag {
                        continue;
                    }
                    break;
                }
            } else if !self.starts_attribute()
                && !self.is_keyword(Keyword::Inline)
                && !self.cpp_is(b"constexpr")
                && !self.cpp_is(b"explicit")
            {
                leading = false;
            }
            self.advance(system)?;
        }
        Ok(!virtual_ && (opening || deleted || (function && !pointer && !special && !saw_tag)))
    }

    fn defaulted_member_definition(
        &mut self,
        system: &mut System,
        c: usize,
        m_idx: usize,
    ) -> Result<(), Error> {
        let m = self.cpp.member_at(m_idx);
        if m.role == Role::Destructor {
            self.method_head(system, m_idx, b"(defn ")?;
            let mut line = Line::new();
            line.put(b" (begin");
            self.destroy_parts(c, &mut line);
            line.put(b"))\n");
            self.write(system, line.get())?;
            return self.flush(system);
        }
        let (params, result) = self.signature(system, m_idx)?;
        if m.role == Role::Constructor && params.length == 0 {
            self.method_head(system, m_idx, b"(defn ")?;
            self.write(system, b" (begin")?;
            self.constructor_initializers(system, c, false)?;
            self.write(system, b"))\n")?;
            return self.flush(system);
        }
        let is_assign = m.role == Role::Method && m.name() == b"operator=";
        if (m.role == Role::Constructor || is_assign) && params.length > 0 {
            let pb = params.get();
            let mut sp = 0usize;
            while sp < pb.len() && pb[sp] != b' ' {
                sp += 1;
            }
            let unnamed = sp == 1 && pb[0] == b'_';
            let mut pname = Line::new();
            if unnamed {
                pname.put(b"other");
            } else {
                pname.put(&pb[..sp]);
            }
            let mut head = Line::new();
            head.put(b"(defn ");
            head.put(m.mangled());
            head.put(b" {:cpp/in-class true} [this ");
            self.member_this(c, m_idx, &mut head);
            head.put(if m.role == Role::Constructor {
                INITIALIZES
            } else {
                ONE
            });
            head.put(b", ");
            if unnamed {
                head.put(b"other");
                head.put(&pb[sp..]);
            } else {
                head.put(pb);
            }
            head.put(b"] ");
            head.put(result.get());
            head.put(b" (begin");
            let class = self.cpp.class_at(c);
            let mut bi = 0usize;
            while bi < class.base_count {
                let bcls = class.bases[bi];
                if bcls != NONE {
                    let mut bname = Line::new();
                    super::support::put_base_field_name(&class, bi, &mut bname);
                    if self.cpp.class_at(bcls).destructor {
                        head.put(b"\n(call ");
                        self.copy_name(system, bcls, is_assign, &mut head)?;
                        head.put(b" (addr-of (field (deref this) ");
                        head.put(bname.get());
                        head.put(b")) (borrow (field (deref ");
                        head.put(pname.get());
                        head.put(b") ");
                        head.put(bname.get());
                        head.put(b")))");
                    } else {
                        head.put(b"\n(set! (field (deref this) ");
                        head.put(bname.get());
                        head.put(b") (field (deref ");
                        head.put(pname.get());
                        head.put(b") ");
                        head.put(bname.get());
                        head.put(b"))");
                    }
                }
                bi += 1;
            }
            if class.base_count == 0 && class.base != NONE {
                let base = class.base;
                if self.cpp.class_at(base).destructor {
                    head.put(b"\n(call ");
                    self.copy_name(system, base, is_assign, &mut head)?;
                    head.put(b" (addr-of (field (deref this) __base)) (borrow (field (deref ");
                    head.put(pname.get());
                    head.put(b") __base)))");
                } else {
                    head.put(b"\n(set! (field (deref this) __base) (field (deref ");
                    head.put(pname.get());
                    head.put(b") __base))");
                }
            }
            if !is_assign && class.polymorphic {
                self.set_vptr(c, &mut head);
            }
            let mut fi = 0usize;
            while fi < self.cpp.member_count {
                let fm = self.cpp.member_at(fi);
                fi += 1;
                if fm.class != c || fm.role != Role::Field || fm.static_ {
                    continue;
                }
                let owner = fm.field_reach == Reach::Value
                    && fm.field_class != NONE
                    && self.cpp.class_at(fm.field_class).destructor;
                if owner {
                    head.put(b"\n(call ");
                    self.copy_name(system, fm.field_class, is_assign, &mut head)?;
                    head.put(b" (addr-of (field (deref this) ");
                    head.put(fm.name());
                    head.put(b")) (borrow (field (deref ");
                    head.put(pname.get());
                    head.put(b") ");
                    head.put(fm.name());
                    head.put(b")))");
                } else {
                    head.put(b"\n(set! (field (deref this) ");
                    head.put(fm.name());
                    head.put(b") (field (deref ");
                    head.put(pname.get());
                    head.put(b") ");
                    head.put(fm.name());
                    head.put(b"))");
                }
            }
            if is_assign {
                head.put(b"\n(return (borrow-mut (deref this)))");
            }
            head.put(b"))\n");
            if !head.overflow {
                self.write(system, head.get())?;
                return self.flush(system);
            }
        }
        Ok(())
    }

    fn deleting_destructor(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        self.runtime_declarations(system)?;
        let mut line = Line::new();
        line.put(b"(defn ");
        self.deleting_name(c, &mut line);
        line.put(b" [this ");
        self.this_type(c, false, &mut line);
        line.put(ONE);
        line.put(b"] void (begin (call ");
        self.destructor_name(c, &mut line);
        line.put(b" this) (call cxx/_ZdlPv this)))\n");
        if line.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, line.get())?;
        self.flush(system)
    }

    pub(crate) fn deleting_name(&self, c: usize, line: &mut Line) {
        self.class_nested(c, line);
        line.put(b"D0Ev");
    }

    pub(crate) fn destroy_parts(&self, c: usize, line: &mut Line) {
        if self.cpp.class_at(c).union {
            return;
        }
        let mut i = self.cpp.member_count;
        while i > 0 {
            i -= 1;
            let m = self.cpp.member_at(i);
            if m.class == c
                && m.role == Role::Field
                && m.field_reach == Reach::Value
                && m.field_class != NONE
                && self.cpp.class_at(m.field_class).destructor
            {
                line.put(b"\n(call ");
                self.destructor_name(m.field_class, line);
                line.put(b" (addr-of (field (deref this) ");
                line.put(m.name());
                line.put(b")))");
            }
        }
        let cl = self.cpp.class_at(c);
        if cl.base_count > 0 {
            let mut bi = cl.base_count;
            while bi > 0 {
                bi -= 1;
                let base = cl.bases[bi];
                if base != NONE && self.cpp.class_at(base).destructor {
                    line.put(b"\n(call ");
                    self.destructor_name(base, line);
                    line.put(b" (addr-of (field (deref this) ");
                    super::support::put_base_field_name(&cl, bi, line);
                    line.put(b")))");
                }
            }
        } else if cl.base != NONE && self.cpp.class_at(cl.base).destructor {
            line.put(b"\n(call ");
            self.destructor_name(cl.base, line);
            line.put(b" (addr-of (field (deref this) __base)))");
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn emit_base_ctor_call(
        &mut self,
        system: &mut System,
        c: usize,
        base: usize,
        path: &[usize; 8],
        path_len: usize,
        base_given: bool,
        base_args: (u64, u64),
        base_ctor: usize,
        base_arg_count: usize,
        line: &mut Line,
    ) -> Result<(), Error> {
        let base_has_args = base_given && base_args.1 > base_args.0;
        if !self.cpp.class_at(base).construct {
            line.put(b"\n(set! ");
            let mut pi = 0usize;
            while pi < path_len {
                line.put(b"(field ");
                pi += 1;
            }
            line.put(b"(deref this)");
            let mut cur_cls = c;
            let mut pj = 0usize;
            while pj < path_len {
                let cl = self.cpp.class_at(cur_cls);
                line.put(b" ");
                super::support::put_base_field_name(&cl, path[pj], line);
                line.put(b")");
                cur_cls = if cl.base_count > 0 {
                    cl.bases[path[pj]]
                } else {
                    cl.base
                };
                pj += 1;
            }
            line.put(b" ");
            if base_has_args {
                self.cpp_get(system, base_args, line)?;
            } else {
                line.put(b"(zero-init ");
                line.put(self.cpp.class_at(base).lisp());
                line.put(b")");
            }
            line.put(b")");
            return Ok(());
        }
        line.put(b"\n(call ");
        let mut emitted_base = false;
        let mut base_refs = 0u32;
        let mut base_reads = 0u32;
        let mut default_sig = (0u64, 0u64);
        let bk = self.cpp_constructor(base);
        if base_has_args && base_ctor != NONE {
            self.cpp.mark_member_used(base_ctor);
            let cm = self.cpp.member_at(base_ctor);
            line.put(cm.mangled());
            default_sig = cm.signature;
            emitted_base = true;
        } else if !base_has_args {
            if let Some(ch) = self.cpp_chosen_constructor(system, bk, false)? {
                self.cpp.mark_member_used(ch);
                line.put(self.cpp.member_at(ch).mangled());
                emitted_base = true;
            }
        } else if bk != NONE {
            let mut abuf = Line::new();
            self.cpp_get(system, base_args, &mut abuf)?;
            let mut argc = 0usize;
            let ab = abuf.get();
            let mut ai = 0usize;
            let mut depth = 0u32;
            let mut in_tok = false;
            while ai < ab.len() {
                let ch_b = ab[ai];
                if ch_b == b'(' || ch_b == b'[' || ch_b == b'{' {
                    if depth == 0 && !in_tok {
                        argc += 1;
                        in_tok = true;
                    }
                    depth += 1;
                } else if ch_b == b')' || ch_b == b']' || ch_b == b'}' {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        in_tok = false;
                    }
                } else if ch_b == b' ' && depth == 0 {
                    in_tok = false;
                } else if depth == 0 && !in_tok {
                    argc += 1;
                    in_tok = true;
                }
                ai += 1;
            }
            let found = self.cpp.overloads(bk);
            let mut matched = [NONE; 16];
            let mut matched_count = 0usize;
            let mut picked = NONE;
            let mut oi = 0usize;
            while oi < found.count {
                let cand = found.found[oi];
                let cm = self.cpp.member_at(cand);
                if !cm.deleted && !self.cpp_is_copy_constructor(cand) {
                    let mut pcnt = 0usize;
                    let mut csig = Line::new();
                    if self.cpp_get(system, cm.signature, &mut csig).is_ok() {
                        let mut cl = super::lisp::Lisp::new();
                        if let Some(cf) = cl.read(csig.get()) {
                            let cp = fn_parameters(&cl, cf);
                            if cp != super::lisp::NIL {
                                let mut pp = cl.first(cp);
                                if pp != super::lisp::NIL && cl.bytes(pp) == b"this" {
                                    pp = super::lisp::parameter(&cl, pp).1;
                                }
                                while pp != super::lisp::NIL {
                                    pcnt += 1;
                                    pp = super::lisp::parameter(&cl, pp).1;
                                }
                            }
                        }
                    }
                    if pcnt == argc {
                        if matched_count < matched.len() {
                            matched[matched_count] = cand;
                            matched_count += 1;
                        }
                        let cm_dn = cm.mangled().ends_with(b"Dn");
                        let picked_dn =
                            picked != NONE && self.cpp.member_at(picked).mangled().ends_with(b"Dn");
                        if picked == NONE
                            || (picked_dn && !cm_dn)
                            || (!cm_dn && cm.reads > self.cpp.member_at(picked).reads)
                        {
                            picked = cand;
                        }
                    }
                }
                oi += 1;
            }
            if matched_count > 1 {
                let first_m = self.cpp.member_at(matched[0]);
                let mut same_ref = true;
                let mut mi = 1usize;
                while mi < matched_count {
                    let mm = self.cpp.member_at(matched[mi]);
                    if mm.references != first_m.references || mm.reads != first_m.reads {
                        same_ref = false;
                        break;
                    }
                    mi += 1;
                }
                if same_ref {
                    line.put(b"(overload \"");
                    line.put(self.cpp.class_at(base).name());
                    line.put(b"\"");
                    let mut mj = 0usize;
                    while mj < matched_count {
                        self.cpp.mark_member_used(matched[mj]);
                        line.put(b" ");
                        line.put(self.cpp.member_at(matched[mj]).mangled());
                        mj += 1;
                    }
                    line.put(b")");
                    base_refs = first_m.references;
                    base_reads = first_m.reads;
                    emitted_base = true;
                }
            }
            if !emitted_base && picked != NONE {
                self.cpp.mark_member_used(picked);
                let cm = self.cpp.member_at(picked);
                line.put(cm.mangled());
                base_refs = cm.references;
                base_reads = cm.reads;
                emitted_base = true;
            }
        }
        if !emitted_base {
            self.constructor_name(system, base, line)?;
        }
        line.put(b" (addr-of ");
        let mut pi = 0usize;
        while pi < path_len {
            line.put(b"(field ");
            pi += 1;
        }
        line.put(b"(deref this)");
        let mut cur_cls = c;
        let mut pj = 0usize;
        while pj < path_len {
            let cl = self.cpp.class_at(cur_cls);
            line.put(b" ");
            super::support::put_base_field_name(&cl, path[pj], line);
            line.put(b")");
            cur_cls = if cl.base_count > 0 {
                cl.bases[path[pj]]
            } else {
                cl.base
            };
            pj += 1;
        }
        line.put(b")");
        if base_has_args {
            line.put(b" ");
            if base_ctor == NONE && base_refs & 1 != 0 {
                line.put(if base_reads & 1 != 0 {
                    b"(borrow "
                } else {
                    b"(borrow-mut "
                });
                self.cpp_get(system, base_args, line)?;
                line.put(b")");
            } else {
                self.cpp_get(system, base_args, line)?;
            }
            if default_sig.1 > default_sig.0 {
                let _ = self.cpp_defaults_into(system, default_sig, base_arg_count, line)?;
            }
        }
        line.put(b")");
        Ok(())
    }

    #[allow(dead_code)]
    fn field_class(&self, c: usize, f: usize) -> usize {
        let c16 = super::state::idx_u16(c);
        let mut i = 0;
        let mut k = 0;
        while i < self.cpp.member_count {
            if i < super::state::HASH_CAP && self.cpp.member_class[i] != c16 {
                i += 1;
                continue;
            }
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field {
                if k == f {
                    return if m.field_reach == Reach::Value {
                        m.field_class
                    } else {
                        NONE
                    };
                }
                k += 1;
            }
            i += 1;
        }
        NONE
    }

    fn field_number(&self, c: usize, name: &[u8]) -> usize {
        let c16 = super::state::idx_u16(c);
        let mut i = 0;
        let mut f = 0;
        while i < self.cpp.member_count {
            if i < super::state::HASH_CAP && self.cpp.member_class[i] != c16 {
                i += 1;
                continue;
            }
            let m = self.cpp.member_at(i);
            if m.class == c && m.role == Role::Field {
                if m.name() == name {
                    return f;
                }
                f += 1;
            }
            i += 1;
        }
        NONE
    }

    fn friend_declaration(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        self.advance(system)?;
        let start = self.cpp_record(system)?;
        let mut depth = 0usize;
        let mut is_inline_def = false;
        let mut fname = Line::new();
        let mut saw_key = false;
        loop {
            if self.t.kind == Kind::End {
                let _ = self.cpp_stop();
                return Err(self.expected(b"`;` ending a friend declaration"));
            }
            if depth == 0 && self.is(b";") {
                self.advance(system)?;
                break;
            }
            if depth == 0 && self.is(b"{") {
                is_inline_def = true;
                self.skip_balanced(system)?;
                break;
            }
            if depth == 0 {
                if self.cpp_is(b"class")
                    || self.is_keyword(Keyword::Struct)
                    || self.is_keyword(Keyword::Union)
                {
                    saw_key = true;
                } else if self.is_name() {
                    let (w, k) = self.cpp_word();
                    let kw = &w[..k];
                    let skip_kw = kw == b"constexpr"
                        || kw == b"consteval"
                        || kw == b"inline"
                        || kw == b"static"
                        || kw == b"const"
                        || kw == b"virtual";
                    if !skip_kw && (saw_key || fname.length == 0) {
                        fname.clear();
                        fname.put(kw);
                        saw_key = false;
                    }
                }
            }
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = depth.saturating_sub(1);
            }
            self.advance(system)?;
        }
        let range = self.cpp_range(start);
        if fname.length > 0 && c != NONE {
            let mut cl = self.cpp.class_at(c);
            let mut existing = Line::new();
            if cl.friends.1 > cl.friends.0 {
                self.cpp_get(system, cl.friends, &mut existing)?;
                existing.put(b" ");
            }
            existing.put(fname.get());
            if !existing.overflow {
                cl.friends = self.cpp_put(system, existing.get())?;
                self.cpp.set_class(c, &cl);
            }
        }
        if is_inline_def
            && !self.cpp.dependent
            && !self.cpp.generic
            && c != NONE
            && self.cpp.pending_friend_count < self.cpp.pending_friends.len()
        {
            let n = self.cpp.pending_friend_count;
            self.cpp.pending_friends[n] = (c, (range.start, range.end));
            self.cpp.pending_friend_count = n + 1;
        }
        Ok(())
    }

    fn is_static_member_template_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let mut found = false;
        let mut depth = 0u32;
        let mut seen = 0u32;
        while self.t.kind != Kind::End && seen < 256 {
            seen += 1;
            if depth == 0 {
                if self.is_keyword(Keyword::Static) {
                    found = true;
                    break;
                }
                if self.is(b"{") || self.is(b";") || self.is(b"=") {
                    break;
                }
                if self.is(b"(") {
                    depth = 1;
                    self.advance(system)?;
                    continue;
                }
                if self.is(b"[[") {
                    depth = 2;
                    self.advance(system)?;
                    continue;
                }
                if self.is(b"[") {
                    depth = 1;
                    self.advance(system)?;
                    continue;
                }
            } else if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"]]") {
                depth = depth.saturating_sub(2);
            } else if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                depth += 1;
            } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                depth = depth.saturating_sub(1);
            }
            self.advance(system)?;
        }
        let r = self.cpp_range(start);
        self.cpp_replay(system, r.start, r.end, NONE)?;
        Ok(found)
    }

    fn lift_hoisted_anon_fields(
        &mut self,
        system: &mut System,
        c: usize,
        ty_name: &[u8],
        hbuf: &[u8],
        tok: Token,
        depth: usize,
    ) -> Result<(), Error> {
        if depth >= 8 {
            return Ok(());
        }
        let mut needle = Line::new();
        needle.put(b" ");
        needle.put(ty_name);
        needle.put(b" ");
        let pos = match super::declarations::find(hbuf, needle.get()) {
            Some(p) => p,
            None => return Ok(()),
        };
        let mut scan = pos + needle.length;
        while scan < hbuf.len() && hbuf[scan] == b' ' {
            scan += 1;
        }
        if scan < hbuf.len() && hbuf[scan] == b'{' {
            let mut md = 0u32;
            while scan < hbuf.len() {
                if hbuf[scan] == b'{' {
                    md += 1;
                } else if hbuf[scan] == b'}' {
                    md = md.saturating_sub(1);
                    if md == 0 {
                        scan += 1;
                        break;
                    }
                }
                scan += 1;
            }
            while scan < hbuf.len() && hbuf[scan] == b' ' {
                scan += 1;
            }
        }
        if scan >= hbuf.len() || hbuf[scan] != b'[' {
            return Ok(());
        }
        let list_start = scan;
        let mut bdepth = 0u32;
        let mut list_end = list_start;
        let mut bi = list_start;
        while bi < hbuf.len() {
            if hbuf[bi] == b'[' {
                bdepth += 1;
            } else if hbuf[bi] == b']' {
                bdepth = bdepth.saturating_sub(1);
                if bdepth == 0 {
                    list_end = bi;
                    break;
                }
            }
            bi += 1;
        }
        let mut l = Lisp::new();
        if list_end <= list_start {
            return Ok(());
        }
        let vec_n = match l.read(&hbuf[list_start..=list_end]) {
            Some(v) => v,
            None => return Ok(()),
        };
        let mut ch = l.first(vec_n);
        while ch != NIL {
            let fname = l.bytes(ch);
            let fty = l.next(ch);
            if fty == NIL {
                break;
            }
            let mut next_ch = l.next(fty);
            if next_ch != NIL && l.shape(next_ch) == super::lisp::Shape::Map {
                next_ch = l.next(next_ch);
            }
            if fname == b"_" {
                let sub_ty = l.bytes(fty);
                let sub_c = self.cpp.class(sub_ty);
                if sub_c != NONE {
                    let mc = self.cpp.member_count;
                    let mut mi = 0;
                    while mi < mc {
                        let am = self.cpp.member_at(mi);
                        if am.class == sub_c && am.role == Role::Field {
                            let sname = am.name();
                            if sname != b"_" && sname.len() <= super::state::NAME {
                                let mut pm = Member::new();
                                pm.role = Role::Field;
                                pm.defaulted = true;
                                pm.signature = am.signature;
                                pm.field_class = am.field_class;
                                pm.field_reach = am.field_reach;
                                let mut pname = Name::new();
                                pname.token = tok;
                                pname.text[..sname.len()].copy_from_slice(sname);
                                pname.length = sname.len();
                                pname.given = true;
                                self.add_member(c, pm, &pname)?;
                            }
                        }
                        mi += 1;
                    }
                } else {
                    self.lift_hoisted_anon_fields(system, c, sub_ty, hbuf, tok, depth + 1)?;
                }
            } else if fname.len() <= super::state::NAME {
                let mut pm = Member::new();
                pm.role = Role::Field;
                pm.defaulted = true;
                pm.signature = self.cpp_put(system, l.bytes(fty))?;
                let (fc, fr) = self.cpp_reach(&l, fty);
                pm.field_class = fc;
                pm.field_reach = fr;
                let mut pname = Name::new();
                pname.token = tok;
                pname.text[..fname.len()].copy_from_slice(fname);
                pname.length = fname.len();
                pname.given = true;
                self.add_member(c, pm, &pname)?;
            }
            ch = next_ch;
        }
        Ok(())
    }

    fn made_constructor(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let mut line = Line::new();
        line.put(b"(defn ");
        self.constructor_name(system, c, &mut line)?;
        line.put(b" [this ");
        self.this_type(c, false, &mut line);
        line.put(INITIALIZES);
        line.put(b"] void (begin");
        self.write(system, line.get())?;
        self.constructor_initializers(system, c, false)?;
        self.write(system, b"))\n")?;
        self.flush(system)
    }

    fn made_destructor(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let mut line = Line::new();
        line.put(b"(defn ");
        self.destructor_name(c, &mut line);
        line.put(b" [this ");
        self.this_type(c, false, &mut line);
        line.put(ONE);
        line.put(b"] void (begin");
        self.destroy_parts(c, &mut line);
        line.put(b"))\n");
        self.write(system, line.get())?;
        self.flush(system)
    }

    pub(crate) fn mangle_member(
        &mut self,
        system: &mut System,
        c: usize,
        m: &mut Member,
        name: &[u8],
        at: &Token,
    ) -> Result<(), Error> {
        let mut line = Line::new();
        self.cpp_get(system, m.signature, &mut line)?;
        let mut l = Lisp::new();
        let form = match l.read(line.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = fn_parameters(&l, form);
        let mut g = Mangler::new();
        let mut p = 0;
        while self.cpp.dependent && p < self.cpp.declaring_count {
            let mut spelled = [0u8; 64];
            let k = self
                .pp
                .spelling(system, self.cpp.declaring[p], &mut spelled)?;
            g.parameter(&spelled[..if k < 64 { k } else { 64 }]);
            p += 1;
        }
        let t = self.cpp.typedefs();
        let class = self.cpp.class_at(c);
        let special = m.role == Role::Constructor || m.role == Role::Destructor;
        g.method(
            class.lisp(),
            name,
            special,
            m.constant,
            m.volatile_,
            m.ref_qual,
            &l,
            params,
            &t,
        );
        if g.unknown || g.out.overflow {
            return Err(Error::at(
                b"X005",
                at,
                &[
                    b"a parameter type of `",
                    name,
                    b"` cannot be mangled in the covered C++ subset",
                ],
            ));
        }
        if self.cpp.dependent && super::generic::is_generic_class(class.lisp()) {
            let mut dotted = Line::new();
            match m.role {
                Role::Constructor => {
                    self.generic_special(c, b"", &mut dotted);
                }
                Role::Destructor => {
                    self.generic_special(c, b"~", &mut dotted);
                }
                _ => {
                    dotted.put(class.lisp());
                    dotted.put(b".");
                    if name.starts_with(b"operator ") {
                        dotted.put(b"operator-");
                        dotted.put(&name[9..]);
                    } else {
                        dotted.put(name);
                    }
                }
            }
            if dotted.overflow {
                return Err(self.cpp_long());
            }
            keep(&mut m.mangled, &mut m.mangled_length, dotted.get());
        } else {
            keep(&mut m.mangled, &mut m.mangled_length, g.out.get());
        }
        let (r, w) = super::support::references(&l, params);
        m.references = r;
        m.reads = w;
        m.classes = self.parameter_classes(&l, params);
        let mut lease = Line::new();
        let copies = self.by_value_leases(&l, params, &mut lease);
        if copies != 0 {
            if lease.overflow {
                return Err(self.cpp_long());
            }
            super::temporaries::mark_copies(&mut m.classes, copies);
            m.signature = self.cpp_put(system, lease.get())?;
        }
        Ok(())
    }

    fn member_alias(&mut self, system: &mut System) -> Result<(), Error> {
        let c = self.cpp.member_typedef;
        self.advance(system)?;
        if self.is_keyword(Keyword::Enum) {
            self.advance(system)?;
            while !self.is(b";") && self.t.kind != Kind::End {
                self.advance(system)?;
            }
            return self.expect(system, b";");
        }
        let typename_ = self.cpp_is(b"typename");
        if typename_ {
            self.advance(system)?;
        }
        if !self.is_name() && !self.is(b":") {
            return Err(self.expected(b"a name after `using`"));
        }
        let at = self.t;
        let mut w = [0u8; 256];
        let mut k = 0usize;
        if self.is_name() {
            let (ww, kk) = self.cpp_word();
            w[..kk].copy_from_slice(&ww[..kk]);
            k = kk;
            self.advance(system)?;
        }
        self.cpp_class_attributes(system)?;
        if !typename_ && self.is(b"=") {
            self.advance(system)?;
            let start = self.mark();
            self.type_name(system)?;
            let end = self.mark();
            self.cpp_typedef(system, &w[..k], &at, start, end)?;
            return self.expect(system, b";");
        }
        if self.is(b"<") {
            self.skip_angles(system)?;
        }
        let mut base = if k > 0 {
            self.cpp_class_or_typedef(&w[..k])
        } else {
            NONE
        };
        let mut prev_part = Line::new();
        prev_part.put(&w[..k]);
        let mut last = Line::new();
        while self.is(b":") {
            self.advance(system)?;
            self.expect(system, b":")?;
            if last.length > 0 {
                prev_part.clear();
                prev_part.put(last.get());
            }
            last.clear();
            if self.cpp_is(b"operator") {
                self.advance(system)?;
                self.operator_name(system, &mut last)?;
            } else if self.is_name() {
                let (mw, mk) = self.cpp_word();
                last.put(&mw[..mk]);
                self.advance(system)?;
                if self.is(b"<") {
                    self.skip_angles(system)?;
                }
                if self.is(b":") {
                    let next_c = self.cpp_class_or_typedef(last.get());
                    if next_c != NONE {
                        base = next_c;
                    }
                }
            } else {
                break;
            }
        }
        let same_as_prev = last.length > 0 && prev_part.length > 0 && last.get() == prev_part.get();
        if same_as_prev
            && c != NONE
            && self.cpp.class_at(c).base != NONE
            && (base == NONE
                || (base != self.cpp.class_at(c).base && self.base_steps(c, base) == 0))
        {
            base = self.cpp.class_at(c).base;
        }
        if c != NONE && base != NONE && last.length > 0 {
            let td = self.cpp.member_typedef_of(base, last.get());
            if td != NONE {
                let mut ty = [0u8; super::state::TYPE];
                let tn = self.cpp.typedef_type(td, &mut ty);
                let tm = self.mark();
                self.write(system, &ty[..tn])?;
                let te = self.mark();
                self.cpp_typedef(system, last.get(), &at, tm, te)?;
                self.out.truncate(tm);
            }
            let bname = self.cpp.class_at(base);
            if (last.get() == bname.name() || same_as_prev)
                && (bname.construct || bname.constructor != NONE)
            {
                let mut cl = self.cpp.class_at(c);
                cl.construct = true;
                self.cpp.set_class(c, &cl);
                let mut bi = 0usize;
                let total = self.cpp.member_count;
                while bi < total {
                    let bm = self.cpp.member_at(bi);
                    let is_copy_or_move = bm.classes[0] != super::state::NO_PARAM && {
                        let p0 = (bm.classes[0] & 0x00ff_ffff) as usize;
                        p0 == base || self.base_steps(base, p0) > 0
                    };
                    let eligible = bm.class == base
                        && bm.role == Role::Constructor
                        && bm.template == NONE
                        && bm.instance == NONE
                        && !bm.deleted
                        && !is_copy_or_move;
                    let has_params = if eligible {
                        let mut bsig = Line::new();
                        let _ = self.cpp_get(system, bm.signature, &mut bsig);
                        let mut bl = Lisp::new();
                        if let Some(f) = bl.read(bsig.get()) {
                            let ps = fn_parameters(&bl, f);
                            if ps != NIL {
                                let p0 = bl.first(ps);
                                if p0 != NIL && bl.bytes(p0) == b"this" {
                                    let (_, after_this) = super::lisp::parameter(&bl, p0);
                                    after_this != NIL
                                } else {
                                    p0 != NIL
                                }
                            } else {
                                false
                            }
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if eligible
                        && (!bm.defaulted || !has_params)
                        && (has_params || self.cpp.class_at(c).constructor == NONE)
                    {
                        let mut cm = bm;
                        cm.class = c;
                        cm.body = (0, 0);
                        cm.used = false;
                        cm.written = false;
                        cm.deferred = false;
                        cm.defaulted = false;
                        cm.inherited = bi;
                        self.mangle_member(system, c, &mut cm, b"C1", &at)?;
                        let mut cname = Name::new();
                        cname.token = at;
                        self.add_member(c, cm, &cname)?;
                        let idx = self.cpp.member_count - 1;
                        if idx < super::state::HASH_CAP {
                            self.cpp.member_inherited[idx] = super::state::idx_u16(bi);
                        }
                        let mut cl2 = self.cpp.class_at(c);
                        if !has_params || cl2.constructor == NONE {
                            cl2.constructor = idx;
                        }
                        cl2.construct = true;
                        self.cpp.set_class(c, &cl2);
                    }
                    bi += 1;
                }
            }
        }
        while !self.is(b";") && self.t.kind != Kind::End {
            self.advance(system)?;
        }
        self.expect(system, b";")
    }

    fn member_declaration_inner(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        if self.is(b";") {
            return self.advance(system);
        }
        if self.cpp_is(b"public") || self.cpp_is(b"protected") || self.cpp_is(b"private") {
            self.advance(system)?;
            return self.expect(system, b":");
        }
        if self.is(b"~") {
            return self.destructor_declaration(system, c, false);
        }
        let mut virtual_ = false;
        let mut mutable_ = false;
        let mut no_unique_address = false;
        let mut explicit_ = false;
        self.cpp.member_always_inline = false;
        loop {
            if self.is_keyword(Keyword::Alignas) {
                self.advance(system)?;
                if self.is(b"(") {
                    self.advance(system)?;
                    let start = self.cpp_record(system)?;
                    let mut depth = 1u32;
                    while self.t.kind != Kind::End && depth > 0 {
                        if self.is(b"(") {
                            depth += 1;
                        } else if self.is(b")") {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        self.advance(system)?;
                    }
                    let range = self.cpp_range(start);
                    if self.is(b")") {
                        self.advance(system)?;
                    }
                    if let Some(a) = self.cpp_eval_alignas(system, range, self.cpp.instance)? {
                        let mut cl = self.cpp.class_at(c);
                        if a > cl.align {
                            cl.align = a;
                            self.cpp.set_class(c, &cl);
                        }
                    }
                }
                continue;
            }
            if self.starts_attribute() {
                if self.cpp_member_attributes(system)? {
                    no_unique_address = true;
                }
                continue;
            }
            if self.cpp_is(b"virtual") {
                virtual_ = true;
            } else if self.cpp_is(b"mutable") {
                mutable_ = true;
            } else if self.cpp_is(b"explicit") {
                explicit_ = true;
                self.advance(system)?;
                if self.is(b"(") {
                    self.skip_balanced(system)?;
                }
                continue;
            } else if self.cpp_is(b"constexpr") {
                self.cpp.evaluation.specifier = super::evaluate::CONSTEXPR;
            } else if self.cpp_is(b"consteval") {
                self.cpp.evaluation.specifier = super::evaluate::CONSTEVAL;
            } else if self.cpp_is(b"constinit") {
                self.cpp.evaluation.specifier = super::evaluate::CONSTINIT;
            } else if !self.is_keyword(Keyword::Inline) {
                break;
            }
            self.advance(system)?;
        }
        if self.is(b"~") {
            return self.destructor_declaration(system, c, virtual_);
        }
        if self.cpp_is(b"operator") {
            return self.conversion_declaration(system, c, virtual_);
        }
        if self.is_keyword(Keyword::Static) {
            return self.static_member(system, c);
        }
        if self.is_keyword(Keyword::Typedef) || self.cpp_is(b"using") {
            return self.member_typedef(system, c);
        }
        if self.t.kind == Kind::Identifier {
            let (w, n) = self.cpp_word();
            if &w[..n] == b"static_assert" {
                return self.static_assertion(system, true);
            }
            if &w[..n] == b"friend" {
                return self.friend_declaration(system, c);
            }
            if let Some(what) = super::dialect::not_covered(&w[..n]) {
                return Err(self.cpp_not_covered(what));
            }
            if &w[..n] == b"template" {
                return self.member_template(system, c);
            }
        }
        if !self.cpp.generic && self.cpp_abbreviated_ahead(system)? {
            return self.abbreviated_member_template(system, c);
        }
        if (self.cpp_is(b"class")
            || self.is_keyword(Keyword::Struct)
            || self.is_keyword(Keyword::Union))
            && self.nested_class_ahead(system)?
        {
            let m = self.mark();
            self.class_specifier(system)?;
            if self.cpp.dependent || self.cpp.generic {
                self.out.truncate(m);
                return Ok(());
            }
            return self.hoist(system, m);
        }
        let mut s = Specifiers::new(self.mark());
        if self.cpp_is(b"class") {
            let anon_c = self.cpp.class_count;
            let a0 = self.mark();
            self.cpp.class_in_declaration = true;
            let read = self.class_specifier(system);
            self.cpp.class_in_declaration = false;
            read?;
            if self.cpp.dependent || self.cpp.generic {
                self.out.truncate(a0);
            } else {
                self.hoist(system, a0)?;
            }
            if anon_c < self.cpp.class_count {
                let ak = self.cpp.class_at(anon_c);
                s.type_start = self.mark();
                self.write(system, ak.lisp())?;
                s.end = self.mark();
                s.written = true;
                s.any = true;
                s.anonymous = true;
            }
        }
        if !s.written
            && (self.t.kind == Kind::TypedefName || self.t.kind == Kind::Identifier)
            && self.text() == self.cpp.class_at(c).name()
        {
            let token = self.t;
            self.advance(system)?;
            if self.is(b"(") {
                return self.constructor_declaration(system, c, token);
            }
            if self.is(b":") {
                self.advance(system)?;
                self.expect(system, b":")?;
                self.cpp_own_member_type(system, c)?;
            } else {
                let t = self.cpp.class_at(c).template;
                if t != NONE && self.is(b"<") && self.cpp.generic {
                    let before = self.mark();
                    self.generic_template_type(system, &mut s, t, &token, before)?;
                } else {
                    let named = if t != NONE && self.is(b"<") {
                        self.template_id(system, t, &token)?
                    } else {
                        c
                    };
                    let name = self.cpp.class_at(named);
                    self.write(system, name.lisp())?;
                }
            }
            s.written = true;
            s.any = true;
        }
        let enum_ = self.is_keyword(Keyword::Enum);
        let hoisted0 = self.hoisted.length();
        let owner = self.cpp.enum_owner;
        self.cpp.enum_owner = if enum_ { c } else { NONE };
        let read = self.declaration_specifiers(system, &mut s);
        self.cpp.enum_owner = owner;
        read?;
        if enum_ && self.is(b";") {
            self.out.truncate(s.start);
            return self.advance(system);
        }
        if s.typedef {
            return Err(self.cpp_not_covered(b"member typedefs after other specifiers"));
        }
        if s.type_start > s.start {
            let mut line = Line::new();
            self.cpp_copy(system, s.start, s.type_start, &mut line)?;
            if super::declarations::find(line.get(), b":static").is_some() {
                return Err(self.cpp_not_covered(b"static members"));
            }
        }
        if s.anonymous && self.is(b";") {
            let mut ty_line = Line::new();
            self.cpp_copy(system, s.type_start, s.end, &mut ty_line)?;
            let ty = self.cpp_put(system, ty_line.get())?;
            self.out.truncate(s.start);
            let tok = self.t;
            self.advance(system)?;
            let mut m = Member::new();
            m.role = Role::Field;
            m.signature = ty;
            let mut aname = Name::new();
            aname.token = tok;
            aname.text[0] = b'_';
            aname.length = 1;
            aname.given = true;
            self.add_member(c, m, &aname)?;
            let anon_c = self.cpp.class(ty_line.get());
            if anon_c != NONE {
                let mc = self.cpp.member_count;
                let mut mi = 0;
                while mi < mc {
                    let am = self.cpp.member_at(mi);
                    if am.class == anon_c && am.role == Role::Field {
                        let fname = am.name();
                        if fname != b"_" && fname.len() <= super::state::NAME {
                            let mut pm = Member::new();
                            pm.role = Role::Field;
                            pm.defaulted = true;
                            pm.signature = am.signature;
                            pm.field_class = am.field_class;
                            pm.field_reach = am.field_reach;
                            let mut pname = Name::new();
                            pname.token = tok;
                            pname.text[..fname.len()].copy_from_slice(fname);
                            pname.length = fname.len();
                            pname.given = true;
                            self.add_member(c, pm, &pname)?;
                        }
                    }
                    mi += 1;
                }
            } else {
                let hlen = self.hoisted.length();
                let scan_from = hlen.saturating_sub(4096);
                let mut hbuf = [0u8; 4096];
                let hn = (hlen - scan_from) as usize;
                if hn > 0 {
                    self.hoisted.copy(system, scan_from, &mut hbuf[..hn])?;
                    self.lift_hoisted_anon_fields(system, c, ty_line.get(), &hbuf[..hn], tok, 0)?;
                }
            }
            if self.cpp.generic || self.cpp.dependent {
                self.hoisted.truncate(hoisted0);
            }
            return Ok(());
        }
        self.member_rest_flags(
            system,
            c,
            &s,
            virtual_,
            mutable_,
            no_unique_address,
            explicit_,
        )
    }

    fn member_declarator_flags(
        &mut self,
        system: &mut System,
        c: usize,
        s: &Specifiers,
        virtual_: bool,
        mutable_: bool,
        no_unique_address: bool,
        explicit_: bool,
    ) -> Result<bool, Error> {
        self.cpp.deducing_this = false;
        if !self.cpp.generic {
            self.cpp.trailing = Range::new();
        }
        let cm = self.mark();
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - cm;
        let mut name = Name::new();
        self.cpp.saw_noexcept = false;
        self.declarator(system, cm, n, &mut name)?;
        let explicit_this = self.cpp.deducing_this;
        self.cpp.deducing_this = false;
        if !name.given {
            return Err(self.expected(b"a member name"));
        }
        self.cpp_class_attributes(system)?;
        let mut bit_width: u8 = 0;
        if self.is(b":") {
            self.advance(system)?;
            let bf_start = self.cpp_record(system)?;
            let mut depth = 0u32;
            while self.t.kind != Kind::End {
                if depth == 0 && (self.is(b";") || self.is(b",") || self.is(b"=") || self.is(b"{"))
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
            let bf_range = self.cpp_range(bf_start);
            if let Ok(Some(val)) = self.cpp_evaluate(system, bf_range) {
                if val.v == 0 {
                    bit_width = 255;
                } else if val.v > 0 && val.v <= 128 {
                    bit_width = val.v as u8;
                }
            }
        }
        self.cpp_qualified(system, &name)?;
        let mut head = [0u8; 4];
        self.out.copy(system, cm, &mut head)?;
        if &head != b"(fn " {
            let mut dmi = super::state::Range { start: 0, end: 0 };
            if self.is(b"=") {
                self.advance(system)?;
                if self.is(b"{") {
                    self.advance(system)?;
                    if self.is(b"}") {
                        dmi = super::state::Range { start: 1, end: 0 };
                        self.advance(system)?;
                    } else {
                        let start = self.cpp_record(system)?;
                        let mut depth = 1u32;
                        while self.t.kind != Kind::End && depth > 0 {
                            if self.is(b"{") {
                                depth += 1;
                            } else if self.is(b"}") {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                            }
                            self.advance(system)?;
                        }
                        dmi = self.cpp_range(start);
                        if self.is(b"}") {
                            self.advance(system)?;
                        }
                    }
                } else {
                    let start = self.cpp_record(system)?;
                    let mut depth = 0u32;
                    while self.t.kind != Kind::End {
                        if depth == 0 && (self.is(b";") || self.is(b",")) {
                            break;
                        }
                        if self.is(b"(") || self.is(b"[") || self.is(b"{") {
                            depth += 1;
                        } else if self.is(b")") || self.is(b"]") || self.is(b"}") {
                            depth = depth.saturating_sub(1);
                        }
                        self.advance(system)?;
                    }
                    dmi = self.cpp_range(start);
                }
            } else if self.is(b"{") {
                self.advance(system)?;
                if self.is(b"}") {
                    dmi = super::state::Range { start: 1, end: 0 };
                    self.advance(system)?;
                } else {
                    let start = self.cpp_record(system)?;
                    let mut depth = 1u32;
                    while self.t.kind != Kind::End && depth > 0 {
                        if self.is(b"{") {
                            depth += 1;
                        } else if self.is(b"}") {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        self.advance(system)?;
                    }
                    dmi = self.cpp_range(start);
                    if self.is(b"}") {
                        self.advance(system)?;
                    }
                }
            }
            let ty = self.cpp_keep(system, cm)?;
            let mut m = Member::new();
            m.role = Role::Field;
            m.signature = ty;
            m.body = (dmi.start, dmi.end);
            m.instance = if dmi.end > dmi.start {
                self.cpp.instance
            } else {
                NONE
            };
            m.mutable_ = mutable_;
            m.no_unique_address = no_unique_address;
            let mut line = Line::new();
            self.cpp_get(system, ty, &mut line)?;
            let mut l = Lisp::new();
            if let Some(t) = l.read(line.get()) {
                let (fc, fr) = self.cpp_reach(&l, t);
                m.field_class = fc;
                m.field_reach = fr;
                if fr == Reach::Value && fc == c {
                    return Err(Error::at(
                        b"X006",
                        &name.token,
                        &[b"field `", name.spelling(), b"` has incomplete type"],
                    ));
                }
            }
            self.add_member(c, m, &name)?;
            let mk = self.cpp.member_count - 1;
            if mk < super::state::HASH_CAP {
                self.cpp.member_bits[mk] = bit_width;
            }
            return Ok(false);
        }
        let mut m = Member::new();
        m.role = Role::Method;
        m.virtual_ = virtual_;
        m.explicit_ = explicit_;
        m.explicit_this = explicit_this;
        m.noexcept_ = self.cpp.saw_noexcept;
        self.cpp.saw_noexcept = false;
        m.constexpr_ = self.cpp.evaluation.specifier == super::evaluate::CONSTEXPR
            || self.cpp.evaluation.specifier == super::evaluate::CONSTEVAL;
        m.always_inline = self.cpp.member_always_inline;
        self.function_tail(system, &mut m)?;
        m.signature = self.cpp_keep(system, cm)?;
        if !self.cpp.generic {
            let mut sig_check = Line::new();
            self.cpp_get(system, m.signature, &mut sig_check)?;
            let sb = sig_check.get();
            if let Some(lbr) = super::declarations::find(sb, b"[")
                && let Some(rbr) = super::declarations::find(&sb[lbr..], b"]")
                && super::declarations::find(&sb[lbr..lbr + rbr], b"__auto_type").is_some()
            {
                return Err(self.cpp_not_covered(
                    b"an abbreviated member function template (`auto` parameter)",
                ));
            }
        }
        self.mangle_member(system, c, &mut m, name.spelling(), &name.token)?;
        if self.is(b"=") {
            self.advance(system)?;
            if self.is_keyword(Keyword::Default) {
                m.defaulted = true;
                self.advance(system)?;
            } else if self.cpp_is(b"delete") {
                m.deleted = true;
                self.advance(system)?;
            } else {
                if self.t.kind != Kind::Number || self.text() != b"0" {
                    return Err(self.expected(b"`0`, `default`, or `delete`"));
                }
                m.pure = true;
                self.advance(system)?;
            }
        }
        self.add_member(c, m, &name)?;
        Ok(true)
    }

    fn member_rest(
        &mut self,
        system: &mut System,
        c: usize,
        s: &Specifiers,
        virtual_: bool,
    ) -> Result<(), Error> {
        self.member_rest_flags(system, c, s, virtual_, false, false, false)
    }

    fn member_rest_flags(
        &mut self,
        system: &mut System,
        c: usize,
        s: &Specifiers,
        virtual_: bool,
        mutable_: bool,
        no_unique_address: bool,
        explicit_: bool,
    ) -> Result<(), Error> {
        let method = self.member_declarator_flags(
            system,
            c,
            s,
            virtual_,
            mutable_,
            no_unique_address,
            explicit_,
        )?;
        if method && self.is(b"{") {
            self.out.truncate(s.start);
            let k = self.cpp.member_count - 1;
            let mut m = self.cpp.member_at(k);
            self.function_body(system, &mut m)?;
            self.cpp.set_member(k, &m);
            return Ok(());
        }
        while self.is(b",") {
            self.advance(system)?;
            self.member_declarator_flags(
                system,
                c,
                s,
                virtual_,
                mutable_,
                no_unique_address,
                explicit_,
            )?;
        }
        self.out.truncate(s.start);
        self.expect(system, b";")
    }

    pub(crate) fn member_this(&self, c: usize, m: usize, line: &mut Line) {
        if m == NONE || !self.cpp.member_at(m).volatile_ {
            let constant = m != NONE && self.cpp.member_at(m).constant;
            self.this_type(c, constant, line);
            return;
        }
        line.put(b"(ptr (volatile ");
        if self.cpp.member_at(m).constant {
            line.put(b"(const ");
        }
        line.put(self.cpp.class_at(c).lisp());
        if self.cpp.member_at(m).constant {
            line.put(b")");
        }
        line.put(b"))");
    }

    fn member_typedef(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let m = self.mark();
        let outer = self.cpp.member_typedef;
        self.cpp.member_typedef = c;
        let r = if self.cpp_is(b"using") {
            self.member_alias(system)
        } else {
            self.declaration(system)
        };
        self.cpp.member_typedef = outer;
        r?;
        self.out.truncate(m);
        Ok(())
    }

    fn method_body_in_scope(
        &mut self,
        system: &mut System,
        c: usize,
        member: &Member,
        l: &Lisp,
        params: usize,
        result: usize,
    ) -> Result<(), Error> {
        self.cpp_parameters(system, l, params, result)?;
        self.cpp_replay(system, member.body.0, member.body.1, member.instance)?;
        match member.role {
            Role::Constructor => {
                self.write(system, b"(begin")?;
                self.constructor_initializers(system, c, true)?;
                self.write(system, b"\n")?;
                self.compound_statement(system)?;
                self.write(system, b")")
            }
            Role::Destructor => {
                self.write(system, b"(begin")?;
                if self.cpp.class_at(c).polymorphic {
                    let mut set = Line::new();
                    self.set_vptr(c, &mut set);
                    self.write(system, set.get())?;
                }
                self.write(system, b"\n")?;
                self.compound_statement(system)?;
                let mut tail = Line::new();
                self.destroy_parts(c, &mut tail);
                self.write(system, tail.get())?;
                self.write(system, b")")
            }
            _ => self.compound_statement(system),
        }
    }

    pub(crate) fn method_definition(&mut self, system: &mut System, m: usize) -> Result<(), Error> {
        let member = self.cpp.member_at(m);
        let c = member.class;
        self.method_head(system, m, b"(defn ")?;
        self.write(system, b" ")?;
        let outer_class = self.cpp.class;
        let outer_method = self.cpp.method;
        self.cpp.class = c;
        self.cpp.method = m;
        let mut line = Line::new();
        self.cpp_get(system, member.signature, &mut line)?;
        let mut l = Lisp::new();
        let form = match l.read(line.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = fn_parameters(&l, form);
        let result = if params == NIL { NIL } else { l.next(params) };
        let is_auto_ret =
            result != NIL && super::declarations::find(l.bytes(result), b"__auto_type").is_some();
        let body_start = self.mark();
        self.scope.enter(&self.t)?;
        let body_res = self.method_body_in_scope(system, c, &member, &l, params, result);
        if body_res.is_ok() && is_auto_ret {
            let body_end = self.mark();
            let mut deduced = Line::new();
            let mut saw_value_return = false;
            let mut scan = body_start;
            let mut defn_depth = 0u32;
            let mut in_str = false;
            let mut in_comment = false;
            let mut chunk = [0u8; 512];
            while scan < body_end && deduced.length == 0 {
                let want = ((body_end - scan) as usize).min(chunk.len());
                let n = self.out.copy(system, scan, &mut chunk[..want]).unwrap_or(0);
                if n == 0 {
                    break;
                }
                let mut pos = 0usize;
                while pos < n {
                    let ch = chunk[pos];
                    if in_comment {
                        if ch == b'\n' {
                            in_comment = false;
                        }
                        pos += 1;
                        continue;
                    }
                    if in_str {
                        if ch == b'\\' {
                            if pos + 1 >= n && scan + (n as u64) < body_end {
                                break;
                            }
                            pos = (pos + 2).min(n);
                            continue;
                        }
                        if ch == b'"' {
                            in_str = false;
                        }
                        pos += 1;
                        continue;
                    }
                    if ch == b';' {
                        in_comment = true;
                        pos += 1;
                        continue;
                    }
                    if ch == b'"' {
                        in_str = true;
                        pos += 1;
                        continue;
                    }
                    if defn_depth > 0 {
                        if ch == b'(' || ch == b'[' || ch == b'{' {
                            defn_depth += 1;
                        } else if ch == b')' || ch == b']' || ch == b'}' {
                            defn_depth -= 1;
                        }
                        pos += 1;
                        continue;
                    }
                    if ch == b'(' {
                        if pos + 8 > n && scan + (n as u64) < body_end {
                            break;
                        }
                        if pos + 6 <= n && &chunk[pos..pos + 6] == b"(defn " {
                            defn_depth = 1;
                            pos += 6;
                            continue;
                        }
                        if pos + 8 <= n && &chunk[pos..pos + 8] == b"(return " {
                            saw_value_return = true;
                            let expr_abs = scan + pos as u64 + 8;
                            let expr_cap =
                                ((body_end - expr_abs) as usize).min(super::support::LINE);
                            let mut expr_line = Line::new();
                            let _ = self.cpp_copy(
                                system,
                                expr_abs,
                                expr_abs + expr_cap as u64,
                                &mut expr_line,
                            );
                            let ebytes = expr_line.get();
                            let mut pdepth = 1u32;
                            let mut j = 0usize;
                            let mut estr = false;
                            while j < ebytes.len() && pdepth > 0 {
                                let ech = ebytes[j];
                                if estr {
                                    if ech == b'\\' && j + 1 < ebytes.len() {
                                        j += 2;
                                        continue;
                                    }
                                    if ech == b'"' {
                                        estr = false;
                                    }
                                } else if ech == b'"' {
                                    estr = true;
                                } else if ech == b'(' || ech == b'[' || ech == b'{' {
                                    pdepth += 1;
                                } else if ech == b')' || ech == b']' || ech == b'}' {
                                    pdepth -= 1;
                                    if pdepth == 0 {
                                        break;
                                    }
                                }
                                j += 1;
                            }
                            if j > 0 {
                                let mut ety = Line::new();
                                if self
                                    .cpp_text_type(system, &ebytes[..j], false, &mut ety)
                                    .unwrap_or(false)
                                    && ety.length > 0
                                    && !ety.overflow
                                {
                                    deduced.put(ety.get());
                                    break;
                                }
                            }
                            pos += 8;
                            continue;
                        }
                    }
                    pos += 1;
                }
                if pos == 0 {
                    break;
                }
                scan += pos as u64;
            }
            if !saw_value_return {
                deduced.put(b"void");
            }
            if deduced.length > 0 && !deduced.overflow && deduced.get() != b"__auto_type" {
                let mut new_sig = Line::new();
                let raw_sig = line.get();
                let auto_kw: &[u8] = b"__auto_type";
                if let Some(pos) = super::declarations::find(raw_sig, auto_kw) {
                    let mut db = deduced.get();
                    if pos > 0 && raw_sig[..pos].ends_with(b"(lease write ") {
                        if db.starts_with(b"(rref ") && db.ends_with(b")") {
                            db = &db[6..db.len() - 1];
                        } else if db.starts_with(b"(lease write ") && db.ends_with(b")") {
                            db = &db[13..db.len() - 1];
                        } else if db.starts_with(b"(lease read ") && db.ends_with(b")") {
                            db = &db[12..db.len() - 1];
                        }
                    }
                    new_sig.put(&raw_sig[..pos]);
                    new_sig.put(db);
                    new_sig.put(&raw_sig[pos + auto_kw.len()..]);
                    if !new_sig.overflow
                        && let Ok(span) = self.cpp_put(system, new_sig.get())
                    {
                        let mut upd = self.cpp.member_at(m);
                        upd.signature = span;
                        self.cpp.set_member(m, &upd);
                    }
                }
            }
        }
        let _ = self.scope.leave(system);
        let depth = self.scope.depth;
        let floor = self.cpp.variable_floor;
        let mut write = floor;
        let mut read = floor;
        while read < self.cpp.variable_count {
            let var = self.cpp.variables[read];
            if var.depth <= depth {
                self.cpp.variables[write] = var;
                write += 1;
            }
            read += 1;
        }
        self.cpp.variable_count = write;
        self.cpp.class = outer_class;
        self.cpp.method = outer_method;
        body_res?;
        self.write(system, b")\n")?;
        self.flush(system)
    }

    fn method_head(&mut self, system: &mut System, m: usize, word: &[u8]) -> Result<(), Error> {
        let member = self.cpp.member_at(m);
        if word == b"(defn " {
            let t = self.t;
            self.t = member.token;
            if !self.cpp.dependent {
                self.loc(system)?;
            }
            self.t = t;
        }
        let mut line = Line::new();
        self.method_line(system, m, word, &mut line)?;
        self.write(system, line.get())
    }

    pub(crate) fn method_line(
        &mut self,
        system: &mut System,
        m: usize,
        word: &[u8],
        line: &mut Line,
    ) -> Result<(), Error> {
        let member = self.cpp.member_at(m);
        let (params, result) = self.signature(system, m)?;
        line.put(word);
        line.put(member.mangled());
        let mut mmeta = Line::new();
        if self.cpp.class_at(member.class).lambda {
            let r = result.get();
            mmeta.put(b", :private true");
            if r.starts_with(b"(lease ") && r.ends_with(b" __auto_type)") {
                mmeta.put(b", :cpp/auto \"ref\"");
            }
        } else if word == b"(defn " {
            let mut ns = self.cpp.class_at(member.class).namespace;
            let mut anon = false;
            while ns != super::state::GLOBAL {
                let n = self.cpp.namespace_at(ns);
                if n.anonymous {
                    anon = true;
                    break;
                }
                ns = n.parent;
            }
            if anon {
                mmeta.put(b", :private true");
            } else {
                mmeta.put(b", :cpp/in-class true");
            }
        }
        if member.explicit_this {
            mmeta.put(b", :cpp/deducing-this true");
        }
        if member.constexpr_ {
            mmeta.put(b", :cpp/constexpr \"constexpr\"");
        }
        if !self.cpp.class_at(member.class).lambda {
            let r = result.get();
            if r == b"(rref __auto_type)" || r == b"(lease write __auto_type)" {
                mmeta.put(b", :cpp/auto \"forward\"");
            }
        }
        if member.noexcept_ {
            mmeta.put(b", :noexcept true");
        }
        if member.explicit_ {
            mmeta.put(b", :explicit true");
        }
        if member.always_inline && word == b"(defn " {
            mmeta.put(b", :always_inline true");
        }
        if mmeta.length > 0 {
            line.put(b" {");
            line.put(&mmeta.get()[2..]);
            line.put(b"}");
        }
        if member.static_ || member.explicit_this {
            line.put(b" [");
            line.put(params.get());
        } else {
            line.put(b" [this ");
            self.member_this(member.class, m, line);
            line.put(if member.role == Role::Constructor {
                INITIALIZES
            } else {
                ONE
            });
            if params.length > 0 {
                line.put(b", ");
                line.put(params.get());
            }
        }
        line.put(b"] ");
        line.put(result.get());
        if line.overflow {
            return Err(self.cpp_long());
        }
        Ok(())
    }

    fn nested_class_ahead(&mut self, system: &mut System) -> Result<bool, Error> {
        let start = self.cpp_record(system)?;
        let res = self.nested_class_probe(system);
        let range = self.cpp_range(start);
        self.cpp_replay(system, range.start, range.end, NONE)?;
        res
    }

    fn nested_class_probe(&mut self, system: &mut System) -> Result<bool, Error> {
        self.advance(system)?;
        self.cpp_class_attributes(system)?;
        if !self.is_name() {
            return Ok(false);
        }
        self.advance(system)?;
        if self.cpp_is(b"final") {
            self.advance(system)?;
        }
        if self.is(b":") || self.is(b";") {
            return Ok(true);
        }
        if self.is(b"{") {
            self.skip_balanced(system)?;
            return Ok(self.is(b";"));
        }
        Ok(false)
    }

    pub(crate) fn saved_body(
        &mut self,
        system: &mut System,
        m: &mut Member,
        initializers: bool,
    ) -> Result<(), Error> {
        if self.is(b"=") && m.role != Role::Method {
            self.advance(system)?;
            if self.is_keyword(Keyword::Default) {
                m.defaulted = true;
                self.advance(system)?;
            } else if self.cpp_is(b"delete") {
                m.deleted = true;
                self.advance(system)?;
            } else if self.t.kind == Kind::Number && self.text() == b"0" {
                m.pure = true;
                self.advance(system)?;
            } else {
                return Err(self.expected(b"`default`, `delete`, or `0`"));
            }
            return self.expect(system, b";");
        }
        let start = self.cpp_record(system)?;
        if initializers && self.is(b":") {
            self.advance(system)?;
            loop {
                if !self.is_name() {
                    return Err(self.expected(b"a member or base to initialise"));
                }
                self.advance(system)?;
                self.skip_balanced(system)?;
                if !self.is(b",") {
                    break;
                }
                self.advance(system)?;
            }
        }
        if !self.is(b"{") {
            return Err(self.expected(b"`{`"));
        }
        self.skip_balanced(system)?;
        let end = self.cpp_stop();
        m.body = (start, end);
        Ok(())
    }

    pub(crate) fn set_vptr(&self, c: usize, line: &mut Line) {
        let mut root = c;
        let mut steps = 0usize;
        let mut path_cls = [0usize; 8];
        while !self.cpp.class_at(root).vptr && self.cpp.class_at(root).base != NONE && steps < 8 {
            path_cls[steps] = root;
            root = self.cpp.class_at(root).base;
            steps += 1;
        }
        line.put(b"\n(set! ");
        let mut k = 0;
        while k <= steps {
            line.put(b"(field ");
            k += 1;
        }
        line.put(b"(deref this)");
        k = 0;
        while k < steps {
            let cl = self.cpp.class_at(path_cls[k]);
            line.put(b" ");
            super::support::put_base_field_name(&cl, 0, line);
            line.put(b")");
            k += 1;
        }
        line.put(b" __vptr) ");
        if root != c {
            line.put(b"(cast (ptr vtable.");
            line.put(self.cpp.class_at(root).lisp());
            line.put(b") ");
        }
        line.put(b"(addr-of (field ");
        let mut g = Mangler::new();
        let t = self.cpp.typedefs();
        g.special(b"TV", self.cpp.class_at(c).lisp(), &t);
        line.put(g.out.get());
        line.put(b" __slots))");
        if root != c {
            line.put(b")");
        }
        line.put(b")");
    }

    fn signature(&mut self, system: &mut System, m: usize) -> Result<(Line, Line), Error> {
        let mut params = Line::new();
        let mut result = Line::new();
        if m == NONE {
            result.put(b"void");
            return Ok((params, result));
        }
        let mut line = Line::new();
        let sig = self.cpp.member_at(m).signature;
        self.cpp_get(system, sig, &mut line)?;
        let mut l = Lisp::new();
        let form = match l.read(line.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let p = fn_parameters(&l, form);
        if p != NIL {
            let b = l.bytes(p);
            params.put(&b[1..b.len() - 1]);
            let r = l.next(p);
            if r != NIL {
                result.put(l.bytes(r));
            }
        }
        Ok((params, result))
    }

    pub(crate) fn skip_balanced(&mut self, system: &mut System) -> Result<(), Error> {
        if !self.is(b"(") && !self.is(b"{") {
            return Err(self.expected(b"`(` or `{`"));
        }
        let mut depth = 0u32;
        loop {
            if self.is(b"[[") {
                depth += 2;
            } else if self.is(b"(") || self.is(b"{") || self.is(b"[") {
                depth += 1;
            } else if self.is(b")") || self.is(b"}") || self.is(b"]") {
                depth -= 1;
                if depth == 0 {
                    return self.advance(system);
                }
            } else if self.t.kind == Kind::End {
                return Err(self.expected(b"the end of a member function"));
            }
            self.advance(system)?;
        }
    }

    fn slot_entry(
        &mut self,
        system: &mut System,
        slots: &Slots,
        s: usize,
        deleting: bool,
        line: &mut Line,
    ) -> Result<(), Error> {
        let d = slots.declared[s];
        let f = slots.final_[s];
        let fclass = if f == NONE {
            slots.owner[s]
        } else {
            self.cpp.member_at(f).class
        };
        let dclass = if d == NONE {
            fclass
        } else {
            self.cpp.member_at(d).class
        };
        let pure = f != NONE && self.cpp.member_at(f).pure;
        if fclass != dclass || pure {
            line.put(b"(cast ");
            self.slot_type(system, d, dclass, line)?;
            line.put(b" ");
        }
        if pure {
            line.put(b"(the int 0)");
        } else if deleting {
            self.deleting_name(fclass, line);
        } else if f == NONE {
            self.destructor_name(fclass, line);
        } else {
            line.put(self.cpp.member_at(f).mangled());
        }
        if fclass != dclass || pure {
            line.put(b")");
        }
        Ok(())
    }

    pub(crate) fn slot_name(&self, d: usize, line: &mut Line) {
        if d == NONE || self.cpp.member_at(d).role == Role::Destructor {
            line.put(b"__destructor");
        } else {
            let mem = self.cpp.member_at(d);
            let mname = mem.name();
            if mname.starts_with(b"operator") && mname.len() > 8 {
                line.put(b"__op_");
                if let Some(code) = super::mangle::operator_code(&mname[8..]) {
                    line.put(code);
                } else {
                    line.put(b"conv");
                }
            } else {
                line.put(mname);
            }
            let idx = self.cpp.overload_index(d);
            if idx > 0 {
                line.put(b"__ov_");
                line.number(idx as u64);
            }
        }
    }

    fn slot_type(
        &mut self,
        system: &mut System,
        d: usize,
        owner: usize,
        line: &mut Line,
    ) -> Result<(), Error> {
        let class = if d == NONE {
            owner
        } else {
            self.cpp.member_at(d).class
        };
        line.put(b"(ptr (fn [this ");
        self.member_this(class, d, line);
        let (params, result) = self.signature(system, d)?;
        if params.length > 0 {
            line.put(b", ");
            line.put(params.get());
        }
        line.put(b"] ");
        line.put(result.get());
        line.put(b"))");
        Ok(())
    }

    pub(crate) fn slots(&mut self, system: &mut System, c: usize, out: &mut Slots) {
        let cl = self.cpp.class_at(c);
        let base = cl.base;
        if base == NONE {
            out.count = 0;
        } else {
            self.slots(system, base, out);
        }
        let mut bidx = 1usize;
        while bidx < cl.base_count {
            let sb = cl.bases[bidx];
            if sb != NONE {
                let mut sslots = Slots {
                    declared: [NONE; SLOTS],
                    final_: [NONE; SLOTS],
                    owner: [NONE; SLOTS],
                    count: 0,
                };
                self.slots(system, sb, &mut sslots);
                let mut sk = 0;
                while sk < sslots.count && out.count < SLOTS {
                    let sd = sslots.declared[sk];
                    let mut dup = false;
                    let mut ek = 0;
                    while ek < out.count {
                        if out.declared[ek] == sd {
                            dup = true;
                            break;
                        }
                        ek += 1;
                    }
                    if !dup {
                        out.declared[out.count] = sd;
                        out.final_[out.count] = sslots.final_[sk];
                        out.owner[out.count] = sslots.owner[sk];
                        out.count += 1;
                    }
                    sk += 1;
                }
            }
            bidx += 1;
        }
        let c16 = super::state::idx_u16(c);
        let mut i = 0;
        while i < self.cpp.member_count {
            if i < super::state::HASH_CAP && self.cpp.member_class[i] != c16 {
                i += 1;
                continue;
            }
            let m = self.cpp.member_at(i);
            if m.class == c
                && (m.role == Role::Method || m.role == Role::Destructor)
                && m.template == NONE
                && m.instance == NONE
            {
                let mut k = 0;
                let mut found = NONE;
                while k < out.count {
                    let d = out.declared[k];
                    let same = if m.role == Role::Destructor {
                        d == NONE || self.cpp.member_at(d).role == Role::Destructor
                    } else if d != NONE {
                        let dm = self.cpp.member_at(d);
                        dm.role == Role::Method
                            && dm.name() == m.name()
                            && self.same_method_params(system, &dm, &m)
                    } else {
                        false
                    };
                    if same {
                        found = k;
                    }
                    k += 1;
                }
                if found != NONE {
                    out.final_[found] = i;
                    let mut mi = self.cpp.member_at(i);
                    mi.virtual_ = true;
                    mi.slot = found as u32;
                    self.cpp.set_member(i, &mi);
                } else if m.virtual_ && out.count < SLOTS {
                    out.declared[out.count] = i;
                    out.final_[out.count] = i;
                    out.owner[out.count] = c;
                    let mut mi = self.cpp.member_at(i);
                    mi.slot = out.count as u32;
                    self.cpp.set_member(i, &mi);
                    out.count += 1;
                }
            }
            i += 1;
        }
        let mut k = 0;
        while k < out.count {
            let d = out.declared[k];
            let destructor = d == NONE || self.cpp.member_at(d).role == Role::Destructor;
            if destructor && !self.cpp.class_at(c).user_destructor {
                out.final_[k] = NONE;
                out.owner[k] = c;
            }
            k += 1;
        }
    }

    fn static_member(&mut self, system: &mut System, c: usize) -> Result<(), Error> {
        let mut s = Specifiers::new(self.mark());
        self.declaration_specifiers(system, &mut s)?;
        let cm = self.mark();
        self.out.duplicate(system, s.type_start, s.end)?;
        let n = self.mark() - cm;
        let mut name = Name::new();
        self.cpp.saw_noexcept = false;
        self.declarator(system, cm, n, &mut name)?;
        if !name.given {
            return Err(self.expected(b"a member name"));
        }
        let mut head = [0u8; 4];
        self.out.copy(system, cm, &mut head)?;
        if &head == b"(fn " {
            return self.static_member_function(system, c, &s, cm, &name);
        }
        let (inline, is_constexpr) = {
            let mut spec = Line::new();
            self.cpp_copy(system, s.start, s.type_start, &mut spec)?;
            (
                super::declarations::find(spec.get(), b":inline").is_some(),
                self.cpp.evaluation.specifier == super::evaluate::CONSTEXPR
                    || super::declarations::find(spec.get(), b":cpp/constexpr").is_some(),
            )
        };
        let mut ty = Line::new();
        let end = self.mark();
        self.cpp_copy(system, cm, end, &mut ty)?;
        if is_constexpr && !ty.get().starts_with(b"(const ") {
            let mut cty = Line::new();
            cty.put(b"(const ");
            cty.put(ty.get());
            cty.put(b")");
            if !cty.overflow {
                ty = cty;
            }
        }
        self.out.truncate(s.start);
        let mut value = None;
        let mut struct_val: Option<super::evaluate::ConstStruct> = None;
        let mut init = Line::new();
        let mut init_tokens = Range::new();
        let mut elem_class = NONE;
        if self.is(b"=") {
            let start = self.cpp_record(system)?;
            self.advance(system)?;
            let first = self.cpp.last;
            let starts_brace = self.is(b"{");
            let starts_string = self.t.kind == Kind::StringLiteral;
            self.cpp_skip_until(system, b";", b",")?;
            let r = self.cpp_range(start);
            if !starts_brace && !starts_string {
                let eval0 = self.mark();
                self.cpp.evaluation.last_struct = None;
                value = self.cpp_evaluate(
                    system,
                    super::state::Range {
                        start: first,
                        end: r.end,
                    },
                )?;
                self.out.truncate(eval0);
                if let Some(mut cs) = self.cpp.evaluation.last_struct {
                    let mn = self.pp.intern(system, name.spelling())?;
                    cs.name = mn;
                    cs.owner = c;
                    self.record_const_struct(cs);
                    struct_val = Some(cs);
                }
            }
            if starts_brace || starts_string || value.is_none() {
                let depth = self.cpp_replay(system, r.start, r.end, NONE)?;
                self.advance(system)?;
                let e0 = self.mark();
                let is_braced = self.is(b"{");
                let expr_res = if is_braced {
                    self.initializer(system)
                } else {
                    self.assignment_expression(system)
                };
                if let Err(e) = expr_res {
                    self.out.truncate(e0);
                    if !is_braced
                        && e.code == b"X005"
                        && let Some(v) = value
                    {
                        self.cpp_abandon(system, depth)?;
                        init.clear();
                        init.put(b"(the ");
                        init.put(ty.get());
                        init.put(b" ");
                        if v.v < 0 {
                            init.put(b"-");
                            init.number(v.v.unsigned_abs() as u64);
                        } else {
                            init.number(v.v as u64);
                        }
                        init.put(b")");
                    } else {
                        return Err(e);
                    }
                } else {
                    let e1 = self.mark();
                    self.cpp_copy(system, e0, e1, &mut init)?;
                    self.out.truncate(e0);
                }
                if is_braced {
                    init_tokens = Range {
                        start: first,
                        end: r.end,
                    };
                    let mut tl = Lisp::new();
                    if let Some(tn) = tl.read(ty.get()) {
                        let mut arr_node = tn;
                        if tl.is(arr_node, b"const") || tl.is(arr_node, b"volatile") {
                            arr_node = tl.nth(arr_node, 1);
                        }
                        if tl.is(arr_node, b"array") {
                            let elem_n = tl.nth(arr_node, 1);
                            let size_n = tl.nth(arr_node, 2);
                            if elem_n != NIL {
                                let mut ename = Line::new();
                                ename.put(tl.bytes(elem_n));
                                let eb = ename.get();
                                let inner = if eb.starts_with(b"(const ") && eb.ends_with(b")") {
                                    &eb[7..eb.len() - 1]
                                } else {
                                    eb
                                };
                                elem_class = self.cpp.class(inner);
                            }
                            if size_n == NIL || tl.bytes(size_n) == b"_" {
                                let mut il = Lisp::new();
                                let mut count = 0u64;
                                if let Some(in_node) = il.read(init.get()) {
                                    let mut ch = il.first(in_node);
                                    while ch != NIL {
                                        count += 1;
                                        ch = il.next(ch);
                                    }
                                }
                                let mut fixed_ty = Line::new();
                                if tl.is(tn, b"const") {
                                    fixed_ty.put(b"(const (array ");
                                    fixed_ty.put(tl.bytes(elem_n));
                                    fixed_ty.put(b" ");
                                    fixed_ty.number(count);
                                    fixed_ty.put(b"))");
                                } else {
                                    fixed_ty.put(b"(array ");
                                    fixed_ty.put(tl.bytes(elem_n));
                                    fixed_ty.put(b" ");
                                    fixed_ty.number(count);
                                    fixed_ty.put(b")");
                                }
                                if !fixed_ty.overflow {
                                    ty = fixed_ty;
                                }
                            }
                        }
                    }
                }
            }
        } else if self.is(b"{") {
            return Err(self.cpp_not_covered(b"brace initializers of static data members"));
        }
        if self.is(b",") {
            return Err(self.cpp_not_covered(b"several static data members in one declaration"));
        }
        self.expect(system, b";")?;
        let k = self.cpp.class_enumerator_count;
        let spelled = name.spelling();
        if k == super::state::CLASS_ENUMERATORS || spelled.len() > super::state::NAME {
            return Err(Error::at(
                b"R010",
                &name.token,
                &[b"too many enumerators and static members in classes (CLASS_ENUMERATORS)"],
            ));
        }
        let generic = self.cpp.generic || self.cpp.dependent;
        let mut symbol = (0, 0);
        if !generic {
            let mut g = Mangler::new();
            let t = self.cpp.typedefs();
            let class = self.cpp.class_at(c);
            g.static_member(class.lisp(), spelled, &t);
            if g.unknown || g.out.overflow {
                return Err(Error::at(
                    b"X005",
                    &name.token,
                    &[
                        b"static data member `",
                        spelled,
                        b"` cannot be mangled in the covered C++ subset",
                    ],
                ));
            }
            let mut def = Line::new();
            def.put(b"(def ");
            def.put(g.out.get());
            def.put(b" {:cpp/name \"");
            def.put(class.lisp());
            def.put(b".");
            def.put(spelled);
            def.put(b"\", :static true} ");
            def.put(ty.get());
            def.put(b" ");
            let mut wrote_struct = false;
            if let Some(cs) = struct_val
                && cs.class != NONE
                && cs.count > 0
            {
                let mut tcanon = Line::new();
                self.canonical_types(ty.get(), &mut tcanon, 0);
                let mut ts = tcanon.get();
                while (ts.starts_with(b"(const ") || ts.starts_with(b"(volatile "))
                    && ts.ends_with(b")")
                {
                    let pref = if ts.starts_with(b"(const ") { 7 } else { 10 };
                    ts = &ts[pref..ts.len() - 1];
                }
                if self.cpp.class(ts) != NONE {
                    def.put(b"(make ");
                    def.put(ts);
                    def.put(b" {");
                    let mut fi = 0usize;
                    let mut mi = 0usize;
                    while mi < self.cpp.member_count && fi < cs.count {
                        let mem = self.cpp.member_at(mi);
                        if mem.class == cs.class && mem.role == Role::Field && mem.instance == NONE
                        {
                            if fi > 0 {
                                def.put(b", ");
                            }
                            def.put(b":");
                            def.put(mem.name());
                            def.put(b" (the int ");
                            let fv = cs.fields[fi].v;
                            if fv < 0 {
                                def.put(b"-");
                                def.number(fv.unsigned_abs() as u64);
                            } else {
                                def.number(fv as u64);
                            }
                            def.put(b")");
                            fi += 1;
                        }
                        mi += 1;
                    }
                    def.put(b"})");
                    wrote_struct = true;
                }
            }
            if !wrote_struct {
                match value {
                    Some(v) if ty.get() == b"_Bool" || ty.get() == b"(const _Bool)" => {
                        def.put(if v.v != 0 { b"true" } else { b"false" })
                    }
                    Some(v) if v.v < 0 => {
                        def.put(b"-");
                        def.number((-v.v) as u64);
                    }
                    Some(v) => def.number(v.v as u64),
                    None => def.put(init.get()),
                }
            }
            def.put(b")\n");
            if def.overflow || ty.overflow || init.overflow {
                return Err(self.cpp_long());
            }
            if init.length > 0 || value.is_some() {
                self.hoisted.add(system, def.get())?;
            } else if inline {
                let mut zero = Line::new();
                zero.put(b"(def ");
                zero.put(g.out.get());
                zero.put(b" {:cpp/name \"");
                zero.put(class.lisp());
                zero.put(b".");
                zero.put(spelled);
                zero.put(b"\", :static true, :weak true} ");
                zero.put(ty.get());
                zero.put(b")\n");
                if zero.overflow {
                    return Err(self.cpp_long());
                }
                self.hoisted.add(system, zero.get())?;
            }
            symbol = self.cpp_put(system, g.out.get())?;
            if !ty.overflow {
                let sym_id = self.pp.intern(system, g.out.get())?;
                let ty_span = self.cpp_put(system, ty.get())?;
                let mut tl = Lisp::new();
                let (vc, vr) = match tl.read(ty.get()) {
                    Some(n) => self.cpp_reach(&tl, n),
                    None => (NONE, Reach::Plain),
                };
                let _ = self.cpp_variable(&name.token, sym_id, vc, vr, false, 0, ty_span);
            }
        }
        let mut e = super::state::ClassEnumerator::new();
        e.class = c;
        e.name[..spelled.len()].copy_from_slice(spelled);
        e.length = spelled.len();
        e.value = match value {
            Some(v) => v.v,
            None => 0,
        };
        e.known = value.is_some();
        e.symbol = symbol;
        e.init_tokens = init_tokens;
        e.elem_class = elem_class;
        if !ty.overflow {
            e.ty = self.cpp_put(system, ty.get())?;
        }
        if self.cpp.push_class_enum(&e).is_none() {
            return Err(Error::at(
                b"R010",
                &name.token,
                &[b"too many enumerators and static members in classes (CLASS_ENUMERATORS)"],
            ));
        }
        Ok(())
    }

    fn static_member_function(
        &mut self,
        system: &mut System,
        c: usize,
        s: &Specifiers,
        cm: u64,
        name: &Name,
    ) -> Result<(), Error> {
        let mut m = Member::new();
        m.role = Role::Method;
        m.static_ = true;
        self.function_tail(system, &mut m)?;
        m.signature = self.cpp_keep(system, cm)?;
        if !self.cpp.generic {
            let mut sig_check = Line::new();
            self.cpp_get(system, m.signature, &mut sig_check)?;
            let sb = sig_check.get();
            if let Some(lbr) = super::declarations::find(sb, b"[")
                && let Some(rbr) = super::declarations::find(&sb[lbr..], b"]")
                && super::declarations::find(&sb[lbr..lbr + rbr], b"__auto_type").is_some()
            {
                return Err(self.cpp_not_covered(
                    b"an abbreviated member function template (`auto` parameter)",
                ));
            }
        }
        self.mangle_member(system, c, &mut m, name.spelling(), &name.token)?;
        if self.is(b"=") {
            self.advance(system)?;
            if self.is_keyword(Keyword::Default) {
                m.defaulted = true;
                self.advance(system)?;
            } else if self.cpp_is(b"delete") {
                m.deleted = true;
                self.advance(system)?;
            } else {
                return Err(self.expected(b"`default` or `delete`"));
            }
            self.add_member(c, m, name)?;
            self.out.truncate(s.start);
            return self.expect(system, b";");
        }
        self.add_member(c, m, name)?;
        self.out.truncate(s.start);
        if self.is(b"{") {
            let k = self.cpp.member_count - 1;
            let mut m = self.cpp.member_at(k);
            self.function_body(system, &mut m)?;
            self.cpp.set_member(k, &m);
            return Ok(());
        }
        self.expect(system, b";")
    }

    pub(crate) fn this_type(&self, c: usize, constant: bool, line: &mut Line) {
        if constant {
            line.put(b"(ptr (const ");
            line.put(self.cpp.class_at(c).lisp());
            line.put(b"))");
        } else {
            line.put(b"(ptr ");
            line.put(self.cpp.class_at(c).lisp());
            line.put(b")");
        }
    }

    fn vtable_symbol(&self, c: usize, line: &mut Line) -> Result<(), Error> {
        let mut g = Mangler::new();
        let t = self.cpp.typedefs();
        g.special(b"TV", self.cpp.class_at(c).lisp(), &t);
        if g.unknown || g.out.overflow {
            return Err(Error::at(
                b"X005",
                &self.t,
                &[b"a class whose vtable name cannot be mangled"],
            ));
        }
        line.put(g.out.get());
        Ok(())
    }
}

impl Parser {
    pub(crate) fn cpp_forwards(&mut self, system: &mut System) -> Result<(), Error> {
        let mut head = [0u8; 512];
        let n = self.out.copy(system, 0, &mut head)?;
        let h = &head[..n];
        if !is_definition(h, b"defn")
            && !is_definition(h, b"defglobal")
            && !is_definition(h, b"record")
        {
            return Ok(());
        }
        let mut c = 0;
        while c < self.cpp.class_count {
            if c < super::state::HASH_CAP && !self.cpp.class_forward[c] {
                c += 1;
                continue;
            }
            let k = self.cpp.class_at(c);
            if k.forward && self.cpp_names_class(system, k.lisp())? {
                self.cpp.set_class_forward(c, false);
                self.cpp.forwards -= 1;
                let mut line = Line::new();
                line.put(b"(declare-record ");
                line.put(k.lisp());
                line.put(b")\n");
                if line.overflow {
                    return Err(self.cpp_long());
                }
                self.hoisted.add(system, line.get())?;
            }
            c += 1;
        }
        Ok(())
    }

    fn cpp_names(&mut self, system: &mut System, symbol: &[u8]) -> Result<bool, Error> {
        let end = self.out.length();
        let mut chunk = [0u8; 256];
        let mut before = b' ';
        let mut matched = 0;
        let mut at = 0;
        while at < end {
            let n = self.out.copy(system, at, &mut chunk)?;
            if n == 0 {
                break;
            }
            let mut i = 0;
            while i < n {
                let b = chunk[i];
                if matched == symbol.len() {
                    if is_delimiter(b) {
                        return Ok(true);
                    }
                    matched = 0;
                }
                if matched < symbol.len()
                    && b == symbol[matched]
                    && (matched > 0 || is_delimiter(before))
                {
                    matched += 1;
                } else {
                    matched = 0;
                }
                before = b;
                i += 1;
            }
            at += n as u64;
        }
        Ok(matched == symbol.len() && matched > 0)
    }

    fn cpp_names_class(&mut self, system: &mut System, lisp: &[u8]) -> Result<bool, Error> {
        if self.cpp_names(system, lisp)? {
            return Ok(true);
        }
        let h = super::state::name_hash(lisp);
        let mut t = 0;
        let mut ty = [0u8; super::state::TYPE];
        let mut name = [0u8; super::state::NAME];
        while t < self.cpp.typedef_count {
            if t < super::state::HASH_CAP
                && (self.cpp.typedef_class_owner[t] != super::state::NO_U16
                    || self.cpp.typedef_type_hashes[t] != h)
            {
                t += 1;
                continue;
            }
            let n = self.cpp.typedef_type(t, &mut ty);
            let (_, _, class_owner) = self.cpp.typedef_meta(t);
            if &ty[..n] == lisp && class_owner == NONE {
                let l = self.cpp.typedef_name(t, &mut name);
                if self.cpp_names(system, &name[..l])? {
                    return Ok(true);
                }
            }
            t += 1;
        }
        Ok(false)
    }

    pub(crate) fn cpp_register_c_record(
        &mut self,
        system: &mut System,
        a0: u64,
        union: bool,
    ) -> Result<(), Error> {
        let end = self.mark();
        if end <= a0 || (end - a0) as usize >= super::support::LINE {
            return Ok(());
        }
        let mut buf = Line::new();
        self.cpp_copy(system, a0, end, &mut buf)?;
        if buf.overflow {
            return Ok(());
        }
        let mut l = Lisp::new();
        let form = match l.read(buf.get()) {
            Some(f) => f,
            None => return Ok(()),
        };
        let lisp_node = l.nth(form, 1);
        if lisp_node == NIL || l.shape(lisp_node) != Shape::Atom {
            return Ok(());
        }
        let lisp_bytes = l.bytes(lisp_node);
        if self.cpp.class(lisp_bytes) != NONE {
            return Ok(());
        }
        let short_name = if let Some(rest) = lisp_bytes.strip_prefix(b"struct.") {
            rest
        } else if let Some(rest) = lisp_bytes.strip_prefix(b"union.") {
            rest
        } else {
            lisp_bytes
        };
        let mut cl = Class::new();
        keep(&mut cl.name, &mut cl.length, short_name);
        keep(&mut cl.lisp, &mut cl.lisp_length, lisp_bytes);
        cl.complete = true;
        cl.union = union;
        cl.namespace = self.cpp.namespace;
        let c = match self.cpp.push_class(&cl) {
            Some(i) => i,
            None => return Ok(()),
        };
        let mut vec = l.next(lisp_node);
        while vec != NIL && l.shape(vec) != Shape::Vector {
            vec = l.next(vec);
        }
        if vec == NIL {
            return Ok(());
        }
        let mut item = l.first(vec);
        while item != NIL {
            let ty_node = l.next(item);
            if ty_node == NIL {
                break;
            }
            let mut next_item = l.next(ty_node);
            if next_item != NIL && l.shape(next_item) == Shape::Map {
                next_item = l.next(next_item);
            }
            if l.shape(item) == Shape::Atom {
                let fname = l.bytes(item);
                if fname == b"_" {
                    let sub_c = self.cpp.class(l.bytes(ty_node));
                    if sub_c != NONE {
                        let mc = self.cpp.member_count;
                        let mut mi = 0;
                        while mi < mc {
                            let am = self.cpp.member_at(mi);
                            if am.class == sub_c && am.role == Role::Field {
                                let sname = am.name();
                                if !sname.is_empty() && sname != b"_" {
                                    let mut mem = Member::new();
                                    mem.class = c;
                                    mem.role = Role::Field;
                                    mem.defaulted = true;
                                    keep(&mut mem.name, &mut mem.length, sname);
                                    mem.signature = am.signature;
                                    mem.field_class = am.field_class;
                                    mem.field_reach = am.field_reach;
                                    let _ = self.cpp.push_member(&mem);
                                }
                            }
                            mi += 1;
                        }
                    }
                } else if !fname.is_empty() {
                    let mut mem = Member::new();
                    mem.class = c;
                    mem.role = Role::Field;
                    keep(&mut mem.name, &mut mem.length, fname);
                    let sig = self.cpp_put(system, l.bytes(ty_node))?;
                    mem.signature = sig;
                    let (fc, fr) = self.cpp_reach(&l, ty_node);
                    mem.field_class = fc;
                    mem.field_reach = fr;
                    let _ = self.cpp.push_member(&mem);
                }
            }
            item = next_item;
        }
        Ok(())
    }

    fn same_method_params(&mut self, system: &mut System, a: &Member, b: &Member) -> bool {
        if a.constant != b.constant || a.volatile_ != b.volatile_ || a.ref_qual != b.ref_qual {
            return false;
        }
        let mut sa = Line::new();
        let mut sb = Line::new();
        if self.cpp_get(system, a.signature, &mut sa).is_ok()
            && self.cpp_get(system, b.signature, &mut sb).is_ok()
            && !sa.overflow
            && !sb.overflow
        {
            let mut la = Lisp::new();
            let mut lb = Lisp::new();
            if let (Some(fa), Some(fb)) = (la.read(sa.get()), lb.read(sb.get())) {
                let pa = if la.shape(fa) == Shape::Vector {
                    fa
                } else {
                    fn_parameters(&la, fa)
                };
                let pb = if lb.shape(fb) == Shape::Vector {
                    fb
                } else {
                    fn_parameters(&lb, fb)
                };
                let mut ma = Mangler::new();
                let mut mb = Mangler::new();
                let td = self.cpp.typedefs();
                ma.parameters_of(&la, pa, &td, false);
                mb.parameters_of(&lb, pb, &td, false);
                if !ma.unknown && !mb.unknown && !ma.out.overflow && !mb.out.overflow {
                    return ma.out.get() == mb.out.get();
                }
            }
        }
        same_mangled_params(a, b)
    }
}

pub fn fn_parameters(l: &Lisp, form: usize) -> usize {
    if form == NIL {
        return NIL;
    }
    let mut p = l.nth(form, 1);
    if p != NIL && l.shape(p) == Shape::Map {
        p = l.next(p);
    }
    if p != NIL && l.shape(p) == Shape::Vector {
        p
    } else {
        NIL
    }
}

fn is_definition(h: &[u8], head: &[u8]) -> bool {
    let mut at = 0;
    if h.starts_with(b"(loc ") {
        while at < h.len() && h[at] != b'\n' {
            at += 1;
        }
        at += 1;
    }
    let h = if at < h.len() { &h[at..] } else { b"" as &[u8] };
    h.len() > head.len() + 1
        && h[0] == b'('
        && &h[1..1 + head.len()] == head
        && h[1 + head.len()] == b' '
}

fn is_delimiter(b: u8) -> bool {
    b == b' ' || b == b'(' || b == b')' || b == b'[' || b == b']' || b == b'\n' || b == b','
}

fn is_destructor_slot(p: &Parser, d: usize) -> bool {
    d == NONE || p.cpp.member_at(d).role == Role::Destructor
}

fn mangled_params(m: &[u8]) -> &[u8] {
    let s = if m.starts_with(b"cxx/") { &m[4..] } else { m };
    if !s.starts_with(b"_ZN") {
        return b"";
    }
    let mut i = 3usize;
    while i < s.len()
        && (s[i] == b'r' || s[i] == b'V' || s[i] == b'K' || s[i] == b'R' || s[i] == b'O')
    {
        i += 1;
    }
    let mut depth = 1u32;
    while i < s.len() {
        let b = s[i];
        if b.is_ascii_digit() {
            let mut len = 0usize;
            while i < s.len() && s[i].is_ascii_digit() {
                len = len
                    .saturating_mul(10)
                    .saturating_add((s[i] - b'0') as usize);
                i += 1;
            }
            i = i.saturating_add(len).min(s.len());
            continue;
        }
        if b == b'S' && i + 1 < s.len() {
            let n = s[i + 1];
            if n == b't'
                || n == b'a'
                || n == b'b'
                || n == b'd'
                || n == b'i'
                || n == b'o'
                || n == b's'
            {
                i += 2;
                continue;
            }
            i += 1;
            while i < s.len() && s[i] != b'_' {
                i += 1;
            }
            if i < s.len() {
                i += 1;
            }
            continue;
        }
        if b == b'T' {
            i += 1;
            while i < s.len() && s[i] != b'_' {
                i += 1;
            }
            if i < s.len() {
                i += 1;
            }
            continue;
        }
        if b == b'I' || b == b'N' || b == b'L' {
            depth += 1;
        } else if b == b'E' {
            depth -= 1;
            if depth == 0 {
                return &s[i + 1..];
            }
        }
        i += 1;
    }
    b""
}

fn same_mangled_params(a: &Member, b: &Member) -> bool {
    if a.constant != b.constant || a.volatile_ != b.volatile_ || a.ref_qual != b.ref_qual {
        return false;
    }
    let ap = mangled_params(a.mangled());
    let bp = mangled_params(b.mangled());
    !ap.is_empty() && ap == bp
}
