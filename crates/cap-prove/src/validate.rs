// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common_riscv::tables::set::Set;
use cap_kernel::check::Context;
use cap_kernel::expr::{CmpOp, Expr, Exprs, NO_EXPR, write_bytes};
use cap_kernel::rv64::{
    CodeBytes, Exploration, MAX_PARAMS, TargetIsa, check_rv64_equiv_form, check_rv64_form,
    explore_equiv_isa, explore_function_isa, load_rv64_set, load_target_set, read_symbol_code,
    read_symbol_code_for_isa,
};

use crate::lisp::{DefnSpan, FuncAnalysis, MAX_FUNCS, analyze_defn, scan_defns};
use crate::solver::{ProofBuf, prove};

const MAX_CERT: usize = 32_768;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ValidateStatus {
    Validated,
    Skipped,
    Failed,
}

pub fn validate_function(
    system: &mut System,
    set: &Set,
    func: &mut FuncAnalysis,
    obj_path: &[u8],
    emit_buf: &mut [u8],
    emit_len: &mut usize,
) -> ValidateStatus {
    validate_function_isa(
        system,
        set,
        TargetIsa::Rv64Imc,
        func,
        obj_path,
        emit_buf,
        emit_len,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn validate_function_isa(
    system: &mut System,
    set: &Set,
    isa: TargetIsa,
    func: &mut FuncAnalysis,
    obj_path: &[u8],
    emit_buf: &mut [u8],
    emit_len: &mut usize,
) -> ValidateStatus {
    if func.spec_expr == NO_EXPR || func.param_count > MAX_PARAMS {
        return ValidateStatus::Skipped;
    }

    let mut code = CodeBytes::new();
    let read_res = if isa == TargetIsa::Rv64Imc {
        read_symbol_code(system, obj_path, func.name_slice(), &mut code)
    } else {
        read_symbol_code_for_isa(system, isa, obj_path, func.name_slice(), &mut code)
    };
    if read_res.is_err() {
        return ValidateStatus::Failed;
    }

    let mut params = [0u16; MAX_PARAMS];
    let mut p = 0;
    while p < func.param_count {
        params[p] = func.params[p].var_expr;
        p += 1;
    }

    let mut exp = Exploration::new();
    let exp_res = if isa == TargetIsa::Rv64Imc {
        explore_function_isa(
            set,
            isa,
            &code.bytes[..code.len],
            &mut func.exprs,
            &params[..func.param_count],
            &[],
            &func.pre_hyps[..func.pre_hyp_count],
            func.spec_expr,
            &mut exp,
        )
    } else {
        let mut target_set = Set::new();
        if load_target_set(system, isa, &mut target_set).is_err() {
            return ValidateStatus::Failed;
        }
        explore_function_isa(
            &target_set,
            isa,
            &code.bytes[..code.len],
            &mut func.exprs,
            &params[..func.param_count],
            &[],
            &func.pre_hyps[..func.pre_hyp_count],
            func.spec_expr,
            &mut exp,
        )
    };
    if exp_res.is_err() {
        return ValidateStatus::Failed;
    }

    let isa_name: &[u8] = match isa {
        TargetIsa::Rv64Imc => b"rv64imc",
        TargetIsa::Rv64Imcy => b"rv64imcy",
        TargetIsa::Cheriot => b"cheriot",
    };

    let mut cert = [0u8; MAX_CERT];
    let mut pos = 0usize;
    if !write_bytes(b"(rv64-refines :isa ", &mut cert, &mut pos)
        || !write_bytes(isa_name, &mut cert, &mut pos)
        || !write_bytes(b" :object \"", &mut cert, &mut pos)
        || !write_bytes(obj_path, &mut cert, &mut pos)
        || !write_bytes(b"\" :symbol ", &mut cert, &mut pos)
        || !write_bytes(func.name_slice(), &mut cert, &mut pos)
        || !write_bytes(b" :params [", &mut cert, &mut pos)
    {
        return ValidateStatus::Failed;
    }
    let mut k = 0;
    while k < func.param_count {
        if k > 0 && !write_bytes(b" ", &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        if !func.exprs.format(params[k], &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        k += 1;
    }
    if !write_bytes(b"] :pre [", &mut cert, &mut pos) {
        return ValidateStatus::Failed;
    }
    let mut h = 0;
    while h < func.pre_hyp_count {
        if h > 0 && !write_bytes(b" ", &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        if !func.exprs.format(func.pre_hyps[h], &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        h += 1;
    }
    if !write_bytes(b"] :spec ", &mut cert, &mut pos)
        || !func.exprs.format(func.spec_expr, &mut cert, &mut pos)
        || !write_bytes(b" :proofs [", &mut cert, &mut pos)
    {
        return ValidateStatus::Failed;
    }

    let mut pbuf = ProofBuf::new();
    let mut ob_i = 0;
    while ob_i < exp.count {
        let ob = exp.obligations[ob_i];
        if !prove(
            &mut func.exprs,
            &ob.hyps[..ob.hyp_count],
            ob.goal,
            &mut pbuf,
        ) {
            return ValidateStatus::Failed;
        }
        if ob_i > 0 && !write_bytes(b" ", &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        if !write_bytes(pbuf.slice(), &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        ob_i += 1;
    }
    if !write_bytes(b"])\n", &mut cert, &mut pos) {
        return ValidateStatus::Failed;
    }

    let mut check_pos = 13usize;
    let mut ctx = Context::new();
    if check_rv64_form(system, set, &mut ctx, &cert[..pos], &mut check_pos).is_err() {
        return ValidateStatus::Failed;
    }

    if !emit_buf.is_empty() {
        let _ = write_bytes(&cert[..pos], emit_buf, emit_len);
    }
    ValidateStatus::Validated
}

fn slice_contains(hay: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || needle.len() > hay.len() {
        return false;
    }
    let mut i = 0usize;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            return true;
        }
        i += 1;
    }
    false
}

fn max_load_width(span: &[u8]) -> u32 {
    let mut max_w = 0u32;
    let patterns: [(&[u8], u32); 6] = [
        (b"(load u8", 1),
        (b"(load i8", 1),
        (b"(load u16", 2),
        (b"(load i16", 2),
        (b"(load u32", 4),
        (b"(load i32", 4),
    ];
    let mut i = 0;
    while i < patterns.len() {
        if slice_contains(span, patterns[i].0) && patterns[i].1 > max_w {
            max_w = patterns[i].1;
        }
        i += 1;
    }
    if (slice_contains(span, b"(load u64")
        || slice_contains(span, b"(load i64")
        || slice_contains(span, b"(load usize"))
        && 8 > max_w
    {
        max_w = 8;
    }
    if (slice_contains(span, b"(load cap")
        || slice_contains(span, b"(load (ptr")
        || slice_contains(span, b"(cap-load"))
        && 16 > max_w
    {
        max_w = 16;
    }
    max_w
}

/// Checks semantic soundness guards that must hold BEFORE algebraic equivalence:
/// - SEM-005: `poison` is deferred UB and must never escalate to immediate `(trap)`.
/// - SEM-006: `undef` must never refine to `poison`, and `(add y y)` on `undef`
///   must never rewrite to `(mul y 2)` / `(shl y 1)`.
/// - CAP-005: CHERI load-widening (widening a narrow load across capability bounds/tags) is banned.
fn opt_refinement_violated(before_span: &[u8], after_span: &[u8]) -> bool {
    let before_undef =
        slice_contains(before_span, b"(undef") || slice_contains(before_span, b" undef)");
    let before_poison =
        slice_contains(before_span, b"(poison") || slice_contains(before_span, b" poison)");
    let after_poison =
        slice_contains(after_span, b"(poison") || slice_contains(after_span, b" poison)");
    let after_trap = slice_contains(after_span, b"(trap");
    let before_trap = slice_contains(before_span, b"(trap");

    // SEM-006: undef -> poison is unsound because poison is strictly more undefined.
    if before_undef && !before_poison && after_poison {
        return true;
    }
    // SEM-005: deferred poison must not escalate into an unconditional immediate trap.
    if before_poison && !before_trap && after_trap {
        return true;
    }
    // SEM-006: y + y -> 2 * y (or y << 1) is unsound under the undef model.
    if before_undef
        && (slice_contains(before_span, b"(add.wrap ") || slice_contains(before_span, b"(add "))
        && (slice_contains(after_span, b"(mul.wrap ")
            || slice_contains(after_span, b"(mul ")
            || slice_contains(after_span, b"(shl"))
    {
        return true;
    }
    // CAP-005: CHERI load-widening ban.
    let bw = max_load_width(before_span);
    let aw = max_load_width(after_span);
    bw > 0 && aw > bw
}

pub fn validate_opt_source(
    before_src: &[u8],
    after_src: &[u8],
    only_prefix: &[u8],
    emit_buf: &mut [u8],
    emit_len: &mut usize,
) -> (u32, u32) {
    let mut before_defns = [DefnSpan::empty(); MAX_FUNCS];
    let mut after_defns = [DefnSpan::empty(); MAX_FUNCS];
    let nb = scan_defns(before_src, &mut before_defns);
    let na = scan_defns(after_src, &mut after_defns);

    let mut b_func = FuncAnalysis::new();
    let mut a_func = FuncAnalysis::new();
    let mut pbuf = ProofBuf::new();
    let mut proved = 0u32;
    let mut failed = 0u32;

    let mut bi = 0;
    while bi < nb {
        let bs = before_defns[bi];
        if !only_prefix.is_empty() && !bs.name_slice().starts_with(only_prefix) {
            bi += 1;
            continue;
        }
        let mut found_a: Option<DefnSpan> = None;
        let mut ai = 0;
        while ai < na {
            if after_defns[ai].name_slice() == bs.name_slice() {
                found_a = Some(after_defns[ai]);
                break;
            }
            ai += 1;
        }
        let aspan = match found_a {
            Some(s) => s,
            None => {
                bi += 1;
                continue;
            }
        };
        let before_bytes = &before_src[bs.start..bs.end];
        let after_bytes = &after_src[aspan.start..aspan.end];
        if opt_refinement_violated(before_bytes, after_bytes) {
            failed += 1;
            bi += 1;
            continue;
        }
        if !analyze_defn(before_src, &bs, &mut b_func)
            || !analyze_defn(after_src, &aspan, &mut a_func)
        {
            bi += 1;
            continue;
        }
        if b_func.spec_expr == NO_EXPR || a_func.spec_expr == NO_EXPR {
            bi += 1;
            continue;
        }
        let mut fbuf = [0u8; 4096];
        let mut fpos = 0usize;
        if !a_func.exprs.format(a_func.spec_expr, &mut fbuf, &mut fpos) {
            failed += 1;
            bi += 1;
            continue;
        }
        let mut rpos = 0usize;
        let a_in_b = match b_func.exprs.parse(&fbuf[..fpos], &mut rpos) {
            Some(e) => e,
            None => {
                failed += 1;
                bi += 1;
                continue;
            }
        };
        let eq_goal = match b_func
            .exprs
            .add(Expr::Cmp(CmpOp::Eq, b_func.spec_expr, a_in_b))
        {
            Some(e) => e,
            None => {
                failed += 1;
                bi += 1;
                continue;
            }
        };
        if prove(
            &mut b_func.exprs,
            &b_func.pre_hyps[..b_func.pre_hyp_count],
            eq_goal,
            &mut pbuf,
        ) {
            proved += 1;
            if !emit_buf.is_empty() {
                let _ = write_bytes(b"(theorem opt.", emit_buf, emit_len);
                let _ = write_bytes(bs.name_slice(), emit_buf, emit_len);
                let _ = write_bytes(b" :hyps [", emit_buf, emit_len);
                let mut h = 0;
                while h < b_func.pre_hyp_count {
                    if h > 0 {
                        let _ = write_bytes(b" ", emit_buf, emit_len);
                    }
                    let _ = b_func.exprs.format(b_func.pre_hyps[h], emit_buf, emit_len);
                    h += 1;
                }
                let _ = write_bytes(b"] :goal ", emit_buf, emit_len);
                let _ = b_func.exprs.format(eq_goal, emit_buf, emit_len);
                let _ = write_bytes(b" :proof ", emit_buf, emit_len);
                let _ = write_bytes(pbuf.slice(), emit_buf, emit_len);
                let _ = write_bytes(b")\n", emit_buf, emit_len);
            }
        } else {
            failed += 1;
        }
        bi += 1;
    }
    (proved, failed)
}

#[allow(clippy::too_many_arguments)]
pub fn validate_equiv_objects(
    system: &mut System,
    set: &Set,
    isa: TargetIsa,
    before_obj: &[u8],
    after_obj: &[u8],
    symbol: &[u8],
    param_count: usize,
    emit_buf: &mut [u8],
    emit_len: &mut usize,
) -> ValidateStatus {
    if param_count > MAX_PARAMS {
        return ValidateStatus::Failed;
    }
    let mut before_code = CodeBytes::new();
    let mut after_code = CodeBytes::new();
    if read_symbol_code_for_isa(system, isa, before_obj, symbol, &mut before_code).is_err()
        || read_symbol_code_for_isa(system, isa, after_obj, symbol, &mut after_code).is_err()
    {
        return ValidateStatus::Failed;
    }

    let mut exprs = Exprs::new();
    let pnames: [&[u8]; 8] = [b"a0", b"a1", b"a2", b"a3", b"a4", b"a5", b"a6", b"a7"];
    let mut params = [0u16; MAX_PARAMS];
    let mut i = 0;
    while i < param_count {
        params[i] = match exprs.var(pnames[i]) {
            Some(v) => v,
            None => return ValidateStatus::Failed,
        };
        i += 1;
    }

    let mut exp = Exploration::new();
    let res = if isa == TargetIsa::Rv64Imc {
        explore_equiv_isa(
            set,
            isa,
            &before_code.bytes[..before_code.len],
            &after_code.bytes[..after_code.len],
            &mut exprs,
            &params[..param_count],
            &[],
            &[],
            &[],
            &mut exp,
        )
    } else {
        let mut target_set = Set::new();
        if load_target_set(system, isa, &mut target_set).is_err() {
            return ValidateStatus::Failed;
        }
        explore_equiv_isa(
            &target_set,
            isa,
            &before_code.bytes[..before_code.len],
            &after_code.bytes[..after_code.len],
            &mut exprs,
            &params[..param_count],
            &[],
            &[],
            &[],
            &mut exp,
        )
    };
    if res.is_err() {
        return ValidateStatus::Failed;
    }

    let isa_name: &[u8] = match isa {
        TargetIsa::Rv64Imc => b"rv64imc",
        TargetIsa::Rv64Imcy => b"rv64imcy",
        TargetIsa::Cheriot => b"cheriot",
    };

    let mut cert = [0u8; MAX_CERT];
    let mut pos = 0usize;
    if !write_bytes(b"(rv64-equiv :isa ", &mut cert, &mut pos)
        || !write_bytes(isa_name, &mut cert, &mut pos)
        || !write_bytes(b" :before \"", &mut cert, &mut pos)
        || !write_bytes(before_obj, &mut cert, &mut pos)
        || !write_bytes(b"\" :after \"", &mut cert, &mut pos)
        || !write_bytes(after_obj, &mut cert, &mut pos)
        || !write_bytes(b"\" :symbol ", &mut cert, &mut pos)
        || !write_bytes(symbol, &mut cert, &mut pos)
        || !write_bytes(b" :params [", &mut cert, &mut pos)
    {
        return ValidateStatus::Failed;
    }
    let mut k = 0;
    while k < param_count {
        if k > 0 && !write_bytes(b" ", &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        if !write_bytes(pnames[k], &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        k += 1;
    }
    if !write_bytes(b"] :pre [] :proofs [", &mut cert, &mut pos) {
        return ValidateStatus::Failed;
    }

    let mut pbuf = ProofBuf::new();
    let mut ob_i = 0;
    while ob_i < exp.count {
        let ob = exp.obligations[ob_i];
        if !prove(&mut exprs, &ob.hyps[..ob.hyp_count], ob.goal, &mut pbuf) {
            return ValidateStatus::Failed;
        }
        if ob_i > 0 && !write_bytes(b" ", &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        if !write_bytes(pbuf.slice(), &mut cert, &mut pos) {
            return ValidateStatus::Failed;
        }
        ob_i += 1;
    }
    if !write_bytes(b"])\n", &mut cert, &mut pos) {
        return ValidateStatus::Failed;
    }

    let mut check_pos = 11usize;
    let mut ctx = Context::new();
    if check_rv64_equiv_form(system, set, &mut ctx, &cert[..pos], &mut check_pos).is_err() {
        return ValidateStatus::Failed;
    }
    if !emit_buf.is_empty() {
        let _ = write_bytes(&cert[..pos], emit_buf, emit_len);
    }
    ValidateStatus::Validated
}

pub fn init_rv64(system: &mut System, set: &mut Set) -> bool {
    load_rv64_set(system, set).is_ok()
}
