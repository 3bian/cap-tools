// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::semantics::{MAX_ARGS, SemKeyword, SemNode, SemOp};

use crate::check::Reject;
use crate::expr::{CmpOp, ConstVal, Expr, Exprs};

use super::MAX_PATHS;
use super::abi::{
    check_return_abi_and_spec, emit_cap_mem_obligations, emit_unsigned_non_neg_obligations,
};
use super::exec::{
    add_expr_opt, add_pc, eval_const_i64, eval_reg_idx,
    sym_add64, sym_exec_node,
};
use super::exploration::Exploration;
use super::obligation_kind::ObligationKind;
use super::state::{CapAccess, PathState, StepFlow, SymStep, sym_to_expr, sym_val_expr};
use super::sym_cap::SymCap;
use super::sym_val::SymVal;

#[allow(clippy::too_many_arguments)]
pub(super) fn sym_exec_call(
    step: &mut SymStep,
    op: SemOp,
    args: &[u16; MAX_ARGS],
    count: usize,
    st: &mut PathState,
    exprs: &mut Exprs,
    worklist: &mut [PathState; MAX_PATHS],
    wl_len: &mut usize,
    out: &mut Exploration,
    depth: usize,
) -> Result<SymVal, Reject> {
    match op {
        SemOp::Nop | SemOp::Fence => Ok(SymVal::Unknown),
        SemOp::Trap => {
            if count == 1 && *step.sem.node(args[0]) == SemNode::Keyword(SemKeyword::Ebreak) {
                let fals = exprs.bool_lit(false).ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::TrapUnreachable, st, fals)?;
                step.flow = StepFlow::Trapped;
                return Ok(SymVal::Unknown);
            }
            Err(Reject::Rv64Failed)
        }
        SemOp::Reg | SemOp::Creg => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let r = eval_reg_idx(step, args[0])?;
            Ok(st.regs[r])
        }
        SemOp::Set | SemOp::Cset => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let rd = eval_reg_idx(step, args[0])?;
            if rd == 0 {
                return Ok(SymVal::Unknown);
            }
            if let SemNode::Call {
                op: SemOp::Add64,
                args: a,
                count: 2,
            } = *step.sem.node(args[1])
                && *step.sem.node(a[0]) == SemNode::Pc
            {
                return Err(Reject::Rv64Failed);
            }
            if let SemNode::Call {
                op: SemOp::CheriotLink,
                ..
            } = *step.sem.node(args[1])
            {
                return Err(Reject::Rv64Failed);
            }
            let val = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            st.set_reg(rd, val);
            Ok(SymVal::Unknown)
        }
        SemOp::SetPc | SemOp::SetPcc => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let target = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match target {
                SymVal::PcVal(next_pc) => {
                    step.flow = StepFlow::Jumped(next_pc);
                    Ok(SymVal::Unknown)
                }
                SymVal::CalleeSaved(1) => {
                    check_return_abi_and_spec(step.isa, st, exprs, step.spec_expr, out)?;
                    step.flow = StepFlow::Returned;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        SemOp::CapJumpRel | SemOp::CheriotJumpRel => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let off_v = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let off = match eval_const_i64(step, exprs, off_v) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            let next_pc = add_pc(st.pc, off, step.code_len)?;
            Ok(SymVal::PcVal(next_pc))
        }
        SemOp::CapJumpInd => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let target = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm_v = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = eval_const_i64(step, exprs, imm_v).unwrap_or(-1);
            if imm == 0 && target == SymVal::CalleeSaved(1) {
                Ok(SymVal::CalleeSaved(1))
            } else {
                Err(Reject::Rv64Failed)
            }
        }
        SemOp::CheriotJumpInd => {
            if count != 4 {
                return Err(Reject::Rv64Failed);
            }
            let target = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm_v = sym_exec_node(step, args[3], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = eval_const_i64(step, exprs, imm_v).unwrap_or(-1);
            if imm == 0 && target == SymVal::CalleeSaved(1) {
                Ok(SymVal::CalleeSaved(1))
            } else {
                Err(Reject::Rv64Failed)
            }
        }
        SemOp::CheriotLink => Ok(SymVal::Unknown),
        SemOp::Add64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            sym_add64(step, exprs, a, b)
        }
        SemOp::Add32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => {
                    if let Some(ConstVal::Int(0)) = exprs.eval_const(be) {
                        Ok(SymVal::Expr(ae))
                    } else if let Some(ConstVal::Int(0)) = exprs.eval_const(ae) {
                        Ok(SymVal::Expr(be))
                    } else {
                        Ok(SymVal::Expr(
                            exprs
                                .add(Expr::Add(ae, be))
                                .ok_or(Reject::CapacityExceeded)?,
                        ))
                    }
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Sub64 | SemOp::Sub32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Sub(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Mul64 | SemOp::Mul32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Mul(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Sext32 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let v = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let SemNode::Call {
                op: SemOp::Load32, ..
            } = *step.sem.node(args[0])
            {
                return Ok(v);
            }
            match v {
                SymVal::Expr(e) | SymVal::Sext32(e) => {
                    if let Some(ConstVal::Int(k)) = exprs.eval_const(e) {
                        let s = (k as i32) as i128;
                        return Ok(SymVal::Expr(exprs.int(s).ok_or(Reject::CapacityExceeded)?));
                    }
                    Ok(SymVal::Sext32(e))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::Sext8 | SemOp::Sext16 | SemOp::Zext8 | SemOp::Zext16 | SemOp::Zext32 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let v = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let Some(e) = sym_val_expr(v) {
                let (lo, hi): (i128, i128) = match op {
                    SemOp::Sext8 => (-128, 127),
                    SemOp::Sext16 => (-32_768, 32_767),
                    SemOp::Zext8 => (0, 255),
                    SemOp::Zext16 => (0, 65_535),
                    _ => (0, 4_294_967_295),
                };
                let lo_c = exprs.int(lo).ok_or(Reject::CapacityExceeded)?;
                let hi_c = exprs.int(hi).ok_or(Reject::CapacityExceeded)?;
                let ge_lo = exprs
                    .add(Expr::Cmp(CmpOp::Ge, e, lo_c))
                    .ok_or(Reject::CapacityExceeded)?;
                let le_hi = exprs
                    .add(Expr::Cmp(CmpOp::Le, e, hi_c))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::NarrowRange, st, ge_lo)?;
                out.push(ObligationKind::NarrowRange, st, le_hi)?;
                Ok(SymVal::Expr(e))
            } else {
                Ok(v)
            }
        }
        SemOp::Sll64 | SemOp::Sll32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let (Some(ae), Some(sh)) = (sym_to_expr(a), eval_const_i64(step, exprs, b))
                && (0..63).contains(&sh)
            {
                let mc = exprs
                    .int(1i128 << (sh as u32))
                    .ok_or(Reject::CapacityExceeded)?;
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Mul(ae, mc))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Shl(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Srl64 | SemOp::Srl32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Shr(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Or64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::BitOr(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Slt | SemOp::Sltu => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (sym_to_expr(a), sym_to_expr(b)) {
                (Some(ae), Some(be)) => {
                    if op == SemOp::Sltu {
                        emit_unsigned_non_neg_obligations(st, exprs, ae, be, out)?;
                    }
                    Ok(SymVal::BoolCmp(CmpOp::Lt, ae, be))
                }
                _ => {
                    if op == SemOp::Sltu {
                        Err(Reject::Rv64Failed)
                    } else {
                        Ok(SymVal::Unknown)
                    }
                }
            }
        }
        SemOp::Xor64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let SymVal::BoolCmp(bop, ba, bb) = a
                && eval_const_i64(step, exprs, b) == Some(1)
            {
                return Ok(SymVal::BoolCmp(bop.negate(), ba, bb));
            }
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::BitXor(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::And64 | SemOp::And32 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let a = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let b = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            if a == SymVal::CalleeSaved(1) && eval_const_i64(step, exprs, b) == Some(-2) {
                return Ok(SymVal::CalleeSaved(1));
            }
            if let (Some(ae), Some(mask)) = (sym_to_expr(a), eval_const_i64(step, exprs, b))
                && let Some(ConstVal::Int(av)) = exprs.eval_const(ae)
            {
                let res = (av as i64) & mask;
                return Ok(SymVal::Expr(
                    exprs.int(res as i128).ok_or(Reject::CapacityExceeded)?,
                ));
            }
            if let (Some(ae), Some(be)) = (sym_to_expr(a), sym_to_expr(b)) {
                return Ok(SymVal::Expr(
                    exprs
                        .add(Expr::BitAnd(ae, be))
                        .ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::Load8 | SemOp::Load16 | SemOp::Load32 | SemOp::Load64 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = match op {
                SemOp::Load8 => 1,
                SemOp::Load16 => 2,
                SemOp::Load32 => 4,
                _ => 8,
            };
            let addr = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match addr {
                SymVal::StackPtr(sp_off) => Ok(st.load_stack(sp_off)),
                SymVal::Cap(cap) => {
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::Load,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        SemOp::Store8 | SemOp::Store16 | SemOp::Store32 | SemOp::Store64 => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = match op {
                SemOp::Store8 => 1,
                SemOp::Store16 => 2,
                SemOp::Store32 => 4,
                _ => 8,
            };
            let addr = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let data = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match addr {
                SymVal::StackPtr(sp_off) => {
                    st.store_stack(sp_off, data)?;
                    Ok(SymVal::Unknown)
                }
                SymVal::Cap(cap) => {
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::Store,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }

        SemOp::CapIncAddr | SemOp::CheriotIncAddr => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let delta = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::StackPtr(sp_off) => {
                    if let Some(d) = eval_const_i64(step, exprs, delta) {
                        Ok(SymVal::StackPtr(sp_off + d))
                    } else {
                        Ok(SymVal::Unknown)
                    }
                }
                SymVal::Cap(mut cap) => {
                    if cap.sealed {
                        cap.tag = false;
                    }
                    if let Some(de) = sym_to_expr(delta) {
                        cap.addr = add_expr_opt(exprs, cap.addr, de)?;
                        Ok(SymVal::Cap(cap))
                    } else {
                        Ok(SymVal::Unknown)
                    }
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapSetAddr | SemOp::CheriotSetAddr => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let new_a = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (cval, sym_to_expr(new_a)) {
                (SymVal::Cap(mut cap), Some(ae)) => {
                    if cap.sealed {
                        cap.tag = false;
                    }
                    cap.addr = ae;
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapDecodeBndsUimm9 => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let uval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            if let Some(u) = eval_const_i64(step, exprs, uval) {
                let raw = (u as u64) & 0x1ff;
                let mant = raw & 0x3f;
                let shift = (raw >> 6) & 0x7;
                let len = (mant << (shift * 3)) as i128;
                return Ok(SymVal::Expr(
                    exprs.int(len).ok_or(Reject::CapacityExceeded)?,
                ));
            }
            Ok(SymVal::Unknown)
        }
        SemOp::CapSetBoundsExact
        | SemOp::CapSetBoundsRound
        | SemOp::CapSetBoundsRoundDown
        | SemOp::CheriotSetBounds
        | SemOp::CheriotSetBoundsExact
        | SemOp::CheriotSetBoundsRoundDown => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let lval = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let cap = match cval {
                SymVal::Cap(c) => c,
                _ => return Err(Reject::Rv64Failed),
            };
            let len_e = match sym_to_expr(lval) {
                Some(e) => e,
                None => return Err(Reject::Rv64Failed),
            };
            if !cap.tag || cap.sealed {
                return Err(Reject::Rv64Failed);
            }
            let zero = exprs.int(0).ok_or(Reject::CapacityExceeded)?;
            let new_base = cap.addr;
            let new_top = add_expr_opt(exprs, cap.addr, len_e)?;
            let ge_zero = exprs
                .add(Expr::Cmp(CmpOp::Ge, len_e, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let ge_base = exprs
                .add(Expr::Cmp(CmpOp::Ge, new_base, cap.base))
                .ok_or(Reject::CapacityExceeded)?;
            let le_top = exprs
                .add(Expr::Cmp(CmpOp::Le, new_top, cap.top))
                .ok_or(Reject::CapacityExceeded)?;
            out.push(ObligationKind::CapBounds, st, ge_zero)?;
            out.push(ObligationKind::CapBounds, st, ge_base)?;
            out.push(ObligationKind::CapBounds, st, le_top)?;
            Ok(SymVal::Cap(SymCap {
                addr: new_base,
                base: new_base,
                top: new_top,
                perms: cap.perms,
                tag: true,
                sealed: false,
            }))
        }
        SemOp::CapClearPerms | SemOp::CheriotAndPerms => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let mask_v = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::Cap(mut cap) => {
                    if cap.sealed {
                        cap.tag = false;
                    }
                    if cap.perms != crate::expr::NO_EXPR
                        && let (Some(ConstVal::Int(p)), Some(m)) = (
                            exprs.eval_const(cap.perms),
                            eval_const_i64(step, exprs, mask_v),
                        )
                    {
                        let next_p = if op == SemOp::CapClearPerms {
                            (p as u64) & !(m as u64)
                        } else {
                            (p as u64) & (m as u64)
                        };
                        cap.perms = exprs.int(next_p as i128).ok_or(Reject::CapacityExceeded)?;
                    } else if cap.perms != crate::expr::NO_EXPR
                        && op == SemOp::CheriotAndPerms
                        && let Some(me) = sym_to_expr(mask_v)
                    {
                        cap.perms = exprs
                            .add(Expr::BitAnd(cap.perms, me))
                            .ok_or(Reject::CapacityExceeded)?;
                    } else if cap.perms != crate::expr::NO_EXPR
                        && op == SemOp::CapClearPerms
                        && let Some(m) = eval_const_i64(step, exprs, mask_v)
                    {
                        let keep = exprs
                            .int((!(m as u64)) as i128)
                            .ok_or(Reject::CapacityExceeded)?;
                        cap.perms = exprs
                            .add(Expr::BitAnd(cap.perms, keep))
                            .ok_or(Reject::CapacityExceeded)?;
                    } else {
                        cap.perms = crate::expr::NO_EXPR;
                    }
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapSealEntry => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::Cap(mut cap) => {
                    if cap.tag && !cap.sealed {
                        cap.sealed = true;
                    } else {
                        cap.tag = false;
                    }
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CheriotSeal => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let auth = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            match (cval, auth) {
                (SymVal::Cap(mut cap), SymVal::Cap(a)) => {
                    if cap.tag && !cap.sealed && a.tag && !a.sealed {
                        cap.sealed = true;
                    } else {
                        cap.tag = false;
                    }
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CheriotClearTag => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            let cval = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            match cval {
                SymVal::Cap(mut cap) => {
                    cap.tag = false;
                    Ok(SymVal::Cap(cap))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapBase | SemOp::CheriotBase => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(cap.base)),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapTop | SemOp::CheriotTop => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(cap.top)),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapLen | SemOp::CheriotLen => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(
                    exprs
                        .add(Expr::Sub(cap.top, cap.base))
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapAddr | SemOp::CheriotAddr => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(cap.addr)),
                SymVal::PcVal(pc) => Ok(SymVal::Expr(
                    exprs.int(pc as i128).ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapPerms | SemOp::CheriotPerms => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) if cap.perms != crate::expr::NO_EXPR => {
                    Ok(SymVal::Expr(cap.perms))
                }
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::CapTag | SemOp::CheriotTag => {
            if count != 1 {
                return Err(Reject::Rv64Failed);
            }
            match sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)? {
                SymVal::Cap(cap) => Ok(SymVal::Expr(
                    exprs
                        .int(if cap.tag { 1 } else { 0 })
                        .ok_or(Reject::CapacityExceeded)?,
                )),
                _ => Ok(SymVal::Unknown),
            }
        }
        SemOp::LoadCapY | SemOp::LoadCapCheriot => {
            if count != 2 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = if op == SemOp::LoadCapY { 16 } else { 8 };
            let base = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let off = match eval_const_i64(step, exprs, imm) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            match base {
                SymVal::StackPtr(sp_off) => Ok(st.load_stack(sp_off + off)),
                SymVal::Cap(mut cap) => {
                    let off_e = exprs.int(off as i128).ok_or(Reject::CapacityExceeded)?;
                    cap.addr = add_expr_opt(exprs, cap.addr, off_e)?;
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::LoadCap,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        SemOp::StoreCapY | SemOp::StoreCapCheriot => {
            if count != 3 {
                return Err(Reject::Rv64Failed);
            }
            let width: i128 = if op == SemOp::StoreCapY { 16 } else { 8 };
            let base = sym_exec_node(step, args[0], st, exprs, worklist, wl_len, out, depth + 1)?;
            let imm = sym_exec_node(step, args[1], st, exprs, worklist, wl_len, out, depth + 1)?;
            let data = sym_exec_node(step, args[2], st, exprs, worklist, wl_len, out, depth + 1)?;
            let off = match eval_const_i64(step, exprs, imm) {
                Some(k) => k,
                None => return Err(Reject::Rv64Failed),
            };
            match base {
                SymVal::StackPtr(sp_off) => {
                    st.store_stack(sp_off + off, data)?;
                    Ok(SymVal::Unknown)
                }
                SymVal::Cap(mut cap) => {
                    let off_e = exprs.int(off as i128).ok_or(Reject::CapacityExceeded)?;
                    cap.addr = add_expr_opt(exprs, cap.addr, off_e)?;
                    emit_cap_mem_obligations(
                        step.isa,
                        st,
                        exprs,
                        &cap,
                        width,
                        CapAccess::StoreCap,
                        out,
                    )?;
                    Ok(SymVal::Unknown)
                }
                _ => Err(Reject::Rv64Failed),
            }
        }
        _ => Err(Reject::Rv64Failed),
    }
}
