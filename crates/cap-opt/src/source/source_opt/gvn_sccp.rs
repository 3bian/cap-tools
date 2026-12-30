// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Bounded lexical-dominance GVN/CSE (backed by paged `HashIndex`),
//! branch-condition SCCP, and constant-time-safe jump threading / branchless
//! `if`-conversion on canonical CAP LISP `Nodes` (`OPTC-005`, `CAP-004`, `OPT-009`).

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::words::one_of;
use cap_common::window::hash_index::{HashIndex, hash_bytes, mix64};

use crate::barriers;
use crate::fold;
use crate::rules;
use crate::trace::Provenance;
use crate::tree::{self, Short};

use super::{SKIP, SourceOpt, window};

const GVN_ENTRIES: usize = 64;

const GVN_PURE_OPS: [&[u8]; 18] = [
    b"add.wrap",
    b"sub.wrap",
    b"mul.wrap",
    b"and",
    b"or",
    b"xor",
    b"not",
    b"eq",
    b"ne",
    b"lt",
    b"le",
    b"gt",
    b"ge",
    b"shl.mask",
    b"shr.mask",
    b"sar.mask",
    b"cast",
    b"cast.bits",
];

const MAX_DEPTH: u32 = 96;

const MAX_MUTATED: usize = 64;

#[derive(Clone, Copy)]
struct GvnEntry {
    name: Short,
    expr_node: u32,
    hash: u64,
}

struct GvnScope {
    entries: [GvnEntry; GVN_ENTRIES],
    count: usize,
    mutated: [Short; MAX_MUTATED],
    mutated_count: usize,
    mutated_overflow: bool,
    constant_time: bool,
}

impl GvnScope {
    fn is_mutated(&self, name: &[u8]) -> bool {
        if self.mutated_overflow {
            return true;
        }
        let mut i = 0;
        while i < self.mutated_count {
            if self.mutated[i].get() == name {
                return true;
            }
            i += 1;
        }
        false
    }

    fn new(constant_time: bool) -> GvnScope {
        GvnScope {
            entries: [GvnEntry {
                name: Short::empty(),
                expr_node: NO_NODE,
                hash: 0,
            }; GVN_ENTRIES],
            count: 0,
            mutated: [Short::empty(); MAX_MUTATED],
            mutated_count: 0,
            mutated_overflow: false,
            constant_time,
        }
    }

    fn note_mutated(&mut self, name: Short) {
        if name.length == 0 || self.mutated_overflow {
            return;
        }
        let mut i = 0;
        while i < self.mutated_count {
            if self.mutated[i].get() == name.get() {
                return;
            }
            i += 1;
        }
        if self.mutated_count < MAX_MUTATED {
            self.mutated[self.mutated_count] = name;
            self.mutated_count += 1;
        } else {
            self.mutated_overflow = true;
        }
    }
}

impl SourceOpt {
    pub(super) fn gvn_sccp_cfg(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        first_stmt: u32,
        constant_time: bool,
    ) -> Result<(), Error> {
        let mut scope = GvnScope::new(constant_time);
        let mut scan = first_stmt;
        while scan != NO_NODE {
            collect_mutated(system, nodes, scan, &mut scope, 0)?;
            scan = tree::next(system, nodes, scan)?;
        }
        let dir = self.directory;
        let mut index = HashIndex::new(system, &dir[..self.directory_length], 2).map_err(window)?;
        let mut at = first_stmt;
        let result = loop {
            if at == NO_NODE {
                break Ok(());
            }
            let next = match tree::next(system, nodes, at) {
                Ok(n) => n,
                Err(e) => break Err(e),
            };
            if let Err(e) = self.gvn_visit(system, nodes, provenance, at, &mut scope, &mut index, 0)
            {
                break Err(e);
            }
            at = next;
        };
        index.finish(system);
        result
    }

    #[allow(clippy::too_many_arguments)]
    fn gvn_visit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        node: u32,
        scope: &mut GvnScope,
        index: &mut HashIndex,
        depth: u32,
    ) -> Result<(), Error> {
        if node == NO_NODE || depth > MAX_DEPTH || !self.can_fire() {
            return Ok(());
        }
        let n = nodes.get(system, node)?;
        if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
            return Ok(());
        }
        let h = tree::head(system, nodes, node)?;
        let hw = h.get();
        if one_of(hw, &SKIP) || barriers::is_effect_barrier(hw) {
            return Ok(());
        }

        // Branch-condition SCCP and constant-time-safe CFG simplifications on `if`.
        if hw == b"if" {
            let cond = tree::child(system, nodes, node, 1)?;
            let arm_t = tree::child(system, nodes, node, 2)?;
            let arm_e = tree::child(system, nodes, node, 3)?;
            self.gvn_visit(system, nodes, provenance, cond, scope, index, depth + 1)?;
            let cond = tree::child(system, nodes, node, 1)?;
            if let Some((var, val_node, eq_positive)) = match_eq_literal(system, nodes, cond)?
                && !scope.is_mutated(var.get())
            {
                let target_arm = if eq_positive { arm_t } else { arm_e };
                if target_arm != NO_NODE && self.can_fire() {
                    let changed = propagate_const_in_arm(
                        system,
                        nodes,
                        provenance,
                        target_arm,
                        var.get(),
                        val_node,
                        &mut self.fired,
                        self.bisect_limit,
                        0,
                    )?;
                    if changed {
                        let _ = self.expression(system, nodes, provenance, target_arm)?;
                    }
                }
            }
            // Jump threading: `(if cond (if cond a b) c)` -> `(if cond a c)` (skipped on `:constant-time true`).
            let cond = tree::child(system, nodes, node, 1)?;
            let arm_t = tree::child(system, nodes, node, 2)?;
            if !scope.constant_time
                && self.can_fire()
                && arm_t != NO_NODE
                && is_pure_value_expr(system, nodes, cond, scope, 0)?
                && tree::head(system, nodes, arm_t)?.get() == b"if"
            {
                let inner_cond = tree::child(system, nodes, arm_t, 1)?;
                let inner_then = tree::child(system, nodes, arm_t, 2)?;
                if inner_then != NO_NODE && same_tree(system, nodes, cond, inner_cond, 0)? {
                    let orig_id = nodes.get(system, arm_t)?.id;
                    let rep = copy_subtree(system, nodes, inner_then, NO_NODE)?;
                    tree::replace(system, nodes, arm_t, rep)?;
                    provenance.link(system, nodes, rep, rules::JUMP_THREAD, orig_id, Role::Merged)?;
                    provenance.fired(system, nodes, rep, rules::JUMP_THREAD)?;
                    self.fired += 1;
                }
            }
            // Branchless if-conversion: `(if c x x)` -> `x` (skipped on `:constant-time true`).
            let cond = tree::child(system, nodes, node, 1)?;
            let arm_t = tree::child(system, nodes, node, 2)?;
            let arm_e = tree::child(system, nodes, node, 3)?;
            if !scope.constant_time
                && self.can_fire()
                && arm_t != NO_NODE
                && arm_e != NO_NODE
                && is_pure_value_expr(system, nodes, cond, scope, 0)?
                && is_pure_value_expr(system, nodes, arm_t, scope, 0)?
                && same_tree(system, nodes, arm_t, arm_e, 0)?
            {
                let orig_id = nodes.get(system, node)?.id;
                let rep = copy_subtree(system, nodes, arm_t, NO_NODE)?;
                tree::replace(system, nodes, node, rep)?;
                provenance.link(system, nodes, rep, rules::IF_CONVERT, orig_id, Role::Merged)?;
                provenance.fired(system, nodes, rep, rules::IF_CONVERT)?;
                self.fired += 1;
                return Ok(());
            }
            // Visit arms in isolated lexical GVN scope so arm bindings do not leak.
            let saved = scope.count;
            let arm_t = tree::child(system, nodes, node, 2)?;
            self.gvn_visit(system, nodes, provenance, arm_t, scope, index, depth + 1)?;
            scope.count = saved;
            let arm_e = tree::child(system, nodes, node, 3)?;
            self.gvn_visit(system, nodes, provenance, arm_e, scope, index, depth + 1)?;
            scope.count = saved;
            return Ok(());
        }

        // Lexical-dominance `let` scope: record immutable pure scalar bindings for GVN/CSE.
        if hw == b"let" {
            let vec = tree::child(system, nodes, node, 1)?;
            if vec == NO_NODE || nodes.get(system, vec)?.bracket != Bracket::Square {
                return Ok(());
            }
            let saved = scope.count;
            let mut b = nodes.get(system, vec)?.first;
            while b != NO_NODE {
                let val = tree::next(system, nodes, b)?;
                if val == NO_NODE {
                    break;
                }
                let next_b = tree::next(system, nodes, val)?;
                self.gvn_visit(system, nodes, provenance, val, scope, index, depth + 1)?;
                let val = tree::next(system, nodes, b)?;
                let (name_node, is_mut) = cap_common::lisp::shape::binding_name(system, nodes, b)?;
                let name = tree::text(system, nodes, name_node)?;
                if !is_mut
                    && name.length > 0
                    && !scope.is_mutated(name.get())
                    && is_pure_gvn_expr(system, nodes, val, scope, 0)?
                    && scope.count < GVN_ENTRIES
                {
                    let hval = hash_subtree(system, nodes, val, 0)?;
                    let slot = scope.count as u64;
                    scope.entries[scope.count] = GvnEntry {
                        name,
                        expr_node: val,
                        hash: hval,
                    };
                    scope.count += 1;
                    let _ = index.insert(system, hval, slot, depth as u64);
                }
                b = next_b;
            }
            let mut stmt = tree::next(system, nodes, vec)?;
            while stmt != NO_NODE {
                let next_s = tree::next(system, nodes, stmt)?;
                self.gvn_visit(system, nodes, provenance, stmt, scope, index, depth + 1)?;
                stmt = next_s;
            }
            scope.count = saved;
            return Ok(());
        }

        // Recurse into children first (except loops: keep outer GVN bindings read-only inside loop).
        let mut child = nodes.get(system, node)?.first;
        if child != NO_NODE {
            child = nodes.get(system, child)?.next;
        }
        while child != NO_NODE {
            let next_c = nodes.get(system, child)?.next;
            self.gvn_visit(system, nodes, provenance, child, scope, index, depth + 1)?;
            child = next_c;
        }

        // Try GVN / CSE lookup against dominating pure immutable bindings via paged HashIndex.
        if self.can_fire() && scope.count > 0 && is_pure_gvn_expr(system, nodes, node, scope, 0)? {
            let hval = hash_subtree(system, nodes, node, 0)?;
            let mut probe = index.probe(hval);
            let mut matched: Option<Short> = None;
            while let Some((slot, _)) = index.probe_next(system, hval, &mut probe).map_err(window)?
            {
                let idx = slot as usize;
                if idx < scope.count {
                    let entry = scope.entries[idx];
                    if entry.hash == hval
                        && entry.expr_node != node
                        && !scope.is_mutated(entry.name.get())
                        && same_tree(system, nodes, entry.expr_node, node, 0)?
                    {
                        matched = Some(entry.name);
                        break;
                    }
                }
            }
            if let Some(name) = matched {
                let orig_id = nodes.get(system, node)?.id;
                let sym = tree::symbol(system, nodes, NO_NODE, name.get())?;
                tree::replace(system, nodes, node, sym)?;
                provenance.made(system, nodes, sym, rules::GVN_CSE, orig_id)?;
                provenance.link(system, nodes, sym, rules::GVN_CSE, orig_id, Role::Merged)?;
                provenance.fired(system, nodes, sym, rules::GVN_CSE)?;
                self.fired += 1;
            }
        }
        Ok(())
    }
}

fn collect_mutated(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    scope: &mut GvnScope,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        let hw = h.get();
        if hw == b"set!" || hw == b"addr-of" || hw == b"borrow-mut" {
            let target = tree::child(system, nodes, node, 1)?;
            let t = root_symbol(system, nodes, target)?;
            if t.length > 0 {
                scope.note_mutated(t);
            }
        } else if hw == b"let" {
            let vec = tree::child(system, nodes, node, 1)?;
            if vec != NO_NODE && nodes.get(system, vec)?.bracket == Bracket::Square {
                let mut b = nodes.get(system, vec)?.first;
                while b != NO_NODE {
                    let val = tree::next(system, nodes, b)?;
                    if val == NO_NODE {
                        break;
                    }
                    let (name_node, is_mut) =
                        cap_common::lisp::shape::binding_name(system, nodes, b)?;
                    if is_mut {
                        let nm = tree::text(system, nodes, name_node)?;
                        scope.note_mutated(nm);
                    }
                    b = tree::next(system, nodes, val)?;
                }
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        collect_mutated(system, nodes, at, scope, depth + 1)?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

fn copy_subtree(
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
            let _ = copy_subtree(system, nodes, at, list)?;
            at = next_c;
        }
        Ok(list)
    } else {
        tree::copy_atom(system, nodes, src, parent)
    }
}

fn hash_subtree(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    depth: u32,
) -> Result<u64, Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(0);
    }
    let n = nodes.get(system, node)?;
    let mut h = match n.kind {
        Kind::Integer => mix64((n.value as u64) ^ if n.negative { 0x55aa } else { 0x11 }),
        Kind::Boolean => mix64(0x2000 | (n.value as u64)),
        Kind::Symbol => {
            let t = tree::text(system, nodes, node)?;
            mix64(hash_bytes(t.get()) ^ 0x3000)
        }
        Kind::List => mix64(0x4000 | (n.children as u64)),
        _ => mix64(0x9000),
    };
    let mut at = n.first;
    while at != NO_NODE {
        let ch = hash_subtree(system, nodes, at, depth + 1)?;
        h = mix64(h.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ ch);
        at = nodes.get(system, at)?.next;
    }
    Ok(h)
}

fn is_pure_gvn_expr(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    scope: &GvnScope,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 24 {
        return Ok(false);
    }
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(false);
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    if !one_of(hw, &GVN_PURE_OPS) {
        return Ok(false);
    }
    // Never value-number casts to pointer/capability types (`CAP-004`, `OPTC-005`).
    if hw == b"cast" || hw == b"cast.bits" {
        let ty = tree::child(system, nodes, node, 1)?;
        if ty == NO_NODE || nodes.get(system, ty)?.kind != Kind::Symbol {
            return Ok(false);
        }
        let tt = tree::text(system, nodes, ty)?;
        if !fold::is_scalar_type(tt.get()) {
            return Ok(false);
        }
    }
    let mut at = nodes.get(system, n.first)?.next;
    if hw == b"cast" || hw == b"cast.bits" {
        if at == NO_NODE {
            return Ok(false);
        }
        at = nodes.get(system, at)?.next;
    }
    while at != NO_NODE {
        let cn = nodes.get(system, at)?;
        match cn.kind {
            Kind::Integer | Kind::Boolean => {}
            Kind::Symbol => {
                let t = tree::text(system, nodes, at)?;
                if t.length == 0 || scope.is_mutated(t.get()) {
                    return Ok(false);
                }
            }
            Kind::List => {
                if !is_pure_gvn_expr(system, nodes, at, scope, depth + 1)? {
                    return Ok(false);
                }
            }
            _ => return Ok(false),
        }
        at = cn.next;
    }
    Ok(true)
}

fn is_pure_value_expr(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    scope: &GvnScope,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > 24 {
        return Ok(false);
    }
    let n = nodes.get(system, node)?;
    match n.kind {
        Kind::Integer | Kind::Boolean => Ok(true),
        Kind::Symbol => {
            let t = tree::text(system, nodes, node)?;
            Ok(t.length > 0 && !scope.is_mutated(t.get()))
        }
        Kind::List => is_pure_gvn_expr(system, nodes, node, scope, depth),
        _ => Ok(false),
    }
}

fn match_eq_literal(
    system: &mut System,
    nodes: &mut Nodes,
    cond: u32,
) -> Result<Option<(Short, u32, bool)>, Error> {
    if cond == NO_NODE {
        return Ok(None);
    }
    let n = nodes.get(system, cond)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round {
        return Ok(None);
    }
    let h = tree::head(system, nodes, cond)?;
    let eq_pos = if h.get() == b"eq" || h.get() == b"=" {
        true
    } else if h.get() == b"ne" || h.get() == b"!=" {
        false
    } else {
        return Ok(None);
    };
    let a = tree::child(system, nodes, cond, 1)?;
    let b = tree::child(system, nodes, cond, 2)?;
    if a == NO_NODE || b == NO_NODE {
        return Ok(None);
    }
    let na = nodes.get(system, a)?;
    let nb = nodes.get(system, b)?;
    if na.kind == Kind::Symbol && (nb.kind == Kind::Integer || nb.kind == Kind::Boolean) {
        let var = tree::text(system, nodes, a)?;
        if var.length > 0 {
            return Ok(Some((var, b, eq_pos)));
        }
    }
    if nb.kind == Kind::Symbol && (na.kind == Kind::Integer || na.kind == Kind::Boolean) {
        let var = tree::text(system, nodes, b)?;
        if var.length > 0 {
            return Ok(Some((var, a, eq_pos)));
        }
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
fn propagate_const_in_arm(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    node: u32,
    var: &[u8],
    val_node: u32,
    fired: &mut u64,
    bisect_limit: Option<u64>,
    depth: u32,
) -> Result<bool, Error> {
    if node == NO_NODE || depth > MAX_DEPTH {
        return Ok(false);
    }
    if let Some(lim) = bisect_limit
        && *fired >= lim
    {
        return Ok(false);
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        if t.get() == var {
            let orig_id = n.id;
            let lit = tree::copy_atom(system, nodes, val_node, NO_NODE)?;
            tree::replace(system, nodes, node, lit)?;
            provenance.made(system, nodes, lit, rules::SCCP_FOLD, orig_id)?;
            provenance.link(
                system,
                nodes,
                lit,
                rules::SCCP_FOLD,
                orig_id,
                Role::Contributing,
            )?;
            provenance.fired(system, nodes, lit, rules::SCCP_FOLD)?;
            *fired += 1;
            return Ok(true);
        }
        return Ok(false);
    }
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(false);
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    if one_of(hw, &SKIP)
        || barriers::is_effect_barrier(hw)
        || hw == b"set!"
        || hw == b"addr-of"
        || hw == b"borrow"
        || hw == b"borrow-mut"
        || hw == b"let"
        || hw == b"field"
    {
        return Ok(false);
    }
    let mut changed = false;
    let mut at = nodes.get(system, n.first)?.next;
    while at != NO_NODE {
        let next = nodes.get(system, at)?.next;
        if propagate_const_in_arm(
            system,
            nodes,
            provenance,
            at,
            var,
            val_node,
            fired,
            bisect_limit,
            depth + 1,
        )? {
            changed = true;
        }
        at = next;
    }
    Ok(changed)
}

fn root_symbol(system: &mut System, nodes: &mut Nodes, mut node: u32) -> Result<Short, Error> {
    let mut guard = 0;
    while node != NO_NODE && guard < 16 {
        let n = nodes.get(system, node)?;
        if n.kind == Kind::Symbol {
            return tree::text(system, nodes, node);
        }
        if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
            let h = tree::head(system, nodes, node)?;
            if h.get() == b"field" || h.get() == b"index" || h.get() == b"deref" {
                node = tree::child(system, nodes, node, 1)?;
                guard += 1;
                continue;
            }
        }
        break;
    }
    Ok(Short::empty())
}

fn same_tree(
    system: &mut System,
    nodes: &mut Nodes,
    a: u32,
    b: u32,
    depth: u32,
) -> Result<bool, Error> {
    if depth > 24 {
        return Ok(false);
    }
    let na = nodes.get(system, a)?;
    let nb = nodes.get(system, b)?;
    if na.kind != nb.kind || na.bracket != nb.bracket || na.children != nb.children {
        return Ok(false);
    }
    match na.kind {
        Kind::Integer => Ok(na.value == nb.value && na.negative == nb.negative),
        Kind::Boolean => Ok(na.value == nb.value),
        Kind::Symbol => tree::same_text(system, nodes, a, b),
        Kind::List => {
            let mut ca = na.first;
            let mut cb = nb.first;
            while ca != NO_NODE && cb != NO_NODE {
                if !same_tree(system, nodes, ca, cb, depth + 1)? {
                    return Ok(false);
                }
                ca = nodes.get(system, ca)?.next;
                cb = nodes.get(system, cb)?.next;
            }
            Ok(ca == NO_NODE && cb == NO_NODE)
        }
        _ => Ok(false),
    }
}
