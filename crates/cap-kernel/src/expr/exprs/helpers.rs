// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use super::Exprs;
use super::super::cmp_op::CmpOp;
use super::super::expr::Expr;
use super::super::{is_delim, parse_i128, skip_sexpr, skip_ws, write_bytes};

impl Exprs {
    pub(super) fn format_bin(&self, op: &[u8], a: u16, b: u16, out: &mut [u8], pos: &mut usize) -> bool {
        write_bytes(b"(", out, pos)
            && write_bytes(op, out, pos)
            && write_bytes(b" ", out, pos)
            && self.format(a, out, pos)
            && write_bytes(b" ", out, pos)
            && self.format(b, out, pos)
            && write_bytes(b")", out, pos)
    }

    pub(super) fn parse_call(&mut self, op: &[u8], src: &[u8], pos: &mut usize, depth: usize) -> Option<u16> {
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

    pub(super) fn parse_depth(&mut self, src: &[u8], pos: &mut usize, depth: usize) -> Option<u16> {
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

    pub(super) fn subst_vars_bin(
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
}
