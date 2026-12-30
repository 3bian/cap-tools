// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Pure Base Rust CAP LISP Scalar Evolution (chains of recurrences
//! `{start, +, step}_loop`) for loop bounds-check elimination and loop-header
//! hoisting respecting `.trap`/`.wrap`/`.sat` overflow semantics (`RETRO-024`,
//! `OPTC-007`, `OPTC-TST-003`, `OPTC-TST-004`).

pub mod add_rec;
pub mod overflow_mode;
pub mod scev_outcome;

mod licm_lsr;

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::barriers;
use crate::rules;
pub use crate::scev::add_rec::AddRec;
pub use crate::scev::overflow_mode::OverflowMode;
pub use crate::scev::scev_outcome::ScevOutcome;
use crate::trace::Provenance;
use crate::tree::{self, Short};

/// Analyse a `(let [i START] (while (lt i LIMIT) ...))` pattern and return its `AddRec`.
pub fn analyse_counted_loop(
    system: &mut System,
    nodes: &mut Nodes,
    let_node: u32,
) -> Result<Option<(u32, AddRec)>, Error> {
    if tree::head(system, nodes, let_node)?.get() != b"let" {
        return Ok(None);
    }
    let vec = tree::child(system, nodes, let_node, 1)?;
    if vec == NO_NODE || nodes.get(system, vec)?.bracket != Bracket::Square {
        return Ok(None);
    }
    let while_node = tree::next(system, nodes, vec)?;
    if while_node == NO_NODE || tree::head(system, nodes, while_node)?.get() != b"while" {
        return Ok(None);
    }
    let cond = tree::child(system, nodes, while_node, 1)?;
    let ch = tree::head(system, nodes, cond)?;
    let strict_lt = if ch.get() == b"lt" {
        true
    } else if ch.get() == b"le" {
        false
    } else {
        return Ok(None);
    };
    let iv_node = tree::child(system, nodes, cond, 1)?;
    let lim_node = tree::child(system, nodes, cond, 2)?;
    let var = tree::text(system, nodes, iv_node)?;
    if var.length == 0 {
        return Ok(None);
    }

    // Find initial value of `var` in the enclosing `let` vector.
    let mut start_opt: Option<i64> = None;
    if let Some(mut stream) = FormStream::enter_vector(system, nodes, vec)? {
        while let Some((b, val)) = stream.next_pair(system, nodes)? {
            let (name_node, _) = cap_common::lisp::shape::binding_name(system, nodes, b)?;
            if tree::text(system, nodes, name_node)?.get() == var.get() {
                start_opt = literal_int(system, nodes, val)?;
            }
        }
    }
    let start = match start_opt {
        Some(s) => s,
        None => return Ok(None),
    };

    let first_body = tree::child(system, nodes, while_node, 2)?;
    let (step, overflow) = match find_step(system, nodes, first_body, var.get())? {
        Some(pair) => pair,
        None => return Ok(None),
    };

    let limit_const = literal_int(system, nodes, lim_node)?;
    let limit_var = if limit_const.is_none() {
        tree::text(system, nodes, lim_node)?
    } else {
        Short::empty()
    };
    if limit_const.is_none() && limit_var.length == 0 {
        return Ok(None);
    }
    // Limit variable must be loop-invariant!
    if limit_var.length > 0 && is_mutated(system, nodes, while_node, limit_var.get(), 0)? {
        return Ok(None);
    }

    Ok(Some((
        while_node,
        AddRec {
            var,
            start,
            step,
            overflow,
            limit_var,
            limit_const,
            strict_lt,
        },
    )))
}

fn copy_within(
    system: &mut System,
    nodes: &mut Nodes,
    src: u32,
    parent: u32,
) -> Result<u32, Error> {
    let n = nodes.get(system, src)?;
    if n.kind == Kind::List {
        let list = tree::list(system, nodes, parent, n.bracket)?;
        let mut at = n.first;
        while at != NO_NODE {
            let next_c = nodes.get(system, at)?.next;
            let _ = copy_within(system, nodes, at, list)?;
            at = next_c;
        }
        Ok(list)
    } else {
        tree::copy_atom(system, nodes, src, parent)
    }
}

fn count_mutations(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    var: &[u8],
    depth: u32,
) -> Result<u32, Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(2);
    }
    let mut count = 0u32;
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if h.get() == b"set!" {
            let target = tree::child(system, nodes, node, 1)?;
            let t = tree::text(system, nodes, target)?;
            if t.get() == var {
                count += 1;
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        count = count.saturating_add(count_mutations(system, nodes, at, var, depth + 1)?);
        at = nodes.get(system, at)?.next;
    }
    Ok(count)
}

/// Find the single induction step `(set! var (add.{trap,wrap,sat} var STEP))` in a loop body.
fn find_step(
    system: &mut System,
    nodes: &mut Nodes,
    first_stmt: u32,
    var: &[u8],
) -> Result<Option<(i64, OverflowMode)>, Error> {
    let mut at = first_stmt;
    let mut found: Option<(i64, OverflowMode)> = None;
    let mut total_muts = 0u32;
    while at != NO_NODE {
        total_muts = total_muts.saturating_add(count_mutations(system, nodes, at, var, 0)?);
        if found.is_none() {
            found = find_step_in_node(system, nodes, at, var, 0)?;
        }
        at = tree::next(system, nodes, at)?;
    }
    if total_muts != 1 {
        return Ok(None);
    }
    Ok(found)
}

fn find_step_in_node(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    var: &[u8],
    depth: u32,
) -> Result<Option<(i64, OverflowMode)>, Error> {
    if node == NO_NODE || depth > 64 {
        return Ok(None);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if h.get() == b"set!" {
            let target = tree::child(system, nodes, node, 1)?;
            let rhs = tree::child(system, nodes, node, 2)?;
            if tree::text(system, nodes, target)?.get() == var && rhs != NO_NODE {
                let rh = tree::head(system, nodes, rhs)?;
                let mode = if rh.get() == b"add.trap" {
                    Some(OverflowMode::Trap)
                } else if rh.get() == b"add.wrap" {
                    Some(OverflowMode::Wrap)
                } else if rh.get() == b"add.sat" {
                    Some(OverflowMode::Sat)
                } else {
                    None
                };
                if let Some(m) = mode {
                    let a1 = tree::child(system, nodes, rhs, 1)?;
                    let a2 = tree::child(system, nodes, rhs, 2)?;
                    if tree::text(system, nodes, a1)?.get() == var
                        && let Some(step) = literal_int(system, nodes, a2)?
                        && step > 0
                    {
                        return Ok(Some((step, m)));
                    }
                }
            }
            return Ok(None);
        }
        let mut at = tree::next(system, nodes, n.first)?;
        while at != NO_NODE {
            if let Some(found) = find_step_in_node(system, nodes, at, var, depth + 1)? {
                return Ok(Some(found));
            }
            at = tree::next(system, nodes, at)?;
        }
    }
    Ok(None)
}

fn is_mutated(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    var: &[u8],
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(true);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if h.get() == b"set!" {
            let target = tree::child(system, nodes, node, 1)?;
            let t = tree::text(system, nodes, target)?;
            if t.get() == var {
                return Ok(true);
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        if is_mutated(system, nodes, at, var, depth + 1)? {
            return Ok(true);
        }
        at = nodes.get(system, at)?.next;
    }
    Ok(false)
}

fn is_trap_expr(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<bool, Error> {
    if node == NO_NODE {
        return Ok(false);
    }
    let h = tree::head(system, nodes, node)?;
    Ok(h.get() == b"trap" || h.get() == b"unreachable")
}

fn literal_int(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<Option<i64>, Error> {
    if node == NO_NODE {
        return Ok(None);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Integer {
        if n.value > i64::MAX as u128 {
            return Ok(None);
        }
        let v = n.value as i64;
        return Ok(Some(if n.negative { -v } else { v }));
    }
    if n.kind == Kind::List && n.bracket == Bracket::Round {
        let h = tree::head(system, nodes, node)?;
        if h.get() == b"the" {
            let inner = tree::child(system, nodes, node, 2)?;
            return literal_int(system, nodes, inner);
        }
    }
    Ok(None)
}

/// Match a per-iteration bounds guard:
/// - `(if (lt i CAP) safe_arm (trap))` -> `Some((CAP_node, safe_arm))`
/// - `(if (ge i CAP) (trap) safe_arm)` -> `Some((CAP_node, safe_arm))`
/// - `(if (not (lt i CAP)) (trap) safe_arm)` -> `Some((CAP_node, safe_arm))`
/// - `(if (ge i CAP) (trap))` (2-arm guard followed by remaining body) -> `Some((CAP_node, NO_NODE))`
fn match_bounds_guard(
    system: &mut System,
    nodes: &mut Nodes,
    stmt: u32,
    var: &[u8],
) -> Result<Option<(u32, u32)>, Error> {
    if stmt == NO_NODE {
        return Ok(None);
    }
    let n = nodes.get(system, stmt)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round {
        return Ok(None);
    }
    if tree::head(system, nodes, stmt)?.get() != b"if" {
        return Ok(None);
    }
    let cond = tree::child(system, nodes, stmt, 1)?;
    let arm_t = tree::child(system, nodes, stmt, 2)?;
    let arm_e = tree::child(system, nodes, stmt, 3)?;
    let ch = tree::head(system, nodes, cond)?;
    let cw = ch.get();
    if cw == b"lt" {
        let a1 = tree::child(system, nodes, cond, 1)?;
        let a2 = tree::child(system, nodes, cond, 2)?;
        if tree::text(system, nodes, a1)?.get() == var
            && arm_e != NO_NODE
            && is_trap_expr(system, nodes, arm_e)?
        {
            return Ok(Some((a2, arm_t)));
        }
    } else if cw == b"ge" {
        let a1 = tree::child(system, nodes, cond, 1)?;
        let a2 = tree::child(system, nodes, cond, 2)?;
        if tree::text(system, nodes, a1)?.get() == var && is_trap_expr(system, nodes, arm_t)? {
            return Ok(Some((a2, arm_e)));
        }
    } else if cw == b"not" {
        let inner = tree::child(system, nodes, cond, 1)?;
        if tree::head(system, nodes, inner)?.get() == b"lt" {
            let a1 = tree::child(system, nodes, inner, 1)?;
            let a2 = tree::child(system, nodes, inner, 2)?;
            if tree::text(system, nodes, a1)?.get() == var && is_trap_expr(system, nodes, arm_t)? {
                return Ok(Some((a2, arm_e)));
            }
        }
    }
    Ok(None)
}

/// Run SCEV bounds-check elimination and loop-header hoisting over a source LISP subtree.
/// Returns the last non-None `ScevOutcome` and increments `*fired` respecting `bisect_limit`.
pub fn optimize_node(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    node: u32,
    fired: &mut u64,
    bisect_limit: Option<u64>,
    depth: u32,
) -> Result<ScevOutcome, Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(ScevOutcome::None);
    }
    if let Some(lim) = bisect_limit
        && *fired >= lim
    {
        return Ok(ScevOutcome::None);
    }
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round {
        return Ok(ScevOutcome::None);
    }
    let h = tree::head(system, nodes, node)?;
    // Never cross region, volatile, or unsafe barriers.
    if barriers::is_effect_barrier(h.get()) {
        return Ok(ScevOutcome::RefusedBarrier);
    }

    if h.get() == b"let"
        && let Some((while_node, rec)) = analyse_counted_loop(system, nodes, node)?
    {
        // Check for volatile/MMIO/DMA/region barriers across ALL statements in the loop body.
        let first_body = tree::child(system, nodes, while_node, 2)?;
        let mut chk_stmt = first_body;
        while chk_stmt != NO_NODE {
            if barriers::subtree_has_loop_barrier(system, nodes, chk_stmt, 0)? {
                return Ok(ScevOutcome::RefusedBarrier);
            }
            chk_stmt = tree::next(system, nodes, chk_stmt)?;
        }

        // First try capability-aware Loop Strength Reduction (`rules::LSR_REDUCE`) on counted loops.
        let _ = licm_lsr::try_lsr_counted_loop(
            system,
            nodes,
            provenance,
            node,
            while_node,
            &rec,
            fired,
            bisect_limit,
        )?;
        // Also try trap-safe LICM on the counted loop's `while`.
        let _ = licm_lsr::try_licm_while(system, nodes, provenance, while_node, fired, bisect_limit)?;

        // Refuse unsound bounds-check elimination/hoisting on wrapping (`.wrap`) or saturating
        // inductions, negative starts, or non-strict `<=` bounds without proof.
        if rec.overflow != OverflowMode::Trap {
            return Ok(ScevOutcome::RefusedWrapping);
        }
        if rec.start < 0 || !rec.strict_lt {
            return Ok(ScevOutcome::None);
        }

        // Scan statements inside the loop body for a per-iteration bounds guard on `rec.var`.
        let mut stmt = first_body;
        while stmt != NO_NODE {
            if let Some(lim) = bisect_limit
                && *fired >= lim
            {
                return Ok(ScevOutcome::None);
            }
            let next_stmt = tree::next(system, nodes, stmt)?;
            if let Some((cap_node, safe_arm)) =
                match_bounds_guard(system, nodes, stmt, rec.var.get())?
            {
                let cap_const = literal_int(system, nodes, cap_node)?;
                let cap_var = if cap_const.is_none() {
                    tree::text(system, nodes, cap_node)?
                } else {
                    Short::empty()
                };

                // Case 1: Statically provable elimination (`limit <= cap`, or `limit_var == cap_var`).
                let statically_safe = match (rec.limit_const, cap_const) {
                    (Some(l), Some(c)) => l <= c,
                    _ => rec.limit_var.length > 0 && rec.limit_var.get() == cap_var.get(),
                };
                if statically_safe {
                    let stmt_id = nodes.get(system, stmt)?.id;
                    if safe_arm != NO_NODE {
                        tree::replace(system, nodes, stmt, safe_arm)?;
                        provenance.link(
                            system,
                            nodes,
                            safe_arm,
                            rules::SCEV_ELIDE,
                            stmt_id,
                            Role::Merged,
                        )?;
                        provenance.fired(system, nodes, safe_arm, rules::SCEV_ELIDE)?;
                    } else {
                        tree::remove(system, nodes, stmt)?;
                        provenance.link(
                            system,
                            nodes,
                            while_node,
                            rules::SCEV_ELIDE,
                            stmt_id,
                            Role::Merged,
                        )?;
                        provenance.fired(system, nodes, while_node, rules::SCEV_ELIDE)?;
                    }
                    *fired += 1;
                    return Ok(ScevOutcome::Eliminated);
                }

                // Case 2: Loop-invariant dynamic check hoisting (`limit_var != cap_var`, both invariant):
                // Rewrite `(while ...)` -> `(if (le LIMIT CAP) <unchecked-while> <original-while>)`.
                let cap_invariant = cap_const.is_some()
                    || (cap_var.length > 0
                        && !is_mutated(system, nodes, while_node, cap_var.get(), 0)?);
                if cap_invariant && safe_arm != NO_NODE && (rec.limit_var.length > 0 || rec.limit_const.is_some()) {
                    let while_id = nodes.get(system, while_node)?.id;
                    let empty: [(Short, Short); 0] = [];
                    // Build `(if (le LIMIT CAP) <fast-while> <slow-while>)`
                    let outer = tree::list(system, nodes, NO_NODE, Bracket::Round)?;
                    let if_sym = tree::symbol(system, nodes, outer, b"if")?;
                    let guard = tree::list(system, nodes, outer, Bracket::Round)?;
                    let le_sym = tree::symbol(system, nodes, guard, b"le")?;
                    let cond = tree::child(system, nodes, while_node, 1)?;
                    let lim_src = tree::child(system, nodes, cond, 2)?;
                    let _ = copy_within(system, nodes, lim_src, guard)?;
                    let _ = copy_within(system, nodes, cap_node, guard)?;

                    // Clone original loop for the slow fallback path BEFORE modifying fast path.
                    let slow_loop = copy_within(system, nodes, while_node, NO_NODE)?;

                    // Simplify the fast path by removing the inner bounds check.
                    tree::replace(system, nodes, stmt, safe_arm)?;
                    let fast_loop = copy_within(system, nodes, while_node, outer)?;
                    tree::append(system, nodes, outer, slow_loop)?;

                    provenance.made(system, nodes, outer, rules::SCEV_HOIST, while_id)?;
                    provenance.made(system, nodes, if_sym, rules::SCEV_HOIST, while_id)?;
                    provenance.made(system, nodes, guard, rules::SCEV_HOIST, while_id)?;
                    provenance.made(system, nodes, le_sym, rules::SCEV_HOIST, while_id)?;
                    provenance.link(
                        system,
                        nodes,
                        fast_loop,
                        rules::SCEV_HOIST,
                        while_id,
                        Role::Contributing,
                    )?;
                    provenance.fired(system, nodes, outer, rules::SCEV_HOIST)?;
                    tree::replace(system, nodes, while_node, outer)?;
                    *fired += 1;
                    let _ = empty;
                    return Ok(ScevOutcome::Hoisted);
                }
            }
            stmt = next_stmt;
        }
    }

    if h.get() == b"while" {
        if licm_lsr::try_licm_while(system, nodes, provenance, node, fired, bisect_limit)? {
            return Ok(ScevOutcome::Hoisted);
        }
    }

    // Recurse into children.
    let mut at = tree::next(system, nodes, n.first)?;
    let mut outcome = ScevOutcome::None;
    while at != NO_NODE {
        let following = tree::next(system, nodes, at)?;
        let sub = optimize_node(system, nodes, provenance, at, fired, bisect_limit, depth + 1)?;
        if sub != ScevOutcome::None {
            outcome = sub;
        }
        at = following;
    }
    Ok(outcome)
}
