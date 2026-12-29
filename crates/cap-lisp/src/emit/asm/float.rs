// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod field;
pub mod fields;

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;

pub use crate::emit::asm::float::field::Field;
pub use crate::emit::asm::float::fields::Fields;

use super::asm::Emit;
use super::register::Register;

impl Emit {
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

    pub(crate) fn float_load(size: u64) -> &'static [u8] {
        if size == 8 { b"fld" } else { b"flw" }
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

    pub(crate) fn float_store(size: u64) -> &'static [u8] {
        if size == 8 { b"fsd" } else { b"fsw" }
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
