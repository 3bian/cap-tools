// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::lisp::span::Span;
use cap_common::system::system::System;

use crate::error::Error;
use crate::source::child;
use crate::source::head;
use crate::source::is_map;
use crate::source::next;
use crate::source::symbol;
use crate::text::Name;

use super::CrownSolver;
use super::CrownTracker;
use super::CrownVerdict;
use super::LiftCandidate;
use super::MAX_CROWN_PATHS;

/// LISP-direct CROWN + CFG post-dominator RAII lifting result for a function.
pub struct CrownAnalysis {
    pub verdict: CrownVerdict,
    pub cycle_var: Name,
    pub candidates: [LiftCandidate; MAX_CROWN_PATHS],
    pub candidate_count: usize,
    pub solver_steps: u32,
}

impl CrownAnalysis {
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
}
