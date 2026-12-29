// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number;
use cap_common_riscv::encoding::li;
use crate::assembler::{Assembler, Pass};
use crate::fault::Fault;
use crate::syntax::statement::{
    Expr, Form, Kind, NO_SYMBOL, OPERANDS, Operand, Operator, Statement,
};
use super::pseudo::is_register;
use super::{Cursor, Gnu, NAME, TEXT, Value, append, space, split, trim, unescape};

impl Gnu {
    pub(super) fn emit(&mut self, s: &Statement) -> Result<(), Fault> {
        let q = self.push_queue()?;
        self.queue[q].copy_from(s);
        self.queue[q].at = self.line_at;
        self.queue[q].length = 1;
        Ok(())
    }

    pub(super) fn emit_instruction(
        &mut self,
        name: &[u8],
        operands: &[Operand],
    ) -> Result<(), Fault> {
        let q = self.push_queue()?;
        self.queue[q].form = Form::Instruction;
        self.queue[q].set_name(name);
        let mut i = 0;
        while i < operands.len() {
            self.queue[q].push(operands[i]);
            i += 1;
        }
        Ok(())
    }

    pub(super) fn emit_label(&mut self, id: u32) -> Result<(), Fault> {
        let q = self.push_queue()?;
        self.queue[q].form = Form::Label;
        self.queue[q].push(Operand::expr(Expr::symbol(id)));
        Ok(())
    }

    pub(super) fn expr_of(&mut self, asm: &mut Assembler, v: &Value) -> Result<Expr, Fault> {
        match v.expr() {
            Some(e) => Ok(e),
            None => {
                if asm.stage == Pass::Size {
                    return Ok(Expr::number(0));
                }
                Err(self.fault(
                    b"A002",
                    &[b"the expression is not a constant, a symbol plus a constant, or a difference"],
                ))
            }
        }
    }

    pub(super) fn li(&mut self, asm: &mut Assembler, rd: Operand, value: i64) -> Result<(), Fault> {
        let zero = self.reg(asm, b"zero")?;
        let mut steps = [(0u8, 0i64); li::MOST];
        let n = li::li_steps(value, asm.bits(), &mut steps);
        let mut k = 0;
        while k < n {
            let (op, imm) = steps[k];
            let imm = Operand::expr(Expr::number(imm));
            match op {
                li::ADDI_ZERO => self.emit_instruction(b"addi", &[rd, zero, imm])?,
                li::LUI => self.emit_instruction(b"lui", &[rd, imm])?,
                _ => self.emit_instruction(li::mnemonic(op), &[rd, rd, imm])?,
            }
            k += 1;
        }
        Ok(())
    }

    pub(super) fn parse_instruction(
        &mut self,
        asm: &mut Assembler,
        name: &[u8],
        rest: &[u8],
    ) -> Result<(), Fault> {
        let mut lower = [0u8; NAME];
        let mut i = 0;
        while i < name.len() && i < NAME {
            lower[i] = name[i].to_ascii_lowercase();
            i += 1;
        }
        let name = &lower[..i];
        let mut s = Statement::new();
        s.clear(Form::Instruction);
        s.set_name(name);
        s.at = self.line_at;
        s.length = 1;
        self.parse_operand_list(asm, rest, &mut s)?;
        if asm.bits() == 32 {
            let mut k = 0;
            while k < s.count {
                let e = &mut s.operands[k].expr;
                if s.operands[k].kind == Kind::Expr
                    && e.operator == Operator::None
                    && e.plus == NO_SYMBOL
                    && e.minus == NO_SYMBOL
                    && (0x8000_0000..=0xffff_ffff).contains(&e.addend)
                {
                    e.addend = e.addend as u32 as i32 as i64;
                }
                k += 1;
            }
        }
        if self.pseudo(asm, &mut s)? {
            return Ok(());
        }
        self.emit(&s)
    }

    pub(super) fn parse_operand(
        &mut self,
        asm: &mut Assembler,
        text: &[u8],
        s: &mut Statement,
    ) -> Result<(), Fault> {
        if text.is_empty() {
            return Err(self.fault(b"E002", &[b"an empty operand"]));
        }
        if text[0] == b'"' {
            let mut b = [0u8; TEXT];
            let mut n = 0;
            let mut i = 0;
            while i < text.len() {
                while i < text.len() && space(text[i]) {
                    i += 1;
                }
                if i >= text.len() {
                    break;
                }
                if text[i] != b'"' {
                    return Err(self.fault(b"E002", &[b"expected a string"]));
                }
                let start = i + 1;
                let mut j = start;
                while j < text.len() && text[j] != b'"' {
                    if text[j] == b'\\' {
                        j += 1;
                    }
                    j += 1;
                }
                let end = if j > text.len() { text.len() } else { j };
                n += unescape(&text[start..end], &mut b[n..]);
                i = j + 1;
            }
            if !s.push_text(&b[..n], NO_SYMBOL) {
                return Err(self.fault(b"R010", &[b"too many operands"]));
            }
            return Ok(());
        }
        if text[text.len() - 1] == b')' {
            let mut depth = 0i32;
            let mut k = text.len();
            while k > 0 {
                k -= 1;
                if text[k] == b')' {
                    depth += 1;
                } else if text[k] == b'(' {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
            }
            if depth == 0 && k + 1 < text.len() {
                let inner = trim(&text[k + 1..text.len() - 1]);
                if is_register(inner) && (k == 0 || text[k - 1] != b'%') {
                    let before = trim(&text[..k]);
                    let offset = if before.is_empty() {
                        Expr::number(0)
                    } else {
                        let v = self.evaluate(asm, before)?;
                        self.expr_of(asm, &v)?
                    };
                    let base = asm.intern(inner)?;
                    let mut o = Operand::expr(offset);
                    o.kind = Kind::Mem;
                    o.base = base;
                    if !s.push(o) {
                        return Err(self.fault(b"R010", &[b"too many operands"]));
                    }
                    return Ok(());
                }
            }
        }
        let mut c = Cursor::new(text);
        let name = c.name();
        if !name.is_empty() && c.done() && name != b"." {
            let id = asm.intern(name)?;
            if !s.push(Operand::expr(Expr::symbol(id))) {
                return Err(self.fault(b"R010", &[b"too many operands"]));
            }
            return Ok(());
        }
        let v = self.evaluate(asm, text)?;
        let e = self.expr_of(asm, &v)?;
        if !s.push(Operand::expr(e)) {
            return Err(self.fault(b"R010", &[b"too many operands"]));
        }
        Ok(())
    }

    pub(super) fn parse_operand_list(
        &mut self,
        asm: &mut Assembler,
        rest: &[u8],
        s: &mut Statement,
    ) -> Result<(), Fault> {
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(rest, &mut parts);
        let mut i = 0;
        while i < n {
            self.parse_operand(asm, &rest[parts[i].0..parts[i].1], s)?;
            i += 1;
        }
        Ok(())
    }

    pub(super) fn pcrel_label(&mut self, asm: &mut Assembler) -> Result<u32, Fault> {
        let mut t = [0u8; 40];
        let mut k = 0;
        append(&mut t, &mut k, b".Lpcrel_hi");
        let mut d = [0u8; 24];
        let n = number::decimal(self.pcrel as u64, &mut d);
        append(&mut t, &mut k, &d[..n]);
        self.pcrel += 1;
        asm.intern(&t[..k])
    }

    pub(super) fn reg(&mut self, asm: &mut Assembler, name: &[u8]) -> Result<Operand, Fault> {
        Ok(Operand::expr(Expr::symbol(asm.intern(name)?)))
    }
}
