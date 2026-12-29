// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod rules;

use crate::check::{MAX_DEPTH, MAX_HYPS, expect_close, parse_usize, read_token};
use crate::expr::{CmpOp, ConstVal, Expr, Exprs, skip_ws};

use super::reject::Reject;

pub struct Context {
    pub exprs: Exprs,
    pub hyps: [u16; MAX_HYPS],
    pub hyp_count: usize,
    pub allow_axioms: bool,
    pub axioms_used: u32,
}

impl Context {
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

    pub fn clear(&mut self) {
        self.exprs.clear();
        self.hyp_count = 0;
        self.axioms_used = 0;
    }

    pub fn new() -> Context {
        Context {
            exprs: Exprs::new(),
            hyps: [0u16; MAX_HYPS],
            hyp_count: 0,
            allow_axioms: false,
            axioms_used: 0,
        }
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
}
