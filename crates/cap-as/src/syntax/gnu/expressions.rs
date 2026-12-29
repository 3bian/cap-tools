// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;
use crate::assembler::{Assembler, Pass, Place};
use crate::fault::Fault;
use crate::syntax::statement::{HERE, Operator};
use super::{Cursor, DEPTH, Gnu, NAME, NUMERIC, Value, append, decimal, hex_digit, symbol_char, unescape};

static INFIX_BP: [InfixRule; 20] = [
    InfixRule { lbp: 1, op: b"||", rbp: 2, token: b"||" },
    InfixRule { lbp: 3, op: b"&&", rbp: 4, token: b"&&" },
    InfixRule { lbp: 5, op: b"==", rbp: 6, token: b"==" },
    InfixRule { lbp: 5, op: b"!=", rbp: 6, token: b"!=" },
    InfixRule { lbp: 5, op: b"!=", rbp: 6, token: b"<>" },
    InfixRule { lbp: 5, op: b"<=", rbp: 6, token: b"<=" },
    InfixRule { lbp: 5, op: b">=", rbp: 6, token: b">=" },
    InfixRule { lbp: 5, op: b"<", rbp: 6, token: b"<" },
    InfixRule { lbp: 5, op: b">", rbp: 6, token: b">" },
    InfixRule { lbp: 5, op: b"+", rbp: 6, token: b"+" },
    InfixRule { lbp: 5, op: b"-", rbp: 6, token: b"-" },
    InfixRule { lbp: 7, op: b"|", rbp: 8, token: b"|" },
    InfixRule { lbp: 7, op: b"&", rbp: 8, token: b"&" },
    InfixRule { lbp: 7, op: b"^", rbp: 8, token: b"^" },
    InfixRule { lbp: 7, op: b"!", rbp: 8, token: b"!" },
    InfixRule { lbp: 9, op: b"*", rbp: 10, token: b"*" },
    InfixRule { lbp: 9, op: b"/", rbp: 10, token: b"/" },
    InfixRule { lbp: 9, op: b"%", rbp: 10, token: b"%" },
    InfixRule { lbp: 9, op: b"<<", rbp: 10, token: b"<<" },
    InfixRule { lbp: 9, op: b">>", rbp: 10, token: b">>" },
];

#[derive(Clone, Copy)]
struct InfixRule {
    lbp: u8,
    op: &'static [u8],
    rbp: u8,
    token: &'static [u8],
}

impl Gnu {
    fn binary(
        &mut self,
        asm: &mut Assembler,
        op: &[u8],
        a: Value,
        b: Value,
    ) -> Result<Value, Fault> {
        if op == b"+" || op == b"-" {
            let mut v = a;
            if b.operator != Operator::None {
                if v.operator != Operator::None {
                    v.bad = true;
                }
                v.operator = b.operator;
            }
            v.bad |= b.bad;
            if op == b"+" {
                v.addend = v.addend.wrapping_add(b.addend);
            } else {
                v.addend = v.addend.wrapping_sub(b.addend);
            }
            let (bp, bpc, bm, bmc) = if op == b"+" {
                (b.plus, b.plus_count, b.minus, b.minus_count)
            } else {
                (b.minus, b.minus_count, b.plus, b.plus_count)
            };
            let mut i = 0;
            while i < bpc {
                if v.plus_count == 2 {
                    v.bad = true;
                } else {
                    v.plus[v.plus_count] = bp[i];
                    v.plus_count += 1;
                }
                i += 1;
            }
            i = 0;
            while i < bmc {
                if v.minus_count == 2 {
                    v.bad = true;
                } else {
                    v.minus[v.minus_count] = bm[i];
                    v.minus_count += 1;
                }
                i += 1;
            }
            return self.fold(asm, v);
        }
        if !a.constant() || !b.constant() {
            let mut v = Value::number(0);
            v.bad = asm.stage == Pass::Encode;
            return Ok(v);
        }
        let (x, y) = (a.addend, b.addend);
        let r = match op {
            b"*" => x.wrapping_mul(y),
            b"/" => {
                if y == 0 {
                    0
                } else {
                    x.wrapping_div(y)
                }
            }
            b"%" => {
                if y == 0 {
                    0
                } else {
                    x.wrapping_rem(y)
                }
            }
            b"<<" => x.wrapping_shl(y as u32),
            b">>" => x.wrapping_shr(y as u32),
            b"|" => x | y,
            b"&" => x & y,
            b"^" => x ^ y,
            b"!" => x | !y,
            b"==" => -((x == y) as i64),
            b"!=" => -((x != y) as i64),
            b"<" => -((x < y) as i64),
            b">" => -((x > y) as i64),
            b"<=" => -((x <= y) as i64),
            b">=" => -((x >= y) as i64),
            b"&&" => (x != 0 && y != 0) as i64,
            b"||" => (x != 0 || y != 0) as i64,
            _ => 0,
        };
        Ok(Value::number(r))
    }

    pub(super) fn evaluate(&mut self, asm: &mut Assembler, text: &[u8]) -> Result<Value, Fault> {
        let mut c = Cursor::new(text);
        let v = self.parse_expr(asm, &mut c)?;
        if !c.done() {
            return Err(self.fault(b"E002", &[b"unexpected text in expression: ", c.rest()]));
        }
        Ok(v)
    }

    fn fold(&mut self, asm: &mut Assembler, v: Value) -> Result<Value, Fault> {
        let mut v = v;
        let mut i = 0;
        while i < v.plus_count {
            let p = asm.place(v.plus[i])?;
            let mut j = 0;
            let mut paired = false;
            while j < v.minus_count && !paired {
                let m = asm.place(v.minus[j])?;
                let value = match (p, m) {
                    (Place::Defined(a, x), Place::Defined(b, y)) if a == b && !asm.relax => {
                        Some(x as i64 - y as i64)
                    }
                    (Place::Unknown, _) | (_, Place::Unknown) => Some(0),
                    _ => None,
                };
                if let Some(d) = value {
                    v.addend = v.addend.wrapping_add(d);
                    v.plus[i] = v.plus[v.plus_count - 1];
                    v.plus_count -= 1;
                    v.minus[j] = v.minus[v.minus_count - 1];
                    v.minus_count -= 1;
                    paired = true;
                }
                j += 1;
            }
            if !paired {
                i += 1;
            }
        }
        Ok(v)
    }

    pub(super) fn numeric_label(
        &mut self,
        asm: &mut Assembler,
        n: u64,
        offset: u32,
        define: bool,
    ) -> Result<u32, Fault> {
        let mut i = 0;
        while i < self.numeric_count && self.numeric[i].0 != n {
            i += 1;
        }
        if i == self.numeric_count {
            if self.numeric_count == NUMERIC {
                return Err(self.fault(b"R010", &[b"too many numeric labels"]));
            }
            self.numeric[i] = (n, 0);
            self.numeric_count += 1;
        }
        if define {
            self.numeric[i].1 += 1;
        }
        let count = self.numeric[i].1 + offset;
        let mut t = [0u8; 64];
        let mut k = 0;
        append(&mut t, &mut k, b".L");
        let mut d = [0u8; 24];
        let dn = number::decimal(n, &mut d);
        append(&mut t, &mut k, &d[..dn]);
        append(&mut t, &mut k, b"\x02");
        let cn = number::decimal(count as u64, &mut d);
        append(&mut t, &mut k, &d[..cn]);
        asm.intern(&t[..k])
    }

    pub(super) fn parse_expr(
        &mut self,
        asm: &mut Assembler,
        c: &mut Cursor,
    ) -> Result<Value, Fault> {
        self.parse_expr_bp(asm, c, 0)
    }

    fn parse_expr_bp(
        &mut self,
        asm: &mut Assembler,
        c: &mut Cursor,
        min_bp: u8,
    ) -> Result<Value, Fault> {
        let mut left = self.parse_unary(asm, c, 0)?;
        loop {
            c.skip();
            let rule = match peek_infix(c) {
                Some(r) if r.lbp >= min_bp => r,
                _ => return Ok(left),
            };
            c.advance(rule.token.len());
            let right = self.parse_expr_bp(asm, c, rule.rbp)?;
            left = self.binary(asm, rule.op, left, right)?;
        }
    }

    fn parse_number(&mut self, asm: &mut Assembler, c: &mut Cursor) -> Result<Value, Fault> {
        let start = c.offset();
        let text = c.bytes();
        let mut i = start;
        let mut v: u64 = 0;
        if text[i] == b'0' && i + 1 < text.len() && (text[i + 1] == b'x' || text[i + 1] == b'X') {
            i += 2;
            while i < text.len() && text[i].is_ascii_hexdigit() {
                v = v.wrapping_mul(16).wrapping_add(hex_digit(text[i]) as u64);
                i += 1;
            }
        } else if text[i] == b'0'
            && i + 1 < text.len()
            && (text[i + 1] == b'b' || text[i + 1] == b'B')
            && i + 2 < text.len()
            && (text[i + 2] == b'0' || text[i + 2] == b'1')
        {
            i += 2;
            while i < text.len() && (text[i] == b'0' || text[i] == b'1') {
                v = v * 2 + (text[i] - b'0') as u64;
                i += 1;
            }
        } else {
            while i < text.len() && text[i].is_ascii_digit() {
                i += 1;
            }
            if i < text.len()
                && (text[i] == b'b' || text[i] == b'f')
                && !(i + 1 < text.len() && symbol_char(text[i + 1]))
            {
                let n = match decimal(&text[start..i]) {
                    Some(n) => n,
                    None => 0,
                };
                let forward = text[i] == b'f';
                c.advance(i + 1 - start);
                let id = self.numeric_label(asm, n, if forward { 1 } else { 0 }, false)?;
                let mut val = Value::number(0);
                val.plus[0] = id;
                val.plus_count = 1;
                return Ok(val);
            }
            let octal = text[start] == b'0' && i - start > 1;
            let mut k = start;
            while k < i {
                v = if octal {
                    v.wrapping_mul(8).wrapping_add((text[k] - b'0') as u64)
                } else {
                    v.wrapping_mul(10).wrapping_add((text[k] - b'0') as u64)
                };
                k += 1;
            }
        }
        if i < text.len() && (text[i] == b'u' || text[i] == b'U') {
            i += 1;
        }
        let mut l = 0;
        while l < 2 && i < text.len() && (text[i] == b'l' || text[i] == b'L') {
            i += 1;
            l += 1;
        }
        c.advance(i - start);
        Ok(Value::number(v as i64))
    }

    fn parse_primary(&mut self, asm: &mut Assembler, c: &mut Cursor) -> Result<Value, Fault> {
        c.skip();
        let ch = c.peek();
        if ch == b'(' {
            c.advance(1);
            let v = self.parse_expr(asm, c)?;
            if !c.eat(b')') {
                return Err(self.fault(b"E002", &[b"expected )"]));
            }
            return Ok(v);
        }
        if ch == b'%' {
            c.advance(1);
            let op = c.name();
            let operator = match Operator::parse(op) {
                Some(o) => o,
                None => return Err(self.fault(b"A004", &[b"unknown relocation operator %", op])),
            };
            if !c.eat(b'(') {
                return Err(self.fault(b"E002", &[b"expected ( after %", op]));
            }
            let mut v = self.parse_expr(asm, c)?;
            if !c.eat(b')') {
                return Err(self.fault(b"E002", &[b"expected )"]));
            }
            if v.operator != Operator::None {
                v.bad = true;
            }
            v.operator = operator;
            return Ok(v);
        }
        if ch == b'\'' {
            c.advance(1);
            let mut v = c.peek() as i64;
            if c.peek() == b'\\' {
                c.advance(1);
                let mut o = [0u8; 1];
                let e = [b'\\', c.peek()];
                unescape(&e, &mut o);
                v = o[0] as i64;
            }
            c.advance(1);
            if c.peek() == b'\'' {
                c.advance(1);
            }
            return Ok(Value::number(v));
        }
        if ch.is_ascii_digit() {
            return self.parse_number(asm, c);
        }
        if ch == b'.' && !symbol_char(c.peek2()) {
            c.advance(1);
            let mut v = Value::number(0);
            v.plus[0] = HERE;
            v.plus_count = 1;
            return Ok(v);
        }
        let name = c.name();
        if name.is_empty() {
            return Err(self.fault(b"E002", &[b"expected an expression"]));
        }
        let mut n = [0u8; NAME];
        let l = if name.len() > NAME { NAME } else { name.len() };
        n[..l].copy_from_slice(&name[..l]);
        if c.peek() == b'@' {
            c.advance(1);
            c.name();
        }
        let id = asm.intern(&n[..l])?;
        if let Place::Absolute(x) = asm.place(id)? {
            return Ok(Value::number(x));
        }
        let mut v = Value::number(0);
        v.plus[0] = id;
        v.plus_count = 1;
        Ok(v)
    }

    fn parse_unary(
        &mut self,
        asm: &mut Assembler,
        c: &mut Cursor,
        depth: usize,
    ) -> Result<Value, Fault> {
        if depth > DEPTH {
            return Err(self.fault(b"R010", &[b"expression nested too deeply"]));
        }
        c.skip();
        let ch = c.peek();
        if ch == b'-' || ch == b'~' || ch == b'!' || ch == b'+' {
            c.advance(1);
            let v = self.parse_unary(asm, c, depth + 1)?;
            if ch == b'+' {
                return Ok(v);
            }
            if ch == b'-' {
                let mut n = v;
                n.addend = v.addend.wrapping_neg();
                n.plus = v.minus;
                n.plus_count = v.minus_count;
                n.minus = v.plus;
                n.minus_count = v.plus_count;
                if v.operator != Operator::None {
                    n.bad = true;
                }
                return Ok(n);
            }
            if !v.constant() {
                let mut n = Value::number(0);
                n.bad = asm.stage == Pass::Encode;
                return Ok(n);
            }
            return Ok(Value::number(if ch == b'~' {
                !v.addend
            } else {
                (v.addend == 0) as i64
            }));
        }
        self.parse_primary(asm, c)
    }
}

fn peek_infix(c: &Cursor) -> Option<InfixRule> {
    let a = c.peek();
    let b = c.peek2();
    if a == 0 {
        return None;
    }
    let mut best: Option<InfixRule> = None;
    let mut i = 0;
    while i < INFIX_BP.len() {
        let r = INFIX_BP[i];
        let matched = if r.token.len() == 2 {
            a == r.token[0] && b == r.token[1]
        } else if r.token == b"%" {
            a == b'%' && !b.is_ascii_alphabetic()
        } else {
            a == r.token[0]
        };
        if matched {
            let better = match best {
                Some(prev) => r.token.len() > prev.token.len(),
                None => true,
            };
            if better {
                best = Some(r);
            }
        }
        i += 1;
    }
    best
}
