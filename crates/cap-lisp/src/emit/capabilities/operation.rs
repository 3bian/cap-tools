// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::shape::word::Word;

use super::OPERANDS;
use super::super::realisation::Realisation;

#[derive(Clone, Copy)]
pub struct Operation {
    pub name: Word,
    pub operands: [u8; OPERANDS],
    pub operand_count: usize,
    pub result: u8,
    pub how: [[Word; 2]; 4],
}

impl Operation {
    pub fn available(&self, realisation: Realisation) -> bool {
        !self.how[realisation.index()][0].get().is_empty()
            && !self.how[realisation.rules().index()][0].get().is_empty()
    }

    pub(super) const fn empty() -> Operation {
        Operation {
            name: Word::empty(),
            operands: [0; OPERANDS],
            operand_count: 0,
            result: 0,
            how: [[Word::empty(); 2]; 4],
        }
    }
}
