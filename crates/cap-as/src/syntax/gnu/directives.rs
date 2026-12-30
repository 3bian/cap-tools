// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::pack;
use crate::assembler::{Assembler, Pass};
use crate::fault::Fault;
use crate::syntax::statement::{
    Expr, Form, HERE, Kind, NO_SYMBOL, OPERANDS, Operand, Operator, Statement,
};
use super::pseudo::{any_register, opcode_name};
use super::{
    Collect, Cursor, Gnu, NAME, QUEUE, TEXT, append, split, split_arguments, trim, unescape,
    unquote,
};

impl Gnu {
    pub(super) fn insn_field(&mut self, asm: &mut Assembler, t: &[u8]) -> Result<i64, Fault> {
        if let Some(r) = any_register(t) {
            return Ok(r as i64);
        }
        if let Some(v) = opcode_name(t) {
            return Ok(v);
        }
        let v = self.evaluate(asm, t)?;
        if v.constant() {
            return Ok(v.addend);
        }
        if asm.stage == Pass::Size {
            return Ok(0);
        }
        Err(self.fault(b"A002", &[b".insn needs constant fields"]))
    }

    pub(super) fn insn_memory(&mut self, asm: &mut Assembler, t: &[u8]) -> Result<(i64, u8), Fault> {
        let mut open = 0;
        while open < t.len() && t[open] != b'(' {
            open += 1;
        }
        if open == t.len() || t[t.len() - 1] != b')' {
            return Err(self.fault(b"E002", &[b"expected imm(rs1)"]));
        }
        let base = match any_register(trim(&t[open + 1..t.len() - 1])) {
            Some(r) => r,
            None => return Err(self.fault(b"E002", &[b"expected a register in imm(rs1)"])),
        };
        let before = trim(&t[..open]);
        let imm = if before.is_empty() {
            0
        } else {
            self.insn_field(asm, before)?
        };
        Ok((imm, base))
    }

    pub(super) fn parse_assignment(
        &mut self,
        asm: &mut Assembler,
        name: &[u8],
        rest: &[u8],
    ) -> Result<(), Fault> {
        let id = asm.intern(name)?;
        let v = self.evaluate(asm, rest)?;
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        self.queue[q].set_name(b".set");
        self.queue[q].push(Operand::expr(Expr::symbol(id)));
        match v.expr() {
            Some(e) => {
                self.queue[q].push(Operand::expr(e));
                Ok(())
            }
            None => {
                self.queue[q].push(Operand::expr(Expr::number(0)));
                Ok(())
            }
        }
    }

    pub(super) fn parse_directive(
        &mut self,
        asm: &mut Assembler,
        name: &[u8],
        rest: &[u8],
        line: &[u8],
        rest_start: usize,
    ) -> Result<(), Fault> {
        let _ = (line, rest_start);
        match name {
            b".include" => return self.include(asm, rest),
            b".macro" => return self.open_block(asm, Collect::Macro, rest),
            b".rept" => return self.open_block(asm, Collect::Rept, rest),
            b".irp" => return self.open_block(asm, Collect::Irp, rest),
            b".irpc" => return self.open_block(asm, Collect::Irpc, rest),
            b".endm" | b".endr" | b".endmacro" => {
                return Err(self.fault(b"E002", &[name, b" without its opening directive"]));
            }
            b".exitm" => {
                let mut f = self.depth;
                while f > 0 {
                    f -= 1;
                    if self.frames[f].is_macro {
                        self.depth = f;
                        self.line_used = self.line_length;
                        return Ok(());
                    }
                }
                return Err(self.fault(b"E002", &[b".exitm outside a macro"]));
            }
            b".purgem" => {
                if let Some(m) = self.find_macro(asm, trim(rest))? {
                    self.macros[m].live = false;
                }
                return Ok(());
            }
            b".end" => {
                self.ended = true;
                return Ok(());
            }
            b".err" | b".error" => {
                let mut b = [0u8; 160];
                let n = unescape(unquote(rest), &mut b);
                return Err(self.fault(b"E002", &[b".error: ", &b[..n]]));
            }
            b".warning" | b".print" | b".addrsig" | b".addrsig_sym" | b".altmacro"
            | b".noaltmacro" | b".nolist" | b".list" | b".eject" | b".title" | b".sbttl"
            | b".psize" => {
                return Ok(());
            }
            b".insn" => return self.parse_insn_directive(asm, rest),
            b".org" => return self.parse_org_directive(asm, rest),
            b".subsection" => {
                let v = self.evaluate(asm, rest)?;
                let n = if v.constant() { v.addend } else { 0 };
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".subsection");
                self.queue[q].push(Operand::expr(Expr::number(n)));
                return Ok(());
            }
            b".section" | b".pushsection" => return self.parse_section_directive(asm, name, rest),
            b".symver" => {
                let mut parts = [(0usize, 0usize); OPERANDS];
                let n = split(rest, &mut parts);
                if n < 2 || n > 3 {
                    return Err(
                        self.fault(b"E002", &[b"expected .symver SYMBOL, ALIAS@VERSION [, remove]"])
                    );
                }
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".symver");
                let sym = asm.intern(trim(&rest[parts[0].0..parts[0].1]))?;
                let alias = unquote(trim(&rest[parts[1].0..parts[1].1]));
                let mut ab = [0u8; TEXT];
                let al = if alias.len() > TEXT { TEXT } else { alias.len() };
                ab[..al].copy_from_slice(&alias[..al]);
                self.queue[q].push(Operand::expr(Expr::symbol(sym)));
                self.queue[q].push_text(&ab[..al], NO_SYMBOL);
                if n == 3 {
                    let vis = trim(&rest[parts[2].0..parts[2].1]);
                    let vid = asm.intern(vis)?;
                    self.queue[q].push(Operand::expr(Expr::symbol(vid)));
                }
                return Ok(());
            }
            b".type" => {
                let mut parts = [(0usize, 0usize); OPERANDS];
                let n = split_arguments(rest, &mut parts);
                if n != 2 {
                    return Err(self.fault(b"E002", &[b"expected .type SYMBOL, @KIND"]));
                }
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".type");
                let sym = asm.intern(trim(&rest[parts[0].0..parts[0].1]))?;
                let mut kind = trim(&rest[parts[1].0..parts[1].1]);
                if !kind.is_empty() && (kind[0] == b'@' || kind[0] == b'%') {
                    kind = &kind[1..];
                }
                let k = asm.intern(kind)?;
                self.queue[q].push(Operand::expr(Expr::symbol(sym)));
                self.queue[q].push(Operand::expr(Expr::symbol(k)));
                return Ok(());
            }
            b".option" => {
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".option");
                let mut parts = [(0usize, 0usize); OPERANDS];
                let n = split(rest, &mut parts);
                let mut i = 0;
                while i < n {
                    let w = trim(&rest[parts[i].0..parts[i].1]);
                    let id = asm.intern(w)?;
                    self.queue[q].push(Operand::expr(Expr::symbol(id)));
                    i += 1;
                }
                return Ok(());
            }
            _ => {}
        }
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        let mut dn = [0u8; NAME];
        let mut l = 0;
        let name: &[u8] = match name {
            b".chericap" => b".capability",
            b".chericap_ro" => b".capability-ro",
            _ => name,
        };
        append(&mut dn, &mut l, name);
        self.queue[q].set_name(&dn[..l]);
        let mut s = Statement::new();
        s.clear(Form::Directive);
        if name == b".loc" || name == b".file" {
            let mut parts = [(0usize, 0usize); OPERANDS];
            let n = split_arguments(rest, &mut parts);
            let mut k = 0;
            while k < n {
                self.parse_operand(asm, &rest[parts[k].0..parts[k].1], &mut s)?;
                k += 1;
            }
        } else {
            self.parse_operand_list(asm, rest, &mut s)?;
        }
        let i = (self.queue_first + self.queue_count - 1) % QUEUE;
        let mut k = 0;
        while k < s.count {
            if s.operands[k].kind == Kind::Text {
                let t = s.text_of(k);
                let mut b = [0u8; TEXT];
                b[..t.len()].copy_from_slice(t);
                self.queue[i].push_text(&b[..t.len()], NO_SYMBOL);
            } else {
                self.queue[i].push(s.operands[k]);
            }
            k += 1;
        }
        Ok(())
    }

    pub(super) fn parse_insn_directive(
        &mut self,
        asm: &mut Assembler,
        rest: &[u8],
    ) -> Result<(), Fault> {
        let mut c = Cursor::new(rest);
        let format = c.name();
        let mut fb = [0u8; 8];
        let fl = if format.len() > 8 { 8 } else { format.len() };
        fb[..fl].copy_from_slice(&format[..fl]);
        let format = &fb[..fl];
        let tail = c.rest();
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(tail, &mut parts);
        let mut vals = [0i64; 8];
        let mut i = 0;
        while i < n && i < 8 {
            let t = trim(&tail[parts[i].0..parts[i].1]);
            vals[i] = self.insn_field(asm, t)?;
            i += 1;
        }
        let word: u64 = match format {
            b"r" if n == 6 => pack::r_word(
                vals[0] as u32,
                vals[1] as u32,
                vals[2] as u32,
                vals[3] as u32,
                vals[4] as u32,
                vals[5] as u32,
            ) as u64,
            b"i" if n == 5 => pack::i_word(
                vals[0] as u32,
                vals[1] as u32,
                vals[2] as u32,
                vals[3] as u32,
                vals[4] as u64,
            ) as u64,
            b"i" | b"s" if n == 4 => {
                let t = trim(&tail[parts[3].0..parts[3].1]);
                let (imm, base) = self.insn_memory(asm, t)?;
                let word = if format == b"i" {
                    pack::i_word(
                        vals[0] as u32,
                        vals[1] as u32,
                        vals[2] as u32,
                        base as u32,
                        imm as u64,
                    )
                } else {
                    pack::s_word(
                        vals[0] as u32,
                        vals[1] as u32,
                        base as u32,
                        vals[2] as u32,
                        imm as u64,
                    )
                };
                word as u64
            }
            b"u" if n == 3 => pack::u_word(vals[0] as u32, vals[1] as u32, vals[2] as u64) as u64,
            _ => {
                let mut c2 = Cursor::new(rest);
                let _ = c2.name();
                let mut p2 = [(0usize, 0usize); OPERANDS];
                let m = split(rest, &mut p2);
                if m == 1 || m == 2 {
                    let t = trim(&rest[p2[m - 1].0..p2[m - 1].1]);
                    let v = self.evaluate(asm, t)?;
                    if !v.constant() {
                        return Err(self.fault(b"A002", &[b".insn needs constants"]));
                    }
                    v.addend as u64
                } else {
                    return Err(self.fault(b"A004", &[b"unsupported .insn form"]));
                }
            }
        };
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        let short = word & 3 != 3;
        self.queue[q].set_name(if short { b".2byte" } else { b".4byte" });
        self.queue[q].push(Operand::expr(Expr::number(word as i64)));
        Ok(())
    }

    pub(super) fn parse_org_directive(
        &mut self,
        asm: &mut Assembler,
        rest: &[u8],
    ) -> Result<(), Fault> {
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(rest, &mut parts);
        if n == 0 {
            return Err(self.fault(b"E002", &[b"expected .org EXPR"]));
        }
        let v = self.evaluate(asm, &rest[parts[0].0..parts[0].1])?;
        let fill = if n > 1 {
            let f = self.evaluate(asm, &rest[parts[1].0..parts[1].1])?;
            f.addend
        } else {
            0
        };
        let (cur_sec, here) = asm.here()?;
        let here = here as i64;
        let target = if v.plus_count == 1 && v.minus_count == 0 && v.plus[0] == HERE {
            here + v.addend
        } else if v.constant() {
            v.addend
        } else if v.plus_count == 1 && v.minus_count == 0 && v.operator == Operator::None && !v.bad
        {
            let sym = asm.symbol(v.plus[0])?;
            if sym.has(crate::object::symbols::DEFINED)
                && sym.section > 0
                && sym.section as usize - 1 == cur_sec
            {
                sym.value as i64 + v.addend
            } else {
                if asm.stage == Pass::Size {
                    return Ok(());
                }
                return Err(self.fault(b"A002", &[b".org needs an offset in the current section"]));
            }
        } else {
            if asm.stage == Pass::Size {
                return Ok(());
            }
            return Err(self.fault(b"A002", &[b".org needs an offset in the current section"]));
        };
        if target < here {
            if asm.stage == Pass::Size {
                return Ok(());
            }
            return Err(self.fault(b"A002", &[b".org cannot move backwards"]));
        }
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        self.queue[q].set_name(b".zero");
        self.queue[q].push(Operand::expr(Expr::number(target - here)));
        self.queue[q].push(Operand::expr(Expr::number(fill)));
        Ok(())
    }

    pub(super) fn parse_section_directive(
        &mut self,
        asm: &mut Assembler,
        directive: &[u8],
        rest: &[u8],
    ) -> Result<(), Fault> {
        let mut parts = [(0usize, 0usize); OPERANDS];
        let n = split(rest, &mut parts);
        if n == 0 {
            return Err(self.fault(b"E002", &[b"expected a section name"]));
        }
        let q = self.push_queue()?;
        self.queue[q].form = Form::Directive;
        self.queue[q].set_name(directive);
        let name = unquote(trim(&rest[parts[0].0..parts[0].1]));
        let mut nb = [0u8; NAME];
        let nl = if name.len() > NAME { NAME } else { name.len() };
        nb[..nl].copy_from_slice(&name[..nl]);
        self.queue[q].push_text(&nb[..nl], NO_SYMBOL);
        if n > 1 {
            let flags = unquote(trim(&rest[parts[1].0..parts[1].1]));
            let mut fb = [0u8; 32];
            let fl = if flags.len() > 32 { 32 } else { flags.len() };
            fb[..fl].copy_from_slice(&flags[..fl]);
            let key = asm.intern(b":flags")?;
            self.queue[q].push_text(&fb[..fl], key);
        }
        if n > 2 {
            let kind = trim(&rest[parts[2].0..parts[2].1]);
            let mut kb = [0u8; 32];
            let kl = if kind.len() > 32 { 32 } else { kind.len() };
            kb[..kl].copy_from_slice(&kind[..kl]);
            let key = asm.intern(b":type")?;
            self.queue[q].push_text(&kb[..kl], key);
        }
        if n > 3 {
            let group = trim(&rest[parts[3].0..parts[3].1]);
            let mut gb = [0u8; NAME];
            let gl = if group.len() > NAME {
                NAME
            } else {
                group.len()
            };
            gb[..gl].copy_from_slice(&group[..gl]);
            let key = asm.intern(b":group")?;
            self.queue[q].push_text(&gb[..gl], key);
        }
        if n > 4 && trim(&rest[parts[4].0..parts[4].1]) == b"comdat" {
            let key = asm.intern(b":comdat")?;
            self.queue[q].push_text(b"true", key);
        }
        Ok(())
    }
}
