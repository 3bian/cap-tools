// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::isa::instructions::Operation;

pub const SIZE: usize = 1024;

const EMPTY: Entry = Entry {
    encoding: 0,
    length: 0,
    operation: Operation::Addi,
    pc: 0,
    pcc_hi: 0,
    pcc_lo: 0,
    satp: 0,
    tag_bits: 0,
    valid: false,
    word: 0,
};
const HASH_MULTIPLIER: u64 = 0x9e37_79b9_7f4a_7c15;
const HASH_SHIFT: u32 = 54;

pub struct DecodeCache {
    entries: [Entry; SIZE],
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct Entry {
    encoding: u32,
    length: u8,
    operation: Operation,
    pc: u64,
    pcc_hi: u64,
    pcc_lo: u64,
    satp: u64,
    tag_bits: u8,
    valid: bool,
    word: u32,
}

impl DecodeCache {
    pub const BLANK: DecodeCache = DecodeCache {
        entries: [EMPTY; SIZE],
    };

    pub fn clear(&mut self) {
        let mut index = 0;
        while index < SIZE {
            self.entries[index].valid = false;
            index += 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    #[inline(always)]
    pub fn insert(
        &mut self,
        pc: u64,
        satp: u64,
        tag_bits: u8,
        pcc_lo: u64,
        pcc_hi: u64,
        operation: Operation,
        word: u32,
        encoding: u32,
        length: u64,
    ) {
        let slot = index_of(pc);
        self.entries[slot] = Entry {
            encoding,
            length: length as u8,
            operation,
            pc,
            pcc_hi,
            pcc_lo,
            satp,
            tag_bits,
            valid: true,
            word,
        };
    }

    #[inline(always)]
    pub fn lookup(
        &self,
        pc: u64,
        satp: u64,
        tag_bits: u8,
        pcc_lo: u64,
        pcc_hi: u64,
    ) -> Option<(Operation, u32, u32, u64)> {
        let entry = &self.entries[index_of(pc)];
        if entry.valid
            && entry.pc == pc
            && entry.satp == satp
            && entry.tag_bits == tag_bits
            && entry.pcc_lo == pcc_lo
            && entry.pcc_hi == pcc_hi
        {
            return Some((
                entry.operation,
                entry.word,
                entry.encoding,
                u64::from(entry.length),
            ));
        }
        None
    }
}

#[inline(always)]
fn index_of(pc: u64) -> usize {
    (((pc >> 1).wrapping_mul(HASH_MULTIPLIER)) >> HASH_SHIFT) as usize & (SIZE - 1)
}
