// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use super::asm::Emit;
use super::register::Register;

#[derive(Clone, Copy)]
pub struct Field {
    pub offset: u64,
    pub size: u64,
    pub float: bool,
    pub cap: bool,
}

#[derive(Clone, Copy)]
pub struct Fields {
    pub count: usize,
    pub field: [Field; 2],
}

impl Fields {
    pub fn new() -> Fields {
        let f = Field {
            offset: 0,
            size: 0,
            float: false,
            cap: false,
        };
        Fields {
            count: 0,
            field: [f; 2],
        }
    }

    pub fn add(&mut self, float: bool, offset: u64, size: u64) -> bool {
        if self.count == 2 {
            return false;
        }
        self.field[self.count] = Field {
            offset,
            size,
            float,
            cap: false,
        };
        self.count += 1;
        true
    }
}

pub fn float_register(k: usize) -> &'static [u8] {
    match k {
        0 => b"fa0",
        1 => b"fa1",
        2 => b"fa2",
        3 => b"fa3",
        4 => b"fa4",
        5 => b"fa5",
        6 => b"fa6",
        _ => b"fa7",
    }
}

impl Emit {
    pub(crate) fn float_load(size: u64) -> &'static [u8] {
        if size == 8 { b"fld" } else { b"flw" }
    }

    pub(crate) fn float_store(size: u64) -> &'static [u8] {
        if size == 8 { b"fsd" } else { b"fsw" }
    }

    pub(crate) fn float_in(
        &mut self,
        system: &mut System,
        out: &mut Output,
        freg: &[u8],
        size: u64,
        lo: u32,
        hi: u32,
    ) -> Result<(), Error> {
        let load = Emit::float_load(size);
        let base = self.frame_base();
        if hi == 0 {
            let at = self.integer_slot(lo);
            return self.frame_access(system, out, load, freg, base, at, Register::SPARE);
        }
        let x = self.layout.transfer;
        let store = self.store_word();
        let r = Register::RESULT;
        self.load_integer(system, out, r, lo)?;
        self.frame_access(system, out, store, r.name(), base, x, Register::SPARE)?;
        self.load_integer(system, out, r, hi)?;
        self.frame_access(system, out, store, r.name(), base, x + 4, Register::SPARE)?;
        self.frame_access(system, out, load, freg, base, x, Register::SPARE)
    }

    pub(crate) fn float_out(
        &mut self,
        system: &mut System,
        out: &mut Output,
        freg: &[u8],
        size: u64,
        lo: u32,
        hi: u32,
    ) -> Result<(), Error> {
        let r = Register::RESULT;
        if hi == 0 {
            let op: &[u8] = if size == 8 { b"fmv.x.d" } else { b"fmv.x.w" };
            self.instruction(system, out, &[op, r.name(), freg])?;
            return self.store_integer(system, out, r, lo, Register::SPARE);
        }
        let x = self.layout.transfer;
        let load = self.load_word();
        let base = self.frame_base();
        self.frame_access(system, out, b"fsd", freg, base, x, Register::SPARE)?;
        self.frame_access(system, out, load, r.name(), base, x, Register::SPARE)?;
        self.store_integer(system, out, r, lo, Register::SPARE)?;
        self.frame_access(system, out, load, r.name(), base, x + 4, Register::SPARE)?;
        self.store_integer(system, out, r, hi, Register::SPARE)
    }
}
