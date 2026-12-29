// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust field-sensitive 0/1 ownership constraint solver (`CROWN`)
//! and CFG post-dominator stack RAII lifter (`RETRO-019`, `INF-010`,
//! `INF-TST-005`, `OPTC-009`).
//!
//! Solves `O_p in {0, 1}` with linear transfer conservation (`O_{p'} + O_{q'} = O_q`),
//! field monotonicity (`O_q >= O_{(*q).field}`), alias disjointness (`O_a + O_b <= 1`),
//! and cyclic ownership-graph rejection under a strict deterministic step cap.

pub mod crown_analysis;
pub mod crown_solver;
pub mod crown_verdict;
pub mod lift_candidate;

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

pub use crate::crown::crown_analysis::CrownAnalysis;
pub use crate::crown::crown_solver::CrownSolver;
pub use crate::crown::crown_verdict::CrownVerdict;
pub use crate::crown::lift_candidate::LiftCandidate;
use crate::error::Error;
use crate::source::binding_name;
use crate::source::child;
use crate::source::get;
use crate::source::head;
use crate::source::is_vector;
use crate::source::next;
use crate::source::span;
use crate::source::symbol;
use crate::text::Name;

pub const DEFAULT_CROWN_STEPS: u32 = 4096;
pub const MAX_CONSTRAINTS: usize = 256;
pub const MAX_CROWN_PATHS: usize = 64;
pub const MAX_FIELD_EDGES: usize = 128;

const UNASSIGNED: u8 = 0;
const VAL_ONE: u8 = 2;
const VAL_ZERO: u8 = 1;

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

#[derive(Clone, Copy, PartialEq, Eq)]
struct FieldEdge {
    from: u16,
    to: u16,
    field: Name,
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

impl CrownTracker {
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

    fn mark_early_return(&mut self) {
        let mut i = 0;
        while i < self.alloc_count {
            if !self.allocs[i].freed_all_paths {
                self.allocs[i].early_return_before_free = true;
            }
            i += 1;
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
