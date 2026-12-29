// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::headed;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;

use super::MAX_VARS;
use super::NllIssue;
use super::NllIssueKind;
use super::NllVar;

pub struct NllLeasePass {
    pub(super) vars: [NllVar; MAX_VARS],
    pub(super) var_count: usize,
    /// Explicit origin ceiling mask from `{:from [a b]}` or `{:origin-ceiling [a b]}` if present.
    pub(super) explicit_ceiling: u64,
    pub(super) has_explicit_ceiling: bool,
    pub(super) step: u32,
    pub issues: [NllIssue; 16],
    pub issue_count: usize,
}

impl NllLeasePass {
    pub(super) fn add_var(&mut self, name: crate::text::Name, is_local: bool, is_view: bool, origins: u64) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].name == name {
                self.vars[i].is_view = is_view;
                self.vars[i].origins = origins;
                return Some(i);
            }
            i += 1;
        }
        if self.var_count >= MAX_VARS {
            return None;
        }
        let id = self.var_count;
        self.vars[id] = NllVar {
            name,
            is_local,
            is_view,
            origins,
            last_use_step: 0,
        };
        self.var_count += 1;
        Some(id)
    }

    /// Analyse a canonical CAP LISP `(defn ...)` for non-lexical last-use lease shortening
    /// and origin-inferred view diagnostics (`INF-009`).
    pub fn analyse_function(system: &mut System, nodes: &mut Nodes) -> Result<NllLeasePass, Error> {
        let mut pass = NllLeasePass::new();
        if !headed(system, nodes, 0, b"defn")? {
            return Ok(pass);
        }
        let name_node = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name_node)?;
        let mut fn_attrs = NO_NODE;
        if is_map(system, nodes, at)? {
            fn_attrs = at;
            at = next(system, nodes, at)?;
        }
        let params = at;
        if is_vector(system, nodes, params)? {
            let mut p = get(system, nodes, params)?.first;
            while p != NO_NODE {
                let (pn, _) = crate::source::binding_name(system, nodes, p)?;
                let ty = next(system, nodes, p)?;
                if ty == NO_NODE {
                    break;
                }
                let mut after = next(system, nodes, ty)?;
                if after != NO_NODE && is_map(system, nodes, after)? {
                    after = next(system, nodes, after)?;
                }
                if let Some(pname) = crate::source::symbol(system, nodes, pn)?
                    && let Some(id) = pass.add_var(pname, false, false, 0)
                {
                    pass.vars[id].origins = 1u64 << id;
                }
                p = after;
            }
        }
        if fn_attrs != NO_NODE {
            let from_node = {
                let f = crate::source::lookup(system, nodes, fn_attrs, b":from")?;
                if f != NO_NODE {
                    f
                } else {
                    crate::source::lookup(system, nodes, fn_attrs, b":origin-ceiling")?
                }
            };
            if from_node != NO_NODE {
                pass.has_explicit_ceiling = true;
                if is_vector(system, nodes, from_node)? {
                    let mut item = get(system, nodes, from_node)?.first;
                    while item != NO_NODE {
                        if let Some(s) = crate::source::symbol(system, nodes, item)?
                            && let Some(vid) = pass.find_var(&s)
                        {
                            pass.explicit_ceiling |= 1u64 << vid;
                        }
                        item = next(system, nodes, item)?;
                    }
                } else if let Some(s) = crate::source::symbol(system, nodes, from_node)?
                    && let Some(vid) = pass.find_var(&s)
                {
                    pass.explicit_ceiling |= 1u64 << vid;
                }
            }
        }
        let ret = next(system, nodes, params)?;
        let first_body = if ret != NO_NODE {
            next(system, nodes, ret)?
        } else {
            NO_NODE
        };

        // Pass 1: collect bindings, infer origins, and record each variable's exact last-use step.
        pass.step = 0;
        let mut cur = first_body;
        while cur != NO_NODE {
            pass.collect_uses(system, nodes, cur, 0)?;
            cur = next(system, nodes, cur)?;
        }

        // Pass 2: walk statements in execution order enforcing:
        // - Mutations to `x` are ALLOWED once every active lease on `x` has passed its `last_use_step`!
        // - Mutations to `x` BEFORE a lease holder's `last_use_step` are REJECTED!
        // - Returning a view whose inferred origin set contains a local binding is REJECTED with that local named!
        pass.step = 0;
        let mut active_leases: u64 = 0;
        let mut cur = first_body;
        let mut last_expr = NO_NODE;
        while cur != NO_NODE {
            pass.check_stmts(system, nodes, cur, &mut active_leases, 0)?;
            last_expr = cur;
            cur = next(system, nodes, cur)?;
        }
        if last_expr != NO_NODE {
            pass.check_return_expr(system, nodes, last_expr)?;
        }
        Ok(pass)
    }

    pub(super) fn check_return_expr(&mut self, system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<(), Error> {
        if expr == NO_NODE {
            return Ok(());
        }
        if let Some(h) = head(system, nodes, expr)?
            && h.is(b"let")
        {
            let bindings = child(system, nodes, expr, 1)?;
            let mut body = next(system, nodes, bindings)?;
            let mut last = NO_NODE;
            while body != NO_NODE {
                last = body;
                body = next(system, nodes, body)?;
            }
            return self.check_return_expr(system, nodes, last);
        }
        let (is_view, origins) = self.infer_expr_origins(system, nodes, expr)?;
        if !is_view || origins == 0 {
            return Ok(());
        }
        let sp = crate::source::span(system, nodes, expr)?;
        let mut i = 0;
        while i < self.var_count {
            if origins & (1u64 << i) != 0 && self.vars[i].is_local && !self.vars[i].is_view {
                let holder = match crate::source::symbol(system, nodes, expr)? {
                    Some(s) => s,
                    None => self.vars[i].name,
                };
                self.push_issue(NllIssueKind::LocalViewEscape, holder, self.vars[i].name, sp);
                return Ok(());
            }
            i += 1;
        }
        if self.has_explicit_ceiling && (origins & !self.explicit_ceiling) != 0 {
            let extra = (origins & !self.explicit_ceiling).trailing_zeros() as usize;
            if extra < self.var_count {
                let holder = match crate::source::symbol(system, nodes, expr)? {
                    Some(s) => s,
                    None => self.vars[extra].name,
                };
                self.push_issue(
                    NllIssueKind::OriginCeilingMismatch,
                    holder,
                    self.vars[extra].name,
                    sp,
                );
            }
        }
        Ok(())
    }

    pub(super) fn check_stmts(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        active_leases: &mut u64,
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
                    let (bn, _) = crate::source::binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.step += 1;
                    if let Some(vname) = crate::source::symbol(system, nodes, bn)?
                        && let Some(id) = self.find_var(&vname)
                        && self.vars[id].is_view
                    {
                        *active_leases |= 1u64 << id;
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.check_stmts(system, nodes, body, active_leases, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        self.step += 1;
        let cur_step = self.step;
        // End any lease whose holder has already reached its last use BEFORE this statement!
        let mut i = 0;
        while i < self.var_count {
            if (*active_leases & (1u64 << i) != 0) && self.vars[i].last_use_step < cur_step {
                *active_leases &= !(1u64 << i);
            }
            i += 1;
        }
        if let Some(h) = head(system, nodes, node)? {
            let w = h.get();
            if w == b"return" {
                let arg = child(system, nodes, node, 1)?;
                return self.check_return_expr(system, nodes, arg);
            }
            if w == b"set!" {
                let target = child(system, nodes, node, 1)?;
                let mutated_name = if let Some(s) = crate::source::symbol(system, nodes, target)? {
                    Some(s)
                } else if let Some(th) = head(system, nodes, target)?
                    && (th.is(b"index") || th.is(b"deref") || th.is(b"field"))
                {
                    let base = child(system, nodes, target, 1)?;
                    crate::source::symbol(system, nodes, base)?
                } else {
                    None
                };
                if let Some(mname) = mutated_name
                    && let Some(mid) = self.find_var(&mname)
                {
                    let mut h_idx = 0;
                    while h_idx < self.var_count {
                        if (*active_leases & (1u64 << h_idx) != 0)
                            && h_idx != mid
                            && (self.vars[h_idx].origins & (1u64 << mid) != 0)
                            && self.vars[h_idx].last_use_step > cur_step
                        {
                            self.push_issue(
                                NllIssueKind::MutationWhileLeased,
                                self.vars[h_idx].name,
                                mname,
                                crate::source::span(system, nodes, node)?,
                            );
                        }
                        h_idx += 1;
                    }
                }
            }
        }
        Ok(())
    }

    pub(super) fn collect_uses(&mut self, system: &mut System, nodes: &mut Nodes, node: u32, depth: u32) -> Result<(), Error> {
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
                    let (bn, _) = crate::source::binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    self.step += 1;
                    let cur_step = self.step;
                    self.mark_uses_in(system, nodes, val, cur_step, 0)?;
                    let (is_view, origins) = self.infer_expr_origins(system, nodes, val)?;
                    if let Some(vname) = crate::source::symbol(system, nodes, bn)?
                        && let Some(id) = self.add_var(vname, true, is_view, origins)
                        && !is_view
                        && origins == 0
                    {
                        self.vars[id].origins = 1u64 << id;
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.collect_uses(system, nodes, body, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        self.step += 1;
        let cur_step = self.step;
        self.mark_uses_in(system, nodes, node, cur_step, 0)
    }

    pub(super) fn find_var(&self, name: &crate::text::Name) -> Option<usize> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].name == *name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub(super) fn infer_expr_origins(&self, system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<(bool, u64), Error> {
        if expr == NO_NODE {
            return Ok((false, 0));
        }
        if let Some(s) = crate::source::symbol(system, nodes, expr)? {
            if let Some(id) = self.find_var(&s) {
                let origins = if self.vars[id].is_view {
                    self.vars[id].origins
                } else {
                    0
                };
                return Ok((self.vars[id].is_view, origins));
            }
            return Ok((false, 0));
        }
        let h = match head(system, nodes, expr)? {
            Some(h) => h,
            None => return Ok((false, 0)),
        };
        let w = h.get();
        if w == b"borrow" || w == b"borrow-mut" || w == b"addr-of" || w == b"subslice" {
            let arg = child(system, nodes, expr, 1)?;
            if let Some(s) = crate::source::symbol(system, nodes, arg)?
                && let Some(id) = self.find_var(&s)
            {
                let mask = if self.vars[id].origins != 0 {
                    self.vars[id].origins | (1u64 << id)
                } else {
                    1u64 << id
                };
                return Ok((true, mask));
            }
            return Ok((true, 0));
        }
        if w == b"if" {
            let t = child(system, nodes, expr, 2)?;
            let e = child(system, nodes, expr, 3)?;
            let (vt, ot) = self.infer_expr_origins(system, nodes, t)?;
            let (ve, oe) = self.infer_expr_origins(system, nodes, e)?;
            let ot = if vt { ot } else { 0 };
            let oe = if ve { oe } else { 0 };
            return Ok((vt || ve, ot | oe));
        }
        if w == b"the" {
            let inner = child(system, nodes, expr, 2)?;
            return self.infer_expr_origins(system, nodes, inner);
        }
        Ok((false, 0))
    }

    pub fn inferred_origins_of(&self, name: &[u8]) -> u64 {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].name.is(name) {
                return self.vars[i].origins;
            }
            i += 1;
        }
        0
    }

    pub(super) fn mark_uses_in(&mut self, system: &mut System, nodes: &mut Nodes, node: u32, step: u32, depth: u32) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        if let Some(s) = crate::source::symbol(system, nodes, node)? {
            if let Some(id) = self.find_var(&s)
                && step > self.vars[id].last_use_step
            {
                self.vars[id].last_use_step = step;
            }
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        let mut c = n.first;
        while c != NO_NODE {
            self.mark_uses_in(system, nodes, c, step, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    pub fn new() -> NllLeasePass {
        let zspan = cap_common::lisp::span::Span::new(
            0,
            cap_common::lisp::position::Position::new(),
            0,
        );
        NllLeasePass {
            vars: [NllVar {
                name: crate::text::Name::new(),
                is_local: false,
                is_view: false,
                origins: 0,
                last_use_step: 0,
            }; MAX_VARS],
            var_count: 0,
            explicit_ceiling: 0,
            has_explicit_ceiling: false,
            step: 0,
            issues: [NllIssue {
                kind: NllIssueKind::LocalViewEscape,
                holder: crate::text::Name::new(),
                origin_local: crate::text::Name::new(),
                span: zspan,
            }; 16],
            issue_count: 0,
        }
    }

    pub(super) fn push_issue(
        &mut self,
        kind: NllIssueKind,
        holder: crate::text::Name,
        origin_local: crate::text::Name,
        sp: cap_common::lisp::span::Span,
    ) {
        if self.issue_count < 16 {
            self.issues[self.issue_count] = NllIssue {
                kind,
                holder,
                origin_local,
                span: sp,
            };
            self.issue_count += 1;
        }
    }
}
