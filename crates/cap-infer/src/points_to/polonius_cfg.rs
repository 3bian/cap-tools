// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::Error;
use crate::safety::EnforcedBy;
use crate::safety::Enforcement;
use crate::safety::Safety;
use crate::source::binding_name;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::is_map;
use crate::source::is_vector;
use crate::source::next;
use crate::source::span;
use crate::source::symbol;
use crate::text::Name;

use super::MAX_CFG_EDGES;
use super::MAX_CFG_NODES;
use super::MAX_CONFLICTS;
use super::MAX_POL_LOANS;
use super::PoloniusStatus;
use super::TemporalConflict;
use super::TemporalFallback;

/// Polonius-style CFG loan-invalidation analyzer over unannotated raw CAP LISP pointers.
/// Computes `loan_live_at(loan, point)` across CFG edges and reports exact
/// `(invalidated_at_node, live_use_node)` conflict pairs.
pub struct PoloniusCfg {
    pub node_count: usize,
    pub node_spans: [Span; MAX_CFG_NODES],
    pub(super) edges: [(u32, u32); MAX_CFG_EDGES],
    pub(super) edge_count: usize,
    /// Per CFG point: bitmask of origins live on entry (`origin_live_on_entry`).
    pub(super) origin_live: [u64; MAX_CFG_NODES],
    /// Per CFG point: bitmask of loans invalidated at that point (`loan_invalidated_at`).
    pub(super) loan_invalidated: [u64; MAX_CFG_NODES],
    /// Per origin (0..64): bitmask of loans contained in that origin (`loan_issued_at` + `subset`).
    pub(super) origin_loans: [u64; 64],
    /// Per origin: variable name for diagnostics.
    pub(super) origin_names: [Name; 64],
    /// Per origin: last CFG point where origin is used.
    pub(super) origin_last_use: [u32; 64],
    pub origin_count: usize,
    pub loan_count: usize,
    pub(super) subset_edges: [(u8, u8); 128],
    pub(super) subset_count: usize,
    pub conflicts: [TemporalConflict; MAX_CONFLICTS],
    pub conflict_count: usize,
    pub status: PoloniusStatus,
    pub steps: u32,
}

impl PoloniusCfg {
    pub fn add_edge(&mut self, from: u32, to: u32) {
        if self.edge_count < MAX_CFG_EDGES {
            self.edges[self.edge_count] = (from, to);
            self.edge_count += 1;
        }
    }

    pub fn add_node(&mut self, sp: Span) -> u32 {
        if self.node_count >= MAX_CFG_NODES {
            return (MAX_CFG_NODES - 1) as u32;
        }
        let id = self.node_count as u32;
        self.node_spans[self.node_count] = sp;
        self.node_count += 1;
        id
    }

    pub fn add_origin(&mut self, name: Name) -> u8 {
        let mut i = 0;
        while i < self.origin_count {
            if self.origin_names[i] == name {
                return i as u8;
            }
            i += 1;
        }
        if self.origin_count >= 64 {
            return 63;
        }
        let id = self.origin_count;
        self.origin_names[id] = name;
        self.origin_count += 1;
        id as u8
    }

    pub fn add_subset(&mut self, from_origin: u8, to_origin: u8) {
        if self.subset_count < 128 {
            self.subset_edges[self.subset_count] = (from_origin, to_origin);
            self.subset_count += 1;
        }
    }

    /// Build and solve a Polonius CFG directly from a canonical CAP LISP `(defn ...)` on `Nodes`.
    pub fn analyse_function(
        system: &mut System,
        nodes: &mut Nodes,
        enforcement: Enforcement,
        max_steps: u32,
    ) -> Result<PoloniusCfg, Error> {
        let mut cfg = PoloniusCfg::new();
        let is_defn = match head(system, nodes, 0)? {
            Some(h) => h.is(b"defn"),
            None => false,
        };
        if !is_defn {
            return Ok(cfg);
        }
        let name_node = child(system, nodes, 0, 1)?;
        let mut at = next(system, nodes, name_node)?;
        if is_map(system, nodes, at)? {
            at = next(system, nodes, at)?;
        }
        let ret_node = next(system, nodes, at)?;
        let first_body = if ret_node != NO_NODE {
            next(system, nodes, ret_node)?
        } else {
            NO_NODE
        };

        let entry = cfg.add_node(span(system, nodes, 0)?);
        let mut prev_node = entry;
        let mut cur = first_body;
        while cur != NO_NODE {
            prev_node = cfg.build_stmt(system, nodes, cur, prev_node, 0)?;
            cur = next(system, nodes, cur)?;
        }
        cfg.solve(enforcement, max_steps);
        Ok(cfg)
    }

    pub(super) fn build_stmt(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        prev: u32,
        depth: u32,
    ) -> Result<u32, Error> {
        if node == NO_NODE || depth > 64 {
            return Ok(prev);
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => {
                let pt = self.add_node(span(system, nodes, node)?);
                self.add_edge(prev, pt);
                self.note_uses(system, nodes, node, pt, 0)?;
                return Ok(pt);
            }
        };
        let w = h.get();
        if w == b"let" {
            let mut cur_pt = prev;
            let bindings = child(system, nodes, node, 1)?;
            if is_vector(system, nodes, bindings)? {
                let mut b = get(system, nodes, bindings)?.first;
                while b != NO_NODE {
                    let (bn, _) = binding_name(system, nodes, b)?;
                    let val = next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    let pt = self.add_node(span(system, nodes, val)?);
                    self.add_edge(cur_pt, pt);
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        if Self::is_alloc_expr(system, nodes, val)? {
                            let o = self.add_origin(vname);
                            let l = self.new_loan();
                            self.issue_loan(o, l);
                        } else if let Some(src) = symbol(system, nodes, val)? {
                            let o_src = self.add_origin(src);
                            let o_dst = self.add_origin(vname);
                            self.add_subset(o_src, o_dst);
                            self.mark_origin_use(o_src, pt);
                        } else if let Some(vh) = head(system, nodes, val)?
                            && (vh.is(b"borrow")
                                || vh.is(b"borrow-mut")
                                || vh.is(b"addr-of")
                                || vh.is(b"subslice")
                                || vh.is(b"field"))
                        {
                            let arg = child(system, nodes, val, 1)?;
                            let base = match head(system, nodes, arg)? {
                                Some(ah) if ah.is(b"deref") => child(system, nodes, arg, 1)?,
                                _ => arg,
                            };
                            if let Some(src) = symbol(system, nodes, base)? {
                                let o_src = self.add_origin(src);
                                let o_dst = self.add_origin(vname);
                                self.add_subset(o_src, o_dst);
                                self.mark_origin_use(o_src, pt);
                            }
                        } else {
                            self.note_uses(system, nodes, val, pt, 0)?;
                        }
                    }
                    cur_pt = pt;
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                cur_pt = self.build_stmt(system, nodes, body, cur_pt, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(cur_pt);
        }
        if w == b"c/free" || w == b"free" || w == b"drop" {
            let pt = self.add_node(span(system, nodes, node)?);
            self.add_edge(prev, pt);
            let arg = child(system, nodes, node, 1)?;
            if let Some(s) = symbol(system, nodes, arg)? {
                let mut i = 0;
                while i < self.origin_count {
                    if self.origin_names[i] == s {
                        let loans = self.origin_loans[i];
                        let mut l = 0u8;
                        while (l as usize) < self.loan_count {
                            if loans & (1u64 << l) != 0 {
                                self.invalidate_loan_at(l, pt);
                            }
                            l += 1;
                        }
                    }
                    i += 1;
                }
            }
            return Ok(pt);
        }
        if w == b"if" {
            let cond = child(system, nodes, node, 1)?;
            let then_b = child(system, nodes, node, 2)?;
            let else_b = child(system, nodes, node, 3)?;
            let cond_pt = self.add_node(span(system, nodes, cond)?);
            self.add_edge(prev, cond_pt);
            self.note_uses(system, nodes, cond, cond_pt, 0)?;
            let t_end = self.build_stmt(system, nodes, then_b, cond_pt, depth + 1)?;
            let e_end = if else_b != NO_NODE {
                self.build_stmt(system, nodes, else_b, cond_pt, depth + 1)?
            } else {
                cond_pt
            };
            let join = self.add_node(span(system, nodes, node)?);
            self.add_edge(t_end, join);
            self.add_edge(e_end, join);
            return Ok(join);
        }
        if w == b"begin" {
            let mut cur_pt = prev;
            let mut c = child(system, nodes, node, 1)?;
            while c != NO_NODE {
                cur_pt = self.build_stmt(system, nodes, c, cur_pt, depth + 1)?;
                c = next(system, nodes, c)?;
            }
            return Ok(cur_pt);
        }
        let pt = self.add_node(span(system, nodes, node)?);
        self.add_edge(prev, pt);
        self.note_uses(system, nodes, node, pt, 0)?;
        Ok(pt)
    }

    pub fn invalidate_loan_at(&mut self, loan: u8, point: u32) {
        if (loan as usize) < 64 && (point as usize) < MAX_CFG_NODES {
            self.loan_invalidated[point as usize] |= 1u64 << loan;
        }
    }

    pub(super) fn is_alloc_expr(system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<bool, Error> {
        let mut cur = expr;
        if let Some(h) = head(system, nodes, cur)?
            && h.is(b"the")
        {
            cur = child(system, nodes, cur, 2)?;
        }
        if let Some(h) = head(system, nodes, cur)? {
            let w = h.get();
            return Ok(w == b"c/malloc" || w == b"malloc" || w == b"c/calloc" || w == b"alloc");
        }
        Ok(false)
    }

    pub fn issue_loan(&mut self, origin: u8, loan: u8) {
        if (origin as usize) < 64 && (loan as usize) < 64 {
            self.origin_loans[origin as usize] |= 1u64 << loan;
        }
    }

    pub fn mark_origin_use(&mut self, origin: u8, point: u32) {
        if (origin as usize) < 64 && (point as usize) < MAX_CFG_NODES {
            self.origin_live[point as usize] |= 1u64 << origin;
            if point > self.origin_last_use[origin as usize] {
                self.origin_last_use[origin as usize] = point;
            }
        }
    }

    pub fn new() -> PoloniusCfg {
        let zero_span = Span::new(0, Position::new(), 0);
        PoloniusCfg {
            node_count: 0,
            node_spans: [zero_span; MAX_CFG_NODES],
            edges: [(0, 0); MAX_CFG_EDGES],
            edge_count: 0,
            origin_live: [0; MAX_CFG_NODES],
            loan_invalidated: [0; MAX_CFG_NODES],
            origin_loans: [0; 64],
            origin_names: [Name::new(); 64],
            origin_last_use: [0; 64],
            origin_count: 0,
            loan_count: 0,
            subset_edges: [(0, 0); 128],
            subset_count: 0,
            conflicts: [TemporalConflict {
                loan: 0,
                invalidated_at_node: 0,
                live_use_node: 0,
                invalidated_span: zero_span,
                use_span: zero_span,
                alias_var: Name::new(),
                fallback: TemporalFallback::SharedOrClone,
            }; MAX_CONFLICTS],
            conflict_count: 0,
            status: PoloniusStatus::Complete,
            steps: 0,
        }
    }

    pub fn new_loan(&mut self) -> u8 {
        let id = if self.loan_count < MAX_POL_LOANS {
            let l = self.loan_count;
            self.loan_count += 1;
            l
        } else {
            MAX_POL_LOANS - 1
        };
        id as u8
    }

    pub(super) fn note_uses(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: u32,
        cfg_pt: u32,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 64 {
            return Ok(());
        }
        if let Some(s) = symbol(system, nodes, node)? {
            let mut i = 0;
            while i < self.origin_count {
                if self.origin_names[i] == s {
                    self.mark_origin_use(i as u8, cfg_pt);
                }
                i += 1;
            }
            return Ok(());
        }
        let n = get(system, nodes, node)?;
        let mut c = n.first;
        while c != NO_NODE {
            self.note_uses(system, nodes, c, cfg_pt, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }

    /// Run bounded Polonius fixpoint:
    /// 1. Propagate `subset(o1, o2)` transitively into `origin_loans`.
    /// 2. Backward-propagate `origin_live_on_entry` along CFG edges.
    /// 3. For every CFG point `p` with `loan_invalidated_at(L, p)`:
    ///    check if any successor/current point keeps an origin `O` live containing `L`
    ///    and record the exact `(invalidated_at_node = p, live_use_node = last_use[O])` conflict!
    pub fn solve(&mut self, enforcement: Enforcement, max_steps: u32) -> PoloniusStatus {
        let fallback = if enforcement.of(Safety::Temporal) == EnforcedBy::HardwareCheriot {
            TemporalFallback::HardwareCheriot
        } else {
            TemporalFallback::SharedOrClone
        };

        self.steps = 0;
        self.status = PoloniusStatus::Complete;
        self.conflict_count = 0;

        // 1. Subset closure over origin_loans.
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < self.subset_count {
                self.steps = self.steps.saturating_add(1);
                if self.steps > max_steps {
                    self.status = PoloniusStatus::BudgetExceeded;
                    return self.status;
                }
                let (a, b) = self.subset_edges[i];
                let merged = self.origin_loans[b as usize] | self.origin_loans[a as usize];
                if merged != self.origin_loans[b as usize] {
                    self.origin_loans[b as usize] = merged;
                    changed = true;
                }
                i += 1;
            }
        }

        // 2. Backward liveness propagation of `origin_live_on_entry` over CFG edges.
        // An origin is live on entry to `u` if used at `u` or live on entry to any successor `v`
        // (unless `u` is strictly before the origin's issue; conservative backward reachability
        // combined with `origin_last_use` localizes exact downstream use).
        let mut live_after = self.origin_live;
        let mut lchanged = true;
        while lchanged {
            lchanged = false;
            let mut e = 0;
            while e < self.edge_count {
                self.steps = self.steps.saturating_add(1);
                if self.steps > max_steps {
                    self.status = PoloniusStatus::BudgetExceeded;
                    return self.status;
                }
                let (u, v) = self.edges[e];
                if (u as usize) < self.node_count && (v as usize) < self.node_count {
                    let merged = live_after[u as usize] | live_after[v as usize];
                    if merged != live_after[u as usize] {
                        live_after[u as usize] = merged;
                        lchanged = true;
                    }
                }
                e += 1;
            }
        }

        // 3. Emit exact temporal-limit CFG conflict nodes.
        let mut p = 0usize;
        while p < self.node_count {
            let inv = self.loan_invalidated[p];
            if inv != 0 {
                // Collect origins live on any outgoing successor of `p`.
                let mut succ_live = 0u64;
                let mut e = 0;
                while e < self.edge_count {
                    if self.edges[e].0 as usize == p && (self.edges[e].1 as usize) < self.node_count
                    {
                        succ_live |= live_after[self.edges[e].1 as usize];
                    }
                    e += 1;
                }
                let mut o = 0usize;
                while o < self.origin_count {
                    if succ_live & (1u64 << o) != 0 {
                        let clash = inv & self.origin_loans[o];
                        if clash != 0 && self.conflict_count < MAX_CONFLICTS {
                            let loan = clash.trailing_zeros() as u16;
                            let use_node = self.origin_last_use[o];
                            let use_sp = if (use_node as usize) < self.node_count {
                                self.node_spans[use_node as usize]
                            } else {
                                self.node_spans[p]
                            };
                            self.conflicts[self.conflict_count] = TemporalConflict {
                                loan,
                                invalidated_at_node: p as u32,
                                live_use_node: use_node,
                                invalidated_span: self.node_spans[p],
                                use_span: use_sp,
                                alias_var: self.origin_names[o],
                                fallback,
                            };
                            self.conflict_count += 1;
                        }
                    }
                    o += 1;
                }
            }
            p += 1;
        }
        PoloniusStatus::Complete
    }
}
