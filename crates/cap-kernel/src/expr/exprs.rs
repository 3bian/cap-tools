// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

mod helpers;

use super::bv_atoms::BvAtoms;
use super::cmp_op::CmpOp;
use super::const_val::ConstVal;
use super::dir::Dir;
use super::expr::Expr;
use super::lin_expr::LinExpr;
use super::lin_ineq::LinIneq;
use super::var_name::VarName;
use super::{MAX_EXPRS, MAX_LIN_COLS, MAX_NAME, MAX_VARS, write_bytes, write_i128};

pub struct Exprs {
    pub nodes: [Expr; MAX_EXPRS],
    pub count: usize,
    pub vars: [VarName; MAX_VARS],
    pub var_count: usize,
}

impl Exprs {
    pub const MAX_PARSE_DEPTH: usize = 64;

    pub fn add(&mut self, node: Expr) -> Option<u16> {
        if self.count >= MAX_EXPRS {
            return None;
        }
        let id = self.count as u16;
        self.nodes[self.count] = node;
        self.count += 1;
        Some(id)
    }

    pub fn bool_lit(&mut self, b: bool) -> Option<u16> {
        self.add(Expr::Bool(b))
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.var_count = 0;
    }

    pub fn eval_const(&self, id: u16) -> Option<ConstVal> {
        let node = self.get(id)?;
        match node {
            Expr::Int(n) => Some(ConstVal::Int(n)),
            Expr::Bool(b) => Some(ConstVal::Bool(b)),
            Expr::Var(_) => None,
            Expr::Neg(a) => match self.eval_const(a)? {
                ConstVal::Int(v) => Some(ConstVal::Int(v.checked_neg()?)),
                ConstVal::Bool(_) => None,
            },
            Expr::Add(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x.checked_add(y)?)),
                _ => None,
            },
            Expr::Sub(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x.checked_sub(y)?)),
                _ => None,
            },
            Expr::Mul(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x.checked_mul(y)?)),
                _ => None,
            },
            Expr::BitAnd(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x & y)),
                _ => None,
            },
            Expr::BitOr(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x | y)),
                _ => None,
            },
            Expr::BitXor(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) => Some(ConstVal::Int(x ^ y)),
                _ => None,
            },
            Expr::Shl(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) if y >= 0 && y < 126 => {
                    let factor = 1i128.checked_shl(y as u32)?;
                    Some(ConstVal::Int(x.checked_mul(factor)?))
                }
                _ => None,
            },
            Expr::Shr(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) if x >= 0 && y >= 0 && y < 126 => {
                    Some(ConstVal::Int(x >> (y as u32)))
                }
                _ => None,
            },
            Expr::Ite(c, t, e) => match self.eval_const(c)? {
                ConstVal::Bool(true) => self.eval_const(t),
                ConstVal::Bool(false) => self.eval_const(e),
                ConstVal::Int(_) => None,
            },
            Expr::Cmp(op, a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Int(x), ConstVal::Int(y)) => {
                    let r = match op {
                        CmpOp::Eq => x == y,
                        CmpOp::Ne => x != y,
                        CmpOp::Lt => x < y,
                        CmpOp::Le => x <= y,
                        CmpOp::Gt => x > y,
                        CmpOp::Ge => x >= y,
                    };
                    Some(ConstVal::Bool(r))
                }
                (ConstVal::Bool(x), ConstVal::Bool(y)) => match op {
                    CmpOp::Eq => Some(ConstVal::Bool(x == y)),
                    CmpOp::Ne => Some(ConstVal::Bool(x != y)),
                    _ => None,
                },
                _ => None,
            },
            Expr::Not(a) => match self.eval_const(a)? {
                ConstVal::Bool(b) => Some(ConstVal::Bool(!b)),
                ConstVal::Int(_) => None,
            },
            Expr::And(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Bool(x), ConstVal::Bool(y)) => Some(ConstVal::Bool(x && y)),
                _ => None,
            },
            Expr::Or(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Bool(x), ConstVal::Bool(y)) => Some(ConstVal::Bool(x || y)),
                _ => None,
            },
            Expr::Implies(a, b) => match (self.eval_const(a)?, self.eval_const(b)?) {
                (ConstVal::Bool(x), ConstVal::Bool(y)) => Some(ConstVal::Bool(!x || y)),
                _ => None,
            },
        }
    }

    pub fn find_var(&self, name: &[u8]) -> Option<u16> {
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].slice() == name {
                return Some(i as u16);
            }
            i += 1;
        }
        None
    }

    pub fn format(&self, id: u16, out: &mut [u8], pos: &mut usize) -> bool {
        let node = match self.get(id) {
            Some(n) => n,
            None => return false,
        };
        match node {
            Expr::Int(n) => write_i128(n, out, pos),
            Expr::Bool(true) => write_bytes(b"true", out, pos),
            Expr::Bool(false) => write_bytes(b"false", out, pos),
            Expr::Var(v) => {
                let idx = v as usize;
                if idx >= self.var_count {
                    return false;
                }
                write_bytes(self.vars[idx].slice(), out, pos)
            }
            Expr::Neg(a) => {
                write_bytes(b"(- ", out, pos)
                    && self.format(a, out, pos)
                    && write_bytes(b")", out, pos)
            }
            Expr::Not(a) => {
                write_bytes(b"(not ", out, pos)
                    && self.format(a, out, pos)
                    && write_bytes(b")", out, pos)
            }
            Expr::Add(a, b) => self.format_bin(b"+", a, b, out, pos),
            Expr::Sub(a, b) => self.format_bin(b"-", a, b, out, pos),
            Expr::Mul(a, b) => self.format_bin(b"*", a, b, out, pos),
            Expr::BitAnd(a, b) => self.format_bin(b"band", a, b, out, pos),
            Expr::BitOr(a, b) => self.format_bin(b"bor", a, b, out, pos),
            Expr::BitXor(a, b) => self.format_bin(b"bxor", a, b, out, pos),
            Expr::Shl(a, b) => self.format_bin(b"shl", a, b, out, pos),
            Expr::Shr(a, b) => self.format_bin(b"shr", a, b, out, pos),
            Expr::And(a, b) => self.format_bin(b"and", a, b, out, pos),
            Expr::Or(a, b) => self.format_bin(b"or", a, b, out, pos),
            Expr::Implies(a, b) => self.format_bin(b"=>", a, b, out, pos),
            Expr::Cmp(op, a, b) => self.format_bin(op.name(), a, b, out, pos),
            Expr::Ite(c, t, e) => {
                write_bytes(b"(ite ", out, pos)
                    && self.format(c, out, pos)
                    && write_bytes(b" ", out, pos)
                    && self.format(t, out, pos)
                    && write_bytes(b" ", out, pos)
                    && self.format(e, out, pos)
                    && write_bytes(b")", out, pos)
            }
        }
    }

    pub fn get(&self, id: u16) -> Option<Expr> {
        let idx = id as usize;
        if idx >= self.count {
            return None;
        }
        Some(self.nodes[idx])
    }

    pub fn int(&mut self, n: i128) -> Option<u16> {
        self.add(Expr::Int(n))
    }

    pub fn intern_var(&mut self, name: &[u8]) -> Option<u16> {
        if name.is_empty() || name.len() > MAX_NAME {
            return None;
        }
        let mut i = 0;
        while i < self.var_count {
            if self.vars[i].slice() == name {
                return Some(i as u16);
            }
            i += 1;
        }
        if self.var_count >= MAX_VARS {
            return None;
        }
        let mut v = VarName::empty();
        let mut k = 0;
        while k < name.len() {
            v.bytes[k] = name[k];
            k += 1;
        }
        v.len = name.len();
        let id = self.var_count as u16;
        self.vars[self.var_count] = v;
        self.var_count += 1;
        Some(id)
    }

    pub fn linearize(&self, id: u16) -> Option<LinExpr> {
        let mut atoms = BvAtoms::new();
        self.linearize_with_atoms(id, &mut atoms, false)
    }

    pub fn linearize_with_atoms(
        &self,
        id: u16,
        atoms: &mut BvAtoms,
        allow_bv: bool,
    ) -> Option<LinExpr> {
        let node = self.get(id)?;
        let cols = MAX_LIN_COLS;
        match node {
            Expr::Int(n) => {
                let mut l = LinExpr::zero();
                l.constant = n;
                Some(l)
            }
            Expr::Var(v) => {
                let idx = v as usize;
                if idx >= self.var_count {
                    return None;
                }
                let mut l = LinExpr::zero();
                l.coeffs[idx] = 1;
                Some(l)
            }
            Expr::Neg(a) => self
                .linearize_with_atoms(a, atoms, allow_bv)?
                .scale(-1, cols),
            Expr::Add(a, b) => {
                let la = self.linearize_with_atoms(a, atoms, allow_bv)?;
                let lb = self.linearize_with_atoms(b, atoms, allow_bv)?;
                la.add(&lb, cols)
            }
            Expr::Sub(a, b) => {
                let la = self.linearize_with_atoms(a, atoms, allow_bv)?;
                let lb = self.linearize_with_atoms(b, atoms, allow_bv)?;
                la.sub(&lb, cols)
            }
            Expr::Mul(a, b) => {
                if let Some(ConstVal::Int(k)) = self.eval_const(a) {
                    return self
                        .linearize_with_atoms(b, atoms, allow_bv)?
                        .scale(k, cols);
                }
                if let Some(ConstVal::Int(k)) = self.eval_const(b) {
                    return self
                        .linearize_with_atoms(a, atoms, allow_bv)?
                        .scale(k, cols);
                }
                None
            }
            Expr::BitAnd(_, _)
            | Expr::BitOr(_, _)
            | Expr::BitXor(_, _)
            | Expr::Shl(_, _)
            | Expr::Shr(_, _) => {
                if let Some(ConstVal::Int(k)) = self.eval_const(id) {
                    let mut l = LinExpr::zero();
                    l.constant = k;
                    return Some(l);
                }
                if !allow_bv {
                    return None;
                }
                let col = atoms.intern(self, id)?;
                let mut l = LinExpr::zero();
                l.coeffs[col] = 1;
                Some(l)
            }
            _ => None,
        }
    }

    pub fn mentions_var(&self, root: u16, var_id: u16) -> bool {
        let node = match self.get(root) {
            Some(n) => n,
            None => return false,
        };
        match node {
            Expr::Int(_) | Expr::Bool(_) => false,
            Expr::Var(v) => v == var_id,
            Expr::Neg(a) | Expr::Not(a) => self.mentions_var(a, var_id),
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
            | Expr::Cmp(_, a, b) => self.mentions_var(a, var_id) || self.mentions_var(b, var_id),
            Expr::Ite(c, t, e) => {
                self.mentions_var(c, var_id)
                    || self.mentions_var(t, var_id)
                    || self.mentions_var(e, var_id)
            }
        }
    }

    pub fn new() -> Exprs {
        Exprs {
            nodes: [Expr::Int(0); MAX_EXPRS],
            count: 0,
            vars: [VarName::empty(); MAX_VARS],
            var_count: 0,
        }
    }

    pub fn parse(&mut self, src: &[u8], pos: &mut usize) -> Option<u16> {
        self.parse_depth(src, pos, 0)
    }

    pub fn reduce_ite(&mut self, root: u16, cond: u16, take_then: bool) -> Option<u16> {
        let node = self.get(root)?;
        match node {
            Expr::Int(_) | Expr::Bool(_) | Expr::Var(_) => Some(root),
            Expr::Neg(a) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                if na == a {
                    Some(root)
                } else {
                    self.add(Expr::Neg(na))
                }
            }
            Expr::Not(a) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                if na == a {
                    Some(root)
                } else {
                    self.add(Expr::Not(na))
                }
            }
            Expr::Add(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Add(na, nb))
                }
            }
            Expr::Sub(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Sub(na, nb))
                }
            }
            Expr::Mul(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Mul(na, nb))
                }
            }
            Expr::BitAnd(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::BitAnd(na, nb))
                }
            }
            Expr::BitOr(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::BitOr(na, nb))
                }
            }
            Expr::BitXor(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::BitXor(na, nb))
                }
            }
            Expr::Shl(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Shl(na, nb))
                }
            }
            Expr::Shr(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Shr(na, nb))
                }
            }
            Expr::And(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::And(na, nb))
                }
            }
            Expr::Or(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Or(na, nb))
                }
            }
            Expr::Implies(a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Implies(na, nb))
                }
            }
            Expr::Cmp(op, a, b) => {
                let na = self.reduce_ite(a, cond, take_then)?;
                let nb = self.reduce_ite(b, cond, take_then)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Cmp(op, na, nb))
                }
            }
            Expr::Ite(c, t, e) => {
                if self.same(c, cond) {
                    let chosen = if take_then { t } else { e };
                    self.reduce_ite(chosen, cond, take_then)
                } else {
                    let nc = self.reduce_ite(c, cond, take_then)?;
                    let nt = self.reduce_ite(t, cond, take_then)?;
                    let ne = self.reduce_ite(e, cond, take_then)?;
                    if nc == c && nt == t && ne == e {
                        Some(root)
                    } else {
                        self.add(Expr::Ite(nc, nt, ne))
                    }
                }
            }
        }
    }

    pub fn same(&self, a: u16, b: u16) -> bool {
        if a == b {
            return true;
        }
        let na = match self.get(a) {
            Some(n) => n,
            None => return false,
        };
        let nb = match self.get(b) {
            Some(n) => n,
            None => return false,
        };
        match (na, nb) {
            (Expr::Int(x), Expr::Int(y)) => x == y,
            (Expr::Bool(x), Expr::Bool(y)) => x == y,
            (Expr::Var(x), Expr::Var(y)) => x == y,
            (Expr::Neg(x), Expr::Neg(y)) => self.same(x, y),
            (Expr::Not(x), Expr::Not(y)) => self.same(x, y),
            (Expr::Add(x1, x2), Expr::Add(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::Sub(x1, x2), Expr::Sub(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::Mul(x1, x2), Expr::Mul(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::BitAnd(x1, x2), Expr::BitAnd(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::BitOr(x1, x2), Expr::BitOr(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::BitXor(x1, x2), Expr::BitXor(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::Shl(x1, x2), Expr::Shl(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::Shr(x1, x2), Expr::Shr(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::And(x1, x2), Expr::And(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::Or(x1, x2), Expr::Or(y1, y2)) => self.same(x1, y1) && self.same(x2, y2),
            (Expr::Implies(x1, x2), Expr::Implies(y1, y2)) => {
                self.same(x1, y1) && self.same(x2, y2)
            }
            (Expr::Cmp(op1, x1, x2), Expr::Cmp(op2, y1, y2)) => {
                op1 == op2 && self.same(x1, y1) && self.same(x2, y2)
            }
            (Expr::Ite(c1, t1, e1), Expr::Ite(c2, t2, e2)) => {
                self.same(c1, c2) && self.same(t1, t2) && self.same(e1, e2)
            }
            _ => false,
        }
    }

    pub fn subst_var(&mut self, root: u16, var_id: u16, replacement: u16) -> Option<u16> {
        let vars = [var_id];
        let reps = [replacement];
        self.subst_vars(root, &vars, &reps)
    }

    pub fn subst_vars(&mut self, root: u16, vars: &[u16], reps: &[u16]) -> Option<u16> {
        let node = self.get(root)?;
        match node {
            Expr::Int(_) | Expr::Bool(_) => Some(root),
            Expr::Var(v) => {
                let mut i = 0;
                while i < vars.len() && i < reps.len() {
                    if vars[i] == v {
                        return Some(reps[i]);
                    }
                    i += 1;
                }
                Some(root)
            }
            Expr::Neg(a) => {
                let na = self.subst_vars(a, vars, reps)?;
                if na == a {
                    Some(root)
                } else {
                    self.add(Expr::Neg(na))
                }
            }
            Expr::Not(a) => {
                let na = self.subst_vars(a, vars, reps)?;
                if na == a {
                    Some(root)
                } else {
                    self.add(Expr::Not(na))
                }
            }
            Expr::Add(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 0),
            Expr::Sub(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 1),
            Expr::Mul(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 2),
            Expr::BitAnd(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 3),
            Expr::BitOr(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 4),
            Expr::BitXor(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 5),
            Expr::Shl(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 6),
            Expr::Shr(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 7),
            Expr::And(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 8),
            Expr::Or(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 9),
            Expr::Implies(a, b) => self.subst_vars_bin(root, a, b, vars, reps, 10),
            Expr::Cmp(op, a, b) => {
                let na = self.subst_vars(a, vars, reps)?;
                let nb = self.subst_vars(b, vars, reps)?;
                if na == a && nb == b {
                    Some(root)
                } else {
                    self.add(Expr::Cmp(op, na, nb))
                }
            }
            Expr::Ite(c, t, e) => {
                let nc = self.subst_vars(c, vars, reps)?;
                let nt = self.subst_vars(t, vars, reps)?;
                let ne = self.subst_vars(e, vars, reps)?;
                if nc == c && nt == t && ne == e {
                    Some(root)
                } else {
                    self.add(Expr::Ite(nc, nt, ne))
                }
            }
        }
    }

    pub fn to_ineq(&self, id: u16, negated: bool, dir: Dir) -> Option<LinIneq> {
        let mut atoms = BvAtoms::new();
        self.to_ineq_with_atoms(id, negated, dir, &mut atoms, false)
    }

    pub fn to_ineq_with_atoms(
        &self,
        id: u16,
        negated: bool,
        dir: Dir,
        atoms: &mut BvAtoms,
        allow_bv: bool,
    ) -> Option<LinIneq> {
        let node = self.get(id)?;
        let cols = MAX_LIN_COLS;
        match node {
            Expr::Not(inner) => self.to_ineq_with_atoms(inner, !negated, dir, atoms, allow_bv),
            Expr::Bool(b) => {
                let val = if negated { !b } else { b };
                if !val {
                    let mut ineq = LinIneq::zero();
                    ineq.rhs = -1;
                    Some(ineq)
                } else {
                    Some(LinIneq::zero())
                }
            }
            Expr::Cmp(op, a, b) => {
                let eff = if negated { op.negate() } else { op };
                let la = self.linearize_with_atoms(a, atoms, allow_bv)?;
                let lb = self.linearize_with_atoms(b, atoms, allow_bv)?;
                match eff {
                    CmpOp::Le => {
                        let diff = la.sub(&lb, cols)?;
                        let rhs = diff.constant.checked_neg()?;
                        Some(LinIneq {
                            coeffs: diff.coeffs,
                            rhs,
                        })
                    }
                    CmpOp::Lt => {
                        let diff = la.sub(&lb, cols)?;
                        let rhs = diff.constant.checked_neg()?.checked_sub(1)?;
                        Some(LinIneq {
                            coeffs: diff.coeffs,
                            rhs,
                        })
                    }
                    CmpOp::Ge => {
                        let diff = lb.sub(&la, cols)?;
                        let rhs = diff.constant.checked_neg()?;
                        Some(LinIneq {
                            coeffs: diff.coeffs,
                            rhs,
                        })
                    }
                    CmpOp::Gt => {
                        let diff = lb.sub(&la, cols)?;
                        let rhs = diff.constant.checked_neg()?.checked_sub(1)?;
                        Some(LinIneq {
                            coeffs: diff.coeffs,
                            rhs,
                        })
                    }
                    CmpOp::Eq => match dir {
                        Dir::EqLe | Dir::Normal => {
                            let diff = la.sub(&lb, cols)?;
                            let rhs = diff.constant.checked_neg()?;
                            Some(LinIneq {
                                coeffs: diff.coeffs,
                                rhs,
                            })
                        }
                        Dir::EqGe => {
                            let diff = lb.sub(&la, cols)?;
                            let rhs = diff.constant.checked_neg()?;
                            Some(LinIneq {
                                coeffs: diff.coeffs,
                                rhs,
                            })
                        }
                    },
                    CmpOp::Ne => None,
                }
            }
            _ => None,
        }
    }

    pub fn var(&mut self, name: &[u8]) -> Option<u16> {
        let id = self.intern_var(name)?;
        self.add(Expr::Var(id))
    }
}
