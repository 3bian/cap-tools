// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::tables::name::Name;

use super::MAX_OPS;
use super::SemSection;

#[derive(Clone, Copy)]
pub struct SemRule {
    pub section: SemSection,
    pub name: Name,
    pub operands: [Name; MAX_OPS],
    pub operand_count: usize,
    pub body: u16,
}

impl SemRule {
    pub const fn empty() -> SemRule {
        SemRule {
            section: SemSection::Rv64Imc,
            name: Name::empty(),
            operands: [Name::empty(); MAX_OPS],
            operand_count: 0,
            body: 0,
        }
    }

    pub fn mnemonic(&self) -> &[u8] {
        self.name.get()
    }

    pub fn operand_index(&self, name: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.operand_count {
            if self.operands[i].get() == name {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn operand_name(&self, idx: usize) -> Option<&[u8]> {
        if idx < self.operand_count {
            Some(self.operands[idx].get())
        } else {
            None
        }
    }
}
