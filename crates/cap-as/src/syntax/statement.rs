// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod expr;
pub mod form;
pub mod kind;
pub mod operand;
pub mod operator;

use cap_common::lisp::position::Position;
pub use expr::Expr;
pub use form::Form;
pub use kind::Kind;
pub use operand::Operand;
pub use operator::Operator;

pub const HERE: u32 = u32::MAX - 1;
pub const NAME: usize = 32;
pub const NO_NODE_ID: u64 = u64::MAX;
pub const NO_SYMBOL: u32 = u32::MAX;
pub const OPERANDS: usize = 64;
pub const TEXT: usize = 12288;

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
    pub fn clear(&mut self, form: Form) {
        self.form = form;
        self.node = NO_NODE_ID;
        self.name_length = 0;
        self.count = 0;
        self.text_length = 0;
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

    pub fn name(&self) -> &[u8] {
        &self.name[..self.name_length]
    }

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

    pub fn set_name(&mut self, name: &[u8]) -> bool {
        if name.len() > NAME {
            return false;
        }
        self.name[..name.len()].copy_from_slice(name);
        self.name_length = name.len();
        true
    }

    pub fn text_of(&self, i: usize) -> &[u8] {
        let o = &self.operands[i];
        &self.text[o.start..o.start + o.length]
    }
}
