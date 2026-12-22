// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::text::number::align_up;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Place {
    Register(usize),
    Stack(u64),
}

pub struct Convention {
    next: usize,
    floats: usize,
    registers: usize,
    xlen: u64,
    pub stack: u64,
}

impl Convention {
    pub fn new(registers: usize, xlen: u64) -> Convention {
        Convention {
            next: 0,
            floats: 0,
            registers,
            xlen,
            stack: 0,
        }
    }

    pub fn argument(&mut self) -> Place {
        if self.next < self.registers {
            self.next += 1;
            return Place::Register(self.next - 1);
        }
        let at = self.stack;
        self.stack += self.xlen;
        Place::Stack(at)
    }

    pub fn even(&mut self) {
        if self.registers == 8 && self.next < self.registers && self.next % 2 == 1 {
            self.next += 1;
        }
    }

    pub fn pair(&mut self, align: u64) -> (Place, Place) {
        if self.next >= self.registers {
            let a = if align > self.xlen && self.registers == 8 {
                align
            } else {
                self.xlen
            };
            self.stack = align_up(self.stack, a);
        }
        let low = self.argument();
        let high = self.argument();
        (low, high)
    }

    pub fn capability(&mut self, cap: u64) -> Place {
        if self.next < self.registers {
            self.next += 1;
            return Place::Register(self.next - 1);
        }
        let at = align_up(self.stack, cap);
        self.stack = at + cap;
        Place::Stack(at)
    }

    pub fn float(&mut self) -> usize {
        self.floats += 1;
        self.floats - 1
    }

    pub fn force_stack(&mut self) {
        self.next = self.registers;
    }

    pub fn used(&self) -> usize {
        self.next
    }

    pub fn result(k: usize) -> usize {
        k
    }
}
