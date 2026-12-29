// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use super::asm::Emit;
use super::pseudo::fits12;
use super::register::Register;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Virtual {
    Integer(u32),
    Capability(u32),
    Vector(u32),
}

impl Emit {
    pub(crate) fn frame_access(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        reg: &[u8],
        base: &[u8],
        offset: u64,
        scratch: Register,
    ) -> Result<(), Error> {
        if fits12(offset as i128) {
            return self.memory(system, out, op, reg, base, offset as i128);
        }
        let s = scratch.name();
        self.li(system, out, s, offset as i128)?;
        let add = self.pointer_add();
        self.instruction(system, out, &[add, s, base, s])?;
        self.memory(system, out, op, reg, s, 0)
    }

    pub(crate) fn integer_slot(&self, n: u32) -> u64 {
        let k = if n == 0 { 0 } else { n as u64 - 1 };
        self.layout.integers + k * self.xlen
    }

    pub(crate) fn load_integer(
        &mut self,
        system: &mut System,
        out: &mut Output,
        reg: Register,
        n: u32,
    ) -> Result<(), Error> {
        let at = self.integer_slot(n);
        let op = self.load_word();
        let base = self.frame_base();
        self.frame_access(system, out, op, reg.name(), base, at, reg)
    }

    pub(crate) fn load_word(&self) -> &'static [u8] {
        if self.xlen == 8 { b"ld" } else { b"lw" }
    }

    pub(crate) fn move_sp(
        &mut self,
        system: &mut System,
        out: &mut Output,
        delta: i128,
    ) -> Result<(), Error> {
        if fits12(delta) {
            let addi = self.pointer_addi();
            return self.immediate(system, out, addi, b"sp", b"sp", delta);
        }
        let s = Register::SPARE.name();
        self.li(system, out, s, delta)?;
        let add = self.pointer_add();
        self.instruction(system, out, &[add, b"sp", b"sp", s])
    }

    pub(crate) fn store_integer(
        &mut self,
        system: &mut System,
        out: &mut Output,
        reg: Register,
        n: u32,
        scratch: Register,
    ) -> Result<(), Error> {
        let at = self.integer_slot(n);
        let op = self.store_word();
        let base = self.frame_base();
        self.frame_access(system, out, op, reg.name(), base, at, scratch)
    }

    pub(crate) fn store_sized(&self, size: u64) -> &'static [u8] {
        match size {
            1 => b"sb",
            2 => b"sh",
            4 => b"sw",
            8 if self.xlen == 8 => b"sd",
            _ => self.store_word(),
        }
    }

    pub(crate) fn store_word(&self) -> &'static [u8] {
        if self.xlen == 8 { b"sd" } else { b"sw" }
    }
}

pub(crate) fn virtual_register(text: &[u8]) -> Option<Virtual> {
    if text.len() < 2 || text[0] != b'%' {
        return None;
    }
    let (kind, digits) = match text[1] {
        b'c' => (1, &text[2..]),
        b'v' => (2, &text[2..]),
        _ => (0, &text[1..]),
    };
    if digits.is_empty() || digits.len() > 9 {
        return None;
    }
    let mut n: u32 = 0;
    let mut i = 0;
    while i < digits.len() {
        if !digits[i].is_ascii_digit() {
            return None;
        }
        n = n * 10 + (digits[i] - b'0') as u32;
        i += 1;
    }
    Some(match kind {
        0 => Virtual::Integer(n),
        1 => Virtual::Capability(n),
        _ => Virtual::Vector(n),
    })
}
