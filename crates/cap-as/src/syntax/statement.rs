// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::position::Position;

pub const OPERANDS: usize = 64;
pub const TEXT: usize = 12288;
pub const NAME: usize = 32;

pub const NO_SYMBOL: u32 = u32::MAX;
pub const HERE: u32 = u32::MAX - 1;
pub const NO_NODE_ID: u64 = u64::MAX;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Form {
    Label,
    Directive,
    Instruction,
    AsmText,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Operator {
    None,
    Call,
    CallPlt,
    CheriotHi,
    CheriotLoI,
    CheriotLoS,
    CheriotSize,
    GotPcrelHi,
    Hi,
    Lo,
    PcrelHi,
    PcrelLo,
    TlsGdPcrelHi,
    TlsIePcrelHi,
    TlsdescAddLo,
    TlsdescCall,
    TlsdescHi,
    TlsdescLoadLo,
    TprelAdd,
    TprelHi,
    TprelLo,
}

const OPERATORS: [(&[u8], Operator); 20] = [
    (b"call", Operator::Call),
    (b"call_plt", Operator::CallPlt),
    (b"cheriot_compartment_hi", Operator::CheriotHi),
    (b"cheriot_compartment_lo_i", Operator::CheriotLoI),
    (b"cheriot_compartment_lo_s", Operator::CheriotLoS),
    (b"cheriot_compartment_size", Operator::CheriotSize),
    (b"got_pcrel_hi", Operator::GotPcrelHi),
    (b"hi", Operator::Hi),
    (b"lo", Operator::Lo),
    (b"pcrel_hi", Operator::PcrelHi),
    (b"pcrel_lo", Operator::PcrelLo),
    (b"tls_gd_pcrel_hi", Operator::TlsGdPcrelHi),
    (b"tls_ie_pcrel_hi", Operator::TlsIePcrelHi),
    (b"tlsdesc_add_lo", Operator::TlsdescAddLo),
    (b"tlsdesc_call", Operator::TlsdescCall),
    (b"tlsdesc_hi", Operator::TlsdescHi),
    (b"tlsdesc_load_lo", Operator::TlsdescLoadLo),
    (b"tprel_add", Operator::TprelAdd),
    (b"tprel_hi", Operator::TprelHi),
    (b"tprel_lo", Operator::TprelLo),
];

impl Operator {
    pub fn parse(name: &[u8]) -> Option<Operator> {
        let mut i = 0;
        while i < OPERATORS.len() {
            if OPERATORS[i].0 == name {
                return Some(OPERATORS[i].1);
            }
            i += 1;
        }
        None
    }

    pub fn name(self) -> &'static [u8] {
        let mut i = 0;
        while i < OPERATORS.len() {
            if OPERATORS[i].1 == self {
                return OPERATORS[i].0;
            }
            i += 1;
        }
        b""
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Expr {
    pub operator: Operator,
    pub plus: u32,
    pub minus: u32,
    pub addend: i64,
}

impl Expr {
    pub const fn number(value: i64) -> Expr {
        Expr {
            operator: Operator::None,
            plus: NO_SYMBOL,
            minus: NO_SYMBOL,
            addend: value,
        }
    }

    pub const fn symbol(name: u32) -> Expr {
        Expr {
            operator: Operator::None,
            plus: name,
            minus: NO_SYMBOL,
            addend: 0,
        }
    }

    pub fn is_number(&self) -> bool {
        self.operator == Operator::None && self.plus == NO_SYMBOL && self.minus == NO_SYMBOL
    }

    pub fn is_name(&self) -> bool {
        self.operator == Operator::None
            && self.plus != NO_SYMBOL
            && self.plus != HERE
            && self.minus == NO_SYMBOL
            && self.addend == 0
    }

    pub fn combine(self, other: Expr, negate: bool) -> Option<Expr> {
        let (p, m) = if negate {
            (other.minus, other.plus)
        } else {
            (other.plus, other.minus)
        };
        if (p != NO_SYMBOL && self.plus != NO_SYMBOL)
            || (m != NO_SYMBOL && self.minus != NO_SYMBOL)
            || (self.operator != Operator::None && other.operator != Operator::None)
        {
            return None;
        }
        let operator = if self.operator != Operator::None {
            self.operator
        } else {
            other.operator
        };
        let addend = if negate {
            self.addend.wrapping_sub(other.addend)
        } else {
            self.addend.wrapping_add(other.addend)
        };
        Some(Expr {
            operator,
            plus: if p != NO_SYMBOL { p } else { self.plus },
            minus: if m != NO_SYMBOL { m } else { self.minus },
            addend,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Expr,
    Mem,
    Text,
}

#[derive(Clone, Copy)]
pub struct Operand {
    pub kind: Kind,
    pub key: u32,
    pub base: u32,
    pub expr: Expr,
    pub start: usize,
    pub length: usize,
}

impl Operand {
    pub const fn empty() -> Operand {
        Operand {
            kind: Kind::Expr,
            key: NO_SYMBOL,
            base: NO_SYMBOL,
            expr: Expr::number(0),
            start: 0,
            length: 0,
        }
    }

    pub const fn expr(expr: Expr) -> Operand {
        Operand {
            kind: Kind::Expr,
            key: NO_SYMBOL,
            base: NO_SYMBOL,
            expr,
            start: 0,
            length: 0,
        }
    }
}

pub struct Statement {
    pub form: Form,
    pub name: [u8; NAME],
    pub name_length: usize,
    pub operands: [Operand; OPERANDS],
    pub count: usize,
    pub text: [u8; TEXT],
    pub text_length: usize,
    pub at: Position,
    pub length: u64,
    pub node: u64,
}

impl Statement {
    pub fn new() -> Statement {
        Statement {
            form: Form::Instruction,
            name: [0; NAME],
            name_length: 0,
            operands: [Operand::empty(); OPERANDS],
            count: 0,
            text: [0; TEXT],
            text_length: 0,
            at: Position::new(),
            length: 0,
            node: NO_NODE_ID,
        }
    }

    pub fn clear(&mut self, form: Form) {
        self.form = form;
        self.node = NO_NODE_ID;
        self.name_length = 0;
        self.count = 0;
        self.text_length = 0;
    }

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

    pub fn set_name(&mut self, name: &[u8]) -> bool {
        if name.len() > NAME {
            return false;
        }
        self.name[..name.len()].copy_from_slice(name);
        self.name_length = name.len();
        true
    }

    pub fn push(&mut self, operand: Operand) -> bool {
        if self.count == OPERANDS {
            return false;
        }
        self.operands[self.count] = operand;
        self.count += 1;
        true
    }

    pub fn push_text(&mut self, text: &[u8], key: u32) -> bool {
        if self.text_length + text.len() > TEXT {
            return false;
        }
        let start = self.text_length;
        self.text[start..start + text.len()].copy_from_slice(text);
        self.text_length += text.len();
        let mut o = Operand::empty();
        o.kind = Kind::Text;
        o.key = key;
        o.start = start;
        o.length = text.len();
        self.push(o)
    }

    pub fn text_of(&self, i: usize) -> &[u8] {
        let o = &self.operands[i];
        &self.text[o.start..o.start + o.length]
    }

    pub fn positional(&self) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < self.count {
            if self.operands[i].key == NO_SYMBOL {
                n += 1;
            }
            i += 1;
        }
        n
    }

    pub fn copy_from(&mut self, other: &Statement) {
        self.form = other.form;
        self.name = other.name;
        self.name_length = other.name_length;
        let mut i = 0;
        while i < other.count {
            self.operands[i] = other.operands[i];
            i += 1;
        }
        self.count = other.count;
        self.text[..other.text_length].copy_from_slice(&other.text[..other.text_length]);
        self.text_length = other.text_length;
        self.at = other.at;
        self.length = other.length;
    }
}
