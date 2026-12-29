// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::semantics::{MAX_LOCALS, SemanticsTable};

use crate::check::{MAX_HYPS, Reject};
use crate::expr::Exprs;

use super::sym_val::SymVal;
use super::target_isa::TargetIsa;
use super::{
    CALLEE_SAVED_RV32E, CALLEE_SAVED_RV64, MAX_STACK_SLOTS, PERM_CHERIOT_CAP, PERM_CHERIOT_LOAD,
    PERM_CHERIOT_STORE, PERM_RVY_CAP, PERM_RVY_READ, PERM_RVY_WRITE,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CapAccess {
    Load,
    Store,
    LoadCap,
    StoreCap,
}

#[derive(Clone, Copy)]
pub(super) struct PathState {
    pub(super) pc: usize,
    pub(super) steps: usize,
    pub(super) regs: [SymVal; 32],
    pub(super) stack: [StackSlot; MAX_STACK_SLOTS],
    pub(super) stack_count: usize,
    pub(super) hyps: [u16; MAX_HYPS],
    pub(super) hyp_count: usize,
}

#[derive(Clone, Copy)]
pub(super) struct StackSlot {
    pub(super) offset: i64,
    pub(super) val: SymVal,
}

pub(super) enum StepFlow {
    Continue,
    Jumped(usize),
    Returned,
    Trapped,
}

pub(super) struct SymStep<'a> {
    pub(super) sem: &'a SemanticsTable,
    pub(super) isa: TargetIsa,
    pub(super) code_len: usize,
    pub(super) step_bytes: usize,
    pub(super) operands: [i64; 8],
    pub(super) locals: [SymVal; MAX_LOCALS],
    pub(super) spec_expr: u16,
    pub(super) flow: StepFlow,
}

impl PathState {
    pub(super) fn load_stack(&self, off: i64) -> SymVal {
        let mut i = 0;
        while i < self.stack_count {
            if self.stack[i].offset == off {
                return self.stack[i].val;
            }
            i += 1;
        }
        SymVal::Unknown
    }

    pub(super) fn new(isa: TargetIsa) -> PathState {
        let mut regs = [SymVal::Unknown; 32];
        regs[0] = SymVal::Unknown;
        regs[2] = SymVal::StackPtr(0);
        let saved: &[usize] = match isa {
            TargetIsa::Cheriot => &CALLEE_SAVED_RV32E,
            TargetIsa::Rv64Imc | TargetIsa::Rv64Imcy => &CALLEE_SAVED_RV64,
        };
        let mut i = 0;
        while i < saved.len() {
            let r = saved[i];
            regs[r] = SymVal::CalleeSaved(r as u8);
            i += 1;
        }
        PathState {
            pc: 0,
            steps: 0,
            regs,
            stack: [StackSlot {
                offset: 0,
                val: SymVal::Unknown,
            }; MAX_STACK_SLOTS],
            stack_count: 0,
            hyps: [0u16; MAX_HYPS],
            hyp_count: 0,
        }
    }

    pub(super) fn promote_sext32(&mut self, exprs: &Exprs, e: u16) {
        let mut i = 1;
        while i < 32 {
            if let SymVal::Sext32(s) = self.regs[i]
                && exprs.same(s, e)
            {
                self.regs[i] = SymVal::Expr(e);
            }
            i += 1;
        }
        let mut k = 0;
        while k < self.stack_count {
            if let SymVal::Sext32(s) = self.stack[k].val
                && exprs.same(s, e)
            {
                self.stack[k].val = SymVal::Expr(e);
            }
            k += 1;
        }
    }

    pub(super) fn push_hyp(&mut self, h: u16) -> Result<(), Reject> {
        if self.hyp_count >= MAX_HYPS {
            return Err(Reject::CapacityExceeded);
        }
        self.hyps[self.hyp_count] = h;
        self.hyp_count += 1;
        Ok(())
    }

    pub(super) fn set_reg(&mut self, rd: usize, val: SymVal) {
        if rd != 0 && rd < 32 {
            self.regs[rd] = val;
        }
    }

    pub(super) fn store_stack(&mut self, off: i64, val: SymVal) -> Result<(), Reject> {
        let mut i = 0;
        while i < self.stack_count {
            if self.stack[i].offset == off {
                self.stack[i].val = val;
                return Ok(());
            }
            i += 1;
        }
        if self.stack_count >= MAX_STACK_SLOTS {
            return Err(Reject::CapacityExceeded);
        }
        self.stack[self.stack_count] = StackSlot { offset: off, val };
        self.stack_count += 1;
        Ok(())
    }
}

pub(super) fn required_cap_perms(isa: TargetIsa, access: CapAccess) -> Option<u64> {
    match isa {
        TargetIsa::Rv64Imcy => Some(match access {
            CapAccess::Load => PERM_RVY_READ,
            CapAccess::Store => PERM_RVY_WRITE,
            CapAccess::LoadCap => PERM_RVY_READ | PERM_RVY_CAP,
            CapAccess::StoreCap => PERM_RVY_WRITE | PERM_RVY_CAP,
        }),
        TargetIsa::Cheriot => Some(match access {
            CapAccess::Load => PERM_CHERIOT_LOAD,
            CapAccess::Store => PERM_CHERIOT_STORE,
            CapAccess::LoadCap => PERM_CHERIOT_LOAD | PERM_CHERIOT_CAP,
            CapAccess::StoreCap => PERM_CHERIOT_STORE | PERM_CHERIOT_CAP,
        }),
        TargetIsa::Rv64Imc => None,
    }
}

pub(super) fn sym_to_expr(v: SymVal) -> Option<u16> {
    match v {
        SymVal::Expr(e) => Some(e),
        _ => None,
    }
}

pub(super) fn sym_val_expr(v: SymVal) -> Option<u16> {
    match v {
        SymVal::Expr(e) => Some(e),
        SymVal::Sext32(e) => Some(e),
        _ => None,
    }
}

pub(super) fn sym_val_mentions_var(exprs: &Exprs, v: SymVal, vid: u16) -> bool {
    match v {
        SymVal::Expr(e) | SymVal::Sext32(e) => exprs.mentions_var(e, vid),
        SymVal::BoolCmp(_, a, b) => exprs.mentions_var(a, vid) || exprs.mentions_var(b, vid),
        SymVal::Cap(c) => {
            exprs.mentions_var(c.addr, vid)
                || exprs.mentions_var(c.base, vid)
                || exprs.mentions_var(c.top, vid)
                || (c.perms != crate::expr::NO_EXPR && exprs.mentions_var(c.perms, vid))
        }
        SymVal::Unknown | SymVal::StackPtr(_) | SymVal::CalleeSaved(_) | SymVal::PcVal(_) => false,
    }
}
