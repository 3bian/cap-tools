// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_kernel::check::{Context, MAX_HYPS};
use cap_kernel::expr::{
    BvAtoms, CmpOp, ConstVal, Dir, Expr, Exprs, LinIneq, MAX_LIN_COLS, write_bytes, write_i128,
};

const MAX_FM_ROWS: usize = 96;
const MAX_ORIGINS: usize = 24;
const MAX_PROOF_BYTES: usize = 8192;
const MAX_SOLVE_DEPTH: usize = 16;

pub struct ProofBuf {
    pub bytes: [u8; MAX_PROOF_BYTES],
    pub len: usize,
}

impl ProofBuf {
    pub fn new() -> ProofBuf {
        ProofBuf {
            bytes: [0u8; MAX_PROOF_BYTES],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

#[derive(Clone, Copy)]
struct OriginTerm {
    hyp: u16,
    dir: Dir,
    weight: i128,
}

#[derive(Clone, Copy)]
struct FmRow {
    ineq: LinIneq,
    terms: [OriginTerm; MAX_ORIGINS],
    term_count: usize,
    goal_dir: Dir,
    goal_weight: i128,
}

impl FmRow {
    fn empty() -> FmRow {
        FmRow {
            ineq: LinIneq::zero(),
            terms: [OriginTerm {
                hyp: 0,
                dir: Dir::Normal,
                weight: 0,
            }; MAX_ORIGINS],
            term_count: 0,
            goal_dir: Dir::Normal,
            goal_weight: 0,
        }
    }

    fn from_hyp(ineq: LinIneq, hyp: u16, dir: Dir) -> FmRow {
        let mut r = FmRow::empty();
        r.ineq = ineq;
        r.terms[0] = OriginTerm {
            hyp,
            dir,
            weight: 1,
        };
        r.term_count = 1;
        r
    }

    fn from_goal(ineq: LinIneq, dir: Dir) -> FmRow {
        let mut r = FmRow::empty();
        r.ineq = ineq;
        r.goal_dir = dir;
        r.goal_weight = 1;
        r
    }

    fn combine(a: &FmRow, wa: i128, b: &FmRow, wb: i128, vc: usize) -> Option<FmRow> {
        let mut out = FmRow::empty();
        if !out.ineq.add_scaled(&a.ineq, wa, vc) {
            return None;
        }
        if !out.ineq.add_scaled(&b.ineq, wb, vc) {
            return None;
        }
        let ga = a.goal_weight.checked_mul(wa)?;
        let gb = b.goal_weight.checked_mul(wb)?;
        if ga > 0 && gb > 0 && a.goal_dir != b.goal_dir {
            return None;
        }
        out.goal_weight = ga.checked_add(gb)?;
        out.goal_dir = if ga > 0 { a.goal_dir } else { b.goal_dir };

        let mut i = 0;
        while i < a.term_count {
            let t = a.terms[i];
            let w = t.weight.checked_mul(wa)?;
            if !out.add_term(t.hyp, t.dir, w) {
                return None;
            }
            i += 1;
        }
        let mut j = 0;
        while j < b.term_count {
            let t = b.terms[j];
            let w = t.weight.checked_mul(wb)?;
            if !out.add_term(t.hyp, t.dir, w) {
                return None;
            }
            j += 1;
        }
        out.reduce_gcd(vc);
        Some(out)
    }

    fn add_term(&mut self, hyp: u16, dir: Dir, w: i128) -> bool {
        if w == 0 {
            return true;
        }
        let mut i = 0;
        while i < self.term_count {
            if self.terms[i].hyp == hyp && self.terms[i].dir == dir {
                match self.terms[i].weight.checked_add(w) {
                    Some(nw) => {
                        self.terms[i].weight = nw;
                        return true;
                    }
                    None => return false,
                }
            }
            i += 1;
        }
        if self.term_count >= MAX_ORIGINS {
            return false;
        }
        self.terms[self.term_count] = OriginTerm {
            hyp,
            dir,
            weight: w,
        };
        self.term_count += 1;
        true
    }

    fn reduce_gcd(&mut self, vc: usize) {
        let mut g = self.goal_weight;
        let mut i = 0;
        while i < self.term_count {
            g = gcd_i128(g, self.terms[i].weight);
            i += 1;
        }
        if g <= 1 {
            return;
        }
        if self.ineq.rhs % g != 0 {
            return;
        }
        let mut v = 0;
        while v < vc {
            if self.ineq.coeffs[v] % g != 0 {
                return;
            }
            v += 1;
        }
        self.goal_weight /= g;
        let mut k = 0;
        while k < self.term_count {
            self.terms[k].weight /= g;
            k += 1;
        }
        self.ineq.rhs /= g;
        let mut v2 = 0;
        while v2 < vc {
            self.ineq.coeffs[v2] /= g;
            v2 += 1;
        }
    }

    fn format_farkas(&self, out: &mut [u8], pos: &mut usize) -> bool {
        if !write_bytes(b"(farkas [", out, pos) {
            return false;
        }
        let mut first = true;
        let mut i = 0;
        while i < self.term_count {
            let t = self.terms[i];
            if t.weight > 0 {
                if !first && !write_bytes(b" ", out, pos) {
                    return false;
                }
                first = false;
                if !write_bytes(b"(", out, pos) || !write_i128(t.hyp as i128, out, pos) {
                    return false;
                }
                match t.dir {
                    Dir::Normal => {}
                    Dir::EqLe => {
                        if !write_bytes(b" :le", out, pos) {
                            return false;
                        }
                    }
                    Dir::EqGe => {
                        if !write_bytes(b" :ge", out, pos) {
                            return false;
                        }
                    }
                }
                if !write_bytes(b" ", out, pos)
                    || !write_i128(t.weight, out, pos)
                    || !write_bytes(b")", out, pos)
                {
                    return false;
                }
            }
            i += 1;
        }
        if !write_bytes(b"] ", out, pos) {
            return false;
        }
        if self.goal_weight > 0 {
            match self.goal_dir {
                Dir::Normal => {}
                Dir::EqLe => {
                    if !write_bytes(b":le ", out, pos) {
                        return false;
                    }
                }
                Dir::EqGe => {
                    if !write_bytes(b":ge ", out, pos) {
                        return false;
                    }
                }
            }
        }
        write_i128(self.goal_weight, out, pos) && write_bytes(b")", out, pos)
    }
}

fn abs_i128(x: i128) -> i128 {
    if x < 0 { -x } else { x }
}

fn gcd_i128(mut a: i128, mut b: i128) -> i128 {
    a = abs_i128(a);
    b = abs_i128(b);
    while b != 0 {
        let r = a % b;
        a = b;
        b = r;
    }
    a
}

pub fn prove(exprs: &mut Exprs, hyps: &[u16], goal: u16, out: &mut ProofBuf) -> bool {
    if hyps.len() > MAX_HYPS {
        return false;
    }
    let mut hyp_arr = [0u16; MAX_HYPS];
    let mut i = 0;
    while i < hyps.len() {
        hyp_arr[i] = hyps[i];
        i += 1;
    }
    let mut pos = 0usize;
    let saved_count = exprs.count;
    let saved_vars = exprs.var_count;
    if !solve_rec(
        exprs,
        &mut hyp_arr,
        hyps.len(),
        goal,
        0,
        &mut out.bytes,
        &mut pos,
    ) {
        exprs.count = saved_count;
        exprs.var_count = saved_vars;
        out.len = 0;
        return false;
    }
    out.len = pos;

    let mut ctx = Context::new();
    let mut k = 0;
    while k < saved_count {
        ctx.exprs.nodes[k] = exprs.nodes[k];
        k += 1;
    }
    ctx.exprs.count = saved_count;
    let mut v = 0;
    while v < saved_vars {
        ctx.exprs.vars[v] = exprs.vars[v];
        v += 1;
    }
    ctx.exprs.var_count = saved_vars;
    let mut h = 0;
    while h < hyps.len() {
        if ctx.push_hyp(hyps[h]).is_err() {
            out.len = 0;
            return false;
        }
        h += 1;
    }
    exprs.count = saved_count;
    exprs.var_count = saved_vars;

    if ctx.verify(goal, &out.bytes[..out.len]).is_ok() {
        true
    } else {
        out.len = 0;
        false
    }
}

fn solve_rec(
    exprs: &mut Exprs,
    hyps: &mut [u16; MAX_HYPS],
    hyp_count: usize,
    goal: u16,
    depth: usize,
    out: &mut [u8],
    pos: &mut usize,
) -> bool {
    if depth >= MAX_SOLVE_DEPTH {
        return false;
    }

    if let Some(ConstVal::Bool(true)) = exprs.eval_const(goal) {
        return write_bytes(b"(const-eval)", out, pos);
    }

    if let Some(Expr::Cmp(CmpOp::Eq, a, b)) = exprs.get(goal)
        && exprs.same(a, b)
    {
        return write_bytes(b"(refl)", out, pos);
    }

    let mut i = 0;
    while i < hyp_count {
        if exprs.same(hyps[i], goal) {
            return write_bytes(b"(assume ", out, pos)
                && write_i128(i as i128, out, pos)
                && write_bytes(b")", out, pos);
        }
        if let Some(ConstVal::Bool(false)) = exprs.eval_const(hyps[i]) {
            return write_bytes(b"(assume ", out, pos)
                && write_i128(i as i128, out, pos)
                && write_bytes(b")", out, pos);
        }
        i += 1;
    }

    let mut a = 0;
    while a < hyp_count {
        let mut b = a + 1;
        while b < hyp_count {
            if is_direct_neg(exprs, hyps[a], hyps[b]) {
                return write_bytes(b"(contra ", out, pos)
                    && write_i128(a as i128, out, pos)
                    && write_bytes(b" ", out, pos)
                    && write_i128(b as i128, out, pos)
                    && write_bytes(b")", out, pos);
            }
            b += 1;
        }
        a += 1;
    }

    let mut cidx = 0;
    while cidx < hyp_count {
        if let Some(Expr::And(ha, hb)) = exprs.get(hyps[cidx])
            && hyp_count + 2 <= MAX_HYPS
            && !has_hyp(exprs, hyps, hyp_count, ha)
        {
            let mark = *pos;
            hyps[hyp_count] = ha;
            hyps[hyp_count + 1] = hb;
            let ok = write_bytes(b"(and-elim-l ", out, pos)
                && write_i128(cidx as i128, out, pos)
                && write_bytes(b" (and-elim-r ", out, pos)
                && write_i128(cidx as i128, out, pos)
                && write_bytes(b" ", out, pos)
                && solve_rec(exprs, hyps, hyp_count + 2, goal, depth + 1, out, pos)
                && write_bytes(b"))", out, pos);
            if ok {
                return true;
            }
            *pos = mark;
        }
        cidx += 1;
    }

    if let Some(Expr::And(ga, gb)) = exprs.get(goal) {
        let mark = *pos;
        let ok = write_bytes(b"(and-intro ", out, pos)
            && solve_rec(exprs, hyps, hyp_count, ga, depth + 1, out, pos)
            && write_bytes(b" ", out, pos)
            && solve_rec(exprs, hyps, hyp_count, gb, depth + 1, out, pos)
            && write_bytes(b")", out, pos);
        if ok {
            return true;
        }
        *pos = mark;
    }

    if let Some(Expr::Or(ga, gb)) = exprs.get(goal) {
        let mark = *pos;
        let ok_l = write_bytes(b"(or-intro-l ", out, pos)
            && solve_rec(exprs, hyps, hyp_count, ga, depth + 1, out, pos)
            && write_bytes(b")", out, pos);
        if ok_l {
            return true;
        }
        *pos = mark;
        let ok_r = write_bytes(b"(or-intro-r ", out, pos)
            && solve_rec(exprs, hyps, hyp_count, gb, depth + 1, out, pos)
            && write_bytes(b")", out, pos);
        if ok_r {
            return true;
        }
        *pos = mark;
    }

    if let Some(Expr::Implies(ga, gb)) = exprs.get(goal)
        && hyp_count < MAX_HYPS
    {
        let mark = *pos;
        hyps[hyp_count] = ga;
        let ok = write_bytes(b"(implies-intro ", out, pos)
            && solve_rec(exprs, hyps, hyp_count + 1, gb, depth + 1, out, pos)
            && write_bytes(b")", out, pos);
        if ok {
            return true;
        }
        *pos = mark;
    }

    if let Some(cond) = find_ite_cond(exprs, goal, hyps, hyp_count)
        && hyp_count < MAX_HYPS
    {
        let mark = *pos;
        let saved_hyps = *hyps;
        let not_cond = match exprs.add(Expr::Not(cond)) {
            Some(x) => x,
            None => return false,
        };

        let mut ok = write_bytes(b"(ite-branch ", out, pos)
            && exprs.format(cond, out, pos)
            && write_bytes(b" ", out, pos);

        if ok {
            let goal_t = match exprs.reduce_ite(goal, cond, true) {
                Some(x) => x,
                None => return false,
            };
            let mut k = 0;
            while k < hyp_count {
                hyps[k] = match exprs.reduce_ite(saved_hyps[k], cond, true) {
                    Some(x) => x,
                    None => {
                        *hyps = saved_hyps;
                        *pos = mark;
                        return false;
                    }
                };
                k += 1;
            }
            hyps[hyp_count] = cond;
            ok = solve_rec(exprs, hyps, hyp_count + 1, goal_t, depth + 1, out, pos)
                && write_bytes(b" ", out, pos);
        }

        if ok {
            let goal_f = match exprs.reduce_ite(goal, cond, false) {
                Some(x) => x,
                None => {
                    *hyps = saved_hyps;
                    *pos = mark;
                    return false;
                }
            };
            let mut k = 0;
            while k < hyp_count {
                hyps[k] = match exprs.reduce_ite(saved_hyps[k], cond, false) {
                    Some(x) => x,
                    None => {
                        *hyps = saved_hyps;
                        *pos = mark;
                        return false;
                    }
                };
                k += 1;
            }
            hyps[hyp_count] = not_cond;
            ok = solve_rec(exprs, hyps, hyp_count + 1, goal_f, depth + 1, out, pos)
                && write_bytes(b")", out, pos);
        }

        *hyps = saved_hyps;
        if ok {
            return true;
        }
        *pos = mark;
    }

    if let Some(Expr::Cmp(CmpOp::Eq, ga, gb)) = exprs.get(goal) {
        if solve_farkas(exprs, hyps, hyp_count, goal, Dir::Normal, false, out, pos) {
            return true;
        }
        let g_le = match exprs.add(Expr::Cmp(CmpOp::Le, ga, gb)) {
            Some(x) => x,
            None => return false,
        };
        let g_ge = match exprs.add(Expr::Cmp(CmpOp::Le, gb, ga)) {
            Some(x) => x,
            None => return false,
        };
        let mark = *pos;
        let ok = write_bytes(b"(eq-split ", out, pos)
            && solve_rec(exprs, hyps, hyp_count, g_le, depth + 1, out, pos)
            && write_bytes(b" ", out, pos)
            && solve_rec(exprs, hyps, hyp_count, g_ge, depth + 1, out, pos)
            && write_bytes(b")", out, pos);
        if ok {
            return true;
        }
        *pos = mark;
        return false;
    }

    if let Some(Expr::Cmp(CmpOp::Ne, _, _)) = exprs.get(goal) {
        if solve_farkas(exprs, hyps, hyp_count, goal, Dir::EqLe, true, out, pos) {
            return true;
        }
        if solve_farkas(exprs, hyps, hyp_count, goal, Dir::EqGe, true, out, pos) {
            return true;
        }
        return solve_farkas(exprs, hyps, hyp_count, goal, Dir::Normal, false, out, pos);
    }

    if solve_farkas(exprs, hyps, hyp_count, goal, Dir::Normal, true, out, pos) {
        return true;
    }
    if solve_farkas(exprs, hyps, hyp_count, goal, Dir::Normal, false, out, pos) {
        return true;
    }

    if try_bv_lemma(exprs, hyps, hyp_count, goal, depth, out, pos) {
        return true;
    }

    let mut oidx = 0;
    while oidx < hyp_count {
        if let Some(Expr::Or(oa, ob)) = exprs.get(hyps[oidx])
            && hyp_count < MAX_HYPS
            && !has_hyp(exprs, hyps, hyp_count, oa)
            && !has_hyp(exprs, hyps, hyp_count, ob)
        {
            let mark = *pos;
            hyps[hyp_count] = oa;
            let ok1 = write_bytes(b"(or-elim ", out, pos)
                && write_i128(oidx as i128, out, pos)
                && write_bytes(b" ", out, pos)
                && solve_rec(exprs, hyps, hyp_count + 1, goal, depth + 1, out, pos)
                && write_bytes(b" ", out, pos);
            if ok1 {
                hyps[hyp_count] = ob;
                let ok2 = solve_rec(exprs, hyps, hyp_count + 1, goal, depth + 1, out, pos)
                    && write_bytes(b")", out, pos);
                if ok2 {
                    return true;
                }
            }
            *pos = mark;
        }
        oidx += 1;
    }

    let mut nidx = 0;
    while nidx < hyp_count {
        if let Some((a, b)) = extract_ne(exprs, hyps[nidx])
            && hyp_count < MAX_HYPS
        {
            let lt = match exprs.add(Expr::Cmp(CmpOp::Lt, a, b)) {
                Some(x) => x,
                None => return false,
            };
            let gt = match exprs.add(Expr::Cmp(CmpOp::Gt, a, b)) {
                Some(x) => x,
                None => return false,
            };
            if !has_hyp(exprs, hyps, hyp_count, lt) && !has_hyp(exprs, hyps, hyp_count, gt) {
                let mark = *pos;
                let saved = hyps[nidx];
                hyps[hyp_count] = lt;
                let ok1 = write_bytes(b"(ne-elim ", out, pos)
                    && write_i128(nidx as i128, out, pos)
                    && write_bytes(b" ", out, pos)
                    && solve_rec(exprs, hyps, hyp_count + 1, goal, depth + 1, out, pos)
                    && write_bytes(b" ", out, pos);
                if ok1 {
                    hyps[hyp_count] = gt;
                    let ok2 = solve_rec(exprs, hyps, hyp_count + 1, goal, depth + 1, out, pos)
                        && write_bytes(b")", out, pos);
                    if ok2 {
                        return true;
                    }
                }
                hyps[nidx] = saved;
                *pos = mark;
            }
        }
        nidx += 1;
    }

    false
}

fn extract_ne(exprs: &Exprs, id: u16) -> Option<(u16, u16)> {
    match exprs.get(id)? {
        Expr::Cmp(CmpOp::Ne, a, b) => Some((a, b)),
        Expr::Not(inner) => match exprs.get(inner)? {
            Expr::Cmp(CmpOp::Eq, a, b) => Some((a, b)),
            _ => None,
        },
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn solve_farkas(
    exprs: &Exprs,
    hyps: &[u16; MAX_HYPS],
    hyp_count: usize,
    goal: u16,
    goal_dir: Dir,
    include_goal: bool,
    out: &mut [u8],
    pos: &mut usize,
) -> bool {
    let mut atoms = BvAtoms::new();
    let mut rows = [FmRow::empty(); MAX_FM_ROWS];
    let mut row_count = 0usize;

    let mut i = 0;
    while i < hyp_count {
        let h = hyps[i];
        let is_eq = is_equality(exprs, h);
        if is_eq {
            if let Some(ineq_le) = exprs.to_ineq_with_atoms(h, false, Dir::EqLe, &mut atoms, true)
                && row_count < MAX_FM_ROWS
            {
                rows[row_count] = FmRow::from_hyp(ineq_le, i as u16, Dir::EqLe);
                row_count += 1;
            }
            if let Some(ineq_ge) = exprs.to_ineq_with_atoms(h, false, Dir::EqGe, &mut atoms, true)
                && row_count < MAX_FM_ROWS
            {
                rows[row_count] = FmRow::from_hyp(ineq_ge, i as u16, Dir::EqGe);
                row_count += 1;
            }
        } else if let Some(ineq) = exprs.to_ineq_with_atoms(h, false, Dir::Normal, &mut atoms, true)
            && row_count < MAX_FM_ROWS
        {
            rows[row_count] = FmRow::from_hyp(ineq, i as u16, Dir::Normal);
            row_count += 1;
        }
        i += 1;
    }

    if include_goal {
        let is_false_goal = match exprs.eval_const(goal) {
            Some(ConstVal::Bool(false)) => true,
            _ => false,
        };
        if !is_false_goal
            && let Some(g_ineq) = exprs.to_ineq_with_atoms(goal, true, goal_dir, &mut atoms, true)
            && row_count < MAX_FM_ROWS
        {
            rows[row_count] = FmRow::from_goal(g_ineq, goal_dir);
            row_count += 1;
        }
    }

    let vc = atoms.col_count(exprs.var_count);

    let mut r = 0;
    while r < row_count {
        if rows[r].ineq.is_contradiction(vc) {
            return rows[r].format_farkas(out, pos);
        }
        r += 1;
    }

    let mut eliminated = [false; MAX_LIN_COLS];
    let mut step = 0;
    while step < vc {
        let mut best_var: Option<usize> = None;
        let mut best_cost = usize::MAX;
        let mut v = 0;
        while v < vc {
            if !eliminated[v] {
                let mut pos_c = 0usize;
                let mut neg_c = 0usize;
                let mut k = 0;
                while k < row_count {
                    let c = rows[k].ineq.coeffs[v];
                    if c > 0 {
                        pos_c += 1;
                    } else if c < 0 {
                        neg_c += 1;
                    }
                    k += 1;
                }
                if pos_c > 0 && neg_c > 0 {
                    let cost = pos_c * neg_c;
                    if cost < best_cost {
                        best_cost = cost;
                        best_var = Some(v);
                    }
                }
            }
            v += 1;
        }

        let var = match best_var {
            Some(v) => v,
            None => break,
        };
        eliminated[var] = true;

        let mut next = [FmRow::empty(); MAX_FM_ROWS];
        let mut next_count = 0usize;

        let mut k = 0;
        while k < row_count {
            if rows[k].ineq.coeffs[var] == 0 && next_count < MAX_FM_ROWS {
                next[next_count] = rows[k];
                next_count += 1;
            }
            k += 1;
        }

        let mut pi = 0;
        while pi < row_count {
            let cp = rows[pi].ineq.coeffs[var];
            if cp > 0 {
                let mut ni = 0;
                while ni < row_count {
                    let cn = rows[ni].ineq.coeffs[var];
                    if cn < 0 {
                        let b = -cn;
                        let g = gcd_i128(cp, b);
                        let wp = b / g;
                        let wn = cp / g;
                        if let Some(comb) = FmRow::combine(&rows[pi], wp, &rows[ni], wn, vc) {
                            if comb.ineq.is_contradiction(vc) {
                                return comb.format_farkas(out, pos);
                            }
                            if next_count < MAX_FM_ROWS && !is_tautology(&comb.ineq, vc) {
                                next[next_count] = comb;
                                next_count += 1;
                            }
                        }
                    }
                    ni += 1;
                }
            }
            pi += 1;
        }

        rows = next;
        row_count = next_count;
        step += 1;
    }

    false
}

fn is_tautology(ineq: &LinIneq, vc: usize) -> bool {
    if ineq.rhs < 0 {
        return false;
    }
    let mut i = 0;
    while i < vc {
        if ineq.coeffs[i] != 0 {
            return false;
        }
        i += 1;
    }
    true
}

fn is_equality(exprs: &Exprs, id: u16) -> bool {
    match exprs.get(id) {
        Some(Expr::Cmp(CmpOp::Eq, _, _)) => true,
        Some(Expr::Not(inner)) => match exprs.get(inner) {
            Some(Expr::Cmp(CmpOp::Ne, _, _)) => true,
            _ => false,
        },
        _ => false,
    }
}

fn has_hyp(exprs: &Exprs, hyps: &[u16; MAX_HYPS], hyp_count: usize, target: u16) -> bool {
    let mut i = 0;
    while i < hyp_count {
        if exprs.same(hyps[i], target) {
            return true;
        }
        i += 1;
    }
    false
}

fn is_direct_neg(exprs: &Exprs, a: u16, b: u16) -> bool {
    if let Some(Expr::Not(inner)) = exprs.get(a)
        && exprs.same(inner, b)
    {
        return true;
    }
    if let Some(Expr::Not(inner)) = exprs.get(b)
        && exprs.same(inner, a)
    {
        return true;
    }
    if let (Some(Expr::Cmp(op1, x1, y1)), Some(Expr::Cmp(op2, x2, y2))) =
        (exprs.get(a), exprs.get(b))
        && op1.negate() == op2
        && exprs.same(x1, x2)
        && exprs.same(y1, y2)
    {
        return true;
    }
    false
}

fn find_ite_cond(
    exprs: &Exprs,
    goal: u16,
    hyps: &[u16; MAX_HYPS],
    hyp_count: usize,
) -> Option<u16> {
    if let Some(c) = find_ite_in_expr(exprs, goal) {
        return Some(c);
    }
    let mut i = 0;
    while i < hyp_count {
        if let Some(c) = find_ite_in_expr(exprs, hyps[i]) {
            return Some(c);
        }
        i += 1;
    }
    None
}

fn find_ite_in_expr(exprs: &Exprs, id: u16) -> Option<u16> {
    match exprs.get(id)? {
        Expr::Ite(c, _, _) => Some(c),
        Expr::Neg(a) | Expr::Not(a) => find_ite_in_expr(exprs, a),
        Expr::Add(a, b)
        | Expr::Sub(a, b)
        | Expr::Mul(a, b)
        | Expr::BitAnd(a, b)
        | Expr::BitOr(a, b)
        | Expr::BitXor(a, b)
        | Expr::Shl(a, b)
        | Expr::Shr(a, b)
        | Expr::And(a, b)
        | Expr::Or(a, b)
        | Expr::Implies(a, b)
        | Expr::Cmp(_, a, b) => {
            if let Some(c) = find_ite_in_expr(exprs, a) {
                return Some(c);
            }
            find_ite_in_expr(exprs, b)
        }
        Expr::Int(_) | Expr::Bool(_) | Expr::Var(_) => None,
    }
}

fn try_bv_lemma(
    exprs: &mut Exprs,
    hyps: &mut [u16; MAX_HYPS],
    hyp_count: usize,
    goal: u16,
    depth: usize,
    out: &mut [u8],
    pos: &mut usize,
) -> bool {
    if depth + 2 >= MAX_SOLVE_DEPTH || hyp_count + 4 > MAX_HYPS {
        return false;
    }
    let mut cands = [0u16; 16];
    let mut ccount = 0usize;
    collect_bv_terms(exprs, goal, &mut cands, &mut ccount);
    let mut hi = 0;
    while hi < hyp_count {
        collect_bv_terms(exprs, hyps[hi], &mut cands, &mut ccount);
        hi += 1;
    }
    let zero = match exprs.int(0) {
        Some(z) => z,
        None => return false,
    };

    let mut ci = 0;
    while ci < ccount {
        let term = cands[ci];
        ci += 1;
        let node = match exprs.get(term) {
            Some(n) => n,
            None => continue,
        };
        match node {
            Expr::Shl(x, k_expr) => {
                let k = match exprs.eval_const(k_expr) {
                    Some(ConstVal::Int(v)) if v >= 0 && v <= 62 => v as u32,
                    _ => continue,
                };
                let pow = match exprs.int(1i128 << k) {
                    Some(p) => p,
                    None => continue,
                };
                let rhs = match exprs.add(Expr::Mul(x, pow)) {
                    Some(r) => r,
                    None => continue,
                };
                let eq = match exprs.add(Expr::Cmp(CmpOp::Eq, term, rhs)) {
                    Some(e) => e,
                    None => continue,
                };
                if has_hyp(exprs, hyps, hyp_count, eq) {
                    continue;
                }
                let ge0 = match exprs.add(Expr::Cmp(CmpOp::Ge, x, zero)) {
                    Some(g) => g,
                    None => continue,
                };
                let mark = *pos;
                let ok1 = write_bytes(b"(bv-lemma shl-mul ", out, pos)
                    && exprs.format(x, out, pos)
                    && write_bytes(b" ", out, pos)
                    && exprs.format(k_expr, out, pos)
                    && write_bytes(b" ", out, pos)
                    && solve_rec(exprs, hyps, hyp_count, ge0, depth + 2, out, pos)
                    && write_bytes(b" ", out, pos);
                if ok1 {
                    hyps[hyp_count] = eq;
                    let ok2 = solve_rec(exprs, hyps, hyp_count + 1, goal, depth + 1, out, pos)
                        && write_bytes(b")", out, pos);
                    if ok2 {
                        return true;
                    }
                }
                *pos = mark;
            }
            Expr::Shr(x, k_expr) => {
                let k = match exprs.eval_const(k_expr) {
                    Some(ConstVal::Int(v)) if v >= 0 && v <= 62 => v as u32,
                    _ => continue,
                };
                let pow = match exprs.int(1i128 << k) {
                    Some(p) => p,
                    None => continue,
                };
                let one = match exprs.int(1) {
                    Some(o) => o,
                    None => continue,
                };
                let q_ge0 = match exprs.add(Expr::Cmp(CmpOp::Ge, term, zero)) {
                    Some(e) => e,
                    None => continue,
                };
                if has_hyp(exprs, hyps, hyp_count, q_ge0) {
                    continue;
                }
                let lo = match exprs.add(Expr::Mul(term, pow)) {
                    Some(e) => e,
                    None => continue,
                };
                let lo_le = match exprs.add(Expr::Cmp(CmpOp::Le, lo, x)) {
                    Some(e) => e,
                    None => continue,
                };
                let q1 = match exprs.add(Expr::Add(term, one)) {
                    Some(e) => e,
                    None => continue,
                };
                let hi_e = match exprs.add(Expr::Mul(q1, pow)) {
                    Some(e) => e,
                    None => continue,
                };
                let x_lt = match exprs.add(Expr::Cmp(CmpOp::Lt, x, hi_e)) {
                    Some(e) => e,
                    None => continue,
                };
                let ge0 = match exprs.add(Expr::Cmp(CmpOp::Ge, x, zero)) {
                    Some(g) => g,
                    None => continue,
                };
                let mark = *pos;
                let ok1 = write_bytes(b"(bv-lemma shr-div ", out, pos)
                    && exprs.format(x, out, pos)
                    && write_bytes(b" ", out, pos)
                    && exprs.format(k_expr, out, pos)
                    && write_bytes(b" ", out, pos)
                    && solve_rec(exprs, hyps, hyp_count, ge0, depth + 2, out, pos)
                    && write_bytes(b" ", out, pos);
                if ok1 {
                    hyps[hyp_count] = q_ge0;
                    hyps[hyp_count + 1] = lo_le;
                    hyps[hyp_count + 2] = x_lt;
                    let ok2 = solve_rec(exprs, hyps, hyp_count + 3, goal, depth + 1, out, pos)
                        && write_bytes(b")", out, pos);
                    if ok2 {
                        return true;
                    }
                }
                *pos = mark;
            }
            Expr::BitAnd(x, m_expr) => {
                let m = match exprs.eval_const(m_expr) {
                    Some(ConstVal::Int(v)) => v,
                    _ => continue,
                };
                if m >= 0 && m <= i64::MAX as i128 {
                    let step = m + 1;
                    if step >= 2
                        && (step & (step - 1)) == 0
                        && let Some((base, idx, k_val)) = match_aligned_step(exprs, x, step)
                    {
                        let addr_al = match exprs.add(Expr::Cmp(CmpOp::Eq, term, zero)) {
                            Some(e) => e,
                            None => continue,
                        };
                        if !has_hyp(exprs, hyps, hyp_count, addr_al) {
                            let base_rem = match exprs.add(Expr::BitAnd(base, m_expr)) {
                                Some(e) => e,
                                None => continue,
                            };
                            let base_al = match exprs.add(Expr::Cmp(CmpOp::Eq, base_rem, zero)) {
                                Some(e) => e,
                                None => continue,
                            };
                            let mark = *pos;
                            let ok1 = write_bytes(b"(bv-lemma aligned-step ", out, pos)
                                && exprs.format(base, out, pos)
                                && write_bytes(b" ", out, pos)
                                && exprs.format(idx, out, pos)
                                && write_bytes(b" ", out, pos)
                                && write_i128(k_val as i128, out, pos)
                                && write_bytes(b" ", out, pos)
                                && solve_rec(exprs, hyps, hyp_count, base_al, depth + 2, out, pos)
                                && write_bytes(b" ", out, pos);
                            if ok1 {
                                hyps[hyp_count] = addr_al;
                                let ok2 = solve_rec(
                                    exprs,
                                    hyps,
                                    hyp_count + 1,
                                    goal,
                                    depth + 1,
                                    out,
                                    pos,
                                ) && write_bytes(b")", out, pos);
                                if ok2 {
                                    return true;
                                }
                            }
                            *pos = mark;
                        }
                    }

                    let m_ge0 = match exprs.add(Expr::Cmp(CmpOp::Ge, term, zero)) {
                        Some(e) => e,
                        None => continue,
                    };
                    let m_le = match exprs.add(Expr::Cmp(CmpOp::Le, term, m_expr)) {
                        Some(e) => e,
                        None => continue,
                    };
                    let m_le_x = match exprs.add(Expr::Cmp(CmpOp::Le, term, x)) {
                        Some(e) => e,
                        None => continue,
                    };
                    if !has_hyp(exprs, hyps, hyp_count, m_le_x) {
                        let ge0 = match exprs.add(Expr::Cmp(CmpOp::Ge, x, zero)) {
                            Some(g) => g,
                            None => continue,
                        };
                        let mark = *pos;
                        let ok1 = write_bytes(b"(bv-lemma and-mask ", out, pos)
                            && exprs.format(x, out, pos)
                            && write_bytes(b" ", out, pos)
                            && exprs.format(m_expr, out, pos)
                            && write_bytes(b" ", out, pos)
                            && solve_rec(exprs, hyps, hyp_count, ge0, depth + 2, out, pos)
                            && write_bytes(b" ", out, pos);
                        if ok1 {
                            hyps[hyp_count] = m_ge0;
                            hyps[hyp_count + 1] = m_le;
                            hyps[hyp_count + 2] = m_le_x;
                            let ok2 =
                                solve_rec(exprs, hyps, hyp_count + 3, goal, depth + 1, out, pos)
                                    && write_bytes(b")", out, pos);
                            if ok2 {
                                return true;
                            }
                        }
                        *pos = mark;
                    }
                    if !has_hyp(exprs, hyps, hyp_count, m_le) {
                        let mark = *pos;
                        let ok1 = write_bytes(b"(bv-lemma and-mask-any ", out, pos)
                            && exprs.format(x, out, pos)
                            && write_bytes(b" ", out, pos)
                            && exprs.format(m_expr, out, pos)
                            && write_bytes(b" ", out, pos);
                        if ok1 {
                            hyps[hyp_count] = m_ge0;
                            hyps[hyp_count + 1] = m_le;
                            let ok2 =
                                solve_rec(exprs, hyps, hyp_count + 2, goal, depth + 1, out, pos)
                                    && write_bytes(b")", out, pos);
                            if ok2 {
                                return true;
                            }
                        }
                        *pos = mark;
                    }
                } else if m < 0 {
                    let step = -m;
                    if step >= 2 && (step & (step - 1)) == 0 {
                        let mut k = 0u32;
                        let mut s = step;
                        while s > 1 {
                            s >>= 1;
                            k += 1;
                        }
                        if k >= 1 && k <= 62 {
                            let a_ge0 = match exprs.add(Expr::Cmp(CmpOp::Ge, term, zero)) {
                                Some(e) => e,
                                None => continue,
                            };
                            if has_hyp(exprs, hyps, hyp_count, a_ge0) {
                                continue;
                            }
                            let a_le_x = match exprs.add(Expr::Cmp(CmpOp::Le, term, x)) {
                                Some(e) => e,
                                None => continue,
                            };
                            let rem_max = match exprs.int(step - 1) {
                                Some(e) => e,
                                None => continue,
                            };
                            let x_minus = match exprs.add(Expr::Sub(x, rem_max)) {
                                Some(e) => e,
                                None => continue,
                            };
                            let lb = match exprs.add(Expr::Cmp(CmpOp::Le, x_minus, term)) {
                                Some(e) => e,
                                None => continue,
                            };
                            let ge0 = match exprs.add(Expr::Cmp(CmpOp::Ge, x, zero)) {
                                Some(g) => g,
                                None => continue,
                            };
                            let mark = *pos;
                            let ok1 = write_bytes(b"(bv-lemma align-down ", out, pos)
                                && exprs.format(x, out, pos)
                                && write_bytes(b" ", out, pos)
                                && write_i128(k as i128, out, pos)
                                && write_bytes(b" ", out, pos)
                                && solve_rec(exprs, hyps, hyp_count, ge0, depth + 2, out, pos)
                                && write_bytes(b" ", out, pos);
                            if ok1 {
                                hyps[hyp_count] = a_ge0;
                                hyps[hyp_count + 1] = a_le_x;
                                hyps[hyp_count + 2] = lb;
                                let ok2 = solve_rec(
                                    exprs,
                                    hyps,
                                    hyp_count + 3,
                                    goal,
                                    depth + 1,
                                    out,
                                    pos,
                                ) && write_bytes(b")", out, pos);
                                if ok2 {
                                    return true;
                                }
                            }
                            *pos = mark;
                        }
                    }
                }
            }
            _ => {}
        }
    }
    false
}

fn match_aligned_step(exprs: &Exprs, x: u16, step: i128) -> Option<(u16, u16, u32)> {
    let mut k = 0u32;
    let mut s = step;
    while s > 1 {
        s >>= 1;
        k += 1;
    }
    if k < 1 || k > 16 {
        return None;
    }
    if let Some(Expr::Add(a, b)) = exprs.get(x) {
        if let Some(Expr::Mul(i, c)) = exprs.get(b)
            && let Some(ConstVal::Int(cv)) = exprs.eval_const(c)
            && cv == step
        {
            return Some((a, i, k));
        }
        if let Some(Expr::Mul(c, i)) = exprs.get(b)
            && let Some(ConstVal::Int(cv)) = exprs.eval_const(c)
            && cv == step
        {
            return Some((a, i, k));
        }
    }
    None
}

fn collect_bv_terms(exprs: &Exprs, id: u16, out: &mut [u16; 16], count: &mut usize) {
    if *count >= 16 {
        return;
    }
    let node = match exprs.get(id) {
        Some(n) => n,
        None => return,
    };
    match node {
        Expr::BitAnd(a, b) | Expr::BitOr(a, b) | Expr::Shl(a, b) | Expr::Shr(a, b) => {
            collect_bv_terms(exprs, a, out, count);
            collect_bv_terms(exprs, b, out, count);
            if *count < 16 {
                let mut dup = false;
                let mut i = 0;
                while i < *count {
                    if exprs.same(out[i], id) {
                        dup = true;
                        break;
                    }
                    i += 1;
                }
                if !dup {
                    out[*count] = id;
                    *count += 1;
                }
            }
        }
        Expr::BitXor(a, b)
        | Expr::Add(a, b)
        | Expr::Sub(a, b)
        | Expr::Mul(a, b)
        | Expr::And(a, b)
        | Expr::Or(a, b)
        | Expr::Implies(a, b)
        | Expr::Cmp(_, a, b) => {
            collect_bv_terms(exprs, a, out, count);
            collect_bv_terms(exprs, b, out, count);
        }
        Expr::Neg(a) | Expr::Not(a) => collect_bv_terms(exprs, a, out, count),
        Expr::Ite(c, t, e) => {
            collect_bv_terms(exprs, c, out, count);
            collect_bv_terms(exprs, t, out, count);
            collect_bv_terms(exprs, e, out, count);
        }
        Expr::Int(_) | Expr::Bool(_) | Expr::Var(_) => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub fn prove_loop_induct(
    exprs: &mut Exprs,
    hyps: &[u16],
    vars: &[u16],
    inits: &[u16],
    nexts: &[u16],
    cond: u16,
    inv: u16,
    goal: u16,
    out: &mut ProofBuf,
) -> bool {
    if hyps.len() > MAX_HYPS || vars.len() != inits.len() || vars.len() != nexts.len() {
        return false;
    }
    let saved_count = exprs.count;
    let saved_vars = exprs.var_count;

    let inv_base = match exprs.subst_vars(inv, vars, inits) {
        Some(e) => e,
        None => return false,
    };
    let mut p_base = ProofBuf::new();
    if !prove(exprs, hyps, inv_base, &mut p_base) {
        exprs.count = saved_count;
        exprs.var_count = saved_vars;
        return false;
    }

    let mut frame = [0u16; MAX_HYPS];
    let mut fcount = 0usize;
    let mut h = 0;
    while h < hyps.len() {
        let mut mentions = false;
        let mut k = 0;
        while k < vars.len() {
            if exprs.mentions_var(hyps[h], vars[k]) {
                mentions = true;
                break;
            }
            k += 1;
        }
        if !mentions && fcount < MAX_HYPS {
            frame[fcount] = hyps[h];
            fcount += 1;
        }
        h += 1;
    }
    if fcount + 2 > MAX_HYPS {
        exprs.count = saved_count;
        exprs.var_count = saved_vars;
        return false;
    }

    let inv_next = match exprs.subst_vars(inv, vars, nexts) {
        Some(e) => e,
        None => {
            exprs.count = saved_count;
            exprs.var_count = saved_vars;
            return false;
        }
    };
    frame[fcount] = inv;
    frame[fcount + 1] = cond;
    let mut p_step = ProofBuf::new();
    if !prove(exprs, &frame[..fcount + 2], inv_next, &mut p_step) {
        exprs.count = saved_count;
        exprs.var_count = saved_vars;
        return false;
    }

    let not_cond = match exprs.add(Expr::Not(cond)) {
        Some(e) => e,
        None => {
            exprs.count = saved_count;
            exprs.var_count = saved_vars;
            return false;
        }
    };
    frame[fcount] = inv;
    frame[fcount + 1] = not_cond;
    let mut p_exit = ProofBuf::new();
    if !prove(exprs, &frame[..fcount + 2], goal, &mut p_exit) {
        exprs.count = saved_count;
        exprs.var_count = saved_vars;
        return false;
    }

    let mut pos = 0usize;
    let mut ok = write_bytes(b"(loop-induct [", &mut out.bytes, &mut pos);
    let mut k = 0;
    while ok && k < vars.len() {
        if k > 0 {
            ok = write_bytes(b" ", &mut out.bytes, &mut pos);
        }
        let vnode = match exprs.add(Expr::Var(vars[k])) {
            Some(v) => v,
            None => {
                ok = false;
                break;
            }
        };
        ok = ok
            && write_bytes(b"(", &mut out.bytes, &mut pos)
            && exprs.format(vnode, &mut out.bytes, &mut pos)
            && write_bytes(b" ", &mut out.bytes, &mut pos)
            && exprs.format(inits[k], &mut out.bytes, &mut pos)
            && write_bytes(b" ", &mut out.bytes, &mut pos)
            && exprs.format(nexts[k], &mut out.bytes, &mut pos)
            && write_bytes(b")", &mut out.bytes, &mut pos);
        k += 1;
    }
    ok = ok
        && write_bytes(b"] ", &mut out.bytes, &mut pos)
        && exprs.format(cond, &mut out.bytes, &mut pos)
        && write_bytes(b" ", &mut out.bytes, &mut pos)
        && exprs.format(inv, &mut out.bytes, &mut pos)
        && write_bytes(b" ", &mut out.bytes, &mut pos)
        && write_bytes(p_base.slice(), &mut out.bytes, &mut pos)
        && write_bytes(b" ", &mut out.bytes, &mut pos)
        && write_bytes(p_step.slice(), &mut out.bytes, &mut pos)
        && write_bytes(b" ", &mut out.bytes, &mut pos)
        && write_bytes(p_exit.slice(), &mut out.bytes, &mut pos)
        && write_bytes(b")", &mut out.bytes, &mut pos);

    exprs.count = saved_count;
    exprs.var_count = saved_vars;
    if !ok {
        out.len = 0;
        return false;
    }
    out.len = pos;

    let mut ctx = Context::new();
    let mut i = 0;
    while i < saved_count {
        ctx.exprs.nodes[i] = exprs.nodes[i];
        i += 1;
    }
    ctx.exprs.count = saved_count;
    let mut v = 0;
    while v < saved_vars {
        ctx.exprs.vars[v] = exprs.vars[v];
        v += 1;
    }
    ctx.exprs.var_count = saved_vars;
    let mut hi = 0;
    while hi < hyps.len() {
        if ctx.push_hyp(hyps[hi]).is_err() {
            out.len = 0;
            return false;
        }
        hi += 1;
    }
    if ctx.verify(goal, &out.bytes[..out.len]).is_ok() {
        true
    } else {
        out.len = 0;
        false
    }
}
