// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::check::{MAX_HYPS, expect_close, parse_usize, read_token};
use crate::expr::{BvAtoms, CmpOp, ConstVal, Dir, Expr, LinIneq, MAX_LIN_COLS, parse_i128, skip_ws};

use super::Context;
use super::super::reject::Reject;

impl Context {
    pub(super) fn check_bv_lemma(
        &mut self,
        goal: u16,
        src: &[u8],
        pos: &mut usize,
        depth: usize,
    ) -> Result<(), Reject> {
        let kind = read_token(src, pos).ok_or(Reject::Syntax)?;
        let zero = self.exprs.int(0).ok_or(Reject::CapacityExceeded)?;
        let saved = self.hyp_count;

        if kind == b"shl-mul" {
            let x = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k = match self.exprs.eval_const(k_expr) {
                Some(ConstVal::Int(v)) if v >= 0 && v <= 62 => v as u32,
                _ => return Err(Reject::BadGoal),
            };
            let ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, x, zero))
                .ok_or(Reject::CapacityExceeded)?;
            self.check_step(ge0, src, pos, depth + 1)?;
            let pow = self.exprs.int(1i128 << k).ok_or(Reject::CapacityExceeded)?;
            let lhs = self
                .exprs
                .add(Expr::Shl(x, k_expr))
                .ok_or(Reject::CapacityExceeded)?;
            let rhs = self
                .exprs
                .add(Expr::Mul(x, pow))
                .ok_or(Reject::CapacityExceeded)?;
            let eq = self
                .exprs
                .add(Expr::Cmp(CmpOp::Eq, lhs, rhs))
                .ok_or(Reject::CapacityExceeded)?;
            self.push_hyp(eq)?;
        } else if kind == b"shr-div" {
            let x = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k = match self.exprs.eval_const(k_expr) {
                Some(ConstVal::Int(v)) if v >= 0 && v <= 62 => v as u32,
                _ => return Err(Reject::BadGoal),
            };
            let ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, x, zero))
                .ok_or(Reject::CapacityExceeded)?;
            self.check_step(ge0, src, pos, depth + 1)?;
            let pow = self.exprs.int(1i128 << k).ok_or(Reject::CapacityExceeded)?;
            let one = self.exprs.int(1).ok_or(Reject::CapacityExceeded)?;
            let q = self
                .exprs
                .add(Expr::Shr(x, k_expr))
                .ok_or(Reject::CapacityExceeded)?;
            let q_ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, q, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let lo = self
                .exprs
                .add(Expr::Mul(q, pow))
                .ok_or(Reject::CapacityExceeded)?;
            let lo_le = self
                .exprs
                .add(Expr::Cmp(CmpOp::Le, lo, x))
                .ok_or(Reject::CapacityExceeded)?;
            let q1 = self
                .exprs
                .add(Expr::Add(q, one))
                .ok_or(Reject::CapacityExceeded)?;
            let hi = self
                .exprs
                .add(Expr::Mul(q1, pow))
                .ok_or(Reject::CapacityExceeded)?;
            let x_lt = self
                .exprs
                .add(Expr::Cmp(CmpOp::Lt, x, hi))
                .ok_or(Reject::CapacityExceeded)?;
            self.push_hyp(q_ge0)?;
            self.push_hyp(lo_le)?;
            self.push_hyp(x_lt)?;
        } else if kind == b"and-mask" || kind == b"and-mask-any" {
            let x = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let m_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let m = match self.exprs.eval_const(m_expr) {
                Some(ConstVal::Int(v)) if v >= 0 && v <= i64::MAX as i128 => v,
                _ => return Err(Reject::BadGoal),
            };
            let _ = m;
            if kind == b"and-mask" {
                let ge0 = self
                    .exprs
                    .add(Expr::Cmp(CmpOp::Ge, x, zero))
                    .ok_or(Reject::CapacityExceeded)?;
                self.check_step(ge0, src, pos, depth + 1)?;
            }
            let masked = self
                .exprs
                .add(Expr::BitAnd(x, m_expr))
                .ok_or(Reject::CapacityExceeded)?;
            let m_ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, masked, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let m_le = self
                .exprs
                .add(Expr::Cmp(CmpOp::Le, masked, m_expr))
                .ok_or(Reject::CapacityExceeded)?;
            self.push_hyp(m_ge0)?;
            self.push_hyp(m_le)?;
            if kind == b"and-mask" {
                let m_le_x = self
                    .exprs
                    .add(Expr::Cmp(CmpOp::Le, masked, x))
                    .ok_or(Reject::CapacityExceeded)?;
                self.push_hyp(m_le_x)?;
            }
        } else if kind == b"align-down" {
            let x = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k = match self.exprs.eval_const(k_expr) {
                Some(ConstVal::Int(v)) if v >= 1 && v <= 62 => v as u32,
                _ => return Err(Reject::BadGoal),
            };
            let ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, x, zero))
                .ok_or(Reject::CapacityExceeded)?;
            self.check_step(ge0, src, pos, depth + 1)?;
            let step = 1i128 << k;
            let mask_expr = self.exprs.int(-step).ok_or(Reject::CapacityExceeded)?;
            let rem_max = self.exprs.int(step - 1).ok_or(Reject::CapacityExceeded)?;
            let aligned = self
                .exprs
                .add(Expr::BitAnd(x, mask_expr))
                .ok_or(Reject::CapacityExceeded)?;
            let a_ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, aligned, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let a_le_x = self
                .exprs
                .add(Expr::Cmp(CmpOp::Le, aligned, x))
                .ok_or(Reject::CapacityExceeded)?;
            let x_minus = self
                .exprs
                .add(Expr::Sub(x, rem_max))
                .ok_or(Reject::CapacityExceeded)?;
            let lb = self
                .exprs
                .add(Expr::Cmp(CmpOp::Le, x_minus, aligned))
                .ok_or(Reject::CapacityExceeded)?;
            self.push_hyp(a_ge0)?;
            self.push_hyp(a_le_x)?;
            self.push_hyp(lb)?;
        } else if kind == b"or-bound" {
            let x = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let y = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let w_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let w = match self.exprs.eval_const(w_expr) {
                Some(ConstVal::Int(v)) if v >= 1 && v <= 62 => v as u32,
                _ => return Err(Reject::BadGoal),
            };
            let lim = self.exprs.int(1i128 << w).ok_or(Reject::CapacityExceeded)?;
            let x_ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, x, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let x_lt = self
                .exprs
                .add(Expr::Cmp(CmpOp::Lt, x, lim))
                .ok_or(Reject::CapacityExceeded)?;
            let y_ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, y, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let y_lt = self
                .exprs
                .add(Expr::Cmp(CmpOp::Lt, y, lim))
                .ok_or(Reject::CapacityExceeded)?;
            self.check_step(x_ge0, src, pos, depth + 1)?;
            self.check_step(x_lt, src, pos, depth + 1)?;
            self.check_step(y_ge0, src, pos, depth + 1)?;
            self.check_step(y_lt, src, pos, depth + 1)?;
            let ored = self
                .exprs
                .add(Expr::BitOr(x, y))
                .ok_or(Reject::CapacityExceeded)?;
            let o_ge0 = self
                .exprs
                .add(Expr::Cmp(CmpOp::Ge, ored, zero))
                .ok_or(Reject::CapacityExceeded)?;
            let o_lt = self
                .exprs
                .add(Expr::Cmp(CmpOp::Lt, ored, lim))
                .ok_or(Reject::CapacityExceeded)?;
            self.push_hyp(o_ge0)?;
            self.push_hyp(o_lt)?;
        } else if kind == b"aligned-step" {
            let base = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let idx = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let k = match self.exprs.eval_const(k_expr) {
                Some(ConstVal::Int(v)) if v >= 1 && v <= 16 => v as u32,
                _ => return Err(Reject::BadGoal),
            };
            let step = 1i128 << k;
            let mask_expr = self.exprs.int(step - 1).ok_or(Reject::CapacityExceeded)?;
            let base_rem = self
                .exprs
                .add(Expr::BitAnd(base, mask_expr))
                .ok_or(Reject::CapacityExceeded)?;
            let base_al = self
                .exprs
                .add(Expr::Cmp(CmpOp::Eq, base_rem, zero))
                .ok_or(Reject::CapacityExceeded)?;
            self.check_step(base_al, src, pos, depth + 1)?;
            let step_expr = self.exprs.int(step).ok_or(Reject::CapacityExceeded)?;
            let off = self
                .exprs
                .add(Expr::Mul(idx, step_expr))
                .ok_or(Reject::CapacityExceeded)?;
            let addr = self
                .exprs
                .add(Expr::Add(base, off))
                .ok_or(Reject::CapacityExceeded)?;
            let addr_rem = self
                .exprs
                .add(Expr::BitAnd(addr, mask_expr))
                .ok_or(Reject::CapacityExceeded)?;
            let addr_al = self
                .exprs
                .add(Expr::Cmp(CmpOp::Eq, addr_rem, zero))
                .ok_or(Reject::CapacityExceeded)?;
            self.push_hyp(addr_al)?;
        } else {
            return Err(Reject::UnknownRule);
        }

        let r = self.check_step(goal, src, pos, depth + 1);
        self.hyp_count = saved;
        r?;
        expect_close(src, pos)?;
        Ok(())
    }

    pub(super) fn check_farkas(&mut self, goal: u16, src: &[u8], pos: &mut usize) -> Result<(), Reject> {
        skip_ws(src, pos);
        if *pos >= src.len() || src[*pos] != b'[' {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let mut acc = LinIneq::zero();
        let mut atoms = BvAtoms::new();

        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return Err(Reject::Syntax);
            }
            if src[*pos] == b']' {
                *pos += 1;
                break;
            }
            if src[*pos] != b'(' {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            let idx_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let idx = parse_usize(idx_tok).ok_or(Reject::BadIndex)?;
            if idx >= self.hyp_count {
                return Err(Reject::BadIndex);
            }
            let second = read_token(src, pos).ok_or(Reject::Syntax)?;
            let (dir, w_tok) = if second == b":le" {
                (Dir::EqLe, read_token(src, pos).ok_or(Reject::Syntax)?)
            } else if second == b":ge" {
                (Dir::EqGe, read_token(src, pos).ok_or(Reject::Syntax)?)
            } else {
                (Dir::Normal, second)
            };
            expect_close(src, pos)?;
            let weight = parse_i128(w_tok).ok_or(Reject::BadWeight)?;
            if weight < 0 {
                return Err(Reject::BadWeight);
            }
            let ineq = self
                .exprs
                .to_ineq_with_atoms(self.hyps[idx], false, dir, &mut atoms, true)
                .ok_or(Reject::NotLinear)?;
            if !acc.add_scaled(&ineq, weight, MAX_LIN_COLS) {
                return Err(Reject::Overflow);
            }
        }

        let g_first = read_token(src, pos).ok_or(Reject::Syntax)?;
        let (g_dir, g_wtok) = if g_first == b":le" {
            (Dir::EqLe, read_token(src, pos).ok_or(Reject::Syntax)?)
        } else if g_first == b":ge" {
            (Dir::EqGe, read_token(src, pos).ok_or(Reject::Syntax)?)
        } else {
            (Dir::Normal, g_first)
        };
        expect_close(src, pos)?;

        let goal_weight = parse_i128(g_wtok).ok_or(Reject::BadWeight)?;
        if goal_weight < 0 {
            return Err(Reject::BadWeight);
        }
        if goal_weight > 0 {
            let neg_goal = self
                .exprs
                .to_ineq_with_atoms(goal, true, g_dir, &mut atoms, true)
                .ok_or(Reject::NotLinear)?;
            if !acc.add_scaled(&neg_goal, goal_weight, MAX_LIN_COLS) {
                return Err(Reject::Overflow);
            }
        }

        let cols = atoms.col_count(self.exprs.var_count);
        if acc.is_contradiction(cols) {
            Ok(())
        } else {
            Err(Reject::NotContradiction)
        }
    }

    pub(super) fn check_loop_induct(
        &mut self,
        goal: u16,
        src: &[u8],
        pos: &mut usize,
        depth: usize,
    ) -> Result<(), Reject> {
        skip_ws(src, pos);
        if *pos >= src.len() || src[*pos] != b'[' {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        const MAX_LOOP_VARS: usize = 16;
        let mut vars = [0u16; MAX_LOOP_VARS];
        let mut inits = [0u16; MAX_LOOP_VARS];
        let mut nexts = [0u16; MAX_LOOP_VARS];
        let mut vcount = 0usize;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return Err(Reject::Syntax);
            }
            if src[*pos] == b']' {
                *pos += 1;
                break;
            }
            if src[*pos] != b'(' || vcount >= MAX_LOOP_VARS {
                return Err(Reject::Syntax);
            }
            *pos += 1;
            let v_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let var_id = match self.exprs.get(v_expr) {
                Some(Expr::Var(id)) => id,
                _ => return Err(Reject::Syntax),
            };
            let mut dup = 0;
            while dup < vcount {
                if vars[dup] == var_id {
                    return Err(Reject::Syntax);
                }
                dup += 1;
            }
            let init_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let next_expr = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            expect_close(src, pos)?;
            vars[vcount] = var_id;
            inits[vcount] = init_expr;
            nexts[vcount] = next_expr;
            vcount += 1;
        }
        let cond = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
        let inv = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;

        let inv_base = self
            .exprs
            .subst_vars(inv, &vars[..vcount], &inits[..vcount])
            .ok_or(Reject::CapacityExceeded)?;
        self.check_step(inv_base, src, pos, depth + 1)?;

        let saved_hyps = self.hyps;
        let saved_count = self.hyp_count;
        let mut frame = [0u16; MAX_HYPS];
        let mut frame_count = 0usize;
        let mut h = 0;
        while h < saved_count {
            let mut mentions = false;
            let mut k = 0;
            while k < vcount {
                if self.exprs.mentions_var(saved_hyps[h], vars[k]) {
                    mentions = true;
                    break;
                }
                k += 1;
            }
            if !mentions {
                frame[frame_count] = saved_hyps[h];
                frame_count += 1;
            }
            h += 1;
        }

        let inv_next = self
            .exprs
            .subst_vars(inv, &vars[..vcount], &nexts[..vcount])
            .ok_or(Reject::CapacityExceeded)?;
        self.hyps = frame;
        self.hyp_count = frame_count;
        self.push_hyp(inv)?;
        self.push_hyp(cond)?;
        let r_step = self.check_step(inv_next, src, pos, depth + 1);
        self.hyps = saved_hyps;
        self.hyp_count = saved_count;
        r_step?;

        let not_cond = self
            .exprs
            .add(Expr::Not(cond))
            .ok_or(Reject::CapacityExceeded)?;
        self.hyps = frame;
        self.hyp_count = frame_count;
        self.push_hyp(inv)?;
        self.push_hyp(not_cond)?;
        let r_exit = self.check_step(goal, src, pos, depth + 1);
        self.hyps = saved_hyps;
        self.hyp_count = saved_count;
        r_exit?;

        expect_close(src, pos)?;
        Ok(())
    }

    pub(super) fn is_direct_negation(&self, a: u16, b: u16) -> bool {
        if let Some(Expr::Not(inner)) = self.exprs.get(a)
            && self.exprs.same(inner, b)
        {
            return true;
        }
        if let Some(Expr::Not(inner)) = self.exprs.get(b)
            && self.exprs.same(inner, a)
        {
            return true;
        }
        if let (Some(Expr::Cmp(op1, x1, y1)), Some(Expr::Cmp(op2, x2, y2))) =
            (self.exprs.get(a), self.exprs.get(b))
            && op1.negate() == op2
            && self.exprs.same(x1, x2)
            && self.exprs.same(y1, y2)
        {
            return true;
        }
        false
    }
}
