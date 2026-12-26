// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust field-sensitive 0/1 ownership constraint solver (`CROWN`)
//! and CFG post-dominator stack RAII lifter (`RETRO-019`, `INF-010`,
//! `INF-TST-005`, `OPTC-009`).
//!
//! Solves `O_p in {0, 1}` with linear transfer conservation (`O_{p'} + O_{q'} = O_q`),
//! field monotonicity (`O_q >= O_{(*q).field}`), alias disjointness (`O_a + O_b <= 1`),
//! and cyclic ownership-graph rejection under a strict deterministic step cap.

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::{binding_name, child, get, head, is_map, is_vector, next, span, symbol};
use crate::text::Name;

pub const MAX_CROWN_PATHS: usize = 64;
pub const MAX_CONSTRAINTS: usize = 256;
pub const MAX_FIELD_EDGES: usize = 128;
pub const DEFAULT_CROWN_STEPS: u32 = 4096;

const UNASSIGNED: u8 = 0;
const VAL_ZERO: u8 = 1;
const VAL_ONE: u8 = 2;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CrownVerdict {
    UniqueOwner,
    Cyclic,
    Unsatisfiable,
    BudgetExceeded,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Constraint {
    None,
    Force { path: u16, value: u8 },
    /// O_{dst_after} + O_{src_after} == O_{src_before}
    Conservation {
        dst_after: u16,
        src_after: u16,
        src_before: u16,
    },
    /// O_{parent} >= O_{field}
    Monotonicity { parent: u16, field: u16 },
    /// O_a + O_b <= 1
    Disjoint { a: u16, b: u16 },
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FieldEdge {
    from: u16,
    to: u16,
    field: Name,
}

/// Deterministic Base Rust 0/1 ownership constraint solver.
pub struct CrownSolver {
    pub path_count: usize,
    pub path_names: [Name; MAX_CROWN_PATHS],
    values: [u8; MAX_CROWN_PATHS],
    constraints: [Constraint; MAX_CONSTRAINTS],
    constraint_count: usize,
    edges: [FieldEdge; MAX_FIELD_EDGES],
    edge_count: usize,
    pub steps: u32,
    max_steps: u32,
    pub cycle_node: Option<usize>,
}

impl CrownSolver {
    pub fn new(max_steps: u32) -> CrownSolver {
        CrownSolver {
            path_count: 0,
            path_names: [Name::new(); MAX_CROWN_PATHS],
            values: [UNASSIGNED; MAX_CROWN_PATHS],
            constraints: [Constraint::None; MAX_CONSTRAINTS],
            constraint_count: 0,
            edges: [FieldEdge {
                from: 0,
                to: 0,
                field: Name::new(),
            }; MAX_FIELD_EDGES],
            edge_count: 0,
            steps: 0,
            max_steps,
            cycle_node: None,
        }
    }

    pub fn add_path(&mut self, name: Name) -> Option<u16> {
        let mut i = 0;
        while i < self.path_count {
            if self.path_names[i] == name {
                return Some(i as u16);
            }
            i += 1;
        }
        if self.path_count >= MAX_CROWN_PATHS {
            return None;
        }
        let id = self.path_count;
        self.path_names[id] = name;
        self.values[id] = UNASSIGNED;
        self.path_count += 1;
        Some(id as u16)
    }

    pub fn fresh_path(&mut self, name: Name) -> Option<u16> {
        if self.path_count >= MAX_CROWN_PATHS {
            return None;
        }
        let id = self.path_count;
        self.path_names[id] = name;
        self.values[id] = UNASSIGNED;
        self.path_count += 1;
        Some(id as u16)
    }

    fn push_constraint(&mut self, c: Constraint) -> bool {
        if self.constraint_count >= MAX_CONSTRAINTS {
            return false;
        }
        self.constraints[self.constraint_count] = c;
        self.constraint_count += 1;
        true
    }

    pub fn force_owner(&mut self, path: u16) -> bool {
        self.push_constraint(Constraint::Force {
            path,
            value: VAL_ONE,
        })
    }

    pub fn force_non_owner(&mut self, path: u16) -> bool {
        self.push_constraint(Constraint::Force {
            path,
            value: VAL_ZERO,
        })
    }

    pub fn add_conservation(&mut self, dst_after: u16, src_after: u16, src_before: u16) -> bool {
        self.push_constraint(Constraint::Conservation {
            dst_after,
            src_after,
            src_before,
        })
    }

    pub fn add_monotonicity(&mut self, parent: u16, field: u16) -> bool {
        self.push_constraint(Constraint::Monotonicity { parent, field })
    }

    pub fn add_disjoint(&mut self, a: u16, b: u16) -> bool {
        self.push_constraint(Constraint::Disjoint { a, b })
    }

    pub fn add_field_edge(&mut self, from: u16, to: u16, field: Name) {
        if self.edge_count < MAX_FIELD_EDGES {
            self.edges[self.edge_count] = FieldEdge { from, to, field };
            self.edge_count += 1;
        }
    }

    pub fn is_owner(&self, path: u16) -> bool {
        let idx = path as usize;
        idx < self.path_count && self.values[idx] == VAL_ONE
    }

    /// Detect directed cycles in the pointer-field graph (e.g. doubly-linked `next`/`prev`).
    fn detect_cycle(&mut self) -> Option<usize> {
        let mut color = [0u8; MAX_CROWN_PATHS]; // 0=unvisited, 1=visiting, 2=done
        let mut stack_node = [0usize; MAX_CROWN_PATHS];
        let mut stack_edge = [0usize; MAX_CROWN_PATHS];
        let mut start = 0usize;
        while start < self.path_count {
            if color[start] != 0 {
                start += 1;
                continue;
            }
            let mut sp = 0usize;
            stack_node[sp] = start;
            stack_edge[sp] = 0;
            color[start] = 1;
            sp += 1;
            while sp > 0 {
                let u = stack_node[sp - 1];
                let mut e = stack_edge[sp - 1];
                let mut pushed = false;
                while e < self.edge_count {
                    self.steps = self.steps.saturating_add(1);
                    if self.steps > self.max_steps {
                        return None;
                    }
                    let edge = self.edges[e];
                    e += 1;
                    if edge.from as usize == u {
                        let v = edge.to as usize;
                        if v < self.path_count {
                            if color[v] == 1 {
                                self.cycle_node = Some(v);
                                return Some(v);
                            }
                            if color[v] == 0 && sp < MAX_CROWN_PATHS {
                                stack_edge[sp - 1] = e;
                                stack_node[sp] = v;
                                stack_edge[sp] = 0;
                                color[v] = 1;
                                sp += 1;
                                pushed = true;
                                break;
                            }
                        }
                    }
                }
                if !pushed {
                    color[u] = 2;
                    sp -= 1;
                }
            }
            start += 1;
        }
        None
    }

    fn assign(vals: &mut [u8; MAX_CROWN_PATHS], p: u16, v: u8) -> Result<bool, ()> {
        let idx = p as usize;
        if vals[idx] == UNASSIGNED {
            vals[idx] = v;
            Ok(true)
        } else if vals[idx] == v {
            Ok(false)
        } else {
            Err(())
        }
    }

    fn propagate(&mut self, vals: &mut [u8; MAX_CROWN_PATHS]) -> Result<bool, CrownVerdict> {
        let mut changed = true;
        while changed {
            changed = false;
            let mut i = 0;
            while i < self.constraint_count {
                self.steps = self.steps.saturating_add(1);
                if self.steps > self.max_steps {
                    return Err(CrownVerdict::BudgetExceeded);
                }
                match self.constraints[i] {
                    Constraint::None => {}
                    Constraint::Force { path, value } => {
                        match Self::assign(vals, path, value) {
                            Ok(true) => changed = true,
                            Ok(false) => {}
                            Err(()) => return Ok(false),
                        }
                    }
                    Constraint::Monotonicity { parent, field } => {
                        // parent >= field
                        let vp = vals[parent as usize];
                        let vf = vals[field as usize];
                        if vp == VAL_ZERO {
                            match Self::assign(vals, field, VAL_ZERO) {
                                Ok(true) => changed = true,
                                Ok(false) => {}
                                Err(()) => return Ok(false),
                            }
                        } else if vf == VAL_ONE {
                            match Self::assign(vals, parent, VAL_ONE) {
                                Ok(true) => changed = true,
                                Ok(false) => {}
                                Err(()) => return Ok(false),
                            }
                        }
                    }
                    Constraint::Disjoint { a, b } => {
                        // a + b <= 1
                        let va = vals[a as usize];
                        let vb = vals[b as usize];
                        if va == VAL_ONE {
                            match Self::assign(vals, b, VAL_ZERO) {
                                Ok(true) => changed = true,
                                Ok(false) => {}
                                Err(()) => return Ok(false),
                            }
                        } else if vb == VAL_ONE {
                            match Self::assign(vals, a, VAL_ZERO) {
                                Ok(true) => changed = true,
                                Ok(false) => {}
                                Err(()) => return Ok(false),
                            }
                        }
                    }
                    Constraint::Conservation {
                        dst_after,
                        src_after,
                        src_before,
                    } => {
                        // d + s == b  with d, s, b in {0, 1}
                        let vd = vals[dst_after as usize];
                        let vs = vals[src_after as usize];
                        let vb = vals[src_before as usize];
                        if vb == VAL_ZERO {
                            if Self::assign(vals, dst_after, VAL_ZERO).is_err()
                                || Self::assign(vals, src_after, VAL_ZERO).is_err()
                            {
                                return Ok(false);
                            }
                            if vd == UNASSIGNED || vs == UNASSIGNED {
                                changed = true;
                            }
                        } else if vd == VAL_ONE {
                            if Self::assign(vals, src_after, VAL_ZERO).is_err()
                                || Self::assign(vals, src_before, VAL_ONE).is_err()
                            {
                                return Ok(false);
                            }
                            if vs == UNASSIGNED || vb == UNASSIGNED {
                                changed = true;
                            }
                        } else if vs == VAL_ONE {
                            if Self::assign(vals, dst_after, VAL_ZERO).is_err()
                                || Self::assign(vals, src_before, VAL_ONE).is_err()
                            {
                                return Ok(false);
                            }
                            if vd == UNASSIGNED || vb == UNASSIGNED {
                                changed = true;
                            }
                        } else if vb == VAL_ONE && vd == VAL_ZERO {
                            match Self::assign(vals, src_after, VAL_ONE) {
                                Ok(true) => changed = true,
                                Ok(false) => {}
                                Err(()) => return Ok(false),
                            }
                        } else if vb == VAL_ONE && vs == VAL_ZERO {
                            match Self::assign(vals, dst_after, VAL_ONE) {
                                Ok(true) => changed = true,
                                Ok(false) => {}
                                Err(()) => return Ok(false),
                            }
                        } else if vd == VAL_ZERO && vs == VAL_ZERO {
                            match Self::assign(vals, src_before, VAL_ZERO) {
                                Ok(true) => changed = true,
                                Ok(false) => {}
                                Err(()) => return Ok(false),
                            }
                        }
                    }
                }
                i += 1;
            }
        }
        Ok(true)
    }

    fn search(&mut self, vals: [u8; MAX_CROWN_PATHS]) -> CrownVerdict {
        let mut cur = vals;
        match self.propagate(&mut cur) {
            Err(v) => return v,
            Ok(false) => return CrownVerdict::Unsatisfiable,
            Ok(true) => {}
        }
        // Pick first unassigned variable deterministically (prefer 1 for maximal RAII lifting, then 0).
        let mut pick: Option<usize> = None;
        let mut i = 0;
        while i < self.path_count {
            if cur[i] == UNASSIGNED {
                pick = Some(i);
                break;
            }
            i += 1;
        }
        let idx = match pick {
            Some(p) => p,
            None => {
                self.values = cur;
                return CrownVerdict::UniqueOwner;
            }
        };
        let mut branch_one = cur;
        branch_one[idx] = VAL_ONE;
        let r1 = self.search(branch_one);
        if r1 == CrownVerdict::UniqueOwner || r1 == CrownVerdict::BudgetExceeded {
            return r1;
        }
        let mut branch_zero = cur;
        branch_zero[idx] = VAL_ZERO;
        self.search(branch_zero)
    }

    pub fn solve(&mut self) -> CrownVerdict {
        if self.detect_cycle().is_some() {
            return CrownVerdict::Cyclic;
        }
        if self.steps > self.max_steps {
            return CrownVerdict::BudgetExceeded;
        }
        let init = [UNASSIGNED; MAX_CROWN_PATHS];
        self.search(init)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LiftCandidate {
    pub var: Name,
    pub span: Span,
    pub post_dominated_cleanup: bool,
    pub escapes: bool,
    pub can_lift_own: bool,
}

/// LISP-direct CROWN + CFG post-dominator RAII lifting result for a function.
pub struct CrownAnalysis {
    pub verdict: CrownVerdict,
    pub cycle_var: Name,
    pub candidates: [LiftCandidate; MAX_CROWN_PATHS],
    pub candidate_count: usize,
    pub solver_steps: u32,
}

impl CrownAnalysis {
    pub fn empty() -> CrownAnalysis {
        let dummy = LiftCandidate {
            var: Name::new(),
            span: Span::new(0, Position::new(), 0),
            post_dominated_cleanup: false,
            escapes: false,
            can_lift_own: false,
        };
        CrownAnalysis {
            verdict: CrownVerdict::UniqueOwner,
            cycle_var: Name::new(),
            candidates: [dummy; MAX_CROWN_PATHS],
            candidate_count: 0,
            solver_steps: 0,
        }
    }

    /// Analyse a canonical CAP LISP `(defn ...)` directly on `Nodes`.
    pub fn analyse_function(
        system: &mut System,
        nodes: &mut Nodes,
        max_steps: u32,
    ) -> Result<CrownAnalysis, Error> {
        let mut out = CrownAnalysis::empty();
        let is_defn = match head(system, nodes, 0)? {
            Some(h) => h.is(b"defn"),
            None => false,
        };
        if !is_defn {
            return Ok(out);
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

        let mut solver = CrownSolver::new(max_steps);
        let mut tracker = CrownTracker::new();

        // Walk statements in the function body.
        let mut cur = first_body;
        let mut last = NO_NODE;
        while cur != NO_NODE {
            tracker.walk(system, nodes, &mut solver, cur, false, 0)?;
            last = cur;
            cur = next(system, nodes, cur)?;
        }
        // Tail expression return check.
        if last != NO_NODE
            && let Some(ret_sym) = symbol(system, nodes, last)?
        {
            tracker.mark_escape(&ret_sym);
        }

        let verdict = solver.solve();
        out.verdict = verdict;
        out.solver_steps = solver.steps;
        if let Some(cidx) = solver.cycle_node
            && cidx < solver.path_count
        {
            out.cycle_var = solver.path_names[cidx];
        }

        // Populate post-dominator lifting candidates.
        let mut i = 0;
        while i < tracker.alloc_count && out.candidate_count < MAX_CROWN_PATHS {
            let a = tracker.allocs[i];
            let post_dom = a.freed_all_paths && !a.early_return_before_free;
            let unique_ok = verdict == CrownVerdict::UniqueOwner && solver.is_owner(a.path_id);
            let can_lift = unique_ok && post_dom && !a.escapes;
            out.candidates[out.candidate_count] = LiftCandidate {
                var: a.var,
                span: a.span,
                post_dominated_cleanup: post_dom,
                escapes: a.escapes,
                can_lift_own: can_lift,
            };
            out.candidate_count += 1;
            i += 1;
        }
        Ok(out)
    }
}

#[derive(Clone, Copy)]
struct TrackedAlloc {
    var: Name,
    path_id: u16,
    span: Span,
    freed_all_paths: bool,
    early_return_before_free: bool,
    escapes: bool,
}

struct CrownTracker {
    allocs: [TrackedAlloc; MAX_CROWN_PATHS],
    alloc_count: usize,
    /// Current path version per variable name for conservation across transfers.
    var_names: [Name; MAX_CROWN_PATHS],
    var_paths: [u16; MAX_CROWN_PATHS],
    /// Stable canonical object identity for ownership-graph cycle detection.
    var_objs: [u16; MAX_CROWN_PATHS],
    var_count: usize,
}

impl CrownTracker {
    fn new() -> CrownTracker {
        CrownTracker {
            allocs: [TrackedAlloc {
                var: Name::new(),
                path_id: 0,
                span: Span::new(0, Position::new(), 0),
                freed_all_paths: false,
                early_return_before_free: false,
                escapes: false,
            }; MAX_CROWN_PATHS],
            alloc_count: 0,
            var_names: [Name::new(); MAX_CROWN_PATHS],
            var_paths: [0; MAX_CROWN_PATHS],
            var_objs: [0; MAX_CROWN_PATHS],
            var_count: 0,
        }
    }

    fn find_var_path(&self, name: &Name) -> Option<u16> {
        let mut i = 0;
        while i < self.var_count {
            if self.var_names[i] == *name {
                return Some(self.var_paths[i]);
            }
            i += 1;
        }
        None
    }

    fn find_var_obj(&self, name: &Name) -> Option<u16> {
        let mut i = 0;
        while i < self.var_count {
            if self.var_names[i] == *name {
                return Some(self.var_objs[i]);
            }
            i += 1;
        }
        None
    }

    fn bind_var_path(&mut self, name: Name, path: u16) {
        let mut i = 0;
        while i < self.var_count {
            if self.var_names[i] == name {
                self.var_paths[i] = path;
                return;
            }
            i += 1;
        }
        if self.var_count < MAX_CROWN_PATHS {
            self.var_names[self.var_count] = name;
            self.var_paths[self.var_count] = path;
            self.var_objs[self.var_count] = path;
            self.var_count += 1;
        }
    }

    fn mark_escape(&mut self, name: &Name) {
        let mut i = 0;
        while i < self.alloc_count {
            if self.allocs[i].var == *name {
                self.allocs[i].escapes = true;
            }
            i += 1;
        }
    }

    fn mark_free(&mut self, name: &Name, conditional: bool) {
        let mut i = 0;
        while i < self.alloc_count {
            if self.allocs[i].var == *name && !conditional {
                self.allocs[i].freed_all_paths = true;
            }
            i += 1;
        }
    }

    fn mark_early_return(&mut self) {
        let mut i = 0;
        while i < self.alloc_count {
            if !self.allocs[i].freed_all_paths {
                self.allocs[i].early_return_before_free = true;
            }
            i += 1;
        }
    }

    fn is_alloc_expr(system: &mut System, nodes: &mut Nodes, expr: u32) -> Result<bool, Error> {
        let mut cur = expr;
        if let Some(h) = head(system, nodes, cur)?
            && h.is(b"the")
        {
            cur = child(system, nodes, cur, 2)?;
        }
        if let Some(h) = head(system, nodes, cur)? {
            let w = h.get();
            return Ok(w == b"c/malloc"
                || w == b"malloc"
                || w == b"c/calloc"
                || w == b"alloc"
                || w == b"cxx/_Znwm");
        }
        Ok(false)
    }

    fn extract_field_base(
        system: &mut System,
        nodes: &mut Nodes,
        expr: u32,
    ) -> Result<Option<(Name, Name)>, Error> {
        // Matches `(field (deref base) fname)` or `(field base fname)`
        if let Some(h) = head(system, nodes, expr)?
            && h.is(b"field")
        {
            let target = child(system, nodes, expr, 1)?;
            let fname_node = child(system, nodes, expr, 2)?;
            let fname = match symbol(system, nodes, fname_node)? {
                Some(n) => n,
                None => return Ok(None),
            };
            let base = if let Some(th) = head(system, nodes, target)?
                && th.is(b"deref")
            {
                child(system, nodes, target, 1)?
            } else {
                target
            };
            if let Some(bname) = symbol(system, nodes, base)? {
                return Ok(Some((bname, fname)));
            }
        }
        Ok(None)
    }

    fn walk(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        solver: &mut CrownSolver,
        node: u32,
        conditional: bool,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > 128 {
            return Ok(());
        }
        let h = match head(system, nodes, node)? {
            Some(h) => h,
            None => return Ok(()),
        };
        let w = h.get();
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
                    self.walk(system, nodes, solver, val, conditional, depth + 1)?;
                    if let Some(vname) = symbol(system, nodes, bn)? {
                        if Self::is_alloc_expr(system, nodes, val)? {
                            if let Some(pid) = solver.add_path(vname) {
                                solver.force_owner(pid);
                                self.bind_var_path(vname, pid);
                                if self.alloc_count < MAX_CROWN_PATHS {
                                    self.allocs[self.alloc_count] = TrackedAlloc {
                                        var: vname,
                                        path_id: pid,
                                        span: span(system, nodes, val)?,
                                        freed_all_paths: false,
                                        early_return_before_free: false,
                                        escapes: false,
                                    };
                                    self.alloc_count += 1;
                                }
                            }
                        } else if let Some(src_name) = symbol(system, nodes, val)? {
                            // Pointer transfer `let [dst src]`: conservation O_{dst} + O_{src'} = O_{src}.
                            if let Some(src_before) = self.find_var_path(&src_name)
                                && let Some(dst_after) = solver.add_path(vname)
                                && let Some(src_after) = solver.fresh_path(src_name)
                            {
                                solver.add_conservation(dst_after, src_after, src_before);
                                solver.add_disjoint(dst_after, src_after);
                                self.bind_var_path(vname, dst_after);
                                self.bind_var_path(src_name, src_after);
                            }
                        } else if let Some((base_name, _fname)) =
                            Self::extract_field_base(system, nodes, val)?
                        {
                            // Field read `let [dst (field (deref base) f)]`: monotonicity O_base >= O_dst.
                            if let Some(base_pid) = self.find_var_path(&base_name)
                                && let Some(dst_pid) = solver.add_path(vname)
                            {
                                solver.add_monotonicity(base_pid, dst_pid);
                                self.bind_var_path(vname, dst_pid);
                            }
                        }
                    }
                    b = next(system, nodes, val)?;
                }
            }
            let mut body = next(system, nodes, bindings)?;
            while body != NO_NODE {
                self.walk(system, nodes, solver, body, conditional, depth + 1)?;
                body = next(system, nodes, body)?;
            }
            return Ok(());
        }
        if w == b"set!" {
            let lhs = child(system, nodes, node, 1)?;
            let rhs = child(system, nodes, node, 2)?;
            self.walk(system, nodes, solver, rhs, conditional, depth + 1)?;
            if let Some((base_name, fname)) = Self::extract_field_base(system, nodes, lhs)? {
                // Struct-field pointer assignment: `(set! (field (deref a) next) b)`
                if let Some(rhs_name) = symbol(system, nodes, rhs)?
                    && let Some(from_pid) = self.find_var_path(&base_name)
                    && let Some(to_pid) = self.find_var_path(&rhs_name)
                    && let Some(from_obj) = self.find_var_obj(&base_name)
                    && let Some(to_obj) = self.find_var_obj(&rhs_name)
                {
                    solver.add_field_edge(from_obj, to_obj, fname);
                    if let Some(field_slot) = solver.fresh_path(fname)
                        && let Some(rhs_after) = solver.fresh_path(rhs_name)
                    {
                        solver.add_monotonicity(from_pid, field_slot);
                        solver.add_conservation(field_slot, rhs_after, to_pid);
                        self.bind_var_path(rhs_name, rhs_after);
                    }
                    // Transfer into parent field means parent owns rhs; mark rhs transferred.
                    self.mark_free(&rhs_name, conditional);
                }
            } else if let Some(lhs_name) = symbol(system, nodes, lhs)?
                && let Some(rhs_name) = symbol(system, nodes, rhs)?
                && let Some(rhs_before) = self.find_var_path(&rhs_name)
            {
                if self.find_var_path(&lhs_name).is_none() {
                    // Storing into an untracked global escapes ownership.
                    self.mark_escape(&rhs_name);
                } else if let Some(lhs_after) = solver.fresh_path(lhs_name)
                    && let Some(rhs_after) = solver.fresh_path(rhs_name)
                {
                    solver.add_conservation(lhs_after, rhs_after, rhs_before);
                    self.bind_var_path(lhs_name, lhs_after);
                    self.bind_var_path(rhs_name, rhs_after);
                }
            }
            return Ok(());
        }
        if w == b"c/free" || w == b"free" || w == b"drop" {
            let arg = child(system, nodes, node, 1)?;
            if let Some(aname) = symbol(system, nodes, arg)? {
                self.mark_free(&aname, conditional);
                if let Some(pid) = self.find_var_path(&aname) {
                    solver.force_owner(pid);
                }
            } else if let Some((base_name, _)) = Self::extract_field_base(system, nodes, arg)?
                && let Some(pid) = self.find_var_path(&base_name)
            {
                solver.force_owner(pid);
            }
            return Ok(());
        }
        if w == b"return" {
            let arg = child(system, nodes, node, 1)?;
            if let Some(rname) = symbol(system, nodes, arg)? {
                self.mark_escape(&rname);
            }
            self.mark_early_return();
            return Ok(());
        }
        if w == b"if" || w == b"when" || w == b"while" {
            let mut c = child(system, nodes, node, 1)?;
            while c != NO_NODE {
                self.walk(system, nodes, solver, c, true, depth + 1)?;
                c = next(system, nodes, c)?;
            }
            return Ok(());
        }
        let mut c = child(system, nodes, node, 1)?;
        while c != NO_NODE {
            self.walk(system, nodes, solver, c, conditional, depth + 1)?;
            c = next(system, nodes, c)?;
        }
        Ok(())
    }
}
