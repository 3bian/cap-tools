// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::semantics::{SemNode, SemOp};

use crate::check::Reject;
use crate::expr::{CmpOp, ConstVal, Expr, Exprs};

use super::abi::emit_unsigned_non_neg_obligations;
use super::call::sym_exec_call;
use super::exploration::Exploration;
use super::state::{PathState, StepFlow, SymStep, sym_to_expr};
use super::sym_val::SymVal;
use super::{I32_MAX_VAL, I32_MIN_VAL, MAX_EVAL_DEPTH, MAX_PATHS};

pub(super) fn add_expr_opt(exprs: &mut Exprs, a: u16, b: u16) -> Result<u16, Reject> {
    if let Some(ConstVal::Int(0)) = exprs.eval_const(b) {
        return Ok(a);
    }
    if let Some(ConstVal::Int(0)) = exprs.eval_const(a) {
        return Ok(b);
    }
    if let (Some(ConstVal::Int(av)), Some(ConstVal::Int(bv))) =
        (exprs.eval_const(a), exprs.eval_const(b))
    {
        let sum = av.checked_add(bv).ok_or(Reject::Overflow)?;
        return exprs.int(sum).ok_or(Reject::CapacityExceeded);
    }
    exprs.add(Expr::Add(a, b)).ok_or(Reject::CapacityExceeded)
}

pub(super) fn add_pc(pc: usize, off: i64, limit: usize) -> Result<usize, Reject> {
    let next = (pc as i64) + off;
    if next < 0 || (next as usize) >= limit || (next & 1) != 0 {
        return Err(Reject::Rv64Failed);
    }
    Ok(next as usize)
}

pub(super) fn eval_const_i64(step: &SymStep, exprs: &Exprs, v: SymVal) -> Option<i64> {
    let _ = step;
    match v {
        SymVal::Expr(e) => match exprs.eval_const(e) {
            Some(ConstVal::Int(k)) if k >= i64::MIN as i128 && k <= i64::MAX as i128 => {
                Some(k as i64)
            }
            _ => None,
        },
        _ => None,
    }
}

pub(super) fn eval_reg_idx(step: &SymStep, node_idx: u16) -> Result<usize, Reject> {
    match *step.sem.node(node_idx) {
        SemNode::FixedReg(r) if (r as usize) < 32 => Ok(r as usize),
        SemNode::Operand(i) => {
            let v = step.operands[i as usize];
            if (0..32).contains(&v) {
                Ok(v as usize)
            } else {
                Err(Reject::Rv64Failed)
            }
        }
        _ => Err(Reject::Rv64Failed),
    }
}

pub(super) fn match_bool_zero_val(exprs: &Exprs, a: SymVal, b: SymVal) -> Option<(CmpOp, u16, u16)> {
    if let SymVal::BoolCmp(op, x, y) = a
        && let SymVal::Expr(e) = b
        && exprs.eval_const(e) == Some(ConstVal::Int(0))
    {
        return Some((op, x, y));
    }
    if let SymVal::BoolCmp(op, x, y) = b
        && let SymVal::Expr(e) = a
        && exprs.eval_const(e) == Some(ConstVal::Int(0))
    {
        return Some((op, x, y));
    }
    None
}

pub(super) fn match_sext32_pair(exprs: &Exprs, a: SymVal, b: SymVal) -> Option<u16> {
    match (a, b) {
        (SymVal::Expr(e1), SymVal::Sext32(e2)) if exprs.same(e1, e2) => Some(e1),
        (SymVal::Sext32(e2), SymVal::Expr(e1)) if exprs.same(e1, e2) => Some(e1),
        _ => None,
    }
}

pub(super) fn negate_cmp(exprs: &mut Exprs, cond: u16) -> Result<u16, Reject> {
    match exprs.get(cond) {
        Some(Expr::Cmp(op, a, b)) => exprs
            .add(Expr::Cmp(op.negate(), a, b))
            .ok_or(Reject::CapacityExceeded),
        _ => exprs.add(Expr::Not(cond)).ok_or(Reject::CapacityExceeded),
    }
}

pub(super) fn sym_add64(step: &SymStep, exprs: &mut Exprs, a: SymVal, b: SymVal) -> Result<SymVal, Reject> {
    match (a, b) {
        (SymVal::PcVal(pc), other) | (other, SymVal::PcVal(pc)) => {
            let off = match eval_const_i64(step, exprs, other) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            Ok(SymVal::PcVal(add_pc(pc, off, step.code_len)?))
        }
        (SymVal::StackPtr(sp_off), other) | (other, SymVal::StackPtr(sp_off)) => {
            match eval_const_i64(step, exprs, other) {
                Some(imm) => Ok(SymVal::StackPtr(sp_off + imm)),
                None => Ok(SymVal::Unknown),
            }
        }
        (SymVal::Cap(mut cap), other) | (other, SymVal::Cap(mut cap)) => {
            if let Some(de) = sym_to_expr(other) {
                cap.addr = add_expr_opt(exprs, cap.addr, de)?;
                Ok(SymVal::Cap(cap))
            } else {
                Ok(SymVal::Unknown)
            }
        }
        (SymVal::Sext32(e), other) | (other, SymVal::Sext32(e))
            if eval_const_i64(step, exprs, other) == Some(0) =>
        {
            Ok(SymVal::Sext32(e))
        }
        (SymVal::CalleeSaved(r), other) | (other, SymVal::CalleeSaved(r))
            if eval_const_i64(step, exprs, other) == Some(0) =>
        {
            Ok(SymVal::CalleeSaved(r))
        }
        (SymVal::BoolCmp(op, x, y), other) | (other, SymVal::BoolCmp(op, x, y))
            if eval_const_i64(step, exprs, other) == Some(0) =>
        {
            Ok(SymVal::BoolCmp(op, x, y))
        }
        (SymVal::Expr(ae), SymVal::Expr(be)) => Ok(SymVal::Expr(add_expr_opt(exprs, ae, be)?)),
        _ => Ok(SymVal::Unknown),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sym_exec_node(
    step: &mut SymStep,
    node_idx: u16,
    st: &mut PathState,
    exprs: &mut Exprs,
    worklist: &mut [PathState; MAX_PATHS],
    wl_len: &mut usize,
    out: &mut Exploration,
    depth: usize,
) -> Result<SymVal, Reject> {
    if depth >= MAX_EVAL_DEPTH {
        return Err(Reject::DepthExceeded);
    }
    let node = *step.sem.node(node_idx);
    match node {
        SemNode::Int(v) => {
            let e = exprs
                .int(v as i64 as i128)
                .ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Bool(b) => {
            let e = exprs
                .int(if b { 1 } else { 0 })
                .ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Keyword(_) => Ok(SymVal::Unknown),
        SemNode::Pc => Ok(SymVal::PcVal(st.pc)),
        SemNode::Pcc => Ok(SymVal::PcVal(st.pc)),
        SemNode::FixedReg(r) => {
            let e = exprs.int(r as i128).ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Operand(i) => {
            let val = step.operands[i as usize];
            let e = exprs.int(val as i128).ok_or(Reject::CapacityExceeded)?;
            Ok(SymVal::Expr(e))
        }
        SemNode::Local(slot) => Ok(step.locals[slot as usize]),
        SemNode::Let { slot, value, body } => {
            let v = sym_exec_node(step, value, st, exprs, worklist, wl_len, out, depth + 1)?;
            let prev = step.locals[slot as usize];
            step.locals[slot as usize] = v;
            let res = sym_exec_node(step, body, st, exprs, worklist, wl_len, out, depth + 1);
            step.locals[slot as usize] = prev;
            res
        }
        SemNode::Seq { items, count } => {
            let mut last = SymVal::Unknown;
            let mut i = 0usize;
            while i < count as usize {
                last = sym_exec_node(step, items[i], st, exprs, worklist, wl_len, out, depth + 1)?;
                i += 1;
            }
            Ok(last)
        }
        SemNode::When { cond, body } => {
            sym_exec_when(
                step,
                cond,
                body,
                st,
                exprs,
                worklist,
                wl_len,
                out,
                depth + 1,
            )?;
            Ok(SymVal::Unknown)
        }
        SemNode::Call { op, args, count } => sym_exec_call(
            step,
            op,
            &args,
            count as usize,
            st,
            exprs,
            worklist,
            wl_len,
            out,
            depth + 1,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sym_exec_when(
    step: &mut SymStep,
    cond_idx: u16,
    body_idx: u16,
    st: &mut PathState,
    exprs: &mut Exprs,
    worklist: &mut [PathState; MAX_PATHS],
    wl_len: &mut usize,
    out: &mut Exploration,
    depth: usize,
) -> Result<(), Reject> {
    let (op, a_node, b_node) = match *step.sem.node(cond_idx) {
        SemNode::Call { op, args, count: 2 } => (op, args[0], args[1]),
        _ => return Err(Reject::Rv64Failed),
    };
    let lhs = sym_exec_node(step, a_node, st, exprs, worklist, wl_len, out, depth + 1)?;
    let rhs = sym_exec_node(step, b_node, st, exprs, worklist, wl_len, out, depth + 1)?;

    let taken_pc = match *step.sem.node(body_idx) {
        SemNode::Call {
            op: SemOp::SetPc,
            args,
            count: 1,
        } => {
            let tv = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match tv {
                SymVal::PcVal(pc) => pc,
                _ => return Err(Reject::Rv64Failed),
            }
        }
        _ => return Err(Reject::Rv64Failed),
    };
    let fall_pc = st.pc + step.step_bytes;

    let is_eq = op == SemOp::Eq64;
    let is_ne = op == SemOp::Ne64;

    if (is_eq || is_ne)
        && let Some(e) = match_sext32_pair(exprs, lhs, rhs)
    {
        let lo_c = exprs.int(I32_MIN_VAL).ok_or(Reject::CapacityExceeded)?;
        let hi_c = exprs.int(I32_MAX_VAL).ok_or(Reject::CapacityExceeded)?;
        let ge_lo = exprs
            .add(Expr::Cmp(CmpOp::Ge, e, lo_c))
            .ok_or(Reject::CapacityExceeded)?;
        let le_hi = exprs
            .add(Expr::Cmp(CmpOp::Le, e, hi_c))
            .ok_or(Reject::CapacityExceeded)?;
        let lt_lo = exprs
            .add(Expr::Cmp(CmpOp::Lt, e, lo_c))
            .ok_or(Reject::CapacityExceeded)?;
        let gt_hi = exprs
            .add(Expr::Cmp(CmpOp::Gt, e, hi_c))
            .ok_or(Reject::CapacityExceeded)?;

        let (in_range_pc, out_range_pc) = if is_ne {
            (fall_pc, taken_pc)
        } else {
            (taken_pc, fall_pc)
        };

        let mut st_lo = *st;
        st_lo.pc = out_range_pc;
        st_lo.push_hyp(lt_lo)?;
        if *wl_len >= MAX_PATHS {
            return Err(Reject::CapacityExceeded);
        }
        worklist[*wl_len] = st_lo;
        *wl_len += 1;

        let mut st_hi = *st;
        st_hi.pc = out_range_pc;
        st_hi.push_hyp(gt_hi)?;
        if *wl_len >= MAX_PATHS {
            return Err(Reject::CapacityExceeded);
        }
        worklist[*wl_len] = st_hi;
        *wl_len += 1;

        st.push_hyp(ge_lo)?;
        st.push_hyp(le_hi)?;
        st.promote_sext32(exprs, e);
        step.flow = StepFlow::Jumped(in_range_pc);
        return Ok(());
    }

    let branch_cond = if (is_eq || is_ne)
        && let Some((bop, ba, bb)) = match_bool_zero_val(exprs, lhs, rhs)
    {
        let eff = if is_eq { bop.negate() } else { bop };
        exprs
            .add(Expr::Cmp(eff, ba, bb))
            .ok_or(Reject::CapacityExceeded)?
    } else {
        let cmp_op = match op {
            SemOp::Eq64 => CmpOp::Eq,
            SemOp::Ne64 => CmpOp::Ne,
            SemOp::Lt64s | SemOp::Lt64u => CmpOp::Lt,
            SemOp::Ge64s | SemOp::Ge64u => CmpOp::Ge,
            _ => return Err(Reject::Rv64Failed),
        };
        let a = match sym_to_expr(lhs) {
            Some(x) => x,
            None => return Err(Reject::Rv64Failed),
        };
        let b = match sym_to_expr(rhs) {
            Some(x) => x,
            None => return Err(Reject::Rv64Failed),
        };
        if op == SemOp::Lt64u || op == SemOp::Ge64u {
            emit_unsigned_non_neg_obligations(st, exprs, a, b, out)?;
        }
        exprs
            .add(Expr::Cmp(cmp_op, a, b))
            .ok_or(Reject::CapacityExceeded)?
    };

    let not_cond = negate_cmp(exprs, branch_cond)?;
    let mut taken = *st;
    taken.pc = taken_pc;
    taken.push_hyp(branch_cond)?;
    if *wl_len >= MAX_PATHS {
        return Err(Reject::CapacityExceeded);
    }
    worklist[*wl_len] = taken;
    *wl_len += 1;

    st.push_hyp(not_cond)?;
    step.flow = StepFlow::Jumped(fall_pc);
    Ok(())
}
