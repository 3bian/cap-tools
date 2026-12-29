// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::capability::cheriot::Capability as CheriotCap;
use crate::capability::y::{Capability as YCap, POINTER_MODE_BIT, PointerMode};

use super::EvalCtx;
use super::MAX_ARGS;
use super::MAX_DEPTH;
use super::MAX_LOCALS;
use super::MAX_NODES;
use super::MAX_RULES;
use super::Parser;
use super::RefState;
use super::SEMANTICS_TABLE;
use super::SemError;
use super::SemKeyword;
use super::SemNode;
use super::SemOp;
use super::SemRule;
use super::SemSection;
use super::StepTrap;
use super::Val;
use super::as_bool;
use super::as_ch;
use super::as_int;
use super::as_keyword;
use super::as_y;
use super::ch_check_auth;
use super::ch_loaded_strip;
use super::ch_stored_strip;
use super::expect_arity;
use super::normalize_xlen;
use super::y_check_auth;
use super::y_clear_perms;
use super::y_decode_bnds_uimm9;
use super::y_loaded_strip;
use super::y_saturated;
use super::y_set_bounds;
use super::y_set_bounds_round_down;
use super::y_stored_strip;

pub struct SemanticsTable {
    pub(super) rules: [SemRule; MAX_RULES],
    pub(super) rule_count: usize,
    pub(super) nodes: [SemNode; MAX_NODES],
    pub(super) node_count: usize,
}

impl SemanticsTable {
    pub const fn empty() -> SemanticsTable {
        SemanticsTable {
            rules: [SemRule::empty(); MAX_RULES],
            rule_count: 0,
            nodes: [SemNode::Int(0); MAX_NODES],
            node_count: 0,
        }
    }

    pub fn eval_rule(
        &self,
        rule: &SemRule,
        state: &mut RefState,
        operands: &[i64],
        insn_len: u64,
    ) -> Result<(), StepTrap> {
        let mut ctx = EvalCtx {
            section: rule.section,
            state,
            operands,
            locals: [Val::Unit; MAX_LOCALS],
            pc_written: false,
        };
        let _ = self.eval_node(rule.body, &mut ctx, 0)?;
        if !ctx.pc_written {
            let next = normalize_xlen(ctx.state.pc.wrapping_add(insn_len), ctx.state.xlen);
            ctx.state.pc = next;
            match rule.section {
                SemSection::Rvy => {
                    ctx.state.y_pcc = ctx.state.y_pcc.set_address_checked(next, false);
                }
                SemSection::Cheriot => {
                    ctx.state.ch_pcc = ctx.state.ch_pcc.set_address_checked(next as u32);
                }
                SemSection::Rv64Imc => {}
            }
        }
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.rule_count
    }

    pub fn load_builtin() -> Result<SemanticsTable, SemError> {
        SemanticsTable::parse(SEMANTICS_TABLE)
    }

    pub fn lookup(&self, sec: SemSection, mnemonic: &[u8]) -> Option<&SemRule> {
        let mut i = 0;
        while i < self.rule_count {
            let r = &self.rules[i];
            if r.section == sec && r.name.get() == mnemonic {
                return Some(r);
            }
            i += 1;
        }
        None
    }

    pub fn lookup_any(&self, mnemonic: &[u8], cap_sec: Option<SemSection>) -> Option<&SemRule> {
        if let Some(sec) = cap_sec
            && let Some(rule) = self.lookup(sec, mnemonic)
        {
            return Some(rule);
        }
        self.lookup(SemSection::Rv64Imc, mnemonic)
    }

    pub fn node(&self, idx: u16) -> &SemNode {
        &self.nodes[idx as usize]
    }

    pub fn node_count(&self) -> usize {
        self.node_count
    }

    pub fn parse(src: &[u8]) -> Result<SemanticsTable, SemError> {
        let mut table = SemanticsTable::empty();
        let mut parser = Parser { src, pos: 0 };
        parser.parse_file(&mut table)?;
        Ok(table)
    }

    pub fn rule(&self, idx: usize) -> &SemRule {
        &self.rules[idx]
    }

    pub fn section_count(&self, sec: SemSection) -> usize {
        let mut count = 0;
        let mut i = 0;
        while i < self.rule_count {
            if self.rules[i].section == sec {
                count += 1;
            }
            i += 1;
        }
        count
    }

    pub(super) fn alloc_node(&mut self, node: SemNode) -> Result<u16, SemError> {
        if self.node_count >= MAX_NODES {
            return Err(SemError::TooManyNodes);
        }
        let idx = self.node_count as u16;
        self.nodes[self.node_count] = node;
        self.node_count += 1;
        Ok(idx)
    }
}

impl SemanticsTable {
    pub(super) fn eval_arg(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        self.eval_node(args[idx], ctx, depth + 1)
    }

    pub(super) fn eval_arg_ch(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<CheriotCap, StepTrap> {
        as_ch(self.eval_arg(args, idx, ctx, depth)?)
    }

    pub(super) fn eval_arg_int(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<u64, StepTrap> {
        as_int(self.eval_arg(args, idx, ctx, depth)?)
    }

    pub(super) fn eval_arg_y(
        &self,
        args: &[u16; MAX_ARGS],
        idx: usize,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<YCap, StepTrap> {
        as_y(self.eval_arg(args, idx, ctx, depth)?)
    }

    #[allow(clippy::manual_checked_ops)]
    pub(super) fn eval_call(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::Reg => {
                expect_arity(count, 1)?;
                let r = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                Ok(Val::Int(ctx.state.read_x(r)))
            }
            SemOp::Set => {
                expect_arity(count, 2)?;
                let rd = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                let v = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_x(rd, v);
                Ok(Val::Unit)
            }
            SemOp::Creg => {
                expect_arity(count, 1)?;
                let r = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                match ctx.section {
                    SemSection::Rvy => Ok(Val::YCap(ctx.state.read_y_reg(r))),
                    SemSection::Cheriot => Ok(Val::ChCap(ctx.state.read_ch_reg(r))),
                    SemSection::Rv64Imc => Err(StepTrap::TypeError),
                }
            }
            SemOp::Cset => {
                expect_arity(count, 2)?;
                let cd = self.eval_arg_int(args, 0, ctx, depth)? as usize;
                let v = self.eval_arg(args, 1, ctx, depth)?;
                match v {
                    Val::YCap(cap) => ctx.state.write_y_reg(cd, cap),
                    Val::ChCap(cap) => ctx.state.write_ch_reg(cd, cap),
                    _ => return Err(StepTrap::TypeError),
                }
                Ok(Val::Unit)
            }
            SemOp::SetPc => {
                expect_arity(count, 1)?;
                let target = self.eval_arg_int(args, 0, ctx, depth)?;
                ctx.state.pc = normalize_xlen(target, ctx.state.xlen);
                ctx.pc_written = true;
                Ok(Val::Unit)
            }
            SemOp::SetPcc => {
                expect_arity(count, 1)?;
                let v = self.eval_arg(args, 0, ctx, depth)?;
                match v {
                    Val::YCap(cap) => {
                        ctx.state.y_pcc = cap;
                        ctx.state.pc = cap.address;
                        ctx.pc_written = true;
                        Ok(Val::Unit)
                    }
                    Val::ChCap(cap) => {
                        ctx.state.ch_pcc = cap;
                        ctx.state.pc = u64::from(cap.address);
                        ctx.pc_written = true;
                        Ok(Val::Unit)
                    }
                    _ => Err(StepTrap::TypeError),
                }
            }
            SemOp::SetPtrMode => {
                expect_arity(count, 1)?;
                let kw = as_keyword(self.eval_arg(args, 0, ctx, depth)?)?;
                let mode = match kw {
                    SemKeyword::Cap => PointerMode::Capability,
                    SemKeyword::Int => PointerMode::Integer,
                    _ => return Err(StepTrap::TypeError),
                };
                let pcc = ctx.state.current_y_pcc();
                if pcc.mode() != mode {
                    ctx.state.y_pcc = pcc.with_mode(mode);
                }
                Ok(Val::Unit)
            }
            SemOp::Nop => {
                expect_arity(count, 0)?;
                Ok(Val::Unit)
            }
            SemOp::Fence => {
                expect_arity(count, 3)?;
                let _ = self.eval_arg_int(args, 0, ctx, depth)?;
                let _ = self.eval_arg_int(args, 1, ctx, depth)?;
                let _ = self.eval_arg_int(args, 2, ctx, depth)?;
                Ok(Val::Unit)
            }
            SemOp::Trap => {
                expect_arity(count, 1)?;
                let kw = as_keyword(self.eval_arg(args, 0, ctx, depth)?)?;
                match kw {
                    SemKeyword::Ecall => Err(StepTrap::Ecall),
                    SemKeyword::Ebreak => Err(StepTrap::Ebreak),
                    _ => Err(StepTrap::IllegalInstruction),
                }
            }

            SemOp::Add64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_add(b)))
            }
            SemOp::Sub64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_sub(b)))
            }
            SemOp::Xor64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a ^ b))
            }
            SemOp::Or64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a | b))
            }
            SemOp::And64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a & b))
            }
            SemOp::Sll64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_shl((b & 0x3f) as u32)))
            }
            SemOp::Srl64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_shr((b & 0x3f) as u32)))
            }
            SemOp::Sra64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(
                    ((a as i64).wrapping_shr((b & 0x3f) as u32)) as u64,
                ))
            }
            SemOp::Add32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_add(b))))
            }
            SemOp::Sub32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_sub(b))))
            }
            SemOp::And32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a & b)))
            }
            SemOp::Sll32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_shl(b & 0x1f))))
            }
            SemOp::Srl32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_shr(b & 0x1f))))
            }
            SemOp::Sra32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_shr(b & 0x1f) as u32)))
            }
            SemOp::Slt => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Int(u64::from(a < b)))
            }
            SemOp::Sltu => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(a < b)))
            }
            SemOp::Eq64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a == b))
            }
            SemOp::Ne64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a != b))
            }
            SemOp::Lt64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Bool(a < b))
            }
            SemOp::Ge64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Bool(a >= b))
            }
            SemOp::Lt64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a < b))
            }
            SemOp::Ge64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Bool(a >= b))
            }
            SemOp::Sext8 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int((a as i8 as i64) as u64))
            }
            SemOp::Sext16 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int((a as i16 as i64) as u64))
            }
            SemOp::Sext32 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int((a as i32 as i64) as u64))
            }
            SemOp::Zext8 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(a & 0xff))
            }
            SemOp::Zext16 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(a & 0xffff))
            }
            SemOp::Zext32 => {
                expect_arity(count, 1)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(a & 0xffff_ffff))
            }

            _ => self.eval_call_mul_mem(op, args, count, ctx, depth),
        }
    }

    pub(super) fn eval_call_cap_y(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CapIncAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let delta = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(cap.increment_address(delta)))
            }
            SemOp::CapSetAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let addr = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(cap.set_address_checked(addr, false)))
            }
            SemOp::CapAddr => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.address))
            }
            SemOp::CapSetBoundsExact => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_set_bounds(cap, len, true)))
            }
            SemOp::CapDecodeBndsUimm9 => {
                expect_arity(count, 1)?;
                let uimm9 = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(y_decode_bnds_uimm9(uimm9)))
            }
            SemOp::CapSetBoundsRound => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_set_bounds(cap, len, false)))
            }
            SemOp::CapSetBoundsRoundDown => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_set_bounds_round_down(cap, len)))
            }
            SemOp::CapReprMask => {
                expect_arity(count, 1)?;
                let len = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(YCap::representable_mask(len)))
            }
            SemOp::CapClearPerms => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let mask = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::YCap(y_clear_perms(cap, mask)))
            }
            SemOp::CapFromParts => {
                expect_arity(count, 3)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let meta = self.eval_arg_int(args, 1, ctx, depth)?;
                let tag = as_bool(self.eval_arg(args, 2, ctx, depth)?)?;
                Ok(Val::YCap(YCap::from_parts(tag, meta, addr)))
            }
            SemOp::CapSealEntry => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let sealed = cap
                    .cleared_if(cap.is_sealed() || cap.is_malformed())
                    .sealed();
                Ok(Val::YCap(sealed))
            }
            SemOp::CapUnsealSentry => {
                expect_arity(count, 2)?;
                let authority = self.eval_arg_y(args, 0, ctx, depth)?;
                let source = self.eval_arg_y(args, 1, ctx, depth)?;
                let unsealed = source.unsealed();
                let tag = authority.tag
                    && unsealed.tag
                    && !authority.is_sealed()
                    && source.is_sealed()
                    && unsealed.is_subset_of(&authority);
                let mut result = unsealed;
                result.tag = tag;
                Ok(Val::YCap(result))
            }
            SemOp::CapBuild => {
                expect_arity(count, 2)?;
                let authority = self.eval_arg_y(args, 0, ctx, depth)?;
                let source = self.eval_arg_y(args, 1, ctx, depth)?;
                let reserved_mode = !ctx.state.zyhybrid && source.metadata & POINTER_MODE_BIT != 0;
                let tag = authority.tag
                    && !authority.is_sealed()
                    && source.is_subset_of(&authority)
                    && !reserved_mode;
                let mut result = source;
                result.tag = tag;
                Ok(Val::YCap(result))
            }
            SemOp::CapSetMode => {
                expect_arity(count, 2)?;
                let source = self.eval_arg_y(args, 0, ctx, depth)?;
                let mode_bit = self.eval_arg_int(args, 1, ctx, depth)?;
                let mode = if mode_bit & 1 == 1 {
                    PointerMode::Integer
                } else {
                    PointerMode::Capability
                };
                let condition = source.is_sealed() || source.is_malformed();
                let source = source.cleared_if(condition);
                let changed = if source.permissions().execute && !condition {
                    source.with_mode(mode)
                } else {
                    source
                };
                Ok(Val::YCap(changed))
            }
            _ => self.eval_call_cap_y_mem(op, args, count, ctx, depth),
        }
    }

    pub(super) fn eval_call_cap_y_mem(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CapBase => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.base()))
            }
            SemOp::CapPerms => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.packed_permissions()))
            }
            SemOp::CapTop => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(y_saturated(cap.top())))
            }
            SemOp::CapLen => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(y_saturated(cap.length())))
            }
            SemOp::CapTag => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.tag)))
            }
            SemOp::CapType => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.is_sealed())))
            }
            SemOp::CapMode => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.mode() == PointerMode::Integer)))
            }
            SemOp::CapHigh => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_y(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.metadata))
            }
            SemOp::CapEqExact => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_y(args, 0, ctx, depth)?;
                let b = self.eval_arg_y(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(a == b)))
            }
            SemOp::CapSubset => {
                expect_arity(count, 2)?;
                let first = self.eval_arg_y(args, 0, ctx, depth)?;
                let second = self.eval_arg_y(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(
                    first.tag == second.tag && second.is_subset_of(&first),
                )))
            }
            SemOp::LoadCapY => {
                expect_arity(count, 2)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let addr = auth.address.wrapping_add(imm);
                y_check_auth(auth, addr, true, false)?;
                let loaded = ctx.state.read_mem_y(addr)?;
                Ok(Val::YCap(y_loaded_strip(loaded, auth)))
            }
            SemOp::StoreCapY => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let val = self.eval_arg_y(args, 2, ctx, depth)?;
                let addr = auth.address.wrapping_add(imm);
                y_check_auth(auth, addr, false, true)?;
                let stored = y_stored_strip(val, auth);
                ctx.state.write_mem_y(addr, stored)?;
                Ok(Val::Unit)
            }
            SemOp::LrCapY => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 1, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 2, ctx, depth)?;
                let addr = auth.address;
                y_check_auth(auth, addr, true, false)?;
                let loaded = ctx.state.read_mem_y(addr)?;
                ctx.state.reservation = Some(addr >> 4);
                Ok(Val::YCap(y_loaded_strip(loaded, auth)))
            }
            SemOp::ScCapY => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let val = self.eval_arg_y(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                y_check_auth(auth, addr, false, true)?;
                let reserved = ctx.state.reservation == Some(addr >> 4);
                ctx.state.reservation = None;
                if !reserved {
                    return Ok(Val::Int(1));
                }
                let stored = y_stored_strip(val, auth);
                ctx.state.write_mem_y(addr, stored)?;
                Ok(Val::Int(0))
            }
            SemOp::AmoswapCapY => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_y(args, 0, ctx, depth)?;
                let val = self.eval_arg_y(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                y_check_auth(auth, addr, true, true)?;
                let loaded = ctx.state.read_mem_y(addr)?;
                let stored = y_stored_strip(val, auth);
                ctx.state.write_mem_y(addr, stored)?;
                Ok(Val::YCap(y_loaded_strip(loaded, auth)))
            }
            SemOp::CapJumpRel => {
                expect_arity(count, 2)?;
                let pcc = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let target = pcc.address.wrapping_add(imm);
                if target & 1 != 0 {
                    return Err(StepTrap::Misaligned(target));
                }
                Ok(Val::YCap(pcc.set_address_checked(target, false)))
            }
            SemOp::CapJumpInd => {
                expect_arity(count, 2)?;
                let target_cap = self.eval_arg_y(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)?;
                let target = target_cap.address.wrapping_add(imm) & !1;
                let next = if imm == 0 && target_cap.address & 1 == 0 {
                    target_cap.unsealed()
                } else {
                    target_cap
                };
                Ok(Val::YCap(next.set_address_checked(target, false)))
            }

            _ => self.eval_call_cheriot(op, args, count, ctx, depth),
        }
    }

    pub(super) fn eval_call_cheriot(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CheriotPerms => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.permissions())))
            }
            SemOp::CheriotOtype => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.object_type)))
            }
            SemOp::CheriotBase => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.base()))
            }
            SemOp::CheriotLen => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.length().min(0xffff_ffff)))
            }
            SemOp::CheriotTag => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.tag)))
            }
            SemOp::CheriotAddr => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(cap.address)))
            }
            SemOp::CheriotHigh => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.metadata()))
            }
            SemOp::CheriotTop => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::Int(cap.top().min(0xffff_ffff)))
            }
            SemOp::CheriotSubset => {
                expect_arity(count, 2)?;
                let outer = self.eval_arg_ch(args, 0, ctx, depth)?;
                let inner = self.eval_arg_ch(args, 1, ctx, depth)?;
                let outer_bounds = outer.bounds();
                let inner_bounds = inner.bounds();
                let subset = outer.tag == inner.tag
                    && inner_bounds.base >= outer_bounds.base
                    && inner_bounds.top <= outer_bounds.top
                    && inner.permissions() & outer.permissions() == inner.permissions();
                Ok(Val::Int(u64::from(subset)))
            }
            SemOp::CheriotEqExact => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_ch(args, 0, ctx, depth)?;
                let b = self.eval_arg_ch(args, 1, ctx, depth)?;
                Ok(Val::Int(u64::from(
                    a.tag == b.tag && a.encode() == b.encode(),
                )))
            }
            SemOp::CheriotClearTag => {
                expect_arity(count, 1)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                Ok(Val::ChCap(cap.cleared_if(true)))
            }
            SemOp::CheriotSetAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let addr = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = cap.cleared_if(cap.is_sealed()).set_address(addr);
                Ok(Val::ChCap(res.capability.cleared_if(!res.exact)))
            }
            SemOp::CheriotIncAddr => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let delta = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let addr = cap.address.wrapping_add(delta);
                let res = cap.cleared_if(cap.is_sealed()).set_address(addr);
                Ok(Val::ChCap(res.capability.cleared_if(!res.exact)))
            }
            SemOp::CheriotSetHigh => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let high = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::ChCap(CheriotCap::decode(
                    false,
                    (high << 32) | (cap.encode() & 0xffff_ffff),
                )))
            }
            SemOp::CheriotSetBounds => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let in_bounds = cap.in_bounds(cap.address, u64::from(len));
                let res = cap.cleared_if(cap.is_sealed()).set_bounds(cap.address, len);
                Ok(Val::ChCap(res.capability.cleared_if(!in_bounds)))
            }
            SemOp::CheriotSetBoundsExact => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let in_bounds = cap.in_bounds(cap.address, u64::from(len));
                let res = cap.cleared_if(cap.is_sealed()).set_bounds(cap.address, len);
                Ok(Val::ChCap(
                    res.capability.cleared_if(!(in_bounds && res.exact)),
                ))
            }
            SemOp::CheriotSetBoundsRoundDown => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let len = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let in_bounds = cap.in_bounds(cap.address, u64::from(len));
                let changed = cap
                    .cleared_if(cap.is_sealed())
                    .set_bounds_round_down(cap.address, len);
                Ok(Val::ChCap(changed.cleared_if(!in_bounds)))
            }
            SemOp::CheriotReprLen => {
                expect_arity(count, 1)?;
                let len = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(CheriotCap::representable_length(len))))
            }
            SemOp::CheriotReprMask => {
                expect_arity(count, 1)?;
                let len = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(CheriotCap::representable_mask(len))))
            }
            _ => self.eval_call_cheriot_mem(op, args, count, ctx, depth),
        }
    }

    pub(super) fn eval_call_cheriot_mem(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::CheriotAndPerms => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let mask = (self.eval_arg_int(args, 1, ctx, depth)? as u32) & 0xfff;
                let changed = cap
                    .cleared_if(cap.is_sealed() && (mask | 1) != 0xfff)
                    .with_permissions(cap.permissions() & mask);
                Ok(Val::ChCap(changed))
            }
            SemOp::CheriotSeal => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let auth = self.eval_arg_ch(args, 1, ctx, depth)?;
                let otype = auth.address;
                let bounds = auth.bounds();
                let permitted_type = if cap.execute {
                    otype >= 1 && otype <= 7
                } else {
                    otype >= 9 && otype <= 15
                };
                let permitted = auth.tag
                    && !auth.is_sealed()
                    && auth.seal
                    && u64::from(otype) >= bounds.base
                    && u64::from(otype) < bounds.top
                    && permitted_type;
                let changed = cap
                    .cleared_if(cap.is_sealed())
                    .sealed_as(otype & 0xf)
                    .cleared_if(!permitted);
                Ok(Val::ChCap(changed))
            }
            SemOp::CheriotUnseal => {
                expect_arity(count, 2)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let auth = self.eval_arg_ch(args, 1, ctx, depth)?;
                let permitted = auth.tag
                    && cap.is_sealed()
                    && !auth.is_sealed()
                    && auth.in_bounds(cap.object_type, 1)
                    && auth.unseal;
                let mut changed = cap.unsealed();
                changed.global = cap.global && auth.global;
                Ok(Val::ChCap(changed.cleared_if(!permitted)))
            }
            SemOp::CheriotScrRw => {
                expect_arity(count, 3)?;
                let scr = self.eval_arg_int(args, 0, ctx, depth)?;
                let cs1_idx = self.eval_arg_int(args, 1, ctx, depth)?;
                let mut val = self.eval_arg_ch(args, 2, ctx, depth)?;
                if scr < 28 || scr > 31 {
                    return Err(StepTrap::IllegalInstruction);
                }
                if !ctx.state.ch_pcc.access_system_registers {
                    return Err(StepTrap::CapPerm);
                }
                let slot = (scr - 28) as usize;
                let old = ctx.state.ch_scrs[slot];
                if cs1_idx != 0 {
                    match scr {
                        28 => {
                            let invalid = val.address & 3 != 0 || val.is_sealed() || !val.execute;
                            val.address &= !3;
                            ctx.state.ch_scrs[0] = val.cleared_if(invalid);
                        }
                        29 => ctx.state.ch_scrs[1] = val,
                        30 => ctx.state.ch_scrs[2] = val,
                        _ => {
                            let invalid = val.address & 1 != 0 || val.is_sealed() || !val.execute;
                            val.address &= !1;
                            ctx.state.ch_scrs[3] = val.cleared_if(invalid);
                        }
                    }
                }
                Ok(Val::ChCap(old))
            }
            SemOp::CheriotLink => {
                expect_arity(count, 3)?;
                let pcc = self.eval_arg_ch(args, 0, ctx, depth)?;
                let cd_idx = self.eval_arg_int(args, 1, ctx, depth)?;
                let offset = self.eval_arg_int(args, 2, ctx, depth)? as u32;
                let next_addr = pcc.address.wrapping_add(offset);
                let link = pcc.set_address(next_addr).capability;
                if cd_idx == 1 {
                    let otype = if ctx.state.mie { 5 } else { 4 };
                    Ok(Val::ChCap(link.sealed_as(otype)))
                } else {
                    Ok(Val::ChCap(link))
                }
            }
            SemOp::CheriotJumpRel => {
                expect_arity(count, 2)?;
                let pcc = self.eval_arg_ch(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let target = pcc.address.wrapping_add(imm);
                if target & 1 != 0 {
                    return Err(StepTrap::Misaligned(u64::from(target)));
                }
                let mut next = pcc;
                next.address = target;
                Ok(Val::ChCap(next))
            }
            SemOp::CheriotJumpInd => {
                expect_arity(count, 4)?;
                let cap = self.eval_arg_ch(args, 0, ctx, depth)?;
                let cd_idx = self.eval_arg_int(args, 1, ctx, depth)?;
                let cs1_idx = self.eval_arg_int(args, 2, ctx, depth)?;
                let imm = self.eval_arg_int(args, 3, ctx, depth)?;
                let allowed = if cd_idx == 0 && cs1_idx == 1 {
                    cap.backward_sentry()
                } else if cd_idx == 1 {
                    !cap.is_sealed() || cap.forward_sentry()
                } else {
                    !cap.is_sealed() || cap.forward_inherit_sentry()
                };
                if !cap.tag {
                    return Err(StepTrap::CapTag);
                }
                if (cap.is_sealed() && imm != 0) || !allowed {
                    return Err(StepTrap::CapSeal);
                }
                if !cap.execute {
                    return Err(StepTrap::CapPerm);
                }
                match cap.object_type {
                    2 | 4 => ctx.state.mie = false,
                    3 | 5 => ctx.state.mie = true,
                    _ => {}
                }
                let target = cap.address.wrapping_add(imm as u32) & !1;
                let mut next = cap.unsealed();
                next.address = target;
                Ok(Val::ChCap(next))
            }
            SemOp::LoadCapCheriot => {
                expect_arity(count, 2)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let addr = auth.address.wrapping_add(imm);
                ch_check_auth(auth, addr, true, false, false)?;
                let loaded = ctx.state.read_mem_cheriot(u64::from(addr))?;
                Ok(Val::ChCap(ch_loaded_strip(loaded, auth)))
            }
            SemOp::StoreCapCheriot => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let imm = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let val = self.eval_arg_ch(args, 2, ctx, depth)?;
                let addr = auth.address.wrapping_add(imm);
                ch_check_auth(auth, addr, false, true, val.tag)?;
                let stored = ch_stored_strip(val, auth);
                ctx.state.write_mem_cheriot(u64::from(addr), stored)?;
                Ok(Val::Unit)
            }
            SemOp::LrCapCheriot => {
                expect_arity(count, 3)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 1, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 2, ctx, depth)?;
                let addr = auth.address;
                ch_check_auth(auth, addr, true, false, false)?;
                let loaded = ctx.state.read_mem_cheriot(u64::from(addr))?;
                ctx.state.reservation = Some(u64::from(addr) >> 3);
                Ok(Val::ChCap(ch_loaded_strip(loaded, auth)))
            }
            SemOp::ScCapCheriot => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let val = self.eval_arg_ch(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                ch_check_auth(auth, addr, false, true, val.tag)?;
                let reserved = ctx.state.reservation == Some(u64::from(addr) >> 3);
                ctx.state.reservation = None;
                if !reserved {
                    return Ok(Val::Int(1));
                }
                let stored = ch_stored_strip(val, auth);
                ctx.state.write_mem_cheriot(u64::from(addr), stored)?;
                Ok(Val::Int(0))
            }
            SemOp::AmoswapCapCheriot => {
                expect_arity(count, 4)?;
                let auth = self.eval_arg_ch(args, 0, ctx, depth)?;
                let val = self.eval_arg_ch(args, 1, ctx, depth)?;
                let _aq = self.eval_arg_int(args, 2, ctx, depth)?;
                let _rl = self.eval_arg_int(args, 3, ctx, depth)?;
                let addr = auth.address;
                ch_check_auth(auth, addr, true, true, val.tag)?;
                let loaded = ctx.state.read_mem_cheriot(u64::from(addr))?;
                let stored = ch_stored_strip(val, auth);
                ctx.state.write_mem_cheriot(u64::from(addr), stored)?;
                Ok(Val::ChCap(ch_loaded_strip(loaded, auth)))
            }
            _ => Err(StepTrap::IllegalInstruction),
        }
    }

    #[allow(clippy::manual_checked_ops)]
    pub(super) fn eval_call_mul_mem(
        &self,
        op: SemOp,
        args: &[u16; MAX_ARGS],
        count: u8,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        match op {
            SemOp::Mul64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(a.wrapping_mul(b)))
            }
            SemOp::Mulh64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as i64;
                Ok(Val::Int(((i128::from(a) * i128::from(b)) >> 64) as u64))
            }
            SemOp::Mulhsu64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as i64;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(((i128::from(a) * i128::from(b)) >> 64) as u64))
            }
            SemOp::Mulhu64 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                Ok(Val::Int(((u128::from(a) * u128::from(b)) >> 64) as u64))
            }
            SemOp::Div64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 {
                    u64::MAX
                } else {
                    (a as i64).wrapping_div(b as i64) as u64
                };
                Ok(Val::Int(res))
            }
            SemOp::Div64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 { u64::MAX } else { a / b };
                Ok(Val::Int(res))
            }
            SemOp::Rem64s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 {
                    a
                } else {
                    (a as i64).wrapping_rem(b as i64) as u64
                };
                Ok(Val::Int(res))
            }
            SemOp::Rem64u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)?;
                let b = self.eval_arg_int(args, 1, ctx, depth)?;
                let res = if b == 0 { a } else { a % b };
                Ok(Val::Int(res))
            }
            SemOp::Mul32 => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                Ok(Val::Int(u64::from(a.wrapping_mul(b))))
            }
            SemOp::Div32s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 {
                    u32::MAX
                } else if a as i32 == i32::MIN && b as i32 == -1 {
                    i32::MIN as u32
                } else {
                    ((a as i32) / (b as i32)) as u32
                };
                Ok(Val::Int(u64::from(res)))
            }
            SemOp::Div32u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 { u32::MAX } else { a / b };
                Ok(Val::Int(u64::from(res)))
            }
            SemOp::Rem32s => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 {
                    a
                } else if a as i32 == i32::MIN && b as i32 == -1 {
                    0u32
                } else {
                    ((a as i32) % (b as i32)) as u32
                };
                Ok(Val::Int(u64::from(res)))
            }
            SemOp::Rem32u => {
                expect_arity(count, 2)?;
                let a = self.eval_arg_int(args, 0, ctx, depth)? as u32;
                let b = self.eval_arg_int(args, 1, ctx, depth)? as u32;
                let res = if b == 0 { a } else { a % b };
                Ok(Val::Int(u64::from(res)))
            }

            SemOp::Load8 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(ctx.state.read_mem_u8(addr)?)))
            }
            SemOp::Load16 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(ctx.state.read_mem_u16(addr)?)))
            }
            SemOp::Load32 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(u64::from(ctx.state.read_mem_u32(addr)?)))
            }
            SemOp::Load64 => {
                expect_arity(count, 1)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                Ok(Val::Int(ctx.state.read_mem_u64(addr)?))
            }
            SemOp::Store8 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u8(addr, val as u8)?;
                Ok(Val::Unit)
            }
            SemOp::Store16 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u16(addr, val as u16)?;
                Ok(Val::Unit)
            }
            SemOp::Store32 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u32(addr, val as u32)?;
                Ok(Val::Unit)
            }
            SemOp::Store64 => {
                expect_arity(count, 2)?;
                let addr = self.eval_arg_int(args, 0, ctx, depth)?;
                let val = self.eval_arg_int(args, 1, ctx, depth)?;
                ctx.state.write_mem_u64(addr, val)?;
                Ok(Val::Unit)
            }

            _ => self.eval_call_cap_y(op, args, count, ctx, depth),
        }
    }

    pub(super) fn eval_node(
        &self,
        node_idx: u16,
        ctx: &mut EvalCtx<'_>,
        depth: usize,
    ) -> Result<Val, StepTrap> {
        if depth >= MAX_DEPTH {
            return Err(StepTrap::DepthExceeded);
        }
        let node = self.nodes[node_idx as usize];
        match node {
            SemNode::Int(v) => Ok(Val::Int(v)),
            SemNode::Bool(b) => Ok(Val::Bool(b)),
            SemNode::Keyword(kw) => Ok(Val::Keyword(kw)),
            SemNode::Pc => Ok(Val::Int(normalize_xlen(ctx.state.pc, ctx.state.xlen))),
            SemNode::Pcc => match ctx.section {
                SemSection::Rvy => Ok(Val::YCap(ctx.state.current_y_pcc())),
                SemSection::Cheriot => Ok(Val::ChCap(ctx.state.current_ch_pcc())),
                SemSection::Rv64Imc => Err(StepTrap::TypeError),
            },
            SemNode::FixedReg(r) => Ok(Val::Int(u64::from(r))),
            SemNode::Operand(i) => {
                let idx = i as usize;
                let v = if idx < ctx.operands.len() {
                    ctx.operands[idx] as u64
                } else {
                    0
                };
                Ok(Val::Int(v))
            }
            SemNode::Local(slot) => Ok(ctx.locals[slot as usize]),
            SemNode::Let { slot, value, body } => {
                let v = self.eval_node(value, ctx, depth + 1)?;
                let prev = ctx.locals[slot as usize];
                ctx.locals[slot as usize] = v;
                let res = self.eval_node(body, ctx, depth + 1);
                ctx.locals[slot as usize] = prev;
                res
            }
            SemNode::Seq { items, count } => {
                let mut last = Val::Unit;
                let mut i = 0;
                while i < count as usize {
                    last = self.eval_node(items[i], ctx, depth + 1)?;
                    i += 1;
                }
                Ok(last)
            }
            SemNode::When { cond, body } => {
                let c = as_bool(self.eval_node(cond, ctx, depth + 1)?)?;
                if c {
                    self.eval_node(body, ctx, depth + 1)
                } else {
                    Ok(Val::Unit)
                }
            }
            SemNode::Call { op, args, count } => self.eval_call(op, &args, count, ctx, depth),
        }
    }
}
