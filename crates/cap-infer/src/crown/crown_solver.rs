// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::text::Name;

use super::Constraint;
use super::CrownVerdict;
use super::FieldEdge;
use super::MAX_CONSTRAINTS;
use super::MAX_CROWN_PATHS;
use super::MAX_FIELD_EDGES;
use super::UNASSIGNED;
use super::VAL_ONE;
use super::VAL_ZERO;

/// Deterministic Base Rust 0/1 ownership constraint solver.
pub struct CrownSolver {
    pub path_count: usize,
    pub path_names: [Name; MAX_CROWN_PATHS],
    pub(super) values: [u8; MAX_CROWN_PATHS],
    pub(super) constraints: [Constraint; MAX_CONSTRAINTS],
    pub(super) constraint_count: usize,
    pub(super) edges: [FieldEdge; MAX_FIELD_EDGES],
    pub(super) edge_count: usize,
    pub steps: u32,
    pub(super) max_steps: u32,
    pub cycle_node: Option<usize>,
}

impl CrownSolver {
    pub fn add_conservation(&mut self, dst_after: u16, src_after: u16, src_before: u16) -> bool {
        self.push_constraint(Constraint::Conservation {
            dst_after,
            src_after,
            src_before,
        })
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

    pub fn add_monotonicity(&mut self, parent: u16, field: u16) -> bool {
        self.push_constraint(Constraint::Monotonicity { parent, field })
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

    pub(super) fn assign(vals: &mut [u8; MAX_CROWN_PATHS], p: u16, v: u8) -> Result<bool, ()> {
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

    /// Detect directed cycles in the pointer-field graph (e.g. doubly-linked `next`/`prev`).
    pub(super) fn detect_cycle(&mut self) -> Option<usize> {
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

    pub fn force_non_owner(&mut self, path: u16) -> bool {
        self.push_constraint(Constraint::Force {
            path,
            value: VAL_ZERO,
        })
    }

    pub fn force_owner(&mut self, path: u16) -> bool {
        self.push_constraint(Constraint::Force {
            path,
            value: VAL_ONE,
        })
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

    pub fn is_owner(&self, path: u16) -> bool {
        let idx = path as usize;
        idx < self.path_count && self.values[idx] == VAL_ONE
    }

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

    pub(super) fn propagate(&mut self, vals: &mut [u8; MAX_CROWN_PATHS]) -> Result<bool, CrownVerdict> {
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

    pub(super) fn push_constraint(&mut self, c: Constraint) -> bool {
        if self.constraint_count >= MAX_CONSTRAINTS {
            return false;
        }
        self.constraints[self.constraint_count] = c;
        self.constraint_count += 1;
        true
    }

    pub(super) fn search(&mut self, vals: [u8; MAX_CROWN_PATHS]) -> CrownVerdict {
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
