// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::encoding::word::decode;
use cap_common_riscv::semantics::{MAX_LOCALS, SemanticsTable};
use cap_common_riscv::tables::set::Set;

use crate::check::{Context, MAX_HYPS, Reject, expect_close, read_token};
use crate::expr::{Expr, Exprs, MAX_NAME, skip_sexpr, skip_ws};

use super::abi::{
    apply_callee_contract, call_instruction_len, check_tail_callee_contract, emit_cut_obligation,
    find_callee, tail_jump_instruction_ok,
};
use super::callee_contract::CalleeContract;
use super::cap_param::CapParam;
use super::code_bytes::CodeBytes;
use super::cut_point::CutPoint;
use super::elf::{load_target_set, read_symbol_code_for_isa};
use super::exec::sym_exec_node;
use super::exploration::Exploration;
use super::obligation_kind::ObligationKind;
use super::state::{PathState, StepFlow, SymStep};
use super::sym_cap::SymCap;
use super::sym_val::SymVal;
use super::target_isa::TargetIsa;
use super::{
    MAX_CALLEES, MAX_CALLEE_CLAUSES, MAX_CODE, MAX_CUTS, MAX_CUT_REGS, MAX_PARAMS, MAX_PATHS,
    MAX_STEPS,
};

/// Verify an inline-assembly routine refinement certificate `(asm-refines ...)` directly
/// against `tables/semantics/riscv.lisp` (`PRV-008`, `:axioms 0`).
pub fn check_asm_refines_form(
    system: &mut System,
    set: &Set,
    ctx: &mut Context,
    src: &[u8],
    pos: &mut usize,
) -> Result<(), Reject> {
    ctx.clear();
    let mut isa = TargetIsa::Rv64Imc;
    let mut sym_len = 0usize;
    let mut code = CodeBytes::new();
    let mut params = [0u16; MAX_PARAMS];
    let mut param_count = 0usize;
    let mut init_hyps = [0u16; MAX_HYPS];
    let mut init_hyp_count = 0usize;
    let mut spec_expr: Option<u16> = None;
    let mut callees = [CalleeContract::empty(); MAX_CALLEES];
    let mut callee_count = 0usize;
    let mut proof_spans: [(usize, usize); MAX_PATHS * 2] = [(0, 0); MAX_PATHS * 2];
    let mut proof_count = 0usize;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":isa" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            isa = TargetIsa::parse(tok).ok_or(Reject::Syntax)?;
        } else if key == b":symbol" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            if tok.is_empty() || tok.len() > MAX_NAME {
                return Err(Reject::Syntax);
            }
            sym_len = tok.len();
        } else if key == b":code" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
                let val = crate::expr::parse_i128(tok).ok_or(Reject::Syntax)?;
                if val < 0 || val > u32::MAX as i128 {
                    return Err(Reject::Syntax);
                }
                let w = val as u32;
                let width = if (w & 0x3) != 0x3 && w <= u16::MAX as u32 {
                    2usize
                } else {
                    4usize
                };
                if code.len + width > MAX_CODE {
                    return Err(Reject::CapacityExceeded);
                }
                code.bytes[code.len] = (w & 0xff) as u8;
                code.bytes[code.len + 1] = ((w >> 8) & 0xff) as u8;
                if width == 4 {
                    code.bytes[code.len + 2] = ((w >> 16) & 0xff) as u8;
                    code.bytes[code.len + 3] = ((w >> 24) & 0xff) as u8;
                }
                code.len += width;
            }
        } else if key == b":params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if param_count >= MAX_PARAMS {
                    return Err(Reject::CapacityExceeded);
                }
                params[param_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                param_count += 1;
            }
        } else if key == b":pre" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if init_hyp_count >= MAX_HYPS {
                    return Err(Reject::CapacityExceeded);
                }
                init_hyps[init_hyp_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                init_hyp_count += 1;
            }
        } else if key == b":callees" {
            parse_callees(&mut ctx.exprs, src, pos, &mut callees, &mut callee_count)?;
        } else if key == b":spec" {
            spec_expr = Some(ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?);
        } else if key == b":deps" {
            skip_ws(src, pos);
            skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proofs" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if proof_count >= proof_spans.len() {
                    return Err(Reject::CapacityExceeded);
                }
                let pstart = *pos;
                skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
                let pend = *pos;
                proof_spans[proof_count] = (pstart, pend);
                proof_count += 1;
            }
        } else {
            return Err(Reject::Syntax);
        }
    }

    let spec = spec_expr.ok_or(Reject::Syntax)?;
    if sym_len == 0 || code.len == 0 {
        return Err(Reject::Syntax);
    }
    let mut exp = Exploration::new();
    if isa == TargetIsa::Rv64Imc {
        explore_function_ext(
            set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &[],
            &init_hyps[..init_hyp_count],
            &[],
            &callees[..callee_count],
            spec,
            &mut exp,
        )?;
    } else {
        let mut target_set = Set::new();
        load_target_set(system, isa, &mut target_set)?;
        explore_function_ext(
            &target_set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &[],
            &init_hyps[..init_hyp_count],
            &[],
            &callees[..callee_count],
            spec,
            &mut exp,
        )?;
    }
    if proof_count != exp.count {
        return Err(Reject::Rv64Failed);
    }
    let mut k = 0;
    while k < exp.count {
        let ob = exp.obligations[k];
        ctx.hyps = ob.hyps;
        ctx.hyp_count = ob.hyp_count;
        let (ps, pe) = proof_spans[k];
        ctx.verify(ob.goal, &src[ps..pe])?;
        k += 1;
    }
    Ok(())
}

pub fn check_rv64_equiv_form(
    system: &mut System,
    set: &Set,
    ctx: &mut Context,
    src: &[u8],
    pos: &mut usize,
) -> Result<(), Reject> {
    ctx.clear();
    let mut isa = TargetIsa::Rv64Imc;
    let mut before_path = [0u8; 512];
    let mut before_len = 0usize;
    let mut after_path = [0u8; 512];
    let mut after_len = 0usize;
    let mut sym_name = [0u8; MAX_NAME];
    let mut sym_len = 0usize;
    let mut params = [0u16; MAX_PARAMS];
    let mut param_count = 0usize;
    let mut init_hyps = [0u16; MAX_HYPS];
    let mut init_hyp_count = 0usize;
    let mut cuts = [CutPoint::empty(); MAX_CUTS];
    let mut cut_count = 0usize;
    let mut callees = [CalleeContract::empty(); MAX_CALLEES];
    let mut callee_count = 0usize;
    let mut proof_spans: [(usize, usize); MAX_PATHS * 2] = [(0, 0); MAX_PATHS * 2];
    let mut proof_count = 0usize;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":isa" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            isa = TargetIsa::parse(tok).ok_or(Reject::Syntax)?;
        } else if key == b":before" {
            before_len = read_string(src, pos, &mut before_path).ok_or(Reject::Syntax)?;
        } else if key == b":after" {
            after_len = read_string(src, pos, &mut after_path).ok_or(Reject::Syntax)?;
        } else if key == b":symbol" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            if tok.len() > MAX_NAME {
                return Err(Reject::Syntax);
            }
            let mut i = 0;
            while i < tok.len() {
                sym_name[i] = tok[i];
                i += 1;
            }
            sym_len = tok.len();
        } else if key == b":params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if param_count >= MAX_PARAMS {
                    return Err(Reject::CapacityExceeded);
                }
                params[param_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                param_count += 1;
            }
        } else if key == b":pre" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if init_hyp_count >= MAX_HYPS {
                    return Err(Reject::CapacityExceeded);
                }
                init_hyps[init_hyp_count] = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                init_hyp_count += 1;
            }
        } else if key == b":cuts" {
            parse_cuts(&mut ctx.exprs, src, pos, &mut cuts, &mut cut_count)?;
        } else if key == b":callees" {
            parse_callees(&mut ctx.exprs, src, pos, &mut callees, &mut callee_count)?;
        } else if key == b":deps" {
            skip_ws(src, pos);
            skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proofs" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if proof_count >= proof_spans.len() {
                    return Err(Reject::CapacityExceeded);
                }
                let pstart = *pos;
                skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
                proof_spans[proof_count] = (pstart, *pos);
                proof_count += 1;
            }
        } else {
            return Err(Reject::Syntax);
        }
    }

    if before_len == 0 || after_len == 0 || sym_len == 0 {
        return Err(Reject::Syntax);
    }
    let mut before_code = CodeBytes::new();
    let mut after_code = CodeBytes::new();
    read_symbol_code_for_isa(
        system,
        isa,
        &before_path[..before_len],
        &sym_name[..sym_len],
        &mut before_code,
    )?;
    read_symbol_code_for_isa(
        system,
        isa,
        &after_path[..after_len],
        &sym_name[..sym_len],
        &mut after_code,
    )?;

    let mut exp = Exploration::new();
    if isa == TargetIsa::Rv64Imc {
        explore_equiv_isa(
            set,
            isa,
            &before_code.bytes[..before_code.len],
            &after_code.bytes[..after_code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            &mut exp,
        )?;
    } else {
        let mut target_set = Set::new();
        load_target_set(system, isa, &mut target_set)?;
        explore_equiv_isa(
            &target_set,
            isa,
            &before_code.bytes[..before_code.len],
            &after_code.bytes[..after_code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            &mut exp,
        )?;
    }

    if proof_count != exp.count {
        return Err(Reject::Rv64Failed);
    }
    let mut k = 0;
    while k < exp.count {
        let ob = exp.obligations[k];
        ctx.hyps = ob.hyps;
        ctx.hyp_count = ob.hyp_count;
        let (ps, pe) = proof_spans[k];
        ctx.verify(ob.goal, &src[ps..pe])?;
        k += 1;
    }
    Ok(())
}

pub fn check_rv64_form(
    system: &mut System,
    set: &Set,
    ctx: &mut Context,
    src: &[u8],
    pos: &mut usize,
) -> Result<(), Reject> {
    ctx.clear();
    let mut isa = TargetIsa::Rv64Imc;
    let mut obj_path = [0u8; 512];
    let mut obj_len = 0usize;
    let mut sym_name = [0u8; MAX_NAME];
    let mut sym_len = 0usize;
    let mut params = [0u16; MAX_PARAMS];
    let mut param_count = 0usize;
    let mut cap_params = [CapParam {
        reg: 0,
        base: 0,
        top: 0,
        addr: 0,
        perms: 0,
    }; MAX_PARAMS];
    let mut cap_param_count = 0usize;
    let mut init_hyps = [0u16; MAX_HYPS];
    let mut init_hyp_count = 0usize;
    let mut cuts = [CutPoint::empty(); MAX_CUTS];
    let mut cut_count = 0usize;
    let mut callees = [CalleeContract::empty(); MAX_CALLEES];
    let mut callee_count = 0usize;
    let mut spec_expr: Option<u16> = None;
    let mut proof_spans: [(usize, usize); MAX_PATHS * 2] = [(0, 0); MAX_PATHS * 2];
    let mut proof_count = 0usize;

    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b')' {
            *pos += 1;
            break;
        }
        let key = read_token(src, pos).ok_or(Reject::Syntax)?;
        if key == b":isa" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            isa = TargetIsa::parse(tok).ok_or(Reject::Syntax)?;
        } else if key == b":object" {
            obj_len = read_string(src, pos, &mut obj_path).ok_or(Reject::Syntax)?;
        } else if key == b":symbol" {
            let tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            if tok.len() > MAX_NAME {
                return Err(Reject::Syntax);
            }
            let mut i = 0;
            while i < tok.len() {
                sym_name[i] = tok[i];
                i += 1;
            }
            sym_len = tok.len();
        } else if key == b":params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if param_count >= MAX_PARAMS {
                    return Err(Reject::CapacityExceeded);
                }
                let p = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                params[param_count] = p;
                param_count += 1;
            }
        } else if key == b":cap-params" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if src[*pos] != b'(' || cap_param_count >= MAX_PARAMS {
                    return Err(Reject::Syntax);
                }
                *pos += 1;
                let reg_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
                let reg_val = crate::expr::parse_i128(reg_tok).ok_or(Reject::Syntax)?;
                if !(1..32).contains(&reg_val) {
                    return Err(Reject::Syntax);
                }
                let base = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                let top = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                let addr = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                let perms = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                expect_close(src, pos)?;
                cap_params[cap_param_count] = CapParam {
                    reg: reg_val as u8,
                    base,
                    top,
                    addr,
                    perms,
                };
                cap_param_count += 1;
            }
        } else if key == b":pre" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if init_hyp_count >= MAX_HYPS {
                    return Err(Reject::CapacityExceeded);
                }
                let h = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                init_hyps[init_hyp_count] = h;
                init_hyp_count += 1;
            }
        } else if key == b":cuts" {
            parse_cuts(&mut ctx.exprs, src, pos, &mut cuts, &mut cut_count)?;
        } else if key == b":callees" {
            parse_callees(&mut ctx.exprs, src, pos, &mut callees, &mut callee_count)?;
        } else if key == b":spec" {
            let s = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            spec_expr = Some(s);
        } else if key == b":deps" {
            skip_ws(src, pos);
            skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proofs" {
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b'[' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() {
                    return Err(Reject::Syntax);
                }
                if src[*pos] == b']' {
                    *pos += 1;
                    break;
                }
                if proof_count >= proof_spans.len() {
                    return Err(Reject::CapacityExceeded);
                }
                let pstart = *pos;
                skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
                let pend = *pos;
                proof_spans[proof_count] = (pstart, pend);
                proof_count += 1;
            }
        } else {
            return Err(Reject::Syntax);
        }
    }

    let spec = spec_expr.ok_or(Reject::Syntax)?;
    if obj_len == 0 || sym_len == 0 {
        return Err(Reject::Syntax);
    }

    let mut code = CodeBytes::new();
    read_symbol_code_for_isa(
        system,
        isa,
        &obj_path[..obj_len],
        &sym_name[..sym_len],
        &mut code,
    )?;

    let mut exp = Exploration::new();
    if isa == TargetIsa::Rv64Imc {
        explore_function_ext(
            set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &cap_params[..cap_param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            spec,
            &mut exp,
        )?;
    } else {
        let mut target_set = Set::new();
        load_target_set(system, isa, &mut target_set)?;
        explore_function_ext(
            &target_set,
            isa,
            &code.bytes[..code.len],
            &mut ctx.exprs,
            &params[..param_count],
            &cap_params[..cap_param_count],
            &init_hyps[..init_hyp_count],
            &cuts[..cut_count],
            &callees[..callee_count],
            spec,
            &mut exp,
        )?;
    }

    if proof_count != exp.count {
        return Err(Reject::Rv64Failed);
    }
    let mut k = 0;
    while k < exp.count {
        let ob = exp.obligations[k];
        ctx.hyps = ob.hyps;
        ctx.hyp_count = ob.hyp_count;
        let (ps, pe) = proof_spans[k];
        ctx.verify(ob.goal, &src[ps..pe])?;
        k += 1;
    }
    Ok(())
}

pub(super) fn conjoin_slice(exprs: &mut Exprs, hyps: &[u16]) -> Result<u16, Reject> {
    if hyps.is_empty() {
        return exprs.bool_lit(true).ok_or(Reject::CapacityExceeded);
    }
    let mut acc = hyps[0];
    let mut i = 1;
    while i < hyps.len() {
        acc = exprs
            .add(Expr::And(acc, hyps[i]))
            .ok_or(Reject::CapacityExceeded)?;
        i += 1;
    }
    Ok(acc)
}

#[allow(clippy::too_many_arguments)]
pub fn explore_equiv_isa(
    set: &Set,
    isa: TargetIsa,
    before_code: &[u8],
    after_code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    init_hyps: &[u16],
    cuts: &[CutPoint],
    callees: &[CalleeContract],
    out: &mut Exploration,
) -> Result<(), Reject> {
    let mut exp_before = Exploration::new();
    explore_function_ext(
        set,
        isa,
        before_code,
        exprs,
        params,
        &[],
        init_hyps,
        &[],
        callees,
        crate::expr::NO_EXPR,
        &mut exp_before,
    )?;

    let mut ret_conds = [crate::expr::NO_EXPR; MAX_PATHS];
    let mut ret_vals = [crate::expr::NO_EXPR; MAX_PATHS];
    let mut ret_count = 0usize;
    let mut trap_conds = [crate::expr::NO_EXPR; MAX_PATHS];
    let mut trap_count = 0usize;

    let mut i = 0;
    while i < exp_before.count {
        let ob = exp_before.obligations[i];
        if ob.kind == ObligationKind::ReturnValue {
            if ret_count >= MAX_PATHS {
                return Err(Reject::CapacityExceeded);
            }
            let path_cond = conjoin_slice(exprs, &ob.hyps[init_hyps.len()..ob.hyp_count])?;
            ret_conds[ret_count] = path_cond;
            ret_vals[ret_count] = ob.goal;
            ret_count += 1;
        } else if ob.kind == ObligationKind::TrapUnreachable {
            if trap_count >= MAX_PATHS {
                return Err(Reject::CapacityExceeded);
            }
            let path_cond = conjoin_slice(exprs, &ob.hyps[init_hyps.len()..ob.hyp_count])?;
            trap_conds[trap_count] = path_cond;
            trap_count += 1;
        }
        i += 1;
    }
    if ret_count == 0 {
        return Err(Reject::Rv64Failed);
    }

    let mut before_spec = ret_vals[ret_count - 1];
    let mut r = ret_count - 1;
    while r > 0 {
        r -= 1;
        before_spec = exprs
            .add(Expr::Ite(ret_conds[r], ret_vals[r], before_spec))
            .ok_or(Reject::CapacityExceeded)?;
    }

    explore_function_ext(
        set,
        isa,
        after_code,
        exprs,
        params,
        &[],
        init_hyps,
        cuts,
        callees,
        before_spec,
        out,
    )?;

    let mut j = 0;
    while j < exp_before.count {
        let ob = exp_before.obligations[j];
        if ob.kind == ObligationKind::UnsignedNonNeg || ob.kind == ObligationKind::NarrowRange {
            if out.count >= out.obligations.len() {
                return Err(Reject::CapacityExceeded);
            }
            out.obligations[out.count] = ob;
            out.count += 1;
        }
        j += 1;
    }

    if trap_count > 0 {
        let mut before_traps = trap_conds[0];
        let mut t = 1;
        while t < trap_count {
            before_traps = exprs
                .add(Expr::Or(before_traps, trap_conds[t]))
                .ok_or(Reject::CapacityExceeded)?;
            t += 1;
        }
        let mut k = 0;
        while k < out.count {
            if out.obligations[k].kind == ObligationKind::TrapUnreachable {
                out.obligations[k].goal = before_traps;
            }
            k += 1;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn explore_function_ext(
    set: &Set,
    isa: TargetIsa,
    code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    cap_params: &[CapParam],
    init_hyps: &[u16],
    cuts: &[CutPoint],
    callees: &[CalleeContract],
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    if code.is_empty()
        || params.len() > MAX_PARAMS
        || init_hyps.len() > MAX_HYPS
        || cuts.len() > MAX_CUTS
        || callees.len() > MAX_CALLEES
    {
        return Err(Reject::Rv64Failed);
    }
    let sem = match SemanticsTable::load_builtin() {
        Ok(t) => t,
        Err(_) => return Err(Reject::Rv64Failed),
    };

    out.count = 0;
    out.paths_explored = 0;

    let mut init = PathState::new(isa);
    let zero_e = exprs.int(0).ok_or(Reject::CapacityExceeded)?;
    init.regs[0] = SymVal::Expr(zero_e);
    let mut p = 0;
    while p < params.len() {
        init.regs[10 + p] = SymVal::Expr(params[p]);
        p += 1;
    }
    let mut cp = 0;
    while cp < cap_params.len() {
        let c = cap_params[cp];
        if (c.reg as usize) > 0 && (c.reg as usize) < 32 {
            init.regs[c.reg as usize] = SymVal::Cap(SymCap {
                addr: c.addr,
                base: c.base,
                top: c.top,
                perms: c.perms,
                tag: true,
                sealed: false,
            });
        }
        cp += 1;
    }
    let mut h = 0;
    while h < init_hyps.len() {
        init.push_hyp(init_hyps[h])?;
        h += 1;
    }

    let mut worklist = [PathState::new(isa); MAX_PATHS];
    worklist[0] = init;
    let mut wl_len = 1usize;

    let mut ci = 0;
    while ci < cuts.len() {
        if wl_len >= MAX_PATHS {
            return Err(Reject::CapacityExceeded);
        }
        let cut = cuts[ci];
        let mut cst = PathState::new(isa);
        cst.pc = cut.pc;
        cst.regs[0] = SymVal::Expr(zero_e);
        let mut cut_var_ids = [0u16; MAX_CUT_REGS];
        let mut cv_count = 0usize;
        let mut r = 0;
        while r < cut.reg_count {
            let (reg_num, v_expr) = cut.regs[r];
            if (reg_num as usize) > 0 && (reg_num as usize) < 32 {
                cst.regs[reg_num as usize] = SymVal::Expr(v_expr);
            }
            if let Some(Expr::Var(vid)) = exprs.get(v_expr) {
                cut_var_ids[cv_count] = vid;
                cv_count += 1;
            }
            r += 1;
        }
        let mut pp = 0;
        while pp < params.len() {
            let reg_idx = 10 + pp;
            let mut overwritten = false;
            let mut rr = 0;
            while rr < cut.reg_count {
                if cut.regs[rr].0 as usize == reg_idx {
                    overwritten = true;
                    break;
                }
                rr += 1;
            }
            if !overwritten {
                cst.regs[reg_idx] = SymVal::Expr(params[pp]);
            }
            pp += 1;
        }
        let mut hi = 0;
        while hi < init_hyps.len() {
            let mut mentions = false;
            let mut vi = 0;
            while vi < cv_count {
                if exprs.mentions_var(init_hyps[hi], cut_var_ids[vi]) {
                    mentions = true;
                    break;
                }
                vi += 1;
            }
            if !mentions {
                cst.push_hyp(init_hyps[hi])?;
            }
            hi += 1;
        }
        cst.push_hyp(cut.inv)?;
        worklist[wl_len] = cst;
        wl_len += 1;
        ci += 1;
    }

    while wl_len > 0 {
        wl_len -= 1;
        let mut st = worklist[wl_len];
        out.paths_explored += 1;
        if out.paths_explored > MAX_PATHS * 2 {
            return Err(Reject::Rv64Failed);
        }

        loop {
            if st.steps > 0 {
                let mut hit_cut = false;
                let mut k = 0;
                while k < cuts.len() {
                    if cuts[k].pc == st.pc {
                        emit_cut_obligation(isa, params, &cuts[k], &st, exprs, out)?;
                        hit_cut = true;
                        break;
                    }
                    k += 1;
                }
                if hit_cut {
                    break;
                }
            }

            if st.steps >= MAX_STEPS || st.pc + 2 > code.len() {
                return Err(Reject::Rv64Failed);
            }
            st.steps += 1;

            let lo = u16::from_le_bytes([code[st.pc], code[st.pc + 1]]) as u32;
            let wide = (lo & 3) == 3;
            let (word, step_bytes) = if wide {
                if st.pc + 4 > code.len() {
                    return Err(Reject::Rv64Failed);
                }
                let w = u32::from_le_bytes([
                    code[st.pc],
                    code[st.pc + 1],
                    code[st.pc + 2],
                    code[st.pc + 3],
                ]);
                (w, 4usize)
            } else {
                (lo, 2usize)
            };

            let dec = match decode(set, word) {
                Some(d) => d,
                None => return Err(Reject::Rv64Failed),
            };
            let name = set.rows[dec.row].name.get();

            if let Some(callee) = find_callee(callees, st.pc) {
                if callee.is_tail {
                    tail_jump_instruction_ok(set, code, st.pc, name, &dec.values)?;
                    check_tail_callee_contract(
                        isa,
                        callee,
                        params,
                        cap_params,
                        &mut st,
                        exprs,
                        spec_expr,
                        out,
                    )?;
                    break;
                }
                let call_len = call_instruction_len(set, code, st.pc, name, step_bytes)?;
                apply_callee_contract(callee, params, cap_params, &mut st, exprs, out)?;
                st.pc += call_len;
                continue;
            }

            let rule = match sem.lookup_any(name, isa.cap_section()) {
                Some(r) => r,
                None => return Err(Reject::Rv64Failed),
            };

            let mut ops = dec.values;
            if name == b"lui" || name == b"auipc" || name == b"auicgp" || name == b"auipcc" {
                ops[1] = ((ops[1] as u32) << 12) as i32 as i64;
            } else if name == b"sb"
                || name == b"sh"
                || name == b"sw"
                || name == b"sd"
                || name == b"c.sw"
                || name == b"c.sd"
                || name == b"sy"
                || name == b"c.sy"
                || name == b"sc"
                || name == b"c.sc"
                || name == b"c.csc"
            {
                let data = ops[0];
                let base = ops[1];
                ops[0] = base;
                ops[1] = data;
            }

            let mut step = SymStep {
                sem: &sem,
                isa,
                code_len: code.len(),
                step_bytes,
                operands: ops,
                locals: [SymVal::Unknown; MAX_LOCALS],
                spec_expr,
                flow: StepFlow::Continue,
            };

            sym_exec_node(
                &mut step,
                rule.body,
                &mut st,
                exprs,
                &mut worklist,
                &mut wl_len,
                out,
                0,
            )?;

            match step.flow {
                StepFlow::Continue => {
                    st.pc += step_bytes;
                }
                StepFlow::Jumped(next_pc) => {
                    st.pc = next_pc;
                }
                StepFlow::Returned | StepFlow::Trapped => {
                    break;
                }
            }
        }
    }

    if out.count == 0 {
        return Err(Reject::Rv64Failed);
    }
    Ok(())
}

pub(super) fn parse_callees(
    exprs: &mut Exprs,
    src: &[u8],
    pos: &mut usize,
    out: &mut [CalleeContract; MAX_CALLEES],
    count: &mut usize,
) -> Result<(), Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'[' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b']' {
            *pos += 1;
            break;
        }
        if src[*pos] != b'(' || *count >= MAX_CALLEES {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let pc_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
        let pc_val = crate::expr::parse_i128(pc_tok).ok_or(Reject::Syntax)?;
        if pc_val < 0 || pc_val > usize::MAX as i128 {
            return Err(Reject::Syntax);
        }
        let mut c = CalleeContract::empty();
        c.call_pc = pc_val as usize;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return Err(Reject::Syntax);
            }
            if src[*pos] == b')' {
                *pos += 1;
                break;
            }
            let k = read_token(src, pos).ok_or(Reject::Syntax)?;
            if k == b":pre" || k == b":post" {
                let is_pre = k == b":pre";
                skip_ws(src, pos);
                if *pos >= src.len() || src[*pos] != b'[' {
                    return Err(Reject::Syntax);
                }
                *pos += 1;
                loop {
                    skip_ws(src, pos);
                    if *pos >= src.len() {
                        return Err(Reject::Syntax);
                    }
                    if src[*pos] == b']' {
                        *pos += 1;
                        break;
                    }
                    let e = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                    if is_pre {
                        if c.pre_count >= MAX_CALLEE_CLAUSES {
                            return Err(Reject::CapacityExceeded);
                        }
                        c.pre[c.pre_count] = e;
                        c.pre_count += 1;
                    } else {
                        if c.post_count >= MAX_CALLEE_CLAUSES {
                            return Err(Reject::CapacityExceeded);
                        }
                        c.post[c.post_count] = e;
                        c.post_count += 1;
                    }
                }
            } else if k == b":tail" {
                let flag = read_token(src, pos).ok_or(Reject::Syntax)?;
                if flag == b"true" {
                    c.is_tail = true;
                } else if flag == b"false" {
                    c.is_tail = false;
                } else {
                    return Err(Reject::Syntax);
                }
            } else if k == b":ret" {
                c.ret_var = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            } else {
                return Err(Reject::Syntax);
            }
        }
        if c.ret_var == crate::expr::NO_EXPR {
            return Err(Reject::Syntax);
        }
        out[*count] = c;
        *count += 1;
    }
    Ok(())
}

pub(super) fn parse_cuts(
    exprs: &mut Exprs,
    src: &[u8],
    pos: &mut usize,
    out: &mut [CutPoint; MAX_CUTS],
    count: &mut usize,
) -> Result<(), Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'[' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    loop {
        skip_ws(src, pos);
        if *pos >= src.len() {
            return Err(Reject::Syntax);
        }
        if src[*pos] == b']' {
            *pos += 1;
            break;
        }
        if src[*pos] != b'(' || *count >= MAX_CUTS {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let pc_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
        let pc_val = crate::expr::parse_i128(pc_tok).ok_or(Reject::Syntax)?;
        if pc_val < 0 || pc_val > usize::MAX as i128 {
            return Err(Reject::Syntax);
        }
        let mut cut = CutPoint::empty();
        cut.pc = pc_val as usize;
        skip_ws(src, pos);
        if *pos >= src.len() || src[*pos] != b'[' {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return Err(Reject::Syntax);
            }
            if src[*pos] == b']' {
                *pos += 1;
                break;
            }
            if src[*pos] != b'(' || cut.reg_count >= MAX_CUT_REGS {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            let rtok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let rval = crate::expr::parse_i128(rtok).ok_or(Reject::Syntax)?;
            if !(1..32).contains(&rval) {
                return Err(Reject::Syntax);
            }
            let vexpr = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            expect_close(src, pos)?;
            cut.regs[cut.reg_count] = (rval as u8, vexpr);
            cut.reg_count += 1;
        }
        cut.inv = exprs.parse(src, pos).ok_or(Reject::Syntax)?;
        expect_close(src, pos)?;
        out[*count] = cut;
        *count += 1;
    }
    Ok(())
}

pub(super) fn read_string(src: &[u8], pos: &mut usize, out: &mut [u8]) -> Option<usize> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b'"' {
        return None;
    }
    *pos += 1;
    let mut len = 0usize;
    while *pos < src.len() {
        let b = src[*pos];
        if b == b'"' {
            *pos += 1;
            return Some(len);
        }
        if b == b'\\' && *pos + 1 < src.len() {
            *pos += 1;
        }
        if len >= out.len() {
            return None;
        }
        out[len] = src[*pos];
        len += 1;
        *pos += 1;
    }
    None
}
