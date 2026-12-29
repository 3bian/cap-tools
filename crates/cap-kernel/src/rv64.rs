// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod callee_contract;
pub mod cap_param;
pub mod code_bytes;
pub mod cut_point;
pub mod exploration;
pub mod obligation_kind;
pub mod path_obligation;
pub mod sym_cap;
pub mod sym_val;
pub mod target_isa;

mod abi;
mod call;
mod elf;
mod exec;
mod forms;
mod state;

use cap_common_riscv::tables::set::Set;

use crate::check::Reject;
use crate::expr::Exprs;
pub use crate::rv64::callee_contract::CalleeContract;
pub use crate::rv64::cap_param::CapParam;
pub use crate::rv64::code_bytes::CodeBytes;
pub use crate::rv64::cut_point::CutPoint;
pub use crate::rv64::elf::{load_rv64_set, load_target_set, read_symbol_code, read_symbol_code_for_isa};
pub use crate::rv64::exploration::Exploration;
pub use crate::rv64::forms::{check_asm_refines_form, check_rv64_equiv_form, check_rv64_form, explore_equiv_isa, explore_function_ext};
pub use crate::rv64::obligation_kind::ObligationKind;
pub use crate::rv64::path_obligation::PathObligation;
pub use crate::rv64::sym_cap::SymCap;
pub use crate::rv64::sym_val::SymVal;
pub use crate::rv64::target_isa::TargetIsa;

const CALLEE_SAVED_RV32E: [usize; 5] = [1, 3, 4, 8, 9];

const CALLEE_SAVED_RV64: [usize; 15] = [1, 3, 4, 8, 9, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27];

const I32_MAX_VAL: i128 = 2_147_483_647;

const I32_MIN_VAL: i128 = -2_147_483_648;

pub const MAX_CALLEES: usize = 8;

pub const MAX_CALLEE_CLAUSES: usize = 8;

pub const MAX_CODE: usize = 4096;

pub const MAX_CUTS: usize = 8;

pub const MAX_CUT_REGS: usize = 8;

const MAX_EVAL_DEPTH: usize = 24;

pub const MAX_PARAMS: usize = 8;

pub const MAX_PATHS: usize = 64;

pub const MAX_STACK_SLOTS: usize = 64;

pub const MAX_STEPS: usize = 256;

pub const PERM_CHERIOT_CAP: u64 = 1 << 6;

pub const PERM_CHERIOT_LOAD: u64 = 1 << 5;

pub const PERM_CHERIOT_STORE: u64 = 1 << 2;

pub const PERM_RVY_CAP: u64 = 1 << 5;

pub const PERM_RVY_READ: u64 = 1 << 18;

pub const PERM_RVY_WRITE: u64 = 1 << 0;

pub fn explore_function(
    set: &Set,
    code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    init_hyps: &[u16],
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    explore_function_isa(
        set,
        TargetIsa::Rv64Imc,
        code,
        exprs,
        params,
        &[],
        init_hyps,
        spec_expr,
        out,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn explore_function_isa(
    set: &Set,
    isa: TargetIsa,
    code: &[u8],
    exprs: &mut Exprs,
    params: &[u16],
    cap_params: &[CapParam],
    init_hyps: &[u16],
    spec_expr: u16,
    out: &mut Exploration,
) -> Result<(), Reject> {
    explore_function_ext(
        set,
        isa,
        code,
        exprs,
        params,
        cap_params,
        init_hyps,
        &[],
        &[],
        spec_expr,
        out,
    )
}
