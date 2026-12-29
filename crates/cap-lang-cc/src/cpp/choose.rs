// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;

use crate::error::Error;
use crate::parse::parser::Parser;

use super::deduce::{NOT_ARITHMETIC, arithmetic, promotes, same_arithmetic};
use super::lisp::{Lisp, NIL, parameter};
use super::state::{CANDIDATES, Candidates, NONE, PARAMS, Role};
use super::support::Line;

const CONVERSION: u8 = 1;
const ELLIPSIS: u8 = 0;
const EXACT: u8 = 3;
const FITS: u8 = 10;
const NO_FIT: u8 = 11;
const PROMOTION: u8 = 2;
const UNKNOWN: u8 = 12;

pub(crate) struct Choice {
    pub best: usize,
    pub tied: usize,
    pub ties: [usize; CANDIDATES],
    pub tie_count: usize,
    pub unknown: bool,
}

impl Parser {
    pub(crate) fn cpp_argument_list(
        &mut self,
        system: &mut System,
        close: &[u8],
        lead: bool,
    ) -> Result<(), Error> {
        let base = self.mark();
        let mut types = Line::new();
        let mut bounds = [(0u64, 0u64); PARAMS];
        let mut n = 0;
        while !self.is(close) {
            if n > 0 {
                self.expect(system, b",")?;
            }
            if lead || n > 0 {
                self.write(system, b" ")?;
            }
            let start = self.mark();
            self.assignment_expression(system)?;
            if !self.cpp_note_argument(system, n, start, base, &mut types, &mut bounds)? {
                return Err(Error::at(
                    b"R010",
                    &self.t,
                    &[b"too many arguments to choose an overload by (PARAMS)"],
                ));
            }
            n += 1;
        }
        self.cpp_keep_arguments(&types, &bounds, n);
        Ok(())
    }

    pub(crate) fn cpp_best(
        &mut self,
        system: &mut System,
        signatures: &[(u64, u64)],
        count: usize,
    ) -> Result<Choice, Error> {
        let mut v = Line::new();
        v.put(b"[");
        v.put(self.cpp.argument_types.get());
        v.put(b"]");
        let mut a = Lisp::new();
        let args = match a.read(v.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let mut choice = Choice {
            best: NONE,
            tied: NONE,
            ties: [NONE; CANDIDATES],
            tie_count: 0,
            unknown: false,
        };
        let mut best_ranks = [ELLIPSIS; PARAMS];
        let mut i = 0;
        while i < count {
            let mut ranks = [ELLIPSIS; PARAMS];
            let fit = self.cpp_ranks(system, signatures[i], &a, args, &mut ranks)?;
            if fit == UNKNOWN {
                choice.unknown = true;
            } else if fit == FITS {
                if choice.best == NONE || better(&ranks, &best_ranks) {
                    choice.best = i;
                    choice.tied = NONE;
                    choice.ties[0] = i;
                    choice.tie_count = 1;
                    best_ranks = ranks;
                } else if !better(&best_ranks, &ranks) {
                    choice.tied = i;
                    if choice.tie_count < CANDIDATES {
                        choice.ties[choice.tie_count] = i;
                        choice.tie_count += 1;
                    }
                }
            }
            i += 1;
        }
        Ok(choice)
    }

    fn cpp_break_member_tie(
        &self,
        choice: &Choice,
        found: &Candidates,
        want_const: bool,
        resolve_non_const: bool,
    ) -> usize {
        let mut pool = [NONE; CANDIDATES];
        let mut n = choice.tie_count;
        let mut i = 0;
        while i < n {
            pool[i] = choice.ties[i];
            i += 1;
        }
        if n > 1 {
            let mut keep = [NONE; CANDIDATES];
            let mut kn = 0;
            let mut j = 0;
            while j < n {
                if self.cpp.member_at(found.found[pool[j]]).ref_qual != 2 {
                    keep[kn] = pool[j];
                    kn += 1;
                }
                j += 1;
            }
            if kn > 0 && kn < n {
                pool = keep;
                n = kn;
            }
        }
        if n > 1 && (want_const || resolve_non_const) {
            let mut keep = [NONE; CANDIDATES];
            let mut kn = 0;
            let mut j = 0;
            while j < n {
                if self.cpp.member_at(found.found[pool[j]]).constant == want_const {
                    keep[kn] = pool[j];
                    kn += 1;
                }
                j += 1;
            }
            if kn > 0 && kn < n {
                pool = keep;
                n = kn;
            }
        }
        if n > 1 {
            let mut keep = [NONE; CANDIDATES];
            let mut kn = 0;
            let mut j = 0;
            while j < n {
                if !self.cpp.member_at(found.found[pool[j]]).volatile_ {
                    keep[kn] = pool[j];
                    kn += 1;
                }
                j += 1;
            }
            if kn > 0 && kn < n {
                pool = keep;
                n = kn;
            }
        }
        if n > 1 {
            let mut keep = [NONE; CANDIDATES];
            let mut kn = 0;
            let mut j = 0;
            while j < n {
                if !self
                    .cpp
                    .member_at(found.found[pool[j]])
                    .mangled()
                    .ends_with(b"Dn")
                {
                    keep[kn] = pool[j];
                    kn += 1;
                }
                j += 1;
            }
            if kn > 0 && kn < n {
                pool = keep;
                n = kn;
            }
        }
        if n > 1 {
            let mut max_reads = 0u32;
            let mut j = 0;
            while j < n {
                let r = self.cpp.member_at(found.found[pool[j]]).reads;
                if j == 0 || r > max_reads {
                    max_reads = r;
                }
                j += 1;
            }
            let mut keep = [NONE; CANDIDATES];
            let mut kn = 0;
            let mut j = 0;
            while j < n {
                if self.cpp.member_at(found.found[pool[j]]).reads == max_reads {
                    keep[kn] = pool[j];
                    kn += 1;
                }
                j += 1;
            }
            if kn > 0 && kn < n {
                pool = keep;
                n = kn;
            }
        }
        if n == 1 { pool[0] } else { NONE }
    }

    pub(crate) fn cpp_carry_defaults(
        &mut self,
        system: &mut System,
        c: u64,
        line: &Line,
        kept: (u64, u64),
    ) -> Result<(), Error> {
        if kept.1 <= kept.0 {
            return Ok(());
        }
        let mut earlier = Line::new();
        self.cpp_get(system, kept, &mut earlier)?;
        let mut k = Lisp::new();
        let mut l = Lisp::new();
        let (kf, lf) = match (k.read(earlier.get()), l.read(line.get())) {
            (Some(a), Some(b)) => (a, b),
            _ => return Err(self.cpp_long()),
        };
        let mut kp = first_vector(&k, kf);
        let mut lp = first_vector(&l, lf);
        kp = if kp == NIL { NIL } else { k.first(kp) };
        lp = if lp == NIL { NIL } else { l.first(lp) };
        let mut at = [(0usize, NIL, false); PARAMS];
        let mut n = 0;
        while kp != NIL && lp != NIL && n < PARAMS {
            let (kt, knext) = parameter(&k, kp);
            let (lt, lnext) = parameter(&l, lp);
            if kt == NIL || lt == NIL {
                break;
            }
            let v = default_of(&k, k.next(kt));
            let map = l.next(lt);
            let has_map = map != NIL && l.shape(map) == super::lisp::Shape::Map;
            if v != NIL && default_of(&l, map) == NIL {
                let offset = if has_map {
                    l.nodes[map].end - 1
                } else {
                    l.nodes[lt].end
                };
                at[n] = (offset, v, has_map);
                n += 1;
            }
            kp = knext;
            lp = lnext;
        }
        while n > 0 {
            n -= 1;
            let (offset, v, into_map) = at[n];
            let mut text = Line::new();
            text.put(if into_map {
                b", :cpp/default " as &[u8]
            } else {
                b" {:cpp/default "
            });
            text.put(k.bytes(v));
            if !into_map {
                text.put(b"}");
            }
            if text.overflow {
                return Err(self.cpp_long());
            }
            self.out.insert(system, c + offset as u64, text.get())?;
        }
        Ok(())
    }

    pub(crate) fn cpp_choose_member(
        &mut self,
        system: &mut System,
        k: usize,
    ) -> Result<usize, Error> {
        let want_const = self.cpp.method != NONE && self.cpp.member_at(self.cpp.method).constant;
        self.cpp_choose_member_with_const(system, k, want_const)
    }

    pub(crate) fn cpp_choose_member_with_const(
        &mut self,
        system: &mut System,
        k: usize,
        want_const: bool,
    ) -> Result<usize, Error> {
        let member = self.cpp.member_at(k);
        let (choice, found) = self.cpp_member_choice(system, k)?;
        let mut picked = choice.best;
        if choice.best != NONE && choice.tied != NONE && !choice.unknown {
            picked = self.cpp_break_member_tie(&choice, &found, want_const, true);
        }
        if picked == NONE || choice.unknown {
            let cl = self.cpp.class_at(member.class);
            return Err(Error::at(
                b"X005",
                &self.t,
                &[
                    b"a call no single overload of `",
                    if member.role == Role::Constructor {
                        cl.name()
                    } else {
                        member.name()
                    },
                    b"` fits best (overloads differing in references are chosen by their \
                      arguments' types alone) is not in the covered C++ subset \
                      (specification section 11.4)",
                ],
            ));
        }
        let best = found.found[picked];
        let mut bm = self.cpp.member_at(best);
        bm.used = true;
        self.cpp.set_member(best, &bm);
        Ok(best)
    }

    pub(crate) fn cpp_chosen_member_call(
        &mut self,
        system: &mut System,
        m: u64,
        k: usize,
        object: &Line,
    ) -> Result<(), Error> {
        let start = self.mark();
        self.write(system, b"(call ")?;
        let callee = self.mark();
        if object.length > 0 {
            self.write(system, b" ")?;
            self.write(system, object.get())?;
        }
        let base = self.mark();
        self.cpp_argument_list(system, b")", true)?;
        self.expect(system, b")")?;
        let receiver_const =
            self.cpp.member_at(k).constant || self.cpp_receiver_const(system, object);
        let chosen = self.cpp_choose_member_with_const(system, k, receiver_const)?;
        self.cpp.mark_member_used(chosen);
        let member = self.cpp.member_at(chosen);
        let mut p = 0;
        while p < PARAMS {
            let class = member.classes[p];
            if class != super::state::NO_PARAM && class >> 24 == super::state::BY_COPY {
                return Err(self.cpp_not_covered(
                    b"by-value class arguments of overloads chosen by their arguments",
                ));
            }
            p += 1;
        }
        let end = self.mark();
        let mut text = [0u8; super::support::LINE];
        if end - base > text.len() as u64 {
            return Err(self.cpp_long());
        }
        let n = self
            .out
            .copy(system, base, &mut text[..(end - base) as usize])?;
        self.out.truncate(base);
        let mut args = Line::new();
        borrowed(
            &text[..n],
            &self.cpp.argument_bounds,
            self.cpp.argument_count,
            member.references,
            member.reads,
            &mut args,
        );
        let given = self.cpp.argument_count;
        let defaults = self.cpp_defaults_into(system, member.signature, given, &mut args)?;
        if args.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, args.get())?;
        self.write(system, b")")?;
        self.out.insert(system, callee, member.mangled())?;
        self.cpp_mark_defaults(system, start, defaults)?;
        self.cpp_reference_result(system, m, member.signature)
    }

    pub(crate) fn cpp_chosen_overload(
        &mut self,
        system: &mut System,
        k: usize,
    ) -> Result<usize, Error> {
        self.cpp_chosen_overload_with_const(system, k, false)
    }

    pub(crate) fn cpp_chosen_overload_with_const(
        &mut self,
        system: &mut System,
        k: usize,
        receiver_const: bool,
    ) -> Result<usize, Error> {
        let (choice, found) = self.cpp_member_choice(system, k)?;
        if choice.best == NONE || choice.unknown {
            return Ok(NONE);
        }
        let picked = if choice.tied != NONE {
            let p = self.cpp_break_member_tie(&choice, &found, receiver_const, false);
            if p == NONE {
                return Ok(NONE);
            }
            p
        } else {
            choice.best
        };
        let best = found.found[picked];
        let mut bm = self.cpp.member_at(best);
        bm.used = true;
        self.cpp.set_member(best, &bm);
        Ok(best)
    }

    pub(crate) fn cpp_chosen_temporary_ctor(
        &mut self,
        system: &mut System,
        k: usize,
        tmp_name: &[u8],
        close: &[u8],
    ) -> Result<(), Error> {
        let callee = self.mark();
        self.write(system, b" (addr-of ")?;
        self.write(system, tmp_name)?;
        self.write(system, b")")?;
        let base = self.mark();
        self.cpp_argument_list(system, close, true)?;
        self.expect(system, close)?;
        let chosen = self.cpp_choose_member(system, k)?;
        let member = self.cpp.member_at(chosen);
        self.cpp.mark_member_used(chosen);
        let end = self.mark();
        let mut text = [0u8; super::support::LINE];
        if end - base > text.len() as u64 {
            return Err(self.cpp_long());
        }
        let n = self
            .out
            .copy(system, base, &mut text[..(end - base) as usize])?;
        self.out.truncate(base);
        let mut args = Line::new();
        borrowed(
            &text[..n],
            &self.cpp.argument_bounds,
            self.cpp.argument_count,
            member.references,
            member.reads,
            &mut args,
        );
        let given = self.cpp.argument_count;
        let _ = self.cpp_defaults_into(system, member.signature, given, &mut args)?;
        if args.overflow {
            return Err(self.cpp_long());
        }
        self.write(system, args.get())?;
        self.out.insert(system, callee, member.mangled())
    }

    pub(crate) fn cpp_defaults_after(
        &mut self,
        system: &mut System,
        kept: (u64, u64),
        n: usize,
    ) -> Result<usize, Error> {
        let mut out = Line::new();
        let given = self.cpp_defaults_into(system, kept, n, &mut out)?;
        self.write(system, out.get())?;
        Ok(given)
    }

    pub(crate) fn cpp_defaults_into(
        &mut self,
        system: &mut System,
        kept: (u64, u64),
        n: usize,
        out: &mut Line,
    ) -> Result<usize, Error> {
        if kept.1 <= kept.0 {
            return Ok(0);
        }
        let mut given = 0;
        let mut sig = Line::new();
        self.cpp_get(system, kept, &mut sig)?;
        let mut l = Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = first_vector(&l, form);
        let mut p = if params == NIL { NIL } else { l.first(params) };
        let mut i = 0;
        while p != NIL {
            let (ty, after) = parameter(&l, p);
            if ty == NIL {
                break;
            }
            if i >= n {
                let v = default_of(&l, l.next(ty));
                if v == NIL {
                    break;
                }
                out.put(b" ");
                let mut wrote_zero = false;
                if l.is(v, b"cast") {
                    let h = l.first(v);
                    if h != NIL {
                        let t_node = l.next(h);
                        let val_node = if t_node != NIL { l.next(t_node) } else { NIL };
                        if t_node != NIL
                            && val_node != NIL
                            && l.next(val_node) == NIL
                            && l.bytes(val_node) == b"(the int 0)"
                            && self.cpp.class(l.bytes(t_node)) != NONE
                        {
                            out.put(b"(zero-init ");
                            out.put(l.bytes(t_node));
                            out.put(b")");
                            wrote_zero = true;
                        }
                    }
                }
                if !wrote_zero {
                    let vb = l.bytes(v);
                    let mut wrote_static = false;
                    if self.cpp.class != NONE && !vb.is_empty() && vb[0] != b'(' {
                        let (mk, _) = self.cpp.member(self.cpp.class, vb);
                        if mk != NONE {
                            let mem = self.cpp.member_at(mk);
                            if mem.static_ && mem.role == super::state::Role::Method {
                                self.cpp.mark_member_used(mk);
                                out.put(mem.mangled());
                                wrote_static = true;
                            }
                        }
                    }
                    if !wrote_static {
                        out.put(vb);
                    }
                }
                given += 1;
            }
            i += 1;
            p = after;
        }
        if out.overflow {
            return Err(self.cpp_long());
        }
        Ok(given)
    }

    pub(crate) fn cpp_keep_arguments(
        &mut self,
        types: &Line,
        bounds: &[(u64, u64); PARAMS],
        n: usize,
    ) {
        self.cpp.argument_types.clear();
        self.cpp.argument_types.put(types.get());
        self.cpp.argument_bounds = *bounds;
        self.cpp.argument_count = n;
    }

    pub(crate) fn cpp_mark_defaults(
        &mut self,
        system: &mut System,
        at: u64,
        n: usize,
    ) -> Result<(), Error> {
        if n == 0 {
            return Ok(());
        }
        let mut meta = Line::new();
        defaults_meta(n, &mut meta);
        self.wrap(system, at, meta.get())
    }

    pub(crate) fn cpp_member_choice(
        &mut self,
        system: &mut System,
        k: usize,
    ) -> Result<(Choice, Candidates), Error> {
        let member = self.cpp.member_at(k);
        let all = self.cpp.overloads(k);
        let copy = self.cpp_is_copy_constructor(k);
        let mut found = Candidates::new();
        let mut signatures = [(0u64, 0u64); CANDIDATES];
        let mut i = 0;
        while i < all.count {
            let o = all.found[i];
            i += 1;
            if member.role == Role::Constructor && !copy && self.cpp_is_copy_constructor(o) {
                continue;
            }
            signatures[found.count] = self.cpp.member_at(o).signature;
            found.found[found.count] = o;
            found.count += 1;
        }
        let choice = self.cpp_best(system, &signatures, found.count)?;
        Ok((choice, found))
    }

    pub(crate) fn cpp_name_chosen(
        &mut self,
        system: &mut System,
        k: usize,
        at: (u64, u64),
    ) -> Result<usize, Error> {
        self.cpp_name_chosen_with_const(system, k, at, false)
    }

    pub(crate) fn cpp_name_chosen_with_const(
        &mut self,
        system: &mut System,
        k: usize,
        at: (u64, u64),
        receiver_const: bool,
    ) -> Result<usize, Error> {
        if at.1 <= at.0 || k == NONE || self.cpp.overloads(k).count < 2 {
            return Ok(k);
        }
        let chosen = self.cpp_chosen_overload_with_const(system, k, receiver_const)?;
        if chosen == NONE {
            return Ok(k);
        }
        self.out.remove(system, at.0, at.1)?;
        let cm = self.cpp.member_at(chosen);
        self.out.insert(system, at.0, cm.mangled())?;
        Ok(chosen)
    }

    pub(crate) fn cpp_note_argument(
        &mut self,
        system: &mut System,
        n: usize,
        start: u64,
        base: u64,
        types: &mut Line,
        bounds: &mut [(u64, u64); PARAMS],
    ) -> Result<bool, Error> {
        if n >= PARAMS {
            return Ok(false);
        }
        if n > 0 {
            types.put(b" ");
        }
        let mut ty = Line::new();
        if self.cpp_argument_type(system, start, &mut ty).is_err() || ty.overflow {
            ty.clear();
            ty.put(b"?");
        }
        types.put(ty.get());
        bounds[n] = (start - base, self.mark() - base);
        if types.overflow {
            return Err(self.cpp_long());
        }
        Ok(true)
    }

    pub(crate) fn cpp_overloads_differ(
        &mut self,
        system: &mut System,
        k: usize,
    ) -> Result<bool, Error> {
        let member = self.cpp.member_at(k);
        if !(member.role == Role::Method || member.role == Role::Constructor)
            || member.template != NONE
        {
            return Ok(false);
        }
        let found = self.cpp.overloads(k);
        if found.count < 2 {
            return Ok(false);
        }
        let copy = self.cpp_is_copy_constructor(k) || self.cpp_is_move_constructor(k);
        let mut base = NONE;
        let mut base_lease = false;
        let mut i = 0;
        while i < found.count {
            let o = self.cpp.member_at(found.found[i]);
            let skipped = o.deleted
                || (o.role == Role::Constructor
                    && !copy
                    && (self.cpp_is_copy_constructor(found.found[i])
                        || self.cpp_is_move_constructor(found.found[i])));
            if !skipped {
                let o_lease = self.cpp_member_returns_lease(system, o.signature)?;
                if base == NONE {
                    base = found.found[i];
                    base_lease = o_lease;
                } else {
                    let bm = self.cpp.member_at(base);
                    if o.references != bm.references || o.reads != bm.reads || o_lease != base_lease
                    {
                        return Ok(true);
                    }
                }
            }
            i += 1;
        }
        Ok(false)
    }

    fn cpp_ranks(
        &mut self,
        system: &mut System,
        signature: (u64, u64),
        a: &Lisp,
        args: usize,
        ranks: &mut [u8; PARAMS],
    ) -> Result<u8, Error> {
        if signature.1 <= signature.0 {
            return Ok(UNKNOWN);
        }
        let mut sig = Line::new();
        self.cpp_get(system, signature, &mut sig)?;
        let mut l = Lisp::new();
        let form = match l.read(sig.get()) {
            Some(f) => f,
            None => return Err(self.cpp_long()),
        };
        let params = first_vector(&l, form);
        let mut p = if params == NIL { NIL } else { l.first(params) };
        let mut arg = a.first(args);
        let mut i = 0;
        while arg != NIL {
            if p != NIL && l.bytes(p) == b"..." {
                return Ok(FITS);
            }
            let (ty, after) = parameter(&l, p);
            if ty == NIL {
                return Ok(NO_FIT);
            }
            let (want_raw, have_raw) = (l.bytes(stripped(&l, ty)), a.bytes(stripped(a, arg)));
            let mut want_c = Line::new();
            let mut have_c = Line::new();
            self.canonical_types(want_raw, &mut want_c, 0);
            self.canonical_types(have_raw, &mut have_c, 0);
            let (want, have) = (
                if want_c.length > 0 {
                    want_c.get()
                } else {
                    want_raw
                },
                if have_c.length > 0 {
                    have_c.get()
                } else {
                    have_raw
                },
            );
            let mut rank = rank_of(want, have);
            if rank == UNKNOWN {
                let wc = self.class_through(want_raw);
                let hc = self.class_through(have_raw);
                if (arithmetic(want) != NOT_ARITHMETIC
                    || want.starts_with(b"(ptr ")
                    || want.starts_with(b"(sealed-cap "))
                    && hc != NONE
                {
                    let mut conv_fits = false;
                    let mut cur = hc;
                    let mut steps = 0usize;
                    while cur != NONE && steps < 8 && !conv_fits {
                        let mut mi = 0usize;
                        while mi < self.cpp.member_count {
                            let mem = self.cpp.member_at(mi);
                            if mem.class == cur
                                && mem.role == Role::Method
                                && !mem.explicit_
                                && mem.template == NONE
                                && mem.name().starts_with(b"operator ")
                            {
                                let mut msig = Line::new();
                                self.cpp_get(system, mem.signature, &mut msig)?;
                                let mut ml = Lisp::new();
                                if let Some(mf) = ml.read(msig.get()) {
                                    let mps = super::classes::fn_parameters(&ml, mf);
                                    let mres = if mps != NIL { ml.next(mps) } else { NIL };
                                    if mres != NIL {
                                        let r_raw = ml.bytes(stripped(&ml, mres));
                                        let mut r_c = Line::new();
                                        self.canonical_types(r_raw, &mut r_c, 0);
                                        let r_ty = if r_c.length > 0 { r_c.get() } else { r_raw };
                                        let rr = rank_of(want, r_ty);
                                        if rr != NO_FIT && rr != UNKNOWN {
                                            conv_fits = true;
                                            break;
                                        }
                                    }
                                }
                            }
                            mi += 1;
                        }
                        cur = self.cpp.class_at(cur).base;
                        steps += 1;
                    }
                    rank = if conv_fits { CONVERSION } else { NO_FIT };
                } else if (arithmetic(have) != NOT_ARITHMETIC && wc != NONE)
                    || ((have.starts_with(b"(ptr ") || have.starts_with(b"(sealed-cap "))
                        && wc != NONE)
                    || (wc != NONE && hc != NONE && wc != hc && self.base_steps(hc, wc) == 0)
                    || (arithmetic(want) != NOT_ARITHMETIC
                        && (have.starts_with(b"enum.") || self.cpp_is_enum_lisp(have)))
                {
                    let want_nonconst_lref =
                        l.is(ty, b"lease") && l.bytes(l.nth(ty, 1)) == b"write";
                    rank = if !want_nonconst_lref && self.converts(system, have, want)? == Some(true)
                    {
                        CONVERSION
                    } else {
                        NO_FIT
                    };
                }
            }
            if rank == UNKNOWN || rank == NO_FIT {
                return Ok(rank);
            }
            if i < PARAMS {
                ranks[i] = rank;
            }
            i += 1;
            arg = a.next(arg);
            p = after;
        }
        while p != NIL && l.bytes(p) != b"..." {
            let (ty, after) = parameter(&l, p);
            if ty == NIL || default_of(&l, l.next(ty)) == NIL {
                return Ok(NO_FIT);
            }
            p = after;
        }
        Ok(FITS)
    }

    pub(crate) fn cpp_receiver_const(&mut self, system: &mut System, object: &Line) -> bool {
        if object.length == 0 {
            return self.cpp.method != NONE && self.cpp.member_at(self.cpp.method).constant;
        }
        if self.cpp.method != NONE
            && self.cpp.member_at(self.cpp.method).constant
            && (object.get() == b"this"
                || super::declarations::find(object.get(), b"(deref this)").is_some())
        {
            return true;
        }
        if object.get().starts_with(b"(addr-of ") && object.get().ends_with(b")") {
            let mut inner = &object.get()[9..object.get().len() - 1];
            if inner.starts_with(b"(deref ") && inner.ends_with(b")") {
                inner = &inner[7..inner.len() - 1];
            }
            if let Ok(vid) = self.pp.intern(system, inner) {
                let vi = self.cpp.variable(vid, self.scope.depth);
                if vi != NONE && self.cpp.variables[vi].ty.1 > self.cpp.variables[vi].ty.0 {
                    let mut vty = Line::new();
                    if self
                        .cpp_get(system, self.cpp.variables[vi].ty, &mut vty)
                        .is_ok()
                    {
                        let s = vty.get();
                        if s.starts_with(b"(const ")
                            || s.starts_with(b"(lease read ")
                            || s.starts_with(b"(ptr (const ")
                        {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
}

fn better(a: &[u8; PARAMS], b: &[u8; PARAMS]) -> bool {
    let mut some = false;
    let mut i = 0;
    while i < PARAMS {
        if a[i] < b[i] {
            return false;
        }
        if a[i] > b[i] {
            some = true;
        }
        i += 1;
    }
    some
}

pub(crate) fn borrowed(
    text: &[u8],
    bounds: &[(u64, u64); PARAMS],
    count: usize,
    refs: u32,
    reads: u32,
    out: &mut Line,
) {
    let mut at = 0;
    let mut i = 0;
    while i < count {
        let (start, end) = (bounds[i].0 as usize, bounds[i].1 as usize);
        if i < 32 && refs & (1 << i) != 0 && end <= text.len() && at <= start {
            out.put(&text[at..start]);
            out.put(if reads & (1 << i) != 0 {
                b"(borrow " as &[u8]
            } else {
                b"(borrow-mut "
            });
            out.put(&text[start..end]);
            out.put(b")");
            at = end;
        }
        i += 1;
    }
    out.put(&text[at..]);
}

pub(crate) fn default_of(l: &Lisp, m: usize) -> usize {
    if m == NIL || l.shape(m) != super::lisp::Shape::Map {
        return NIL;
    }
    let mut k = l.first(m);
    while k != NIL {
        let v = l.next(k);
        if l.bytes(k) == b":cpp/default" {
            return v;
        }
        if v == NIL {
            break;
        }
        k = l.next(v);
    }
    NIL
}

pub(crate) fn defaults_meta(n: usize, out: &mut Line) {
    out.put(b"^{:cpp/defaults ");
    out.number(n as u64);
    out.put(b"} ");
}

pub(crate) fn first_vector(l: &Lisp, form: usize) -> usize {
    let mut v = l.first(form);
    while v != NIL && l.shape(v) != super::lisp::Shape::Vector {
        v = l.next(v);
    }
    v
}

fn rank_of(want: &[u8], have: &[u8]) -> u8 {
    if have == b"?" {
        return UNKNOWN;
    }
    if want == have {
        return EXACT;
    }
    let (w, h) = (arithmetic(want), arithmetic(have));
    if w != NOT_ARITHMETIC && h != NOT_ARITHMETIC {
        return if same_arithmetic(w, h) {
            EXACT
        } else if promotes(h, w) {
            PROMOTION
        } else {
            CONVERSION
        };
    }
    let (wp, hp) = (want.starts_with(b"(ptr "), have.starts_with(b"(ptr "));
    let (wn, hn) = (want == b"std.nullptr_t", have == b"std.nullptr_t");
    if wn {
        return NO_FIT;
    }
    if hn {
        return if wp || (w != NOT_ARITHMETIC && same_arithmetic(w, arithmetic(b"bool"))) {
            CONVERSION
        } else {
            NO_FIT
        };
    }
    if wp && hp {
        return CONVERSION;
    }
    if hp && w != NOT_ARITHMETIC && same_arithmetic(w, arithmetic(b"bool")) {
        return CONVERSION;
    }
    if (wp && h != NOT_ARITHMETIC) || (hp && w != NOT_ARITHMETIC) {
        return NO_FIT;
    }
    UNKNOWN
}

fn stripped(l: &Lisp, mut n: usize) -> usize {
    loop {
        if l.is(n, b"lease") {
            n = l.nth(n, 2);
        } else if l.is(n, b"const") || l.is(n, b"volatile") || l.is(n, b"rref") {
            n = l.nth(n, 1);
        } else {
            return n;
        }
    }
}
