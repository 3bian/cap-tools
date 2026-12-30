// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common_riscv::encoding::registers;
use cap_common_riscv::tables::operand::Class;
use crate::assembler::{Assembler, Pass};
use crate::fault::Fault;
use crate::syntax::statement::{Expr, Form, Kind, Operand, Operator, Statement};
use super::{Gnu, NAME, append};

impl Gnu {
    pub(super) fn pseudo(&mut self, asm: &mut Assembler, s: &mut Statement) -> Result<bool, Fault> {
        let is_cap_mem = match s.name() {
            b"clc" | b"csc" | b"clw" | b"csw" | b"clb" | b"clbu" | b"clh" | b"clhu" | b"csb"
            | b"csh" => true,
            _ => false,
        };
        if is_cap_mem {
            let integer = match s.name() {
                b"clc" | b"csc" => false,
                _ => true,
            };
            let mut b = [0u8; NAME];
            let n = s.name_length - 1;
            b[..n].copy_from_slice(&s.name()[1..]);
            s.set_name(&b[..n]);
            if integer {
                let mut k = 0;
                while k < s.count {
                    if s.operands[k].kind == Kind::Mem {
                        let base = s.operands[k].base;
                        let mut t = [0u8; 16];
                        let m = asm.text(base, &mut t);
                        if m > 1 && m < 16 && t[0] == b'c' && is_register(&t[1..m]) {
                            s.operands[k].base = asm.intern(&t[1..m])?;
                        } else if &t[..m] == b"cnull" {
                            s.operands[k].base = asm.intern(b"zero")?;
                        }
                    }
                    k += 1;
                }
            }
        }
        let is_cheriot_alias = match s.name() {
            b"cincoffset" | b"cincoffsetimm" | b"cincaddr" | b"csetbounds" => true,
            _ => false,
        };
        if is_cheriot_alias && s.count == 3 {
            let last = s.operands[2];
            let register = last.kind == Kind::Expr && is_register_expr(asm, &last.expr);
            let row: &[u8] = match (s.name(), register) {
                (b"csetbounds", false) => b"csetboundsimm",
                (b"csetbounds", true) => b"csetbounds",
                (_, false) => b"cincaddrimm",
                (_, true) => b"cincaddr",
            };
            let mut b = [0u8; NAME];
            b[..row.len()].copy_from_slice(row);
            s.set_name(&b[..row.len()]);
        }
        if asm.y() {
            let mapped: Option<&[u8]> = match s.name() {
                b"modesw.cap" => Some(b"ymodeswy"),
                b"modesw.int" => Some(b"ymodeswi"),
                b"gctag" => Some(b"ytagr"),
                b"gcbase" => Some(b"ybaser"),
                b"gclen" => Some(b"ylenr"),
                b"gcperm" => Some(b"ypermr"),
                b"gctype" => Some(b"ytyper"),
                b"gcmode" => Some(b"ymoder"),
                b"gchi" => Some(b"yhir"),
                b"gctop" => Some(b"ytopr"),
                b"scaddr" => Some(b"yaddrw"),
                b"scbnds" => Some(b"ybndsw"),
                b"scbndsr" => Some(b"ybndsrw"),
                b"scbndsi" => Some(b"ybndswi"),
                b"scmode" => Some(b"ymodew"),
                b"schi" => Some(b"yhiw"),
                b"cram" => Some(b"yamask"),
                b"cbld" => Some(b"ybld"),
                b"sentry" => Some(b"yseale"),
                b"lc" => Some(b"ly"),
                b"sc" => Some(b"sy"),
                b"caddi" => Some(b"yaddi"),
                b"cadd" => Some(b"yadd"),
                b"cmv" => Some(b"ymv"),
                b"sceq" => Some(b"yeq"),
                b"scss" => Some(b"yss"),
                b"csh1add" => Some(b"ysh1add"),
                b"csh2add" => Some(b"ysh2add"),
                b"csh3add" => Some(b"ysh3add"),
                b"csh4add" => Some(b"ysh4add"),
                _ => None,
            };
            if let Some(m) = mapped {
                s.set_name(m);
            } else if s.count >= 2
                && (is_cap_reg_expr(asm, &s.operands[0].expr)
                    || is_cap_reg_expr(asm, &s.operands[1].expr))
            {
                let cap_mapped: Option<&[u8]> = match s.name() {
                    b"mv" | b"move" if s.count == 2 => Some(b"ymv"),
                    b"addi" if s.count == 3 => Some(b"yaddi"),
                    b"add" if s.count == 3 => {
                        if s.operands[2].kind == Kind::Expr
                            && !is_register_expr(asm, &s.operands[2].expr)
                        {
                            Some(b"yaddi")
                        } else {
                            Some(b"yadd")
                        }
                    }
                    b"sh1add" if s.count == 3 => Some(b"ysh1add"),
                    b"sh2add" if s.count == 3 => Some(b"ysh2add"),
                    b"sh3add" if s.count == 3 => Some(b"ysh3add"),
                    b"sh4add" if s.count == 3 => Some(b"ysh4add"),
                    _ => None,
                };
                if let Some(m) = cap_mapped {
                    s.set_name(m);
                }
            }
        }
        let mut nb = [0u8; NAME];
        let nl = s.name_length;
        nb[..nl].copy_from_slice(s.name());
        let name = &nb[..nl];
        let count = s.count;
        let o = s.operands;
        match name {
            b"li" if count == 2 => {
                let e = o[1].expr;
                let value = match asm.constant(&e)? {
                    Some(v) => v,
                    None => {
                        if asm.stage == Pass::Size && e.operator == Operator::None {
                            0
                        } else {
                            return Err(self.fault(b"A002", &[b"li needs a constant"]));
                        }
                    }
                };
                self.li(asm, o[0], value)?;
                Ok(true)
            }
            b"la" | b"lla" | b"lga" | b"llc" | b"lgc" | b"cllc" | b"clgc" if count == 2 => {
                let got = name == b"lga" || name == b"lgc" || name == b"clgc";
                let label = self.pcrel_label(asm)?;
                self.emit_label(label)?;
                let mut hi = o[1].expr;
                hi.operator = if got {
                    Operator::GotPcrelHi
                } else {
                    Operator::PcrelHi
                };
                self.emit_instruction(b"auipc", &[o[0], Operand::expr(hi)])?;
                let mut lo = Expr::symbol(label);
                lo.operator = Operator::PcrelLo;
                if got {
                    let load: &[u8] = if asm.y() {
                        b"ly"
                    } else if asm.bits() == 64 {
                        b"ld"
                    } else {
                        b"lw"
                    };
                    let mut m = Operand::expr(lo);
                    m.kind = Kind::Mem;
                    m.base = o[0].expr.plus;
                    self.emit_instruction(load, &[o[0], m])?;
                } else {
                    let add: &[u8] = if asm.y() { b"yaddi" } else { b"addi" };
                    self.emit_instruction(add, &[o[0], o[0], Operand::expr(lo)])?;
                }
                Ok(true)
            }
            b"call" | b"tail" | b"jump" if count >= 1 => {
                let (target, link) = if name == b"call" {
                    if count == 2 {
                        (o[1].expr, o[0])
                    } else {
                        (o[0].expr, self.reg(asm, b"ra")?)
                    }
                } else if name == b"tail" {
                    (o[0].expr, self.reg(asm, b"t1")?)
                } else {
                    if count < 2 {
                        return Err(self.fault(b"E002", &[b"expected jump SYMBOL, REGISTER"]));
                    }
                    (o[0].expr, o[1])
                };
                let mut hi = target;
                hi.operator = Operator::CallPlt;
                self.emit_instruction(b"auipc", &[link, Operand::expr(hi)])?;
                let rd = if name == b"call" {
                    link
                } else {
                    self.reg(asm, b"zero")?
                };
                self.emit_instruction(b"jalr", &[rd, link, Operand::expr(Expr::number(0))])?;
                Ok(true)
            }
            b"not" if count == 2 => {
                self.emit_instruction(b"xori", &[o[0], o[1], Operand::expr(Expr::number(-1))])?;
                Ok(true)
            }
            b"unimp" if count == 0 => {
                let zero = self.reg(asm, b"zero")?;
                self.emit_instruction(b"csrrw", &[zero, Operand::expr(Expr::number(0xc00)), zero])?;
                Ok(true)
            }
            b"c.unimp" if count == 0 => {
                let q = self.push_queue()?;
                self.queue[q].form = Form::Directive;
                self.queue[q].set_name(b".2byte");
                self.queue[q].push(Operand::expr(Expr::number(0)));
                Ok(true)
            }
            b"negw" if count == 2 => {
                let zero = self.reg(asm, b"zero")?;
                self.emit_instruction(b"subw", &[o[0], zero, o[1]])?;
                Ok(true)
            }
            b"move" => {
                s.set_name(b"mv");
                Ok(false)
            }
            b"add" | b"and" | b"or" | b"xor" | b"sll" | b"srl" | b"sra" | b"slt" | b"sltu"
            | b"addw" | b"sllw" | b"srlw" | b"sraw"
                if count == 3 && o[2].kind == Kind::Expr && !is_register_expr(asm, &o[2].expr) =>
            {
                let mut b = [0u8; 8];
                let mut k = 0;
                let stem = name;
                if stem.len() > 1 && stem[stem.len() - 1] == b'w' {
                    append(&mut b, &mut k, &stem[..stem.len() - 1]);
                    append(&mut b, &mut k, b"iw");
                } else if stem == b"sltu" {
                    append(&mut b, &mut k, b"sltiu");
                } else {
                    append(&mut b, &mut k, stem);
                    append(&mut b, &mut k, b"i");
                }
                s.set_name(&b[..k]);
                Ok(false)
            }
            b"jalr" if count == 2 && o[1].kind == Kind::Mem => {
                let base = Operand::expr(Expr::symbol(o[1].base));
                self.emit_instruction(b"jalr", &[o[0], base, Operand::expr(o[1].expr)])?;
                Ok(true)
            }
            b"jalr" if count == 1 && o[0].kind == Kind::Mem => {
                let ra = self.reg(asm, b"ra")?;
                let base = Operand::expr(Expr::symbol(o[0].base));
                self.emit_instruction(b"jalr", &[ra, base, Operand::expr(o[0].expr)])?;
                Ok(true)
            }
            b"sfence.vma" if count < 2 => {
                let zero = self.reg(asm, b"zero")?;
                let rs1 = if count == 1 { o[0] } else { zero };
                self.emit_instruction(b"sfence.vma", &[rs1, zero])?;
                Ok(true)
            }
            b"cjalr" if (count == 1 || count == 2) && o[count - 1].kind == Kind::Expr => {
                let cd = if count == 2 {
                    o[0]
                } else {
                    self.reg(asm, b"cra")?
                };
                let zero = Operand::expr(Expr::number(0));
                self.emit_instruction(b"cjalr", &[cd, o[count - 1], zero])?;
                Ok(true)
            }
            b"cjal" if count == 1 => {
                let cra = self.reg(asm, b"cra")?;
                self.emit_instruction(b"cjal", &[cra, o[0]])?;
                Ok(true)
            }
            b"cj" if count == 1 => {
                let cnull = self.reg(asm, b"cnull")?;
                self.emit_instruction(b"cjal", &[cnull, o[0]])?;
                Ok(true)
            }
            b"csrw" | b"csrs" | b"csrc"
                if count == 2 && o[1].kind == Kind::Expr && !is_register_expr(asm, &o[1].expr) =>
            {
                let row: &[u8] = match name {
                    b"csrw" => b"csrwi",
                    b"csrs" => b"csrsi",
                    _ => b"csrci",
                };
                self.emit_instruction(row, &[o[0], o[1]])?;
                Ok(true)
            }
            b"frsr" if count == 1 => {
                self.emit_instruction(b"frcsr", &[o[0]])?;
                Ok(true)
            }
            b"fssr" if count == 1 => {
                let zero = self.reg(asm, b"zero")?;
                self.emit_instruction(b"fscsr", &[zero, o[0]])?;
                Ok(true)
            }
            b"fssr" if count == 2 => {
                self.emit_instruction(b"fscsr", &[o[0], o[1]])?;
                Ok(true)
            }
            b"fscsr" | b"fsrm" | b"fsflags" | b"fsrmi" | b"fsflagsi" if count == 1 => {
                let zero = self.reg(asm, b"zero")?;
                self.emit_instruction(name, &[zero, o[0]])?;
                Ok(true)
            }
            b"zext.h" if count == 2 && !asm.target.isa.extensions.has(b"zbb") => {
                let shift = Operand::expr(Expr::number(asm.bits() as i64 - 16));
                self.emit_instruction(b"slli", &[o[0], o[1], shift])?;
                self.emit_instruction(b"srli", &[o[0], o[0], shift])?;
                Ok(true)
            }
            b"cret" if count == 0 => {
                let cnull = self.reg(asm, b"cnull")?;
                let cra = self.reg(asm, b"cra")?;
                let zero = Operand::expr(Expr::number(0));
                self.emit_instruction(b"cjalr", &[cnull, cra, zero])?;
                Ok(true)
            }
            b"cjr" if count == 1 && o[0].kind == Kind::Expr => {
                let cnull = self.reg(asm, b"cnull")?;
                let zero = Operand::expr(Expr::number(0));
                self.emit_instruction(b"cjalr", &[cnull, o[0], zero])?;
                Ok(true)
            }
            b"cspecialr" if count == 2 => {
                let cnull = self.reg(asm, b"cnull")?;
                self.emit_instruction(b"cspecialrw", &[o[0], o[1], cnull])?;
                Ok(true)
            }
            b"cspecialw" if count == 2 => {
                let cnull = self.reg(asm, b"cnull")?;
                self.emit_instruction(b"cspecialrw", &[cnull, o[0], o[1]])?;
                Ok(true)
            }
            b"acperm" if asm.y() && count == 3 => {
                let mut b0 = [0u8; 16];
                let mut b1 = [0u8; 16];
                let mut b2 = [0u8; 16];
                let n0 = asm.text(o[0].expr.plus, &mut b0);
                let n1 = asm.text(o[1].expr.plus, &mut b1);
                let n2 = asm.text(o[2].expr.plus, &mut b2);
                let rd = registers::capability(&b0[..n0]);
                let rs1 = registers::capability(&b1[..n1]);
                let rs2 = registers::capability(&b2[..n2]);
                let neg1 = Operand::expr(Expr::number(-1));
                match (rd, rs1, rs2) {
                    (Some(0), _, _) => {
                        self.emit_instruction(b"ypermc", &[o[0], o[1], o[2]])?;
                    }
                    (Some(d), Some(s1), Some(0)) if d != s1 => {
                        let d_int = self.reg(asm, registers::integer_name(d))?;
                        let zero = self.reg(asm, b"zero")?;
                        self.emit_instruction(b"addi", &[d_int, zero, neg1])?;
                        self.emit_instruction(b"ypermc", &[o[0], o[1], d_int])?;
                    }
                    (Some(d), Some(s1), Some(s2)) if d == s2 && d != s1 => {
                        let s2_int = self.reg(asm, registers::integer_name(s2))?;
                        self.emit_instruction(b"xori", &[s2_int, s2_int, neg1])?;
                        self.emit_instruction(b"ypermc", &[o[0], o[1], s2_int])?;
                    }
                    (Some(_), _, Some(s2)) if s2 != 0 => {
                        let s2_int = self.reg(asm, registers::integer_name(s2))?;
                        self.emit_instruction(b"xori", &[s2_int, s2_int, neg1])?;
                        self.emit_instruction(b"ypermc", &[o[0], o[1], s2_int])?;
                        self.emit_instruction(b"xori", &[s2_int, s2_int, neg1])?;
                    }
                    _ => {
                        self.emit_instruction(b"ypermc", &[o[0], o[1], o[2]])?;
                    }
                }
                Ok(true)
            }
            b"jr" if count == 1 && o[0].kind == Kind::Mem => {
                let zero = self.reg(asm, b"zero")?;
                let base = Operand::expr(Expr::symbol(o[0].base));
                self.emit_instruction(b"jalr", &[zero, base, Operand::expr(o[0].expr)])?;
                Ok(true)
            }
            _ => {
                let load = is_load(name);
                let store = is_store(name);
                if (load && count == 2 || store && count == 3)
                    && o[1].kind == Kind::Expr
                    && !is_register_expr(asm, &o[1].expr)
                {
                    let temp = if store { o[2] } else { o[0] };
                    let label = self.pcrel_label(asm)?;
                    self.emit_label(label)?;
                    let mut hi = o[1].expr;
                    hi.operator = Operator::PcrelHi;
                    self.emit_instruction(b"auipc", &[temp, Operand::expr(hi)])?;
                    let mut lo = Expr::symbol(label);
                    lo.operator = Operator::PcrelLo;
                    let mut m = Operand::expr(lo);
                    m.kind = Kind::Mem;
                    m.base = temp.expr.plus;
                    self.emit_instruction(name, &[o[0], m])?;
                    return Ok(true);
                }
                let (base, aq, rl) = if name.len() > 5 && &name[name.len() - 5..] == b".aqrl" {
                    (&name[..name.len() - 5], 1, 1)
                } else if name.len() > 3 && &name[name.len() - 3..] == b".aq" {
                    (&name[..name.len() - 3], 1, 0)
                } else if name.len() > 3 && &name[name.len() - 3..] == b".rl" {
                    (&name[..name.len() - 3], 0, 1)
                } else {
                    (name, 0, 0)
                };
                let integer = base.len() > 4
                    && base[0] == b'c'
                    && (&base[1..4] == b"amo" || &base[1..3] == b"lr" || &base[1..3] == b"sc")
                    && base[base.len() - 2] == b'.'
                    && base[base.len() - 1] != b'c';
                let alias = base == b"lr.c" || base == b"sc.c" || base == b"amoswap.c";
                let mut prefixed = [0u8; NAME];
                let row = if integer {
                    &base[1..]
                } else if alias && asm.y() {
                    prefixed[..base.len()].copy_from_slice(base);
                    prefixed[base.len() - 1] = b'y';
                    &prefixed[..base.len()]
                } else if alias {
                    prefixed[0] = b'c';
                    prefixed[1..=base.len()].copy_from_slice(base);
                    &prefixed[..=base.len()]
                } else {
                    base
                };
                if (base.len() != name.len() || integer || alias)
                    && row.len() > 3
                    && (&row[..3] == b"amo"
                        || &row[..2] == b"lr"
                        || &row[..2] == b"sc"
                        || &row[..4] == b"camo"
                        || &row[..3] == b"clr"
                        || &row[..3] == b"csc")
                {
                    let mut b = [0u8; NAME];
                    b[..row.len()].copy_from_slice(row);
                    s.set_name(&b[..row.len()]);
                    s.push(Operand::expr(Expr::number(aq)));
                    s.push(Operand::expr(Expr::number(rl)));
                    return Ok(false);
                }
                Ok(false)
            }
        }
    }
}

pub(super) fn any_register(name: &[u8]) -> Option<u8> {
    if let Some(r) = registers::find(Class::Integer, name) {
        return Some(r);
    }
    if let Some(r) = registers::find(Class::Float, name) {
        return Some(r);
    }
    if let Some(r) = registers::find(Class::Vector, name) {
        return Some(r);
    }
    registers::find(Class::Capability, name)
}

fn is_cap_reg_expr(asm: &mut Assembler, e: &Expr) -> bool {
    if !e.is_name() {
        return false;
    }
    let mut t = [0u8; 16];
    let n = asm.text(e.plus, &mut t);
    n >= 2 && n < 16 && t[0] == b'c' && registers::capability(&t[..n]).is_some()
}

fn is_load(name: &[u8]) -> bool {
    match name {
        b"lb" | b"lbu" | b"lh" | b"lhu" | b"lw" | b"lwu" | b"ld" | b"flh" | b"flw" | b"fld"
        | b"flq" => true,
        _ => false,
    }
}

pub(super) fn is_register(name: &[u8]) -> bool {
    any_register(name).is_some()
}

fn is_register_expr(asm: &mut Assembler, e: &Expr) -> bool {
    if !e.is_name() {
        return false;
    }
    let mut t = [0u8; 16];
    let n = asm.text(e.plus, &mut t);
    n < 16 && is_register(&t[..n])
}

fn is_store(name: &[u8]) -> bool {
    match name {
        b"sb" | b"sh" | b"sw" | b"sd" | b"fsh" | b"fsw" | b"fsd" | b"fsq" => true,
        _ => false,
    }
}

pub(super) fn opcode_name(name: &[u8]) -> Option<i64> {
    let v = match name {
        b"LOAD" => 0x03,
        b"LOAD_FP" => 0x07,
        b"CUSTOM_0" => 0x0b,
        b"MISC_MEM" => 0x0f,
        b"OP_IMM" => 0x13,
        b"AUIPC" => 0x17,
        b"OP_IMM_32" => 0x1b,
        b"STORE" => 0x23,
        b"STORE_FP" => 0x27,
        b"CUSTOM_1" => 0x2b,
        b"AMO" => 0x2f,
        b"OP" => 0x33,
        b"LUI" => 0x37,
        b"OP_32" => 0x3b,
        b"MADD" => 0x43,
        b"MSUB" => 0x47,
        b"NMSUB" => 0x4b,
        b"NMADD" => 0x4f,
        b"OP_FP" => 0x53,
        b"OP_V" => 0x57,
        b"CUSTOM_2" => 0x5b,
        b"BRANCH" => 0x63,
        b"JALR" => 0x67,
        b"JAL" => 0x6f,
        b"SYSTEM" => 0x73,
        b"CUSTOM_3" => 0x7b,
        _ => return None,
    };
    Some(v)
}
