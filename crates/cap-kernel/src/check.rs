// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::expr::{
    BvAtoms, CmpOp, ConstVal, Dir, Expr, Exprs, LinIneq, MAX_LIN_COLS, is_delim, parse_i128,
    skip_ws,
};

pub const MAX_HYPS: usize = 128;
pub const MAX_DEPTH: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    Syntax,
    UnknownRule,
    BadIndex,
    BadGoal,
    BadWeight,
    Overflow,
    NotContradiction,
    NotLinear,
    ConstEvalFailed,
    DepthExceeded,
    CapacityExceeded,
    AxiomDisallowed,
    Rv64Failed,
}

impl Reject {
    pub fn message(self) -> &'static [u8] {
        match self {
            Reject::Syntax => b"malformed proof certificate",
            Reject::UnknownRule => b"unknown proof rule",
            Reject::BadIndex => b"hypothesis index out of range",
            Reject::BadGoal => b"proof rule does not match goal",
            Reject::BadWeight => b"negative or invalid Farkas weight",
            Reject::Overflow => b"integer overflow while checking proof",
            Reject::NotContradiction => b"Farkas combination is not a contradiction",
            Reject::NotLinear => b"non-linear term in Farkas certificate",
            Reject::ConstEvalFailed => b"constant evaluation did not reduce to true",
            Reject::DepthExceeded => b"proof nesting exceeds kernel limit",
            Reject::CapacityExceeded => b"expression or hypothesis table full",
            Reject::AxiomDisallowed => b"axiom step rejected (axioms not enabled)",
            Reject::Rv64Failed => b"RV64I machine code does not refine specification",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Stats {
    pub checked: u32,
    pub axioms: u32,
    pub rv64_validated: u32,
}

impl Stats {
    pub fn new() -> Stats {
        Stats {
            checked: 0,
            axioms: 0,
            rv64_validated: 0,
        }
    }
}

pub struct Context {
    pub exprs: Exprs,
    pub hyps: [u16; MAX_HYPS],
    pub hyp_count: usize,
    pub allow_axioms: bool,
    pub axioms_used: u32,
}

impl Context {
    pub fn new() -> Context {
        Context {
            exprs: Exprs::new(),
            hyps: [0u16; MAX_HYPS],
            hyp_count: 0,
            allow_axioms: false,
            axioms_used: 0,
        }
    }

    pub fn clear(&mut self) {
        self.exprs.clear();
        self.hyp_count = 0;
        self.axioms_used = 0;
    }

    pub fn push_hyp(&mut self, e: u16) -> Result<usize, Reject> {
        if self.hyp_count >= MAX_HYPS {
            return Err(Reject::CapacityExceeded);
        }
        let idx = self.hyp_count;
        self.hyps[idx] = e;
        self.hyp_count += 1;
        Ok(idx)
    }

    pub fn verify(&mut self, goal: u16, proof: &[u8]) -> Result<(), Reject> {
        let mut pos = 0usize;
        self.check_step(goal, proof, &mut pos, 0)?;
        skip_ws(proof, &mut pos);
        if pos != proof.len() {
            return Err(Reject::Syntax);
        }
        Ok(())
    }

    pub fn check_step(
        &mut self,
        goal: u16,
        src: &[u8],
        pos: &mut usize,
        depth: usize,
    ) -> Result<(), Reject> {
        if depth >= MAX_DEPTH {
            return Err(Reject::DepthExceeded);
        }
        skip_ws(src, pos);
        if *pos >= src.len() || src[*pos] != b'(' {
            return Err(Reject::Syntax);
        }
        *pos += 1;
        let rule = read_token(src, pos).ok_or(Reject::Syntax)?;

        if rule == b"const-eval" {
            expect_close(src, pos)?;
            match self.exprs.eval_const(goal) {
                Some(ConstVal::Bool(true)) => return Ok(()),
                _ => return Err(Reject::ConstEvalFailed),
            }
        }

        if rule == b"refl" {
            expect_close(src, pos)?;
            match self.exprs.get(goal) {
                Some(Expr::Cmp(CmpOp::Eq, a, b)) if self.exprs.same(a, b) => return Ok(()),
                _ => return Err(Reject::BadGoal),
            }
        }

        if rule == b"assume" {
            let idx_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            expect_close(src, pos)?;
            let idx = parse_usize(idx_tok).ok_or(Reject::BadIndex)?;
            if idx >= self.hyp_count {
                return Err(Reject::BadIndex);
            }
            let h = self.hyps[idx];
            if self.exprs.same(h, goal) {
                return Ok(());
            }
            if let Some(ConstVal::Bool(false)) = self.exprs.eval_const(h) {
                return Ok(());
            }
            return Err(Reject::BadGoal);
        }

        if rule == b"contra" {
            let i_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let j_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            expect_close(src, pos)?;
            let i = parse_usize(i_tok).ok_or(Reject::BadIndex)?;
            let j = parse_usize(j_tok).ok_or(Reject::BadIndex)?;
            if i >= self.hyp_count || j >= self.hyp_count {
                return Err(Reject::BadIndex);
            }
            if self.is_direct_negation(self.hyps[i], self.hyps[j]) {
                return Ok(());
            }
            return Err(Reject::NotContradiction);
        }

        if rule == b"and-intro" {
            let (a, b) = match self.exprs.get(goal) {
                Some(Expr::And(a, b)) => (a, b),
                _ => return Err(Reject::BadGoal),
            };
            self.check_step(a, src, pos, depth + 1)?;
            self.check_step(b, src, pos, depth + 1)?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"and-elim-l" || rule == b"and-elim-r" {
            let idx_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let idx = parse_usize(idx_tok).ok_or(Reject::BadIndex)?;
            if idx >= self.hyp_count {
                return Err(Reject::BadIndex);
            }
            let (a, b) = match self.exprs.get(self.hyps[idx]) {
                Some(Expr::And(a, b)) => (a, b),
                _ => return Err(Reject::BadGoal),
            };
            let saved = self.hyp_count;
            let chosen = if rule == b"and-elim-l" { a } else { b };
            self.push_hyp(chosen)?;
            let res = self.check_step(goal, src, pos, depth + 1);
            self.hyp_count = saved;
            res?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"implies-intro" {
            let (a, b) = match self.exprs.get(goal) {
                Some(Expr::Implies(a, b)) => (a, b),
                _ => return Err(Reject::BadGoal),
            };
            let saved = self.hyp_count;
            self.push_hyp(a)?;
            let res = self.check_step(b, src, pos, depth + 1);
            self.hyp_count = saved;
            res?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"eq-split" {
            let (a, b) = match self.exprs.get(goal) {
                Some(Expr::Cmp(CmpOp::Eq, a, b)) => (a, b),
                _ => return Err(Reject::BadGoal),
            };
            let g_le = self
                .exprs
                .add(Expr::Cmp(CmpOp::Le, a, b))
                .ok_or(Reject::CapacityExceeded)?;
            let g_ge = self
                .exprs
                .add(Expr::Cmp(CmpOp::Le, b, a))
                .ok_or(Reject::CapacityExceeded)?;
            self.check_step(g_le, src, pos, depth + 1)?;
            self.check_step(g_ge, src, pos, depth + 1)?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"ne-elim" {
            let idx_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let idx = parse_usize(idx_tok).ok_or(Reject::BadIndex)?;
            if idx >= self.hyp_count {
                return Err(Reject::BadIndex);
            }
            let (a, b) = match self.exprs.get(self.hyps[idx]) {
                Some(Expr::Cmp(CmpOp::Ne, a, b)) => (a, b),
                Some(Expr::Not(inner)) => match self.exprs.get(inner) {
                    Some(Expr::Cmp(CmpOp::Eq, a, b)) => (a, b),
                    _ => return Err(Reject::BadGoal),
                },
                _ => return Err(Reject::BadGoal),
            };
            let lt = self
                .exprs
                .add(Expr::Cmp(CmpOp::Lt, a, b))
                .ok_or(Reject::CapacityExceeded)?;
            let gt = self
                .exprs
                .add(Expr::Cmp(CmpOp::Gt, a, b))
                .ok_or(Reject::CapacityExceeded)?;
            let saved = self.hyp_count;
            self.push_hyp(lt)?;
            let r1 = self.check_step(goal, src, pos, depth + 1);
            self.hyp_count = saved;
            r1?;
            self.push_hyp(gt)?;
            let r2 = self.check_step(goal, src, pos, depth + 1);
            self.hyp_count = saved;
            r2?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"case-split" {
            let cond = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let not_cond = self
                .exprs
                .add(Expr::Not(cond))
                .ok_or(Reject::CapacityExceeded)?;
            let saved = self.hyp_count;
            self.push_hyp(cond)?;
            let r1 = self.check_step(goal, src, pos, depth + 1);
            self.hyp_count = saved;
            r1?;
            self.push_hyp(not_cond)?;
            let r2 = self.check_step(goal, src, pos, depth + 1);
            self.hyp_count = saved;
            r2?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"ite-branch" {
            let cond = self.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            let not_cond = self
                .exprs
                .add(Expr::Not(cond))
                .ok_or(Reject::CapacityExceeded)?;
            let saved_hyps = self.hyps;
            let saved_count = self.hyp_count;

            let goal_t = self
                .exprs
                .reduce_ite(goal, cond, true)
                .ok_or(Reject::CapacityExceeded)?;
            let mut i = 0;
            while i < saved_count {
                self.hyps[i] = self
                    .exprs
                    .reduce_ite(saved_hyps[i], cond, true)
                    .ok_or(Reject::CapacityExceeded)?;
                i += 1;
            }
            self.push_hyp(cond)?;
            let r1 = self.check_step(goal_t, src, pos, depth + 1);
            self.hyps = saved_hyps;
            self.hyp_count = saved_count;
            r1?;

            let goal_f = self
                .exprs
                .reduce_ite(goal, cond, false)
                .ok_or(Reject::CapacityExceeded)?;
            let mut j = 0;
            while j < saved_count {
                self.hyps[j] = self
                    .exprs
                    .reduce_ite(saved_hyps[j], cond, false)
                    .ok_or(Reject::CapacityExceeded)?;
                j += 1;
            }
            self.push_hyp(not_cond)?;
            let r2 = self.check_step(goal_f, src, pos, depth + 1);
            self.hyps = saved_hyps;
            self.hyp_count = saved_count;
            r2?;

            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"or-intro-l" || rule == b"or-intro-r" {
            let (a, b) = match self.exprs.get(goal) {
                Some(Expr::Or(a, b)) => (a, b),
                _ => return Err(Reject::BadGoal),
            };
            let chosen = if rule == b"or-intro-l" { a } else { b };
            self.check_step(chosen, src, pos, depth + 1)?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"or-elim" {
            let idx_tok = read_token(src, pos).ok_or(Reject::Syntax)?;
            let idx = parse_usize(idx_tok).ok_or(Reject::BadIndex)?;
            if idx >= self.hyp_count {
                return Err(Reject::BadIndex);
            }
            let (a, b) = match self.exprs.get(self.hyps[idx]) {
                Some(Expr::Or(a, b)) => (a, b),
                _ => return Err(Reject::BadGoal),
            };
            let saved = self.hyp_count;
            self.push_hyp(a)?;
            let r1 = self.check_step(goal, src, pos, depth + 1);
            self.hyp_count = saved;
            r1?;
            self.push_hyp(b)?;
            let r2 = self.check_step(goal, src, pos, depth + 1);
            self.hyp_count = saved;
            r2?;
            expect_close(src, pos)?;
            return Ok(());
        }

        if rule == b"loop-induct" {
            return self.check_loop_induct(goal, src, pos, depth);
        }

        if rule == b"bv-lemma" {
            return self.check_bv_lemma(goal, src, pos, depth);
        }

        if rule == b"farkas" {
            return self.check_farkas(goal, src, pos);
        }

        if rule == b"axiom" {
            let _name = read_token(src, pos).ok_or(Reject::Syntax)?;
            expect_close(src, pos)?;
            if !self.allow_axioms {
                return Err(Reject::AxiomDisallowed);
            }
            self.axioms_used += 1;
            return Ok(());
        }

        Err(Reject::UnknownRule)
    }

    fn check_farkas(&mut self, goal: u16, src: &[u8], pos: &mut usize) -> Result<(), Reject> {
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

    fn check_loop_induct(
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

    fn check_bv_lemma(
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

    fn is_direct_negation(&self, a: u16, b: u16) -> bool {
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

pub fn check_theorem_form(ctx: &mut Context, src: &[u8], pos: &mut usize) -> Result<(), Reject> {
    ctx.clear();
    let _name = read_token(src, pos).ok_or(Reject::Syntax)?;
    let mut goal: Option<u16> = None;
    let mut proof_start: usize = 0;
    let mut proof_end: usize = 0;
    let mut has_proof = false;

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
        if key == b":hyps" {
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
                let h = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
                ctx.push_hyp(h)?;
            }
        } else if key == b":goal" {
            let g = ctx.exprs.parse(src, pos).ok_or(Reject::Syntax)?;
            goal = Some(g);
        } else if key == b":deps" {
            skip_ws(src, pos);
            crate::expr::skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
        } else if key == b":proof" {
            skip_ws(src, pos);
            proof_start = *pos;
            crate::expr::skip_sexpr(src, pos).ok_or(Reject::Syntax)?;
            proof_end = *pos;
            has_proof = true;
        } else {
            return Err(Reject::Syntax);
        }
    }

    let g = goal.ok_or(Reject::Syntax)?;
    if !has_proof {
        return Err(Reject::Syntax);
    }
    ctx.verify(g, &src[proof_start..proof_end])
}

pub fn read_token<'a>(src: &'a [u8], pos: &mut usize) -> Option<&'a [u8]> {
    skip_ws(src, pos);
    let start = *pos;
    while *pos < src.len() && !is_delim(src[*pos]) {
        *pos += 1;
    }
    if *pos == start {
        return None;
    }
    Some(&src[start..*pos])
}

pub fn expect_close(src: &[u8], pos: &mut usize) -> Result<(), Reject> {
    skip_ws(src, pos);
    if *pos >= src.len() || src[*pos] != b')' {
        return Err(Reject::Syntax);
    }
    *pos += 1;
    Ok(())
}

pub fn parse_usize(tok: &[u8]) -> Option<usize> {
    let v = parse_i128(tok)?;
    if v < 0 || v > usize::MAX as i128 {
        return None;
    }
    Some(v as usize)
}
