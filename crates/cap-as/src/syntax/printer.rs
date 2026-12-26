// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;

use crate::assembler::Assembler;
use crate::syntax::statement::{Expr, Form, HERE, Kind, NO_SYMBOL, Operator, Statement};

pub const LINE: usize = 16384;

pub fn statement(asm: &mut Assembler, s: &Statement, out: &mut [u8; LINE]) -> Option<usize> {
    let mut w = Line { out, at: 0 };
    let name = s.name();
    match s.form {
        Form::Label => {
            w.put(b"(label ");
            if s.count > 0 {
                expr(asm, &mut w, s.operands[0].expr);
            }
            w.put(b")\n");
            return w.done();
        }
        Form::AsmText => return Some(0),
        Form::Directive if name == b".file" || name == b".loc" => return Some(0),
        _ => {}
    }
    let printed_name: &[u8] = if s.form == Form::Directive {
        match name {
            b".2byte" => b".half",
            b".4byte" => b".word",
            b".8byte" => b".dword",
            _ => name,
        }
    } else {
        name
    };
    w.put(b"(");
    w.put(printed_name);
    let mut i = 0;
    while i < s.count {
        let o = &s.operands[i];
        if o.key != NO_SYMBOL {
            i += 1;
            continue;
        }
        w.put(b" ");
        match o.kind {
            Kind::Text => text(&mut w, s.text_of(i)),
            Kind::Mem => {
                w.put(b"(mem ");
                symbol(asm, &mut w, o.base);
                w.put(b" ");
                expr(asm, &mut w, o.expr);
                w.put(b")");
            }
            Kind::Expr => expr(asm, &mut w, o.expr),
        }
        i += 1;
    }
    attributes(asm, &mut w, s);
    w.put(b")\n");
    w.done()
}

fn attributes(asm: &mut Assembler, w: &mut Line, s: &Statement) {
    let mut first = true;
    let mut i = 0;
    while i < s.count {
        let key = s.operands[i].key;
        if key == NO_SYMBOL || seen_before(s, i) {
            i += 1;
            continue;
        }
        w.put(if first { b" {" } else { b" " });
        first = false;
        symbol(asm, w, key);
        let mut count = 0;
        let mut j = i;
        while j < s.count {
            if s.operands[j].key == key {
                count += 1;
            }
            j += 1;
        }
        w.put(if count > 1 { b" [" } else { b" " });
        let mut j = i;
        let mut gap = false;
        while j < s.count {
            if s.operands[j].key == key {
                if gap {
                    w.put(b" ");
                }
                gap = true;
                if s.operands[j].kind == Kind::Text {
                    text(w, s.text_of(j));
                } else {
                    expr(asm, w, s.operands[j].expr);
                }
            }
            j += 1;
        }
        if count > 1 {
            w.put(b"]");
        }
        i += 1;
    }
    if !first {
        w.put(b"}");
    }
}

fn seen_before(s: &Statement, i: usize) -> bool {
    let mut j = 0;
    while j < i {
        if s.operands[j].key == s.operands[i].key {
            return true;
        }
        j += 1;
    }
    false
}

fn expr(asm: &mut Assembler, w: &mut Line, e: Expr) {
    if e.operator != Operator::None {
        w.put(b"(%");
        w.put(e.operator.name());
        w.put(b" ");
        let inner = Expr {
            operator: Operator::None,
            plus: e.plus,
            minus: e.minus,
            addend: 0,
        };
        if e.plus == NO_SYMBOL && e.minus == NO_SYMBOL {
            integer(w, e.addend);
        } else {
            expr(asm, w, inner);
            if e.addend != 0 {
                w.put(b" ");
                integer(w, e.addend);
            }
        }
        w.put(b")");
        return;
    }
    if e.plus == NO_SYMBOL && e.minus == NO_SYMBOL {
        integer(w, e.addend);
        return;
    }
    if e.addend != 0 {
        w.put(b"(+ ");
    }
    if e.minus != NO_SYMBOL {
        if e.plus == NO_SYMBOL {
            w.put(b"(- ");
        } else {
            w.put(b"(- ");
            symbol(asm, w, e.plus);
            w.put(b" ");
        }
        symbol(asm, w, e.minus);
        w.put(b")");
    } else {
        symbol(asm, w, e.plus);
    }
    if e.addend != 0 {
        w.put(b" ");
        integer(w, e.addend);
        w.put(b")");
    }
}

fn symbol(asm: &mut Assembler, w: &mut Line, id: u32) {
    if id == HERE {
        w.put(b"(here)");
        return;
    }
    let mut t = [0u8; 1024];
    let n = asm.text(id, &mut t);
    let mut i = 0;
    while i < n {
        if t[i] == 0x02 {
            t[i] = b'!';
        }
        i += 1;
    }
    w.put(&t[..n]);
}

fn integer(w: &mut Line, v: i64) {
    let mut d = [0u8; 24];
    if v < 0 {
        w.put(b"-");
        let n = number::decimal(v.unsigned_abs(), &mut d);
        w.put(&d[..n]);
    } else {
        let n = number::decimal(v as u64, &mut d);
        w.put(&d[..n]);
    }
}

fn text(w: &mut Line, t: &[u8]) {
    w.put(b"\"");
    let mut i = 0;
    while i < t.len() {
        let b = t[i];
        match b {
            b'"' => w.put(b"\\\""),
            b'\\' => w.put(b"\\\\"),
            7 => w.put(b"\\a"),
            8 => w.put(b"\\b"),
            9 => w.put(b"\\t"),
            10 => w.put(b"\\n"),
            13 => w.put(b"\\r"),
            _ if b < 32 || b >= 127 => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                w.put(b"\\x");
                w.put(&[HEX[(b >> 4) as usize], HEX[(b & 15) as usize]]);
                w.put(b";");
            }
            _ => w.put(&[b]),
        }
        i += 1;
    }
    w.put(b"\"");
}

struct Line<'a> {
    out: &'a mut [u8; LINE],
    at: usize,
}

impl Line<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if self.at + bytes.len() <= LINE {
            self.out[self.at..self.at + bytes.len()].copy_from_slice(bytes);
        }
        self.at += bytes.len();
    }

    fn done(&self) -> Option<usize> {
        if self.at <= LINE { Some(self.at) } else { None }
    }
}
