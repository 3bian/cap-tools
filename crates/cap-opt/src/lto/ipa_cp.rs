// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Intra-compartment Interprocedural Constant Propagation (IPA-CP) and
//! dead-argument elimination (`rules::IPA_CP`) for `cap-opt --lto`.
//! Strictly preserves exported, `--entry`, sealed, and cross-compartment ABIs.

use cap_common::facts::role::Role;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::hash_index::{HashIndex, hash_bytes};

use crate::barriers;
use crate::rules;
use crate::trace::Provenance;
use crate::tree::{self, Short};

use super::{ConstDef, FuncMeta, MAX_LTO_FUNCS, window};

pub(super) const MAX_IPA_PARAMS: usize = 8;

#[derive(Clone, Copy)]
pub(super) struct IpaFunc {
    pub(super) eligible: bool,
    pub(super) param_count: usize,
    pub(super) param_names: [Short; MAX_IPA_PARAMS],
    pub(super) param_mut: [bool; MAX_IPA_PARAMS],
    pub(super) lattice: [ParamConst; MAX_IPA_PARAMS],
    pub(super) call_sites: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ParamConst {
    Top,
    Int(i64),
    Bool(bool),
    Varying,
}

impl IpaFunc {
    pub(super) fn empty() -> IpaFunc {
        IpaFunc {
            eligible: false,
            param_count: 0,
            param_names: [Short::empty(); MAX_IPA_PARAMS],
            param_mut: [false; MAX_IPA_PARAMS],
            lattice: [ParamConst::Top; MAX_IPA_PARAMS],
            call_sites: 0,
        }
    }

    pub(super) fn has_const_param(&self) -> bool {
        if !self.eligible || self.call_sites == 0 {
            return false;
        }
        let mut p = 0;
        while p < self.param_count {
            if !self.param_mut[p]
                && (matches_const(self.lattice[p]))
            {
                return true;
            }
            p += 1;
        }
        false
    }

    pub(super) fn is_eliminated(&self, p: usize) -> bool {
        self.eligible
            && self.call_sites > 0
            && p < self.param_count
            && !self.param_mut[p]
            && matches_const(self.lattice[p])
    }
}

pub(super) fn analyze_defn_params(
    system: &mut System,
    nodes: &mut Nodes,
    func_meta: &FuncMeta,
    is_entry: bool,
    info: &mut IpaFunc,
) -> Result<(), Error> {
    if func_meta.exported || func_meta.sealed || is_entry {
        info.eligible = false;
        return Ok(());
    }
    let nnode = tree::child(system, nodes, 0, 1)?;
    let mut at = tree::next(system, nodes, nnode)?;
    if at != NO_NODE && nodes.get(system, at)?.bracket == Bracket::Curly {
        if barriers::is_constant_time_attr(system, nodes, at)? {
            info.eligible = false;
            return Ok(());
        }
        at = tree::next(system, nodes, at)?;
    }
    if at == NO_NODE || nodes.get(system, at)?.bracket != Bracket::Square {
        info.eligible = false;
        return Ok(());
    }
    let params_vec = at;
    let res = tree::next(system, nodes, params_vec)?;
    let body = if res != NO_NODE {
        tree::next(system, nodes, res)?
    } else {
        NO_NODE
    };
    let mut p = nodes.get(system, params_vec)?.first;
    let mut count = 0usize;
    while p != NO_NODE {
        let ty = tree::next(system, nodes, p)?;
        if ty == NO_NODE || count >= MAX_IPA_PARAMS {
            info.eligible = false;
            return Ok(());
        }
        let (name_node, is_mut) = cap_common::lisp::shape::binding_name(system, nodes, p)?;
        let nm = tree::text(system, nodes, name_node)?;
        if nm.length == 0 {
            info.eligible = false;
            return Ok(());
        }
        info.param_names[count] = nm;
        info.param_mut[count] = is_mut;
        count += 1;
        p = tree::next(system, nodes, ty)?;
    }
    if count == 0 {
        info.eligible = false;
        return Ok(());
    }
    info.param_count = count;
    info.eligible = true;
    // Mark any parameter mutated or address-taken in body as non-specializable.
    let mut stmt = body;
    while stmt != NO_NODE {
        mark_mutated_params(system, nodes, stmt, info, 0)?;
        stmt = tree::next(system, nodes, stmt)?;
    }
    Ok(())
}

fn eval_arg_const(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    caller_comp: Option<Short>,
    consts: &[ConstDef],
) -> Result<ParamConst, Error> {
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Integer && n.value <= i64::MAX as u128 {
        let v = n.value as i64;
        return Ok(ParamConst::Int(if n.negative { -v } else { v }));
    }
    if n.kind == Kind::Boolean {
        return Ok(ParamConst::Bool(n.value != 0));
    }
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        let mut i = 0;
        while i < consts.len() {
            if consts[i].name.get() == t.get()
                && barriers::same_compartment(caller_comp, consts[i].comp())
            {
                return Ok(if consts[i].is_bool {
                    ParamConst::Bool(consts[i].bool_val)
                } else {
                    ParamConst::Int(consts[i].value)
                });
            }
            i += 1;
        }
    }
    if n.kind == Kind::List && n.bracket == Bracket::Round {
        if tree::head(system, nodes, node)?.get() == b"the" {
            let inner = tree::child(system, nodes, node, 2)?;
            if inner != NO_NODE {
                return eval_arg_const(system, nodes, inner, caller_comp, consts);
            }
        }
    }
    Ok(ParamConst::Varying)
}

fn lookup_func(
    system: &mut System,
    fn_index: &mut HashIndex,
    funcs: &[FuncMeta],
    name: &[u8],
) -> Result<Option<usize>, Error> {
    let kh = hash_bytes(name);
    let mut probe = fn_index.probe(kh);
    while let Some((_, idx)) = fn_index.probe_next(system, kh, &mut probe).map_err(window)? {
        let target = idx as usize;
        if target < funcs.len() && funcs[target].name.get() == name {
            return Ok(Some(target));
        }
    }
    Ok(None)
}

fn mark_mutated_params(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    info: &mut IpaFunc,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        let hw = h.get();
        if hw == b"set!" || hw == b"addr-of" || hw == b"borrow" || hw == b"borrow-mut" {
            let tgt = tree::child(system, nodes, node, 1)?;
            if tgt != NO_NODE && nodes.get(system, tgt)?.kind == Kind::Symbol {
                let t = tree::text(system, nodes, tgt)?;
                let mut i = 0;
                while i < info.param_count {
                    if info.param_names[i].get() == t.get() {
                        info.param_mut[i] = true;
                    }
                    i += 1;
                }
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        mark_mutated_params(system, nodes, at, info, depth + 1)?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

fn matches_const(v: ParamConst) -> bool {
    match v {
        ParamConst::Int(_) | ParamConst::Bool(_) => true,
        ParamConst::Top | ParamConst::Varying => false,
    }
}

fn merge_lattice(cur: ParamConst, next: ParamConst) -> ParamConst {
    match (cur, next) {
        (ParamConst::Top, x) => x,
        (ParamConst::Int(a), ParamConst::Int(b)) if a == b => ParamConst::Int(a),
        (ParamConst::Bool(a), ParamConst::Bool(b)) if a == b => ParamConst::Bool(a),
        _ => ParamConst::Varying,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn observe_calls(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    caller_comp: Option<Short>,
    fn_index: &mut HashIndex,
    funcs: &[FuncMeta],
    consts: &[ConstDef],
    ipa: &mut [IpaFunc; MAX_LTO_FUNCS],
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Symbol {
        // Bare function symbol outside head position -> address taken!
        let parent = n.parent;
        if parent != NO_NODE {
            let pnode = nodes.get(system, parent)?;
            if pnode.first != node {
                let s = tree::text(system, nodes, node)?;
                if s.length > 0
                    && let Some(target) = lookup_func(system, fn_index, funcs, s.get())?
                {
                    ipa[target].eligible = false;
                }
            }
        }
        return Ok(());
    }
    if n.kind == Kind::List && n.bracket == Bracket::Round && n.first != NO_NODE {
        let h = tree::head(system, nodes, node)?;
        if h.length > 0
            && let Some(target) = lookup_func(system, fn_index, funcs, h.get())?
        {
            if !barriers::same_compartment(caller_comp, funcs[target].comp()) {
                ipa[target].eligible = false;
            } else if ipa[target].eligible {
                let expected = ipa[target].param_count;
                let mut arg = nodes.get(system, n.first)?.next;
                let mut idx = 0usize;
                while arg != NO_NODE && idx < expected {
                    let val = eval_arg_const(system, nodes, arg, caller_comp, consts)?;
                    ipa[target].lattice[idx] = merge_lattice(ipa[target].lattice[idx], val);
                    arg = nodes.get(system, arg)?.next;
                    idx += 1;
                }
                if idx != expected || arg != NO_NODE {
                    ipa[target].eligible = false;
                } else {
                    ipa[target].call_sites = ipa[target].call_sites.saturating_add(1);
                }
            }
        }
    }
    let mut at = n.first;
    while at != NO_NODE {
        observe_calls(
            system,
            nodes,
            at,
            caller_comp,
            fn_index,
            funcs,
            consts,
            ipa,
            depth + 1,
        )?;
        at = nodes.get(system, at)?.next;
    }
    Ok(())
}

pub(super) fn specialize_defn(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    info: &IpaFunc,
    fired: &mut u64,
    bisect_limit: Option<u64>,
) -> Result<(), Error> {
    if !info.has_const_param() {
        return Ok(());
    }
    if let Some(lim) = bisect_limit
        && *fired >= lim
    {
        return Ok(());
    }
    let nnode = tree::child(system, nodes, 0, 1)?;
    let mut at = tree::next(system, nodes, nnode)?;
    if at != NO_NODE && nodes.get(system, at)?.bracket == Bracket::Curly {
        at = tree::next(system, nodes, at)?;
    }
    if at == NO_NODE || nodes.get(system, at)?.bracket != Bracket::Square {
        return Ok(());
    }
    let params_vec = at;
    let res = tree::next(system, nodes, params_vec)?;
    let body_start = if res != NO_NODE {
        tree::next(system, nodes, res)?
    } else {
        NO_NODE
    };

    // 1. Substitute constant parameter uses throughout body.
    let mut stmt = body_start;
    while stmt != NO_NODE {
        let next = tree::next(system, nodes, stmt)?;
        substitute_params(system, nodes, provenance, stmt, info, fired, bisect_limit, 0)?;
        stmt = next;
    }

    // 2. Remove eliminated constant parameter (name + type pair) from parameter vector.
    let mut p = nodes.get(system, params_vec)?.first;
    let mut idx = 0usize;
    while p != NO_NODE && idx < info.param_count {
        let ty = tree::next(system, nodes, p)?;
        if ty == NO_NODE {
            break;
        }
        let next_p = tree::next(system, nodes, ty)?;
        if info.is_eliminated(idx) {
            let pid = nodes.get(system, p)?.id;
            tree::remove(system, nodes, p)?;
            tree::remove(system, nodes, ty)?;
            provenance.link(system, nodes, 0, rules::IPA_CP, pid, Role::Merged)?;
            provenance.fired(system, nodes, 0, rules::IPA_CP)?;
            *fired += 1;
        }
        p = next_p;
        idx += 1;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn strip_call_args(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    node: u32,
    fn_index: &mut HashIndex,
    funcs: &[FuncMeta],
    ipa: &[IpaFunc; MAX_LTO_FUNCS],
    fired: &mut u64,
    bisect_limit: Option<u64>,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(());
    }
    // Recurse into children first.
    let mut at = nodes.get(system, n.first)?.next;
    while at != NO_NODE {
        let next = nodes.get(system, at)?.next;
        strip_call_args(
            system,
            nodes,
            provenance,
            at,
            fn_index,
            funcs,
            ipa,
            fired,
            bisect_limit,
            depth + 1,
        )?;
        at = next;
    }
    let h = tree::head(system, nodes, node)?;
    if h.length > 0
        && let Some(target) = lookup_func(system, fn_index, funcs, h.get())?
        && ipa[target].has_const_param()
    {
        let first = nodes.get(system, node)?.first;
        let mut arg = nodes.get(system, first)?.next;
        let mut idx = 0usize;
        while arg != NO_NODE && idx < ipa[target].param_count {
            let next_a = nodes.get(system, arg)?.next;
            if ipa[target].is_eliminated(idx) {
                let aid = nodes.get(system, arg)?.id;
                tree::remove(system, nodes, arg)?;
                provenance.link(system, nodes, node, rules::IPA_CP, aid, Role::Contributing)?;
                provenance.fired(system, nodes, node, rules::IPA_CP)?;
                *fired += 1;
            }
            arg = next_a;
            idx += 1;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn substitute_params(
    system: &mut System,
    nodes: &mut Nodes,
    provenance: &mut Provenance,
    node: u32,
    info: &IpaFunc,
    fired: &mut u64,
    bisect_limit: Option<u64>,
    depth: u32,
) -> Result<(), Error> {
    if node == NO_NODE || depth > 128 {
        return Ok(());
    }
    let n = nodes.get(system, node)?;
    if n.kind == Kind::Symbol {
        let t = tree::text(system, nodes, node)?;
        let mut p = 0;
        while p < info.param_count {
            if info.is_eliminated(p) && info.param_names[p].get() == t.get() {
                let orig_id = n.id;
                let rep = match info.lattice[p] {
                    ParamConst::Int(v) => tree::integer(system, nodes, NO_NODE, v as i128)?,
                    ParamConst::Bool(b) => tree::boolean(system, nodes, NO_NODE, b)?,
                    _ => return Ok(()),
                };
                tree::replace(system, nodes, node, rep)?;
                provenance.made(system, nodes, rep, rules::IPA_CP, orig_id)?;
                provenance.link(system, nodes, rep, rules::IPA_CP, orig_id, Role::Merged)?;
                provenance.fired(system, nodes, rep, rules::IPA_CP)?;
                *fired += 1;
                return Ok(());
            }
            p += 1;
        }
        return Ok(());
    }
    if n.kind != Kind::List || n.bracket != Bracket::Round || n.first == NO_NODE {
        return Ok(());
    }
    let h = tree::head(system, nodes, node)?;
    let hw = h.get();
    if barriers::is_effect_barrier(hw) || hw == b"quote" || hw == b"loc" {
        return Ok(());
    }
    if hw == b"set!" {
        let rhs = tree::child(system, nodes, node, 2)?;
        return substitute_params(
            system,
            nodes,
            provenance,
            rhs,
            info,
            fired,
            bisect_limit,
            depth + 1,
        );
    }
    let mut at = nodes.get(system, n.first)?.next;
    while at != NO_NODE {
        let next = nodes.get(system, at)?.next;
        substitute_params(
            system,
            nodes,
            provenance,
            at,
            info,
            fired,
            bisect_limit,
            depth + 1,
        )?;
        at = next;
    }
    Ok(())
}
