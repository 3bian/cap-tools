// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::encoding::order;
use crate::tables::set::Set;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Write,
    WriteLong,
    Store,
    Branch,
    Jump,
}

const LIST: [(&[u8], Role, &[u8]); 117] = [
    (b"add", Role::Write, b""),
    (b"addi", Role::Write, b""),
    (b"sub", Role::Write, b""),
    (b"and", Role::Write, b""),
    (b"andi", Role::Write, b""),
    (b"or", Role::Write, b""),
    (b"ori", Role::Write, b""),
    (b"xor", Role::Write, b""),
    (b"xori", Role::Write, b""),
    (b"sll", Role::Write, b""),
    (b"slli", Role::Write, b""),
    (b"srl", Role::Write, b""),
    (b"srli", Role::Write, b""),
    (b"sra", Role::Write, b""),
    (b"srai", Role::Write, b""),
    (b"slt", Role::Write, b""),
    (b"slti", Role::Write, b""),
    (b"sltu", Role::Write, b""),
    (b"sltiu", Role::Write, b""),
    (b"lui", Role::Write, b""),
    (b"auipc", Role::Write, b""),
    (b"mv", Role::Write, b""),
    (b"not", Role::Write, b""),
    (b"neg", Role::Write, b""),
    (b"seqz", Role::Write, b""),
    (b"snez", Role::Write, b""),
    (b"sltz", Role::Write, b""),
    (b"sgtz", Role::Write, b""),
    (b"addw", Role::Write, b""),
    (b"addiw", Role::Write, b""),
    (b"subw", Role::Write, b""),
    (b"sllw", Role::Write, b""),
    (b"slliw", Role::Write, b""),
    (b"srlw", Role::Write, b""),
    (b"srliw", Role::Write, b""),
    (b"sraw", Role::Write, b""),
    (b"sraiw", Role::Write, b""),
    (b"sext.w", Role::Write, b""),
    (b"negw", Role::Write, b""),
    (b"mul", Role::Write, b""),
    (b"mulh", Role::Write, b""),
    (b"mulhu", Role::Write, b""),
    (b"mulhsu", Role::Write, b""),
    (b"div", Role::Write, b""),
    (b"divu", Role::Write, b""),
    (b"rem", Role::Write, b""),
    (b"remu", Role::Write, b""),
    (b"mulw", Role::Write, b""),
    (b"divw", Role::Write, b""),
    (b"divuw", Role::Write, b""),
    (b"remw", Role::Write, b""),
    (b"remuw", Role::Write, b""),
    (b"lb", Role::Write, b""),
    (b"lh", Role::Write, b""),
    (b"lw", Role::Write, b""),
    (b"ld", Role::Write, b""),
    (b"lbu", Role::Write, b""),
    (b"lhu", Role::Write, b""),
    (b"lwu", Role::Write, b""),
    (b"sh1add", Role::Write, b""),
    (b"sh2add", Role::Write, b""),
    (b"sh3add", Role::Write, b""),
    (b"add.uw", Role::Write, b""),
    (b"sh1add.uw", Role::Write, b""),
    (b"sh2add.uw", Role::Write, b""),
    (b"sh3add.uw", Role::Write, b""),
    (b"slli.uw", Role::Write, b""),
    (b"zext.w", Role::Write, b""),
    (b"andn", Role::Write, b""),
    (b"orn", Role::Write, b""),
    (b"xnor", Role::Write, b""),
    (b"clz", Role::Write, b""),
    (b"ctz", Role::Write, b""),
    (b"cpop", Role::Write, b""),
    (b"min", Role::Write, b""),
    (b"max", Role::Write, b""),
    (b"minu", Role::Write, b""),
    (b"maxu", Role::Write, b""),
    (b"sext.b", Role::Write, b""),
    (b"sext.h", Role::Write, b""),
    (b"zext.h", Role::Write, b""),
    (b"rev8", Role::Write, b""),
    (b"li", Role::WriteLong, b""),
    (b"la", Role::WriteLong, b""),
    (b"sb", Role::Store, b""),
    (b"sh", Role::Store, b""),
    (b"sw", Role::Store, b""),
    (b"sd", Role::Store, b""),
    (b"fsh", Role::Store, b""),
    (b"fsw", Role::Store, b""),
    (b"fsd", Role::Store, b""),
    (b"sc", Role::Store, b""),
    (b"csc", Role::Store, b""),
    (b"sy", Role::Store, b""),
    (b"beq", Role::Branch, b"bne"),
    (b"bne", Role::Branch, b"beq"),
    (b"blt", Role::Branch, b"bge"),
    (b"bge", Role::Branch, b"blt"),
    (b"bltu", Role::Branch, b"bgeu"),
    (b"bgeu", Role::Branch, b"bltu"),
    (b"bgt", Role::Branch, b"ble"),
    (b"ble", Role::Branch, b"bgt"),
    (b"bgtu", Role::Branch, b"bleu"),
    (b"bleu", Role::Branch, b"bgtu"),
    (b"beqz", Role::Branch, b"bnez"),
    (b"bnez", Role::Branch, b"beqz"),
    (b"bltz", Role::Branch, b"bgez"),
    (b"bgez", Role::Branch, b"bltz"),
    (b"bgtz", Role::Branch, b"blez"),
    (b"blez", Role::Branch, b"bgtz"),
    (b"jal", Role::Jump, b""),
    (b"jalr", Role::Jump, b""),
    (b"j", Role::Jump, b""),
    (b"jr", Role::Jump, b""),
    (b"ret", Role::Jump, b""),
    (b"call", Role::Jump, b""),
    (b"tail", Role::Jump, b""),
];

pub fn role(m: &[u8]) -> Option<Role> {
    let mut i = 0;
    while i < LIST.len() {
        if LIST[i].0 == m {
            return Some(LIST[i].1);
        }
        i += 1;
    }
    None
}

pub fn writes_first(m: &[u8]) -> bool {
    let r = role(m);
    r == Some(Role::Write) || r == Some(Role::WriteLong)
}

pub fn is_store(m: &[u8]) -> bool {
    role(m) == Some(Role::Store)
}

pub fn is_branch(m: &[u8]) -> bool {
    role(m) == Some(Role::Branch)
}

pub fn is_jump(m: &[u8]) -> bool {
    role(m) == Some(Role::Jump)
}

pub fn inverse_branch(m: &[u8]) -> Option<&'static [u8]> {
    let mut i = 0;
    while i < LIST.len() {
        if LIST[i].0 == m && LIST[i].1 == Role::Branch {
            return Some(LIST[i].2);
        }
        i += 1;
    }
    None
}

pub fn row_writes_first(set: &Set, r: usize) -> bool {
    let o = order::of(set, r);
    if o.count == 0 || o.slots[0].operand == order::SP {
        return false;
    }
    let name = set.operands[o.slots[0].operand as usize].name.get();
    name != b"vs3" && order::destination(name)
}
