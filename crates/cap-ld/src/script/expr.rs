// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::script::unsupported::Unsupported;
use super::lexer::parse_u64;
use super::{Expr, Kind, Script};

static INFIX_BP: [(BinOp, u8, u8); 8] = [
    (BinOp::BitOr, 1, 2),
    (BinOp::BitAnd, 3, 4),
    (BinOp::Shl, 5, 6),
    (BinOp::Shr, 5, 6),
    (BinOp::Add, 7, 8),
    (BinOp::Sub, 7, 8),
    (BinOp::Mul, 9, 10),
    (BinOp::Div, 9, 10),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum BinOp {
    Add,
    BitAnd,
    BitOr,
    Div,
    Mul,
    Shl,
    Shr,
    Sub,
}

impl Script {
    pub(super) fn parse_expr(&mut self) -> Result<Expr, Unsupported> {
        self.parse_expr_bp(0)
    }

    pub(super) fn parse_expr_bp(&mut self, min_bp: u8) -> Result<Expr, Unsupported> {
        let mut left = self.parse_unary()?;
        while let Some((op, l_bp, r_bp, two_tokens)) = self.peek_binop() {
            if l_bp < min_bp {
                break;
            }
            self.next_token();
            if two_tokens {
                self.next_token();
            }
            let right = self.parse_expr_bp(r_bp)?;
            left = apply_binop(left, op, right);
        }
        Ok(left)
    }

    pub(super) fn parse_primary(&mut self) -> Result<Expr, Unsupported> {
        let t = self.next_token();
        if t.kind == Kind::End {
            return Err(self.unsupported(b"syntax this reader does not know", &t));
        }
        if self.is(&t, b"(") {
            let inner = self.parse_expr()?;
            self.expect(b")")?;
            return Ok(inner);
        }
        if self.is(&t, b"ABSOLUTE") {
            self.expect(b"(")?;
            let inner = self.parse_expr()?;
            self.expect(b")")?;
            return Ok(inner);
        }
        if self.is(&t, b"ALIGN") {
            self.expect(b"(")?;
            let first = self.parse_expr()?;
            let comma = self.peek_token();
            let align_expr = if self.is(&comma, b",") {
                self.next_token();
                self.parse_expr()?
            } else {
                first
            };
            self.expect(b")")?;
            return match align_expr {
                Expr::Num(n) => Ok(Expr::Align(if n == 0 { 1 } else { n })),
                _ => Err(self.unsupported(b"ALIGN of something not a number", &t)),
            };
        }
        if self.is(&t, b"ADDR") || self.is(&t, b"LOADADDR") {
            self.expect(b"(")?;
            let sec = self.next_token();
            self.expect(b")")?;
            return Ok(Expr::AddrOffset {
                offset: 0,
                sec: (sec.start, sec.end),
            });
        }
        if self.is(&t, b"SIZEOF") {
            self.expect(b"(")?;
            let sec = self.next_token();
            self.expect(b")")?;
            return Ok(Expr::Sizeof {
                sec: (sec.start, sec.end),
            });
        }
        if self.is(&t, b"SIZEOF_HEADERS") {
            return Ok(Expr::SizeofHeaders);
        }
        if self.is(&t, b".") {
            return Ok(Expr::Dot(0));
        }
        if t.kind == Kind::Word {
            let slice = &self.text[t.start..t.end];
            if let Some(n) = parse_u64(slice) {
                return Ok(Expr::Num(n));
            }
            let p = self.peek_token();
            if self.is(&p, b"(") {
                self.skip_parens()?;
                return Ok(Expr::Complex);
            }
            return Ok(Expr::Sym {
                name: (t.start, t.end),
                offset: 0,
            });
        }
        Err(self.unsupported(b"syntax this reader does not know", &t))
    }

    pub(super) fn parse_unary(&mut self) -> Result<Expr, Unsupported> {
        let p = self.peek_token();
        if self.is(&p, b"-") {
            self.next_token();
            let v = self.parse_unary()?;
            return Ok(match v {
                Expr::Num(n) => Expr::Num(0u64.wrapping_sub(n)),
                _ => Expr::Complex,
            });
        }
        if self.is(&p, b"+") {
            self.next_token();
            return self.parse_unary();
        }
        if self.is(&p, b"~") {
            self.next_token();
            let v = self.parse_unary()?;
            return Ok(match v {
                Expr::Num(n) => Expr::Num(!n),
                _ => Expr::Complex,
            });
        }
        self.parse_primary()
    }

    fn peek_binop(&mut self) -> Option<(BinOp, u8, u8, bool)> {
        let p = self.peek_token();
        if p.kind == Kind::End {
            return None;
        }
        let op = if self.is(&p, b"|") {
            Some((BinOp::BitOr, false))
        } else if self.is(&p, b"&") {
            Some((BinOp::BitAnd, false))
        } else if self.is(&p, b"+") {
            Some((BinOp::Add, false))
        } else if self.is(&p, b"-") {
            Some((BinOp::Sub, false))
        } else if self.is(&p, b"*") {
            Some((BinOp::Mul, false))
        } else if self.is(&p, b"/") {
            Some((BinOp::Div, false))
        } else if self.is(&p, b"<") || self.is(&p, b">") {
            let saved = (self.at, self.line, self.peeked);
            let first = self.next_token();
            let second = self.peek_token();
            self.at = saved.0;
            self.line = saved.1;
            self.peeked = saved.2;
            if second.start == first.end && self.is(&first, b"<") && self.is(&second, b"<") {
                Some((BinOp::Shl, true))
            } else if second.start == first.end && self.is(&first, b">") && self.is(&second, b">")
            {
                Some((BinOp::Shr, true))
            } else {
                None
            }
        } else {
            None
        };
        let (kind, two) = op?;
        let (l_bp, r_bp) = lookup_bp(kind)?;
        Some((kind, l_bp, r_bp, two))
    }
}

fn apply_binop(left: Expr, op: BinOp, right: Expr) -> Expr {
    match op {
        BinOp::Add => combine_add(left, right, true),
        BinOp::Sub => combine_add(left, right, false),
        BinOp::BitOr => match (left, right) {
            (Expr::Num(a), Expr::Num(b)) => Expr::Num(a | b),
            _ => Expr::Complex,
        },
        BinOp::BitAnd => match (left, right) {
            (Expr::Num(a), Expr::Num(b)) => Expr::Num(a & b),
            _ => Expr::Complex,
        },
        BinOp::Shl => match (left, right) {
            (Expr::Num(a), Expr::Num(b)) => Expr::Num(a.wrapping_shl((b & 63) as u32)),
            _ => Expr::Complex,
        },
        BinOp::Shr => match (left, right) {
            (Expr::Num(a), Expr::Num(b)) => Expr::Num(a.wrapping_shr((b & 63) as u32)),
            _ => Expr::Complex,
        },
        BinOp::Mul => match (left, right) {
            (Expr::Num(a), Expr::Num(b)) => Expr::Num(a.wrapping_mul(b)),
            _ => Expr::Complex,
        },
        BinOp::Div => match (left, right) {
            (Expr::Num(a), Expr::Num(b)) => match a.checked_div(b) {
                Some(q) => Expr::Num(q),
                None => Expr::Complex,
            },
            _ => Expr::Complex,
        },
    }
}

fn combine_add(left: Expr, right: Expr, is_add: bool) -> Expr {
    match (left, right) {
        (Expr::Num(a), Expr::Num(b)) => Expr::Num(if is_add {
            a.wrapping_add(b)
        } else {
            a.wrapping_sub(b)
        }),
        (Expr::Dot(o), Expr::Num(b)) => {
            let delta = if is_add {
                b as i64
            } else {
                (0u64.wrapping_sub(b)) as i64
            };
            Expr::Dot(o.wrapping_add(delta))
        }
        (Expr::Sym { name, offset }, Expr::Num(b)) => {
            let delta = if is_add {
                b as i64
            } else {
                (0u64.wrapping_sub(b)) as i64
            };
            Expr::Sym {
                name,
                offset: offset.wrapping_add(delta),
            }
        }
        (Expr::AddrOffset { sec, offset }, Expr::Num(b)) => {
            let delta = if is_add {
                b as i64
            } else {
                (0u64.wrapping_sub(b)) as i64
            };
            Expr::AddrOffset {
                offset: offset.wrapping_add(delta),
                sec,
            }
        }
        (Expr::Dot(0), Expr::Sym { name, offset: 0 }) if !is_add => Expr::Diff {
            lhs: (0, 0),
            lhs_dot: true,
            rhs: name,
        },
        (
            Expr::Sym {
                name: lhs,
                offset: 0,
            },
            Expr::Sym {
                name: rhs,
                offset: 0,
            },
        ) if !is_add => Expr::Diff {
            lhs,
            lhs_dot: false,
            rhs,
        },
        _ => Expr::Complex,
    }
}

fn lookup_bp(op: BinOp) -> Option<(u8, u8)> {
    let mut i = 0;
    while i < INFIX_BP.len() {
        if INFIX_BP[i].0 == op {
            return Some((INFIX_BP[i].1, INFIX_BP[i].2));
        }
        i += 1;
    }
    None
}

pub(super) fn matches_align(e: &Expr) -> bool {
    match e {
        Expr::Align(_) => true,
        _ => false,
    }
}

pub(super) fn matches_dot_zero(e: &Expr) -> bool {
    match e {
        Expr::Dot(0) => true,
        _ => false,
    }
}
