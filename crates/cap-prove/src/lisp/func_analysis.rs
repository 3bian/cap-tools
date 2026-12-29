// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::check::MAX_HYPS;
use cap_kernel::expr::{Exprs, MAX_NAME, NO_EXPR};

use super::LoopInfo;
use super::MAX_PARAMS;
use super::MAX_TRAP_SPANS;
use super::MAX_UNSAFE_SPANS;
use super::MAX_VCS;
use super::Param;
use super::TrapSpan;
use super::UnsafeSpan;
use super::Vc;

pub struct FuncAnalysis {
    pub name: [u8; MAX_NAME],
    pub name_len: usize,
    pub exprs: Exprs,
    pub params: [Param; MAX_PARAMS],
    pub param_count: usize,
    pub ret_bounds: Option<(i128, i128)>,
    pub total: bool,
    pub has_contracts: bool,
    pub missing_decreases: bool,
    pub malformed_contract: bool,
    pub effect_violation: bool,
    pub has_effects_decl: bool,
    pub allowed_effects: u8,
    pub observed_effects: u8,
    pub is_recursive: bool,
    pub pre_hyps: [u16; MAX_HYPS],
    pub pre_hyp_count: usize,
    pub spec_expr: u16,
    pub vcs: [Vc; MAX_VCS],
    pub vc_count: usize,
    pub unsafe_spans: [UnsafeSpan; MAX_UNSAFE_SPANS],
    pub unsafe_count: usize,
    pub trap_spans: [TrapSpan; MAX_TRAP_SPANS],
    pub trap_count: usize,
    pub loop_info: LoopInfo,
}

impl FuncAnalysis {
    pub fn name_slice(&self) -> &[u8] {
        &self.name[..self.name_len]
    }

    pub fn new() -> FuncAnalysis {
        FuncAnalysis {
            name: [0u8; MAX_NAME],
            name_len: 0,
            exprs: Exprs::new(),
            params: [Param::empty(); MAX_PARAMS],
            param_count: 0,
            ret_bounds: None,
            total: false,
            has_contracts: false,
            missing_decreases: false,
            malformed_contract: false,
            effect_violation: false,
            has_effects_decl: false,
            allowed_effects: 0,
            observed_effects: 0,
            is_recursive: false,
            pre_hyps: [0u16; MAX_HYPS],
            pre_hyp_count: 0,
            spec_expr: NO_EXPR,
            vcs: [Vc::empty(); MAX_VCS],
            vc_count: 0,
            unsafe_spans: [UnsafeSpan::empty(); MAX_UNSAFE_SPANS],
            unsafe_count: 0,
            trap_spans: [TrapSpan::empty(); MAX_TRAP_SPANS],
            trap_count: 0,
            loop_info: LoopInfo::empty(),
        }
    }
}
