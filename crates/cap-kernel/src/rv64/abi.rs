// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::word::decode;
use cap_common_riscv::tables::set::Set;

use crate::check::Reject;
use crate::expr::{CmpOp, ConstVal, Expr, Exprs};

use super::callee_contract::CalleeContract;
use super::cap_param::CapParam;
use super::cut_point::CutPoint;
use super::exec::add_expr_opt;
use super::exploration::Exploration;
use super::obligation_kind::ObligationKind;
use super::state::{
    CapAccess, PathState, required_cap_perms, sym_val_expr, sym_val_mentions_var,
};
use super::sym_cap::SymCap;
use super::sym_val::SymVal;
use super::target_isa::TargetIsa;
use super::{CALLEE_SAVED_RV32E, CALLEE_SAVED_RV64, I32_MAX_VAL, I32_MIN_VAL, MAX_CUT_REGS, MAX_PARAMS};

pub(super) fn apply_callee_contract(
    callee: &CalleeContract,
    params: &[u16],
    cap_params: &[CapParam],
    st: &mut PathState,
    exprs: &mut Exprs,
    out: &mut Exploration,
) -> Result<(), Reject> {
    let ret_vid = match exprs.get(callee.ret_var) {
        Some(Expr::Var(id)) => id,
        _ => return Err(Reject::Rv64Failed),
    };
    let mut p = 0;
    while p < params.len() {
        if exprs.mentions_var(params[p], ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        p += 1;
    }
    let mut cp = 0;
    while cp < cap_params.len() {
        let c = cap_params[cp];
        if exprs.mentions_var(c.addr, ret_vid)
            || exprs.mentions_var(c.base, ret_vid)
            || exprs.mentions_var(c.top, ret_vid)
            || exprs.mentions_var(c.perms, ret_vid)
        {
            return Err(Reject::Rv64Failed);
        }
        cp += 1;
    }
    let mut hi = 0;
    while hi < st.hyp_count {
        if exprs.mentions_var(st.hyps[hi], ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        hi += 1;
    }
    let mut ri = 1;
    while ri < 32 {
        if sym_val_mentions_var(exprs, st.regs[ri], ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        ri += 1;
    }
    let mut si = 0;
    while si < st.stack_count {
        if sym_val_mentions_var(exprs, st.stack[si].val, ret_vid) {
            return Err(Reject::Rv64Failed);
        }
        si += 1;
    }

    let mut arg_vars = [0u16; MAX_PARAMS];
    let mut arg_reps = [0u16; MAX_PARAMS];
    let mut argc = 0usize;
    let arg_names: [&[u8]; 8] = [
        b"arg0", b"arg1", b"arg2", b"arg3", b"arg4", b"arg5", b"arg6", b"arg7",
    ];
    let mut a = 0usize;
    while a < 8 {
        if let Some(vid) = exprs.find_var(arg_names[a]) {
            if vid == ret_vid {
                return Err(Reject::Rv64Failed);
            }
            let needed = callee_mentions_var(exprs, callee, vid);
            match sym_val_expr(st.regs[10 + a]) {
                Some(re) => {
                    arg_vars[argc] = vid;
                    arg_reps[argc] = re;
                    argc += 1;
                }
                None => {
                    if needed {
                        return Err(Reject::Rv64Failed);
                    }
                }
            }
        }
        a += 1;
    }
    let mut pi = 0;
    while pi < callee.pre_count {
        let pre_g = if argc > 0 {
            exprs
                .subst_vars(callee.pre[pi], &arg_vars[..argc], &arg_reps[..argc])
                .ok_or(Reject::CapacityExceeded)?
        } else {
            callee.pre[pi]
        };
        out.push(ObligationKind::CalleePre, st, pre_g)?;
        pi += 1;
    }
    st.regs[1] = SymVal::Unknown;
    let mut r = 5usize;
    while r <= 7 {
        st.regs[r] = SymVal::Unknown;
        r += 1;
    }
    let mut r2 = 10usize;
    while r2 <= 17 {
        st.regs[r2] = SymVal::Unknown;
        r2 += 1;
    }
    let mut r3 = 28usize;
    while r3 <= 31 {
        st.regs[r3] = SymVal::Unknown;
        r3 += 1;
    }
    st.regs[10] = SymVal::Expr(callee.ret_var);
    let mut qi = 0;
    while qi < callee.post_count {
        let post_h = if argc > 0 {
            exprs
                .subst_vars(callee.post[qi], &arg_vars[..argc], &arg_reps[..argc])
                .ok_or(Reject::CapacityExceeded)?
        } else {
            callee.post[qi]
        };
        st.push_hyp(post_h)?;
        qi += 1;
    }
    Ok(())
}

pub(super) fn call_instruction_len(
    set: &Set,
    code: &[u8],
    pc: usize,
    name: &[u8],
    step_bytes: usize,
) -> Result<usize, Reject> {
    if name == b"jal" || name == b"c.jal" || name == b"jalr" || name == b"c.jalr" {
        return Ok(step_bytes);
    }
    if name == b"auipc" && pc + 8 <= code.len() {
        let w2 = u32::from_le_bytes([code[pc + 4], code[pc + 5], code[pc + 6], code[pc + 7]]);
        if let Some(dec2) = decode(set, w2)
            && set.rows[dec2.row].name.get() == b"jalr"
        {
            return Ok(8);
        }
    }
    Err(Reject::Rv64Failed)
}

pub(super) fn callee_mentions_var(exprs: &Exprs, callee: &CalleeContract, vid: u16) -> bool {
    let mut i = 0;
    while i < callee.pre_count {
        if exprs.mentions_var(callee.pre[i], vid) {
            return true;
        }
        i += 1;
    }
    let mut j = 0;
    while j < callee.post_count {
        if exprs.mentions_var(callee.post[j], vid) {
            return true;
        }
        j += 1;
    }
    false
}

pub(super) fn check_return_abi_and_spec(
    isa: TargetIsa,
    st: &PathState,
    exprs: &mut Exprs,
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if st.regs[2] != SymVal::StackPtr(0) {
        return Err(Reject::Rv64Failed);
    }
    let saved: &[usize] = match isa {
        TargetIsa::Cheriot => &CALLEE_SAVED_RV32E,
        TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => &CALLEE_SAVED_RV64,
    };
    let mut c = 0;
    while c < saved.len() {
        let r = saved[c];
        if st.regs[r] != SymVal::CalleeSaved(r as u8) {
            return Err(Reject::Rv64Failed);
        }
        c += 1;
    }
    match st.regs[10] {
        SymVal::Expr(ret_e) => {
            if spec_expr == crate::expr::NO_EXPR {
                out.push(ObligationKind::ReturnValue, st, ret_e)?;
            } else {
                let eq = exprs
                    .add(Expr::Cmp(CmpOp::Eq, ret_e, spec_expr))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::ReturnMatches, st, eq)?;
            }
        }
        SymVal::Sext32(ret_e) => {
            if spec_expr == crate::expr::NO_EXPR {
                out.push(ObligationKind::ReturnValue, st, ret_e)?;
            } else {
                let lo_c = exprs.int(I32_MIN_VAL).ok_or(Reject::CapacityExceeded)?;
                let hi_c = exprs.int(I32_MAX_VAL).ok_or(Reject::CapacityExceeded)?;
                let ge_lo = exprs
                    .add(Expr::Cmp(CmpOp::Ge, ret_e, lo_c))
                    .ok_or(Reject::CapacityExceeded)?;
                let le_hi = exprs
                    .add(Expr::Cmp(CmpOp::Le, ret_e, hi_c))
                    .ok_or(Reject::CapacityExceeded)?;
                let eq = exprs
                    .add(Expr::Cmp(CmpOp::Eq, ret_e, spec_expr))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::ReturnNoWrap, st, ge_lo)?;
                out.push(ObligationKind::ReturnNoWrap, st, le_hi)?;
                out.push(ObligationKind::ReturnMatches, st, eq)?;
            }
        }
        SymVal::Cap(cap) => {
            if spec_expr == crate::expr::NO_EXPR {
                out.push(ObligationKind::ReturnValue, st, cap.addr)?;
            } else {
                let eq = exprs
                    .add(Expr::Cmp(CmpOp::Eq, cap.addr, spec_expr))
                    .ok_or(Reject::CapacityExceeded)?;
                out.push(ObligationKind::ReturnMatches, st, eq)?;
            }
        }
        _ => return Err(Reject::Rv64Failed),
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check_tail_callee_contract(
    isa: TargetIsa,
    callee: &CalleeContract,
    params: &[u16],
    cap_params: &[CapParam],
    st: &mut PathState,
    exprs: &mut Exprs,
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if st.regs[2] != SymVal::StackPtr(0) || st.regs[1] != SymVal::CalleeSaved(1) {
        return Err(Reject::Rv64Failed);
    }
    let saved: &[usize] = match isa {
        TargetIsa::Cheriot => &CALLEE_SAVED_RV32E,
        TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => &CALLEE_SAVED_RV64,
    };
    let mut c = 0;
    while c < saved.len() {
        let r = saved[c];
        if st.regs[r] != SymVal::CalleeSaved(r as u8) {
            return Err(Reject::Rv64Failed);
        }
        c += 1;
    }
    apply_callee_contract(callee, params, cap_params, st, exprs, out)?;
    st.regs[1] = SymVal::CalleeSaved(1);
    check_return_abi_and_spec(isa, st, exprs, spec_expr, out)
}

pub(super) fn emit_cap_mem_obligations(
    isa: TargetIsa,
    st: &PathState,
    exprs: &mut Exprs,
    cap: &SymCap,
    width: i128,
    access: CapAccess,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if !cap.tag || cap.sealed || cap.perms == crate::expr::NO_EXPR {
        return Err(Reject::Rv64Failed);
    }
    let req = required_cap_perms(isa, access).ok_or(Reject::Rv64Failed)?;
    match exprs.eval_const(cap.perms) {
        Some(ConstVal::Int(p)) if p >= 0 && ((p as u64) & req) == req => {}
        _ => return Err(Reject::Rv64Failed),
    }
    let w_e = exprs.int(width).ok_or(Reject::CapacityExceeded)?;
    let end_e = add_expr_opt(exprs, cap.addr, w_e)?;
    let ge_base = exprs
        .add(Expr::Cmp(CmpOp::Ge, cap.addr, cap.base))
        .ok_or(Reject::CapacityExceeded)?;
    let le_top = exprs
        .add(Expr::Cmp(CmpOp::Le, end_e, cap.top))
        .ok_or(Reject::CapacityExceeded)?;
    out.push(ObligationKind::CapBounds, st, ge_base)?;
    out.push(ObligationKind::CapBounds, st, le_top)?;
    Ok(())
}

pub(super) fn emit_cut_obligation(
    isa: TargetIsa,
    params: &[u16],
    cut: &CutPoint,
    st: &PathState,
    exprs: &mut Exprs,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if st.regs[2] != SymVal::StackPtr(0) {
        return Err(Reject::Rv64Failed);
    }
    let saved: &[usize] = match isa {
        TargetIsa::Cheriot => &CALLEE_SAVED_RV32E,
        TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => &CALLEE_SAVED_RV64,
    };
    let mut c = 0;
    while c < saved.len() {
        let r = saved[c];
        let mut listed = false;
        let mut rr = 0;
        while rr < cut.reg_count {
            if cut.regs[rr].0 as usize == r {
                listed = true;
                break;
            }
            rr += 1;
        }
        if !listed && st.regs[r] != SymVal::CalleeSaved(r as u8) {
            return Err(Reject::Rv64Failed);
        }
        c += 1;
    }
    let mut pp = 0;
    while pp < params.len() {
        let reg_idx = 10 + pp;
        let mut listed = false;
        let mut rr = 0;
        while rr < cut.reg_count {
            if cut.regs[rr].0 as usize == reg_idx {
                listed = true;
                break;
            }
            rr += 1;
        }
        if !listed {
            match sym_val_expr(st.regs[reg_idx]) {
                Some(cur_e) if exprs.same(cur_e, params[pp]) => {}
                _ => return Err(Reject::Rv64Failed),
            }
        }
        pp += 1;
    }

    let mut vars = [0u16; MAX_CUT_REGS];
    let mut reps = [0u16; MAX_CUT_REGS];
    let mut n = 0usize;
    let mut i = 0;
    while i < cut.reg_count {
        let (reg_num, v_expr) = cut.regs[i];
        let vid = match exprs.get(v_expr) {
            Some(Expr::Var(id)) => id,
            _ => return Err(Reject::Rv64Failed),
        };
        let cur_expr = match sym_val_expr(st.regs[reg_num as usize]) {
            Some(e) => e,
            None => return Err(Reject::Rv64Failed),
        };
        vars[n] = vid;
        reps[n] = cur_expr;
        n += 1;
        i += 1;
    }
    let goal = exprs
        .subst_vars(cut.inv, &vars[..n], &reps[..n])
        .ok_or(Reject::CapacityExceeded)?;
    out.push(ObligationKind::CutInvariant, st, goal)
}

pub(super) fn emit_unsigned_non_neg_obligations(
    st: &PathState,
    exprs: &mut Exprs,
    a: u16,
    b: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    let zero = exprs.int(0).ok_or(Reject::CapacityExceeded)?;
    let a_ge0 = exprs
        .add(Expr::Cmp(CmpOp::Ge, a, zero))
        .ok_or(Reject::CapacityExceeded)?;
    let b_ge0 = exprs
        .add(Expr::Cmp(CmpOp::Ge, b, zero))
        .ok_or(Reject::CapacityExceeded)?;
    out.push(ObligationKind::UnsignedNonNeg, st, a_ge0)?;
    out.push(ObligationKind::UnsignedNonNeg, st, b_ge0)?;
    Ok(())
}

pub(super) fn find_callee(callees: &[CalleeContract], pc: usize) -> Option<&CalleeContract> {
    let mut i = 0;
    while i < callees.len() {
        if callees[i].call_pc == pc {
            return Some(&callees[i]);
        }
        i += 1;
    }
    None
}

pub(super) fn tail_jump_instruction_ok(
    set: &Set,
    code: &[u8],
    pc: usize,
    name: &[u8],
    values: &[i64],
) -> Result<(), Reject> {
    if name == b"c.j" {
        return Ok(());
    }
    if (name == b"jal" || name == b"cjal") && !values.is_empty() && values[0] == 0 {
        return Ok(());
    }
    if name == b"c.jr" && !values.is_empty() && values[0] != 1 {
        return Ok(());
    }
    if (name == b"jalr" || name == b"cjalr")
        && values.len() >= 2
        && values[0] == 0
        && values[1] != 1
    {
        return Ok(());
    }
    if name == b"auipc" && pc + 8 <= code.len() {
        let w2 = u32::from_le_bytes([code[pc + 4], code[pc + 5], code[pc + 6], code[pc + 7]]);
        if let Some(dec2) = decode(set, w2) {
            let n2 = set.rows[dec2.row].name.get();
            if (n2 == b"jalr" || n2 == b"cjalr")
                && dec2.values[0] == 0
                && dec2.values[1] != 1
            {
                return Ok(());
            }
        }
    }
    Err(Reject::Rv64Failed)
}
