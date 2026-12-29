// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::binding_name;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::integer;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::lookup;
use crate::source::next;
use crate::source::span;
use crate::source::symbol;
use crate::text::Name;

use super::MAX_OCT_SITES;
use super::NO_VAR;
use super::OCT_DIMS;
use super::OctSiteResult;
use super::OctVerdict;
use super::Octagon;

/// LISP-direct Octagon DBM spatial bounds analyzer scaling up to 64 live integer variables.
pub struct OctagonSpatial {
    pub vars: [Name; OCT_DIMS],
    pub nonneg: [bool; OCT_DIMS],
    pub var_count: usize,
    pub ptr_names: [Name; OCT_DIMS],
    pub ptr_len_var: [usize; OCT_DIMS],
    pub ptr_len_const: [i64; OCT_DIMS],
    pub ptr_has_const_len: [bool; OCT_DIMS],
    pub ptr_count: usize,
    pub results: [OctSiteResult; MAX_OCT_SITES],
    pub result_count: usize,
    pub budget_exceeded: bool,
    pub(super) max_steps: u32,
}

impl OctagonSpatial {
    /// Analyse a canonical CAP LISP `(defn ...)` form using the 64-dim Octagon DBM.
    pub fn analyse_function(
        system: &mut System,
        nodes: &mut Nodes,
        max_steps: u32,
    ) -> Result<OctagonSpatial, Error> {
        let mut analysis = OctagonSpatial::new(max_steps);
        let h = match head(system, nodes, 0)? {
            Some(h) if h.is(b"defn") => h,
            _ => return Ok(analysis),
        };
        let _ = h;
        let name_node = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        // First collect all integer variables and pointer length annotations from params + body.
        let params_node = at;
        let ret_node = next(system, nodes, params_node)?;
        let first_body = if ret_node != NO_NODE {
            next(system, nodes, ret_node)?
        } else {
            NO_NODE
        };

        // Pass 1: collect params (so `counted-by` can reference any param).
        let mut deferred_ptr = [Name::new(); OCT_DIMS];
        let mut deferred_len = [Name::new(); OCT_DIMS];
        let mut deferred_count = 0usize;
        if is_vector(system, nodes, params_node)? {
            let mut p = get(system, nodes, params_node)?.first;
            while p != NO_NODE {
                let (pn, _) = binding_name(system, nodes, p)?;
                let pname = symbol(system, nodes, pn)?;
                let ty = next(system, nodes, p)?;
                if ty == NO_NODE {
                    break;
                }
                let mut after = next(system, nodes, ty)?;
                let mut attr_map = NO_NODE;
                if after != NO_NODE && is_map(system, nodes, after)? {
                    attr_map = after;
                    after = next(system, nodes, after)?;
                }
                if let Some(name) = pname {
                    if Self::is_int_type(system, nodes, ty)? {
                        let nonneg = Self::is_unsigned_type(system, nodes, ty)?;
                        let _ = analysis.intern_var(name, nonneg);
                    } else if attr_map != NO_NODE {
                        let cb = lookup(system, nodes, attr_map, b":counted-by")?;
                        if cb != NO_NODE {
                            if let Some(cval) = integer(system, nodes, cb)? {
                                analysis.set_ptr_len_const(name, cval);
                            } else if let Some(lname) = symbol(system, nodes, cb)?
                                && deferred_count < OCT_DIMS
                            {
                                deferred_ptr[deferred_count] = name;
                                deferred_len[deferred_count] = lname;
                                deferred_count += 1;
                            }
                        }
                    }
                }
                p = after;
            }
        }
        // Pass 1b: collect let-bound integer variables across body so Octagon has exact dims.
        let mut cur = first_body;
        while cur != NO_NODE {
            analysis.collect_vars(system, nodes, cur, 0)?;
            cur = next(system, nodes, cur)?;
        }
        let mut di = 0;
        while di < deferred_count {
            if let Some(v) = analysis.find_var(&deferred_len[di]) {
                analysis.set_ptr_len_var(deferred_ptr[di], v);
            }
            di += 1;
        }
        if analysis.var_count == 0 {
            return Ok(analysis);
        }
        let mut oct = match Octagon::new(analysis.var_count) {
            Some(o) => o,
            None => return Ok(analysis),
        };
        let mut i = 0;
        while i < analysis.var_count {
            if analysis.nonneg[i] {
                oct.add_ge_const(i, 0);
            }
            i += 1;
        }
        let mut cur = first_body;
        while cur != NO_NODE {
            analysis.walk(system, nodes, &mut oct, cur, 0)?;
            cur = next(system, nodes, cur)?;
        }
        if oct.budget_exceeded() {
            analysis.budget_exceeded = true;
        }
        oct.finish();
        Ok(analysis)
    }

    pub(super) fn assume_cond(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        oct: &mut Octagon,
        cond: u32,
        truth: bool,
    ) -> Result<(), Error> {
        if cond == NO_NODE || oct.is_bottom() {
            return Ok(());
        }
        let h = match head(system, nodes, cond)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        let a1 = child(system, nodes, cond, 1)?;
        let a2 = child(system, nodes, cond, 2)?;
        if w == b"not" {
            return self.assume_cond(system, nodes, oct, a1, !truth);
        }
        if (w == b"and" || w == b"and-then") && truth {
            self.assume_cond(system, nodes, oct, a1, true)?;
            return self.assume_cond(system, nodes, oct, a2, true);
        }
        if (w == b"or" || w == b"or-else") && !truth {
            self.assume_cond(system, nodes, oct, a1, false)?;
            return self.assume_cond(system, nodes, oct, a2, false);
        }
        let lhs = match self.parse_linear(system, nodes, a1)? {
            Some(v) => v,
            None => return Ok(()),
        };
        let rhs = match self.parse_linear(system, nodes, a2)? {
            Some(v) => v,
            None => return Ok(()),
        };
        // Normalize all comparisons into `(p1, p2, strict_or_eq)`:
        // kind: 0 = p1 < p2, 1 = p1 <= p2, 2 = p1 == p2
        let (p1, p2, kind) = match (w, truth) {
            (b"lt", true) | (b"ge", false) => (lhs, rhs, 0u8),
            (b"le", true) | (b"gt", false) => (lhs, rhs, 1u8),
            (b"gt", true) | (b"le", false) => (rhs, lhs, 0u8),
            (b"ge", true) | (b"lt", false) => (rhs, lhs, 1u8),
            (b"eq", true) | (b"ne", false) => (lhs, rhs, 2u8),
            _ => return Ok(()),
        };
        let adj = if kind == 0 { -1i64 } else { 0i64 };
        match (p1, p2) {
            ((Some(vx), cx), (Some(vy), cy)) => {
                if let Some(diff) = cy.checked_sub(cx)
                    && let Some(d) = diff.checked_add(adj)
                {
                    if kind == 2 {
                        oct.add_eq_diff(vx, vy, d);
                    } else {
                        oct.add_le_diff(vx, vy, d);
                    }
                }
            }
            ((Some(vx), cx), (None, cy)) => {
                if let Some(diff) = cy.checked_sub(cx)
                    && let Some(d) = diff.checked_add(adj)
                {
                    if kind == 2 {
                        oct.add_eq_const(vx, d);
                    } else {
                        oct.add_le_const(vx, d);
                    }
                }
            }
            ((None, cx), (Some(vy), cy)) => {
                if let Some(diff) = cx.checked_sub(cy)
                    && let Some(d) = diff.checked_sub(adj)
                {
                    if kind == 2 {
                        oct.add_eq_const(vy, d);
                    } else {
                        oct.add_ge_const(vy, d);
                    }
                }
            }
            ((None, cx), (None, cy)) => {
                let sat = match kind {
                    0 => cx < cy,
                    1 => cx <= cy,
                    _ => cx == cy,
                };
                if !sat {
                    oct.bottom = true;
                }
            }
        }
        oct.close(self.max_steps);
        Ok(())
    }

    pub(super) fn check_index(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        oct: &mut Octagon,
        node: u32,
        ptr_node: u32,
        idx_node: u32,
    ) -> Result<(), Error> {
        let ptr = match symbol(system, nodes, ptr_node)? {
            Some(p) => p,
            None => return Ok(()),
        };
        let p_idx = match self.find_ptr(&ptr) {
            Some(i) => i,
            None => return Ok(()),
        };
        let idx_lin = match self.parse_linear(system, nodes, idx_node)? {
            Some(l) => l,
            None => {
                let sp = span(system, nodes, node)?;
                self.record_site(node, sp, ptr, OctVerdict::Unknown);
                return Ok(());
            }
        };
        let sp = span(system, nodes, node)?;
        let verdict = match idx_lin {
            (Some(vi), ci) => {
                if self.ptr_has_const_len[p_idx] {
                    let len_c = self.ptr_len_const[p_idx];
                    let ge0 = match ci.checked_neg() {
                        Some(lo) => oct.entails_ge_const(vi, lo, self.max_steps),
                        None => false,
                    };
                    let lt_len = match len_c.checked_sub(ci) {
                        Some(v) => match v.checked_sub(1) {
                            Some(hi) => oct.entails_le_const(vi, hi, self.max_steps),
                            None => false,
                        },
                        None => false,
                    };
                    let oob_hi = match len_c.checked_sub(ci) {
                        Some(hi) => oct.entails_ge_const(vi, hi, self.max_steps),
                        None => false,
                    };
                    let oob_lo = match ci.checked_neg() {
                        Some(lo) => match lo.checked_sub(1) {
                            Some(hi) => oct.entails_le_const(vi, hi, self.max_steps),
                            None => false,
                        },
                        None => false,
                    };
                    if ge0 && lt_len {
                        OctVerdict::Proven
                    } else if oob_hi || oob_lo {
                        OctVerdict::OutOfBounds
                    } else {
                        OctVerdict::Unknown
                    }
                } else {
                    let lv = self.ptr_len_var[p_idx];
                    if lv != NO_VAR {
                        let ge0 = match ci.checked_neg() {
                            Some(lo) => oct.entails_ge_const(vi, lo, self.max_steps),
                            None => false,
                        };
                        let lt_len = match ci.checked_neg() {
                            Some(v) => match v.checked_sub(1) {
                                Some(d) => oct.entails_le_diff(vi, lv, d, self.max_steps),
                                None => false,
                            },
                            None => false,
                        };
                        let oob_lo = match ci.checked_neg() {
                            Some(lo) => match lo.checked_sub(1) {
                                Some(hi) => oct.entails_le_const(vi, hi, self.max_steps),
                                None => false,
                            },
                            None => false,
                        };
                        let oob = oct.entails_le_diff(lv, vi, ci, self.max_steps) || oob_lo;
                        if ge0 && lt_len {
                            OctVerdict::Proven
                        } else if oob {
                            OctVerdict::OutOfBounds
                        } else {
                            OctVerdict::Unknown
                        }
                    } else {
                        OctVerdict::Unknown
                    }
                }
            }
            (None, ci) => {
                if self.ptr_has_const_len[p_idx] {
                    let len_c = self.ptr_len_const[p_idx];
                    if ci >= 0 && ci < len_c {
                        OctVerdict::Proven
                    } else {
                        OctVerdict::OutOfBounds
                    }
                } else {
                    let lv = self.ptr_len_var[p_idx];
                    if lv != NO_VAR {
                        if ci < 0 {
                            OctVerdict::OutOfBounds
                        } else {
                            let ok = match ci.checked_add(1) {
                                Some(req) => oct.entails_ge_const(lv, req, self.max_steps),
                                None => false,
                            };
                            if ok {
                                OctVerdict::Proven
                            } else if oct.entails_le_const(lv, ci, self.max_steps) {
                                OctVerdict::OutOfBounds
                            } else {
                                OctVerdict::Unknown
                            }
                        }
                    } else {
                        OctVerdict::Unknown
                    }
                }
            }
        };
        self.record_site(node, sp, ptr, verdict);
        Ok(())
    }

    pub(super) fn collect_vars(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, node)?
            && h.is(b"let")
        {
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        let nonneg = self.expr_is_unsigned(system, nodes, val)?;
                        if self.expr_is_int_like(system, nodes, val)? {
                            let _ = self.intern_var(vname, nonneg);
                        }
                    }
                    self.collect_vars(system, nodes, val, depth + 1)?;
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.collect_vars(system, nodes, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        let mut c = n.first;
        while c != NO_NODE {
            self.collect_vars(system, nodes, c, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub(super) fn expr_is_int_like(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        expr: u32,
    ) -> Result<bool, Error> {
        if integer(system, nodes, expr)?.is_some() {
            return Ok(true);
        }
        if let Some(s) = symbol(system, nodes, expr)? {
            return Ok(self.find_var(&s).is_some());
        }
        if let Some(h) = head(system, nodes, expr)? {
            let w = h.get();
            if w == b"the" || w == b"cast" {
                let ty = child(system, nodes, expr, 1)?;
                return Self::is_int_type(system, nodes, ty);
            }
            if w.starts_with(b"add.") || w.starts_with(b"sub.") || w == b"len" {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(super) fn expr_is_unsigned(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        expr: u32,
    ) -> Result<bool, Error> {
        if let Some(h) = head(system, nodes, expr)?
            && (h.is(b"the") || h.is(b"cast"))
        {
            let ty = child(system, nodes, expr, 1)?;
            return Self::is_unsigned_type(system, nodes, ty);
        }
        Ok(false)
    }

    pub(super) fn find_ptr(&self, ptr: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.ptr_count {
            if self.ptr_names[i] == *ptr {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn find_var(&self, name: &Name) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i] == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn intern_var(&mut self, name: Name, nonneg: bool) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i] == name {
                if nonneg {
                    self.nonneg[i] = true;
                }
                return Some(i);
            }
            i += 1;
        }
        if self.var_count >= OCT_DIMS {
            return None;
        }
        let id = self.var_count;
        self.vars[id] = name;
        self.nonneg[id] = nonneg;
        self.var_count += 1;
        Some(id)
    }

    pub(super) fn is_int_type(system: &mut System, nodes: &mut Nodes, ty_node: u32) -> Result<bool, Error> {
        if Self::is_unsigned_type(system, nodes, ty_node)? {
            return Ok(true);
        }
        if let Some(s) = symbol(system, nodes, ty_node)? {
            return Ok(s.is(b"isize")
                || s.is(b"i8")
                || s.is(b"i16")
                || s.is(b"i32")
                || s.is(b"i64")
                || s.is(b"i128"));
        }
        Ok(false)
    }

    pub(super) fn is_unsigned_type(system: &mut System, nodes: &mut Nodes, ty_node: u32) -> Result<bool, Error> {
        if let Some(s) = symbol(system, nodes, ty_node)? {
            return Ok(s.is(b"usize")
                || s.is(b"u8")
                || s.is(b"u16")
                || s.is(b"u32")
                || s.is(b"u64")
                || s.is(b"u128")
                || s.is(b"ptraddr"));
        }
        Ok(false)
    }

    pub fn lookup_verdict(&self, sp: Span) -> Option<OctVerdict> {
        let mut i = 0;
        while i < self.result_count {
            if self.results[i].span == sp {
                return Some(self.results[i].verdict);
            }
            i += 1;
        }
        None
    }

    pub fn new(max_steps: u32) -> OctagonSpatial {
        let dummy = OctSiteResult {
            node: NO_NODE,
            span: Span::new(0, cap_common::lisp::position::Position::new(), 0),
            ptr: Name::new(),
            verdict: OctVerdict::Unknown,
        };
        OctagonSpatial {
            vars: [Name::new(); OCT_DIMS],
            nonneg: [false; OCT_DIMS],
            var_count: 0,
            ptr_names: [Name::new(); OCT_DIMS],
            ptr_len_var: [NO_VAR; OCT_DIMS],
            ptr_len_const: [0; OCT_DIMS],
            ptr_has_const_len: [false; OCT_DIMS],
            ptr_count: 0,
            results: [dummy; MAX_OCT_SITES],
            result_count: 0,
            budget_exceeded: false,
            max_steps,
        }
    }

    pub(super) fn note_ptr_alloc(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        ptr: Name,
        init: u32,
    ) -> Result<(), Error> {
        let mut expr = init;
        if let Some(h) = head(system, nodes, expr)?
            && h.is(b"the")
        {
            let ty = child(system, nodes, expr, 1)?;
            if let Some(th) = head(system, nodes, ty)?
                && th.is(b"array")
            {
                let count_node = child(system, nodes, ty, 2)?;
                if let Some(c) = integer(system, nodes, count_node)? {
                    self.set_ptr_len_const(ptr, c);
                    return Ok(());
                }
            }
            expr = child(system, nodes, expr, 2)?;
        }
        if let Some(h) = head(system, nodes, expr)?
            && (h.is(b"c/malloc") || h.is(b"malloc"))
        {
            let sz = child(system, nodes, expr, 1)?;
            if let Some(c) = integer(system, nodes, sz)? {
                self.set_ptr_len_const(ptr, c);
            } else if let Some(s) = symbol(system, nodes, sz)?
                && let Some(v) = self.find_var(&s)
            {
                self.set_ptr_len_var(ptr, v);
            }
        }
        Ok(())
    }

    /// Parse an integer expression into `(Option<var_idx>, constant_offset)`.
    pub(super) fn parse_linear(
        &self,
        system: &mut System,
        nodes: &mut Nodes,
        expr: u32,
    ) -> Result<Option<(Option<usize>, i64)>, Error> {
        if expr == NO_NODE {
            return Ok(None);
        }
        if let Some(c) = integer(system, nodes, expr)? {
            return Ok(Some((None, c)));
        }
        if let Some(s) = symbol(system, nodes, expr)? {
            return Ok(match self.find_var(&s) {
                Some(v) => Some((Some(v), 0)),
                None => None,
            });
        }
        if let Some(h) = head(system, nodes, expr)? {
            let w = h.get();
            if w == b"the" || w == b"cast" {
                let inner = child(system, nodes, expr, 2)?;
                return self.parse_linear(system, nodes, inner);
            }
            if w.starts_with(b"add.") || w.starts_with(b"sub.") {
                let a = child(system, nodes, expr, 1)?;
                let b = child(system, nodes, expr, 2)?;
                let pa = self.parse_linear(system, nodes, a)?;
                let pb = self.parse_linear(system, nodes, b)?;
                if let (Some((va, ca)), Some((vb, cb))) = (pa, pb) {
                    if w.starts_with(b"add.") {
                        if va.is_none() {
                            return Ok(match ca.checked_add(cb) {
                                Some(c) => Some((vb, c)),
                                None => None,
                            });
                        }
                        if vb.is_none() {
                            return Ok(match ca.checked_add(cb) {
                                Some(c) => Some((va, c)),
                                None => None,
                            });
                        }
                    } else if vb.is_none() {
                        return Ok(match ca.checked_sub(cb) {
                            Some(c) => Some((va, c)),
                            None => None,
                        });
                    }
                }
            }
        }
        Ok(None)
    }

    pub(super) fn record_site(&mut self, node: u32, sp: Span, ptr: Name, verdict: OctVerdict) {
        if self.result_count < MAX_OCT_SITES {
            self.results[self.result_count] = OctSiteResult {
                node,
                span: sp,
                ptr,
                verdict,
            };
            self.result_count += 1;
        }
    }

    pub(super) fn set_ptr_len_const(&mut self, ptr: Name, len_val: i64) {
        let mut i = 0;
        while i < self.ptr_count {
            if self.ptr_names[i] == ptr {
                self.ptr_len_var[i] = NO_VAR;
                self.ptr_len_const[i] = len_val;
                self.ptr_has_const_len[i] = true;
                return;
            }
            i += 1;
        }
        if self.ptr_count < OCT_DIMS {
            let idx = self.ptr_count;
            self.ptr_names[idx] = ptr;
            self.ptr_len_var[idx] = NO_VAR;
            self.ptr_len_const[idx] = len_val;
            self.ptr_has_const_len[idx] = true;
            self.ptr_count += 1;
        }
    }

    pub(super) fn set_ptr_len_var(&mut self, ptr: Name, len_var: usize) {
        let mut i = 0;
        while i < self.ptr_count {
            if self.ptr_names[i] == ptr {
                self.ptr_len_var[i] = len_var;
                self.ptr_has_const_len[i] = false;
                return;
            }
            i += 1;
        }
        if self.ptr_count < OCT_DIMS {
            let idx = self.ptr_count;
            self.ptr_names[idx] = ptr;
            self.ptr_len_var[idx] = len_var;
            self.ptr_has_const_len[idx] = false;
            self.ptr_count += 1;
        }
    }

    pub(super) fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        oct: &mut Octagon,
        node: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 || oct.is_bottom() {
            return Ok(());
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
        if w == b"addr-of" {
            let arg = child(system, nodes, node, 1)?;
            if arg != NO_NODE
                && let Some(ah) = head(system, nodes, arg)?
                && ah.get() == b"index"
            {
                let p = child(system, nodes, arg, 1)?;
                let idx = child(system, nodes, arg, 2)?;
                self.walk(system, nodes, oct, p, depth + 1)?;
                return self.walk(system, nodes, oct, idx, depth + 1);
            }
            return self.walk(system, nodes, oct, arg, depth + 1);
        }
        if w == b"index" {
            let p = child(system, nodes, node, 1)?;
            let idx = child(system, nodes, node, 2)?;
            self.walk(system, nodes, oct, idx, depth + 1)?;
            return self.check_index(system, nodes, oct, node, p, idx);
        }
        if w == b"let" {
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.walk(system, nodes, oct, val, depth + 1)?;
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        if let Some(v) = self.find_var(&vname) {
                            match self.parse_linear(system, nodes, val)? {
                                Some((Some(vy), cy)) => {
                                    oct.assign_var_plus(v, vy, cy, self.max_steps);
                                }
                                Some((None, c)) => oct.assign_const(v, c),
                                None => oct.forget(v),
                            }
                            if self.nonneg[v] {
                                oct.add_ge_const(v, 0);
                            }
                        } else {
                            self.note_ptr_alloc(system, nodes, vname, val)?;
                        }
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.walk(system, nodes, oct, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        if w == b"set!" {
            let target = child(system, nodes, node, 1)?;
            let val = child(system, nodes, node, 2)?;
            self.walk(system, nodes, oct, val, depth + 1)?;
            if let Some(th) = head(system, nodes, target)?
                && th.is(b"index")
            {
                let p = child(system, nodes, target, 1)?;
                let idx = child(system, nodes, target, 2)?;
                self.walk(system, nodes, oct, idx, depth + 1)?;
                return self.check_index(system, nodes, oct, target, p, idx);
            }
            if let Some(vname) = symbol(system, nodes, target)?
                && let Some(v) = self.find_var(&vname)
            {
                match self.parse_linear(system, nodes, val)? {
                    Some((Some(vy), cy)) => oct.assign_var_plus(v, vy, cy, self.max_steps),
                    Some((None, c)) => oct.assign_const(v, c),
                    None => oct.forget(v),
                }
                if self.nonneg[v] {
                    oct.add_ge_const(v, 0);
                }
            }
            return Ok(());
        }
        if w == b"if" {
            let cond = child(system, nodes, node, 1)?;
            let then_b = child(system, nodes, node, 2)?;
            let else_b = child(system, nodes, node, 3)?;
            self.walk(system, nodes, oct, cond, depth + 1)?;
            let mut t_oct = match oct.clone_oct() {
                Some(o) => o,
                None => return Ok(()),
            };
            let mut e_oct = match oct.clone_oct() {
                Some(o) => o,
                None => {
                    t_oct.finish();
                    return Ok(());
                }
            };
            self.assume_cond(system, nodes, &mut t_oct, cond, true)?;
            self.walk(system, nodes, &mut t_oct, then_b, depth + 1)?;
            self.assume_cond(system, nodes, &mut e_oct, cond, false)?;
            if else_b != NO_NODE {
                self.walk(system, nodes, &mut e_oct, else_b, depth + 1)?;
            }
            t_oct.join(&mut e_oct, self.max_steps);
            e_oct.finish();
            oct.finish();
            *oct = t_oct;
            return Ok(());
        }
        if w == b"when" {
            let cond = child(system, nodes, node, 1)?;
            self.walk(system, nodes, oct, cond, depth + 1)?;
            let mut t_oct = match oct.clone_oct() {
                Some(o) => o,
                None => return Ok(()),
            };
            let mut e_oct = match oct.clone_oct() {
                Some(o) => o,
                None => {
                    t_oct.finish();
                    return Ok(());
                }
            };
            self.assume_cond(system, nodes, &mut t_oct, cond, true)?;
            let mut body = next(system, nodes, cond)?;
            while body != NO_NODE {
                self.walk(system, nodes, &mut t_oct, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            self.assume_cond(system, nodes, &mut e_oct, cond, false)?;
            t_oct.join(&mut e_oct, self.max_steps);
            e_oct.finish();
            oct.finish();
            *oct = t_oct;
            return Ok(());
        }
        if w == b"while" {
            let cond = child(system, nodes, node, 1)?;
            // Sound widening loop invariant + body verification.
            let mut inv = match oct.clone_oct() {
                Some(o) => o,
                None => return Ok(()),
            };
            let mut round = 0u32;
            while round < 4 {
                let mut iter_oct = match inv.clone_oct() {
                    Some(o) => o,
                    None => break,
                };
                self.assume_cond(system, nodes, &mut iter_oct, cond, true)?;
                let mut body = next(system, nodes, cond)?;
                let saved_res = self.result_count;
                while body != NO_NODE {
                    self.walk(system, nodes, &mut iter_oct, body, depth + 1)?;
                    body = next(system, nodes, body)?;
                }
                self.result_count = saved_res;
                inv.widen(&mut iter_oct, self.max_steps);
                iter_oct.finish();
                round += 1;
            }
            // Final body check under converged loop invariant.
            let mut body_oct = match inv.clone_oct() {
                Some(o) => o,
                None => {
                    inv.finish();
                    return Ok(());
                }
            };
            self.assume_cond(system, nodes, &mut body_oct, cond, true)?;
            let mut body = next(system, nodes, cond)?;
            while body != NO_NODE {
                self.walk(system, nodes, &mut body_oct, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            body_oct.finish();
            // After loop exit: invariant /\ !cond.
            self.assume_cond(system, nodes, &mut inv, cond, false)?;
            oct.finish();
            *oct = inv;
            return Ok(());
        }
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            self.walk(system, nodes, oct, c, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }
}
