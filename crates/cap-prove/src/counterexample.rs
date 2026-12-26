// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Concrete counterexample extraction for failed VCs (`V001`, `PRV-009`, `PRV-TST-003`)
//! and concrete `:pre` satisfiability witness synthesis (`VAC-002`, `ASM-012`).

use cap_kernel::expr::{CmpOp, ConstVal, Expr, Exprs, MAX_VARS, write_bytes, write_i128};

const MAX_CANDS: usize = 24;
const MAX_EVAL_BUDGET: usize = 4096;

#[derive(Clone, Copy)]
pub struct Model {
    pub vals: [i128; MAX_VARS],
    pub count: usize,
}

impl Model {
    pub fn empty(count: usize) -> Model {
        Model {
            vals: [0i128; MAX_VARS],
            count,
        }
    }
}

/// Evaluate an `Expr` under a concrete integer variable assignment.
pub fn eval_expr(exprs: &Exprs, id: u16, vals: &[i128]) -> Option<ConstVal> {
    eval_expr_depth(exprs, id, vals, 0)
}

fn eval_expr_depth(exprs: &Exprs, id: u16, vals: &[i128], depth: usize) -> Option<ConstVal> {
    if depth >= 64 {
        return None;
    }
    let node = exprs.get(id)?;
    match node {
        Expr::Int(n) => Some(ConstVal::Int(n)),
        Expr::Bool(b) => Some(ConstVal::Bool(b)),
        Expr::Var(v) => {
            let idx = v as usize;
            if idx < vals.len() {
                Some(ConstVal::Int(vals[idx]))
            } else {
                None
            }
        }
        Expr::Neg(a) => match eval_expr_depth(exprs, a, vals, depth + 1)? {
            ConstVal::Int(n) => Some(ConstVal::Int(n.checked_neg()?)),
            _ => None,
        },
        Expr::Not(a) => match eval_expr_depth(exprs, a, vals, depth + 1)? {
            ConstVal::Bool(b) => Some(ConstVal::Bool(!b)),
            _ => None,
        },
        Expr::Add(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x.checked_add(y)?)),
            _ => None,
        },
        Expr::Sub(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x.checked_sub(y)?)),
            _ => None,
        },
        Expr::Mul(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x.checked_mul(y)?)),
            _ => None,
        },
        Expr::BitAnd(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x & y)),
            _ => None,
        },
        Expr::BitOr(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x | y)),
            _ => None,
        },
        Expr::BitXor(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x ^ y)),
            _ => None,
        },
        Expr::Shl(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) if (0..64).contains(&y) => {
                Some(ConstVal::Int(((x as u64).wrapping_shl(y as u32)) as i128))
            }
            _ => None,
        },
        Expr::Shr(a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) if (0..64).contains(&y) => {
                Some(ConstVal::Int(((x as u64).wrapping_shr(y as u32)) as i128))
            }
            _ => None,
        },
        Expr::Cmp(op, a, b) => match (
            eval_expr_depth(exprs, a, vals, depth + 1)?,
            eval_expr_depth(exprs, b, vals, depth + 1)?,
        ) {
            (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Bool(match op {
                CmpOp::Eq => x == y,
                CmpOp::Ne => x != y,
                CmpOp::Lt => x < y,
                CmpOp::Le => x <= y,
                CmpOp::Gt => x > y,
                CmpOp::Ge => x >= y,
            })),
            (ConstVal::Bool(x), ConstVal::Bool(y)) => Some(ConstVal::Bool(match op {
                CmpOp::Eq => x == y,
                CmpOp::Ne => x != y,
                _ => return None,
            })),
            _ => None,
        },
        Expr::And(a, b) => match eval_expr_depth(exprs, a, vals, depth + 1)? {
            ConstVal::Bool(false) => Some(ConstVal::Bool(false)),
            ConstVal::Bool(true) => eval_expr_depth(exprs, b, vals, depth + 1),
            _ => None,
        },
        Expr::Or(a, b) => match eval_expr_depth(exprs, a, vals, depth + 1)? {
            ConstVal::Bool(true) => Some(ConstVal::Bool(true)),
            ConstVal::Bool(false) => eval_expr_depth(exprs, b, vals, depth + 1),
            _ => None,
        },
        Expr::Implies(a, b) => match eval_expr_depth(exprs, a, vals, depth + 1)? {
            ConstVal::Bool(false) => Some(ConstVal::Bool(true)),
            ConstVal::Bool(true) => eval_expr_depth(exprs, b, vals, depth + 1),
            _ => None,
        },
        Expr::Ite(c, t, e) => match eval_expr_depth(exprs, c, vals, depth + 1)? {
            ConstVal::Bool(true) => eval_expr_depth(exprs, t, vals, depth + 1),
            ConstVal::Bool(false) => eval_expr_depth(exprs, e, vals, depth + 1),
            _ => None,
        },
    }
}

fn push_cand(cands: &mut [i128; MAX_CANDS], count: &mut usize, val: i128) {
    let mut i = 0;
    while i < *count {
        if cands[i] == val {
            return;
        }
        i += 1;
    }
    if *count < MAX_CANDS {
        cands[*count] = val;
        *count += 1;
    }
}

fn collect_consts(
    exprs: &Exprs,
    id: u16,
    cands: &mut [i128; MAX_CANDS],
    count: &mut usize,
    depth: usize,
) {
    if depth >= 32 || *count >= MAX_CANDS {
        return;
    }
    let node = match exprs.get(id) {
        Some(n) => n,
        None => return,
    };
    match node {
        Expr::Int(n) => {
            push_cand(cands, count, n);
            if let Some(m) = n.checked_sub(1) {
                push_cand(cands, count, m);
            }
            if let Some(p) = n.checked_add(1) {
                push_cand(cands, count, p);
            }
        }
        Expr::Neg(a) | Expr::Not(a) => collect_consts(exprs, a, cands, count, depth + 1),
        Expr::Add(a, b)
        | Expr::Sub(a, b)
        | Expr::Mul(a, b)
        | Expr::BitAnd(a, b)
        | Expr::BitOr(a, b)
        | Expr::BitXor(a, b)
        | Expr::Shl(a, b)
        | Expr::Shr(a, b)
        | Expr::And(a, b)
        | Expr::Or(a, b)
        | Expr::Implies(a, b)
        | Expr::Cmp(_, a, b) => {
            collect_consts(exprs, a, cands, count, depth + 1);
            collect_consts(exprs, b, cands, count, depth + 1);
        }
        Expr::Ite(c, t, e) => {
            collect_consts(exprs, c, cands, count, depth + 1);
            collect_consts(exprs, t, cands, count, depth + 1);
            collect_consts(exprs, e, cands, count, depth + 1);
        }
        _ => {}
    }
}

/// Propagate equality definitions `(= var expr)` in hypotheses to compute derived variables
/// (such as `result = (+ x 1)`) before checking predicates.
fn propagate_equalities(exprs: &Exprs, hyps: &[u16], vals: &mut [i128]) {
    let mut pass = 0;
    while pass < 4 {
        let mut changed = false;
        let mut h = 0;
        while h < hyps.len() {
            if let Some(Expr::Cmp(CmpOp::Eq, a, b)) = exprs.get(hyps[h]) {
                if let Some(Expr::Var(v)) = exprs.get(a)
                    && let Some(ConstVal::Int(rv)) = eval_expr(exprs, b, vals)
                    && vals[v as usize] != rv
                {
                    vals[v as usize] = rv;
                    changed = true;
                } else if let Some(Expr::Var(v)) = exprs.get(b)
                    && let Some(ConstVal::Int(lv)) = eval_expr(exprs, a, vals)
                    && vals[v as usize] != lv
                {
                    vals[v as usize] = lv;
                    changed = true;
                }
            }
            h += 1;
        }
        if !changed {
            break;
        }
        pass += 1;
    }
}

fn check_sat(exprs: &Exprs, hyps: &[u16], goal_opt: Option<u16>, vals: &[i128]) -> bool {
    let mut i = 0;
    while i < hyps.len() {
        match eval_expr(exprs, hyps[i], vals) {
            Some(ConstVal::Bool(true)) => {}
            _ => return false,
        }
        i += 1;
    }
    if let Some(g) = goal_opt {
        match eval_expr(exprs, g, vals) {
            Some(ConstVal::Bool(false)) => true,
            _ => false,
        }
    } else {
        true
    }
}

fn search_model(exprs: &Exprs, hyps: &[u16], goal_opt: Option<u16>) -> Option<Model> {
    let vc = exprs.var_count;
    let mut cands = [0i128; MAX_CANDS];
    let mut cand_count = 0usize;
    push_cand(&mut cands, &mut cand_count, 0);
    push_cand(&mut cands, &mut cand_count, 1);
    push_cand(&mut cands, &mut cand_count, -1);
    push_cand(&mut cands, &mut cand_count, 2);
    push_cand(&mut cands, &mut cand_count, 10);
    let mut h = 0;
    while h < hyps.len() {
        collect_consts(exprs, hyps[h], &mut cands, &mut cand_count, 0);
        h += 1;
    }
    if let Some(g) = goal_opt {
        collect_consts(exprs, g, &mut cands, &mut cand_count, 0);
    }

    // Identify independent variables (those not defined by `(= v expr)`).
    let mut defined = [false; MAX_VARS];
    let mut h2 = 0;
    while h2 < hyps.len() {
        if let Some(Expr::Cmp(CmpOp::Eq, a, b)) = exprs.get(hyps[h2])
            && let Some(Expr::Var(v)) = exprs.get(a)
            && !exprs.mentions_var(b, v)
        {
            defined[v as usize] = true;
        }
        h2 += 1;
    }
    let mut free_vars = [0usize; MAX_VARS];
    let mut free_count = 0usize;
    let mut v = 0;
    while v < vc {
        if !defined[v] {
            free_vars[free_count] = v;
            free_count += 1;
        }
        v += 1;
    }

    let mut model = Model::empty(vc);
    // 1. All-zero probe first (most common edge case: i = 0, len = 0).
    propagate_equalities(exprs, hyps, &mut model.vals);
    if check_sat(exprs, hyps, goal_opt, &model.vals) {
        return Some(model);
    }

    // 2. Bounded grid search over up to 3 free variables.
    let mut budget = 0usize;
    if free_count == 1 {
        let f0 = free_vars[0];
        let mut i0 = 0;
        while i0 < cand_count && budget < MAX_EVAL_BUDGET {
            model.vals[f0] = cands[i0];
            propagate_equalities(exprs, hyps, &mut model.vals);
            budget += 1;
            if check_sat(exprs, hyps, goal_opt, &model.vals) {
                return Some(model);
            }
            i0 += 1;
        }
    } else if free_count == 2 {
        let f0 = free_vars[0];
        let f1 = free_vars[1];
        let mut i0 = 0;
        while i0 < cand_count && budget < MAX_EVAL_BUDGET {
            let mut i1 = 0;
            while i1 < cand_count && budget < MAX_EVAL_BUDGET {
                model.vals[f0] = cands[i0];
                model.vals[f1] = cands[i1];
                propagate_equalities(exprs, hyps, &mut model.vals);
                budget += 1;
                if check_sat(exprs, hyps, goal_opt, &model.vals) {
                    return Some(model);
                }
                i1 += 1;
            }
            i0 += 1;
        }
    } else if free_count >= 3 {
        let cap_c = if cand_count > 12 { 12 } else { cand_count };
        let f0 = free_vars[0];
        let f1 = free_vars[1];
        let f2 = free_vars[2];
        let mut i0 = 0;
        while i0 < cap_c && budget < MAX_EVAL_BUDGET {
            let mut i1 = 0;
            while i1 < cap_c && budget < MAX_EVAL_BUDGET {
                let mut i2 = 0;
                while i2 < cap_c && budget < MAX_EVAL_BUDGET {
                    model.vals[f0] = cands[i0];
                    model.vals[f1] = cands[i1];
                    model.vals[f2] = cands[i2];
                    propagate_equalities(exprs, hyps, &mut model.vals);
                    budget += 1;
                    if check_sat(exprs, hyps, goal_opt, &model.vals) {
                        return Some(model);
                    }
                    i2 += 1;
                }
                i1 += 1;
            }
            i0 += 1;
        }
    }

    // 3. Deterministic coordinate sweeps for >= 3 variables.
    let mut base = 0;
    while base < cand_count && budget < MAX_EVAL_BUDGET {
        let mut k = 0;
        while k < free_count {
            model.vals[free_vars[k]] = cands[base];
            k += 1;
        }
        propagate_equalities(exprs, hyps, &mut model.vals);
        budget += 1;
        if check_sat(exprs, hyps, goal_opt, &model.vals) {
            return Some(model);
        }
        let mut k2 = 0;
        while k2 < free_count && budget < MAX_EVAL_BUDGET {
            let mut ci = 0;
            while ci < cand_count && budget < MAX_EVAL_BUDGET {
                let prev = model.vals[free_vars[k2]];
                model.vals[free_vars[k2]] = cands[ci];
                propagate_equalities(exprs, hyps, &mut model.vals);
                budget += 1;
                if check_sat(exprs, hyps, goal_opt, &model.vals) {
                    return Some(model);
                }
                model.vals[free_vars[k2]] = prev;
                ci += 1;
            }
            k2 += 1;
        }
        base += 1;
    }
    None
}

/// Find a concrete falsifying assignment satisfying `hyps` and violating `goal` (`PRV-009`).
pub fn find_counterexample(exprs: &Exprs, hyps: &[u16], goal: u16) -> Option<Model> {
    search_model(exprs, hyps, Some(goal))
}

/// Find a concrete witness assignment satisfying all `:pre` hypotheses (`VAC-002`, `ASM-012`).
pub fn find_pre_witness(exprs: &Exprs, pre_hyps: &[u16]) -> Option<Model> {
    search_model(exprs, pre_hyps, None)
}

/// Format a concrete variable assignment as `x = 0, y = 1`.
pub fn format_model(exprs: &Exprs, model: &Model, out: &mut [u8], pos: &mut usize) -> bool {
    let mut i = 0usize;
    while i < model.count && i < exprs.var_count {
        if i > 0 && !write_bytes(b", ", out, pos) {
            return false;
        }
        if !write_bytes(exprs.vars[i].slice(), out, pos)
            || !write_bytes(b" = ", out, pos)
            || !write_i128(model.vals[i], out, pos)
        {
            return false;
        }
        i += 1;
    }
    true
}
