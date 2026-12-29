// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod export_walker;

pub use crate::export::walker::export_walker::ExportWalker;

pub const PREC_ADD: u8 = 10;
pub const PREC_AND: u8 = 3;
pub const PREC_BIT_AND: u8 = 6;
pub const PREC_BIT_OR: u8 = 4;
pub const PREC_BIT_XOR: u8 = 5;
pub const PREC_CMP: u8 = 8;
pub const PREC_EQ: u8 = 7;
pub const PREC_LOWEST: u8 = 0;
pub const PREC_MUL: u8 = 11;
pub const PREC_OR: u8 = 2;
pub const PREC_PRIMARY: u8 = 13;
pub const PREC_SHIFT: u8 = 9;
pub const PREC_UNARY: u8 = 12;

pub fn precedence(head: &[u8]) -> u8 {
    match head {
        b"or-else" => PREC_OR,
        b"and-then" => PREC_AND,
        b"or" => PREC_BIT_OR,
        b"xor" => PREC_BIT_XOR,
        b"and" => PREC_BIT_AND,
        b"eq" | b"ne" => PREC_EQ,
        b"lt" | b"le" | b"gt" | b"ge" | b"spaceship" => PREC_CMP,
        b"shl.trap" | b"shl.mask" | b"shr.trap" | b"shr.mask" | b"sar.trap" | b"sar.mask" => {
            PREC_SHIFT
        }
        b"add.wrap" | b"add.trap" | b"add.sat" | b"sub.wrap" | b"sub.trap" | b"sub.sat"
        | b"fadd" | b"fsub" => PREC_ADD,
        b"mul.wrap" | b"mul.trap" | b"mul.sat" | b"div" | b"div.trap" | b"rem" | b"rem.trap"
        | b"fmul" | b"fdiv" | b"frem" => PREC_MUL,
        b"not" | b"neg.wrap" | b"neg.trap" | b"fneg" | b"deref" | b"addr-of" => PREC_UNARY,
        _ => PREC_PRIMARY,
    }
}
