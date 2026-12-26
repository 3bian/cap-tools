// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub const MAX_EXPRS: usize = 1024;
pub const MAX_VARS: usize = 64;
pub const MAX_BV_ATOMS: usize = 16;
pub const MAX_LIN_COLS: usize = MAX_VARS + MAX_BV_ATOMS;
pub const MAX_NAME: usize = 48;

pub const NO_EXPR: u16 = u16::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl CmpOp {
    pub fn negate(self) -> CmpOp {
        match self {
            CmpOp::Eq => CmpOp::Ne,
            CmpOp::Ne => CmpOp::Eq,
            CmpOp::Lt => CmpOp::Ge,
            CmpOp::Le => CmpOp::Gt,
            CmpOp::Gt => CmpOp::Le,
            CmpOp::Ge => CmpOp::Lt,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            CmpOp::Eq => b"=",
            CmpOp::Ne => b"!=",
            CmpOp::Lt => b"<",
            CmpOp::Le => b"<=",
            CmpOp::Gt => b">",
            CmpOp::Ge => b">=",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Expr {
    Int(i128),
    Bool(bool),
    Var(u16),
    Neg(u16),
    Add(u16, u16),
    Sub(u16, u16),
    Mul(u16, u16),
    BitAnd(u16, u16),
    BitOr(u16, u16),
    BitXor(u16, u16),
    Shl(u16, u16),
    Shr(u16, u16),
    Ite(u16, u16, u16),
    Cmp(CmpOp, u16, u16),
    Not(u16),
    And(u16, u16),
    Or(u16, u16),
    Implies(u16, u16),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct VarName {
    pub bytes: [u8; MAX_NAME],
    pub len: usize,
}

impl VarName {
    pub fn empty() -> VarName {
        VarName {
            bytes: [0u8; MAX_NAME],
            len: 0,
        }
    }

    pub fn slice(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

pub struct Exprs {
    pub nodes: [Expr; MAX_EXPRS],
    pub count: usize,
    pub vars: [VarName; MAX_VARS],
    pub var_count: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LinExpr {
    pub coeffs: [i128; MAX_LIN_COLS],
    pub constant: i128,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LinIneq {
    pub coeffs: [i128; MAX_LIN_COLS],
    pub rhs: i128,
}

#[derive(Clone, Copy)]
pub struct BvAtoms {
    pub nodes: [u16; MAX_BV_ATOMS],
    pub count: usize,
}

impl BvAtoms {
    pub fn new() -> BvAtoms {
        BvAtoms {
            nodes: [NO_EXPR; MAX_BV_ATOMS],
            count: 0,
        }
    }

    pub fn intern(&mut self, exprs: &Exprs, id: u16) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if exprs.same(self.nodes[i], id) {
                return Some(MAX_VARS + i);
            }
            i += 1;
        }
        if self.count >= MAX_BV_ATOMS {
            return None;
        }
        let col = MAX_VARS + self.count;
        self.nodes[self.count] = id;
        self.count += 1;
        Some(col)
    }

    pub fn col_count(&self, var_count: usize) -> usize {
        if self.count == 0 {
            var_count
        } else {
            MAX_VARS + self.count
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dir {
    Normal,
    EqLe,
    EqGe,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConstVal {
    Int(i128),
    Bool(bool),
}

impl LinExpr {
    pub fn zero() -> LinExpr {
        LinExpr {
            coeffs: [0i128; MAX_LIN_COLS],
            constant: 0,
        }
    }

    pub fn add(&self, other: &LinExpr, var_count: usize) -> Option<LinExpr> {
        let mut out = LinExpr::zero();
        out.constant = self.constant.checked_add(other.constant)?;
        let mut i = 0;
        while i < var_count {
            out.coeffs[i] = self.coeffs[i].checked_add(other.coeffs[i])?;
            i += 1;
        }
        Some(out)
    }

    pub fn sub(&self, other: &LinExpr, var_count: usize) -> Option<LinExpr> {
        let mut out = LinExpr::zero();
        out.constant = self.constant.checked_sub(other.constant)?;
        let mut i = 0;
        while i < var_count {
            out.coeffs[i] = self.coeffs[i].checked_sub(other.coeffs[i])?;
            i += 1;
        }
        Some(out)
    }

    pub fn scale(&self, factor: i128, var_count: usize) -> Option<LinExpr> {
        let mut out = LinExpr::zero();
        out.constant = self.constant.checked_mul(factor)?;
        let mut i = 0;
        while i < var_count {
            out.coeffs[i] = self.coeffs[i].checked_mul(factor)?;
            i += 1;
        }
        Some(out)
    }
}

impl LinIneq {
    pub fn zero() -> LinIneq {
        LinIneq {
            coeffs: [0i128; MAX_LIN_COLS],
            rhs: 0,
        }
    }

    pub fn add_scaled(&mut self, other: &LinIneq, weight: i128, var_count: usize) -> bool {
        if weight < 0 {
            return false;
        }
        if weight == 0 {
            return true;
        }
        let dr = match other.rhs.checked_mul(weight) {
            Some(v) => v,
            None => return false,
        };
        self.rhs = match self.rhs.checked_add(dr) {
            Some(v) => v,
            None => return false,
        };
        let mut i = 0;
        while i < var_count {
            let dc = match other.coeffs[i].checked_mul(weight) {
                Some(v) => v,
                None => return false,
            };
            self.coeffs[i] = match self.coeffs[i].checked_add(dc) {
                Some(v) => v,
                None => return false,
            };
            i += 1;
        }
        true
    }

    pub fn is_contradiction(&self, var_count: usize) -> bool {
        if self.rhs >= 0 {
            return false;
        }
        let mut i = 0;
        while i < var_count {
            if self.coeffs[i] != 0 {
                return false;
            }
            i += 1;
        }
        true
    }
}

impl Exprs {
    pub fn new() -> Exprs {
        Exprs {
            nodes: [Expr::Int(0); MAX_EXPRS],
            count: 0,
            vars: [VarName::empty(); MAX_VARS],
            var_count: 0,
        }
    }

    pub fn clear(&mut self) {
        self.count = 0;
        self.var_count = 0;
    }

    pub fn add(&mut self, node: Expr) -> Option<u16> {
        if self.count >= MAX_EXPRS {
            return None;
        }
        let id = self.count as u16;
        self.nodes[self.count] = node;
        self.count += 1;
        Some(id)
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

    pub fn int(&mut self, n: i128) -> Option<u16> {
        self.add(Expr::Int(n))
    }

    pub fn bool_lit(&mut self, b: bool) -> Option<u16> {
        self.add(Expr::Bool(b))
    }

    pub fn var(&mut self, name: &[u8]) -> Option<u16> {
        let id = self.intern_var(name)?;
        self.add(Expr::Var(id))
    }

    pub fn get(&self, id: u16) -> Option<Expr> {
        let idx = id as usize;
        if idx >= self.count {
            return None;
        }
        Some(self.nodes[idx])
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

    fn subst_vars_bin(
        &mut self,
        root: u16,
        a: u16,
        b: u16,
        vars: &[u16],
        reps: &[u16],
        kind: u8,
    ) -> Option<u16> {
        let na = self.subst_vars(a, vars, reps)?;
        let nb = self.subst_vars(b, vars, reps)?;
        if na == a && nb == b {
            return Some(root);
        }
        let expr = match kind {
            0 => Expr::Add(na, nb),
            1 => Expr::Sub(na, nb),
            2 => Expr::Mul(na, nb),
            3 => Expr::BitAnd(na, nb),
            4 => Expr::BitOr(na, nb),
            5 => Expr::BitXor(na, nb),
            6 => Expr::Shl(na, nb),
            7 => Expr::Shr(na, nb),
            8 => Expr::And(na, nb),
            9 => Expr::Or(na, nb),
            _ => Expr::Implies(na, nb),
        };
        self.add(expr)
    }

    pub fn subst_var(&mut self, root: u16, var_id: u16, replacement: u16) -> Option<u16> {
        let vars = [var_id];
        let reps = [replacement];
        self.subst_vars(root, &vars, &reps)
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

pub const MAX_PARSE_DEPTH: usize = 64;

    pub fn parse(&mut self, src: &[u8], pos: &mut usize) -> Option<u16> {
        self.parse_depth(src, pos, 0)
    }

    fn parse_depth(&mut self, src: &[u8], pos: &mut usize, depth: usize) -> Option<u16> {
        if depth >= Self::MAX_PARSE_DEPTH {
            return None;
        }
        skip_ws(src, pos);
        if *pos >= src.len() {
            return None;
        }
        let b = src[*pos];
        if b == b'(' {
            *pos += 1;
            skip_ws(src, pos);
            let op_start = *pos;
            while *pos < src.len() && !is_delim(src[*pos]) {
                *pos += 1;
            }
            let op = &src[op_start..*pos];
            if op.is_empty() {
                return None;
            }
            let res = self.parse_call(op, src, pos, depth + 1)?;
            skip_ws(src, pos);
            if *pos >= src.len() || src[*pos] != b')' {
                return None;
            }
            *pos += 1;
            return Some(res);
        }
        let tok_start = *pos;
        while *pos < src.len() && !is_delim(src[*pos]) {
            *pos += 1;
        }
        let tok = &src[tok_start..*pos];
        if tok.is_empty() {
            return None;
        }
        if tok == b"true" {
            return self.bool_lit(true);
        }
        if tok == b"false" {
            return self.bool_lit(false);
        }
        if let Some(n) = parse_i128(tok) {
            return self.int(n);
        }
        self.var(tok)
    }

    fn parse_call(&mut self, op: &[u8], src: &[u8], pos: &mut usize, depth: usize) -> Option<u16> {
        if depth >= Self::MAX_PARSE_DEPTH {
            return None;
        }
        if op == b"the" {
            skip_ws(src, pos);
            skip_sexpr(src, pos)?;
            return self.parse_depth(src, pos, depth);
        }
        if op == b"not" {
            let a = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Not(a));
        }
        if op == b"neg" || op == b"neg.trap" || op == b"neg.wrap" {
            let a = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Neg(a));
        }
        if op == b"-" || op == b"sub" || op == b"sub.trap" || op == b"sub.wrap" {
            let a = self.parse_depth(src, pos, depth)?;
            skip_ws(src, pos);
            if *pos < src.len() && src[*pos] == b')' {
                return self.add(Expr::Neg(a));
            }
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Sub(a, b));
        }
        if op == b"+" || op == b"add" || op == b"add.trap" || op == b"add.wrap" {
            let mut acc = self.parse_depth(src, pos, depth)?;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() || src[*pos] == b')' {
                    break;
                }
                let rhs = self.parse_depth(src, pos, depth)?;
                acc = self.add(Expr::Add(acc, rhs))?;
            }
            return Some(acc);
        }
        if op == b"*" || op == b"mul" || op == b"mul.trap" || op == b"mul.wrap" {
            let mut acc = self.parse_depth(src, pos, depth)?;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() || src[*pos] == b')' {
                    break;
                }
                let rhs = self.parse_depth(src, pos, depth)?;
                acc = self.add(Expr::Mul(acc, rhs))?;
            }
            return Some(acc);
        }
        if op == b"band" || op == b"and.bits" || op == b"bitand" {
            let a = self.parse_depth(src, pos, depth)?;
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::BitAnd(a, b));
        }
        if op == b"bor" || op == b"or.bits" || op == b"bitor" {
            let a = self.parse_depth(src, pos, depth)?;
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::BitOr(a, b));
        }
        if op == b"bxor" || op == b"xor" || op == b"bitxor" {
            let a = self.parse_depth(src, pos, depth)?;
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::BitXor(a, b));
        }
        if op == b"shl" || op == b"shl.mask" || op == b"shl.trap" || op == b"shl.wrap" {
            let a = self.parse_depth(src, pos, depth)?;
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Shl(a, b));
        }
        if op == b"shr"
            || op == b"shr.mask"
            || op == b"shr.trap"
            || op == b"shr.wrap"
            || op == b"shr.u"
        {
            let a = self.parse_depth(src, pos, depth)?;
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Shr(a, b));
        }
        if op == b"and" {
            let mut acc = self.parse_depth(src, pos, depth)?;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() || src[*pos] == b')' {
                    break;
                }
                let rhs = self.parse_depth(src, pos, depth)?;
                acc = self.add(Expr::And(acc, rhs))?;
            }
            return Some(acc);
        }
        if op == b"or" {
            let mut acc = self.parse_depth(src, pos, depth)?;
            loop {
                skip_ws(src, pos);
                if *pos >= src.len() || src[*pos] == b')' {
                    break;
                }
                let rhs = self.parse_depth(src, pos, depth)?;
                acc = self.add(Expr::Or(acc, rhs))?;
            }
            return Some(acc);
        }
        if op == b"=>" || op == b"implies" {
            let a = self.parse_depth(src, pos, depth)?;
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Implies(a, b));
        }
        if op == b"if" || op == b"ite" {
            let c = self.parse_depth(src, pos, depth)?;
            let t = self.parse_depth(src, pos, depth)?;
            let e = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Ite(c, t, e));
        }
        let cmp = match op {
            b"=" | b"==" | b"eq" => Some(CmpOp::Eq),
            b"!=" | b"ne" => Some(CmpOp::Ne),
            b"<" | b"lt" | b"lt.u" => Some(CmpOp::Lt),
            b"<=" | b"le" | b"le.u" => Some(CmpOp::Le),
            b">" | b"gt" | b"gt.u" => Some(CmpOp::Gt),
            b">=" | b"ge" | b"ge.u" => Some(CmpOp::Ge),
            _ => None,
        };
        if let Some(c) = cmp {
            let a = self.parse_depth(src, pos, depth)?;
            let b = self.parse_depth(src, pos, depth)?;
            return self.add(Expr::Cmp(c, a, b));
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

    fn format_bin(&self, op: &[u8], a: u16, b: u16, out: &mut [u8], pos: &mut usize) -> bool {
        write_bytes(b"(", out, pos)
            && write_bytes(op, out, pos)
            && write_bytes(b" ", out, pos)
            && self.format(a, out, pos)
            && write_bytes(b" ", out, pos)
            && self.format(b, out, pos)
            && write_bytes(b")", out, pos)
    }
}

pub fn skip_ws(src: &[u8], pos: &mut usize) {
    while *pos < src.len() {
        let b = src[*pos];
        if b == b' ' || b == b'\t' || b == b'\r' || b == b'\n' || b == b',' {
            *pos += 1;
        } else if b == b';' {
            while *pos < src.len() && src[*pos] != b'\n' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
}

pub fn is_delim(b: u8) -> bool {
    b == b' '
        || b == b'\t'
        || b == b'\r'
        || b == b'\n'
        || b == b','
        || b == b'('
        || b == b')'
        || b == b'['
        || b == b']'
        || b == b'{'
        || b == b'}'
        || b == b';'
        || b == b'"'
}

pub fn skip_sexpr(src: &[u8], pos: &mut usize) -> Option<()> {
    skip_sexpr_depth(src, pos, 0)
}

fn skip_sexpr_depth(src: &[u8], pos: &mut usize, depth: usize) -> Option<()> {
    if depth >= 128 {
        return None;
    }
    skip_ws(src, pos);
    if *pos >= src.len() {
        return None;
    }
    let b = src[*pos];
    if b == b'(' || b == b'[' || b == b'{' {
        let close = match b {
            b'(' => b')',
            b'[' => b']',
            _ => b'}',
        };
        *pos += 1;
        loop {
            skip_ws(src, pos);
            if *pos >= src.len() {
                return None;
            }
            if src[*pos] == close {
                *pos += 1;
                return Some(());
            }
            skip_sexpr_depth(src, pos, depth + 1)?;
        }
    } else if b == b'"' {
        *pos += 1;
        while *pos < src.len() {
            if src[*pos] == b'\\' && *pos + 1 < src.len() {
                *pos += 2;
            } else if src[*pos] == b'"' {
                *pos += 1;
                return Some(());
            } else {
                *pos += 1;
            }
        }
        None
    } else {
        let start = *pos;
        while *pos < src.len() && !is_delim(src[*pos]) {
            *pos += 1;
        }
        if *pos == start {
            return None;
        }
        Some(())
    }
}

pub fn parse_i128(tok: &[u8]) -> Option<i128> {
    if tok.is_empty() {
        return None;
    }
    let mut i = 0;
    let neg = if tok[0] == b'-' {
        i = 1;
        true
    } else if tok[0] == b'+' {
        i = 1;
        false
    } else {
        false
    };
    if i >= tok.len() {
        return None;
    }
    let mut radix: u128 = 10;
    if i + 2 <= tok.len() && tok[i] == b'0' && (tok[i + 1] == b'x' || tok[i + 1] == b'X') {
        radix = 16;
        i += 2;
        if i >= tok.len() {
            return None;
        }
    }
    let mut val: u128 = 0;
    let mut digits = 0usize;
    while i < tok.len() {
        let b = tok[i];
        if b == b'_' {
            i += 1;
            continue;
        }
        let d = if b >= b'0' && b <= b'9' {
            (b - b'0') as u128
        } else if radix == 16 && b >= b'a' && b <= b'f' {
            (10 + b - b'a') as u128
        } else if radix == 16 && b >= b'A' && b <= b'F' {
            (10 + b - b'A') as u128
        } else {
            return None;
        };
        val = val.checked_mul(radix)?.checked_add(d)?;
        digits += 1;
        i += 1;
    }
    if digits == 0 {
        return None;
    }
    if neg {
        let limit = (i128::MAX as u128) + 1;
        if val > limit {
            return None;
        }
        if val == limit {
            Some(i128::MIN)
        } else {
            Some(-(val as i128))
        }
    } else {
        if val > i128::MAX as u128 {
            return None;
        }
        Some(val as i128)
    }
}

pub fn write_bytes(src: &[u8], out: &mut [u8], pos: &mut usize) -> bool {
    if *pos + src.len() > out.len() {
        return false;
    }
    let mut i = 0;
    while i < src.len() {
        out[*pos] = src[i];
        *pos += 1;
        i += 1;
    }
    true
}

pub fn write_i128(n: i128, out: &mut [u8], pos: &mut usize) -> bool {
    let mut buf = [0u8; 44];
    let mut len = 0usize;
    let mut mag: u128 = if n < 0 {
        if !write_bytes(b"-", out, pos) {
            return false;
        }
        if n == i128::MIN {
            (i128::MAX as u128) + 1
        } else {
            (-n) as u128
        }
    } else {
        n as u128
    };
    if mag == 0 {
        return write_bytes(b"0", out, pos);
    }
    while mag > 0 {
        buf[len] = b'0' + (mag % 10) as u8;
        mag /= 10;
        len += 1;
    }
    while len > 0 {
        len -= 1;
        if *pos >= out.len() {
            return false;
        }
        out[*pos] = buf[len];
        *pos += 1;
    }
    true
}
