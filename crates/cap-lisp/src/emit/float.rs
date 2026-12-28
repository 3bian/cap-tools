// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use super::emit::{Lower, Value, rd};
use crate::types::info::{Shape, Ty};
use crate::types::key::Key;

pub const FLOAT_ARGUMENTS: usize = 8;

#[derive(Clone, Copy)]
pub struct Flat {
    pub count: usize,
    pub offset: [u64; 2],
    pub size: [u64; 2],
    pub float: [bool; 2],
    pub signed: [bool; 2],
    pub cap: [bool; 2],
}

impl Flat {
    fn new() -> Flat {
        Flat {
            count: 0,
            offset: [0; 2],
            size: [0; 2],
            float: [false; 2],
            signed: [false; 2],
            cap: [false; 2],
        }
    }

    fn floats(&self) -> usize {
        let mut n = 0;
        let mut i = 0;
        while i < self.count {
            if self.float[i] {
                n += 1;
            }
            i += 1;
        }
        n
    }
}

#[derive(Clone, Copy)]
pub enum Choice {
    Normal,
    Float,
    Flat(Flat),
}

#[derive(Clone, Copy)]
pub struct Counts {
    pub ints: usize,
    pub floats: usize,
}

impl Counts {
    pub fn new() -> Counts {
        Counts { ints: 0, floats: 0 }
    }
}

impl Lower {
    pub(crate) fn abi_flen(&self) -> u64 {
        let abi = match self.check.target.abi {
            Some(a) => a,
            None => return 0,
        };
        match abi.float() {
            Some(b"d") => 8,
            Some(_) => 4,
            None => 0,
        }
    }

    pub(crate) fn abi_float(&mut self, system: &mut System, ty: Ty) -> Result<bool, Error> {
        let flen = self.abi_flen();
        if flen == 0 {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        Ok(info.shape == Shape::Float && info.size <= flen)
    }

    pub(crate) fn flatten(&mut self, system: &mut System, ty: Ty) -> Result<Option<Flat>, Error> {
        let info = self.info(system, ty)?;
        if info.caps
            && !Lower::one_capability(&info, self.check.types.cap)
            && self.check.realisation.hardware()
            && self.check.types.purecap
        {
            let cap = self.check.types.cap;
            if !info.sized || !info.complete || info.size == 0 || cap == 0 {
                return Ok(None);
            }
            if info.size > 2 * cap || info.size % cap != 0 {
                return Ok(None);
            }
            let mut flat = Flat::new();
            while flat.count * (cap as usize) < info.size as usize {
                let k = flat.count;
                flat.offset[k] = k as u64 * cap;
                flat.size[k] = cap;
                flat.cap[k] = true;
                flat.count += 1;
            }
            return Ok(Some(flat));
        }
        if self.abi_flen() == 0 {
            return Ok(None);
        }
        if info.shape != Shape::Record && info.shape != Shape::Array {
            return Ok(None);
        }
        let mut flat = Flat::new();
        if !self.leaves(system, ty, 0, &mut flat, 0)? {
            return Ok(None);
        }
        let floats = flat.floats();
        if floats == 0 || flat.count == 0 {
            return Ok(None);
        }
        Ok(Some(flat))
    }

    fn leaves(
        &mut self,
        system: &mut System,
        ty: Ty,
        base: u64,
        flat: &mut Flat,
        depth: u32,
    ) -> Result<bool, Error> {
        if depth > 16 {
            return Ok(false);
        }
        let info = self.info(system, ty)?;
        if !info.sized || !info.complete || info.caps {
            return Ok(false);
        }
        match info.shape {
            Shape::Record => {
                let mut i = 0;
                while i < info.fields as u64 {
                    let f = self.check.types.field(system, info.first + i)?;
                    if f.bitfield {
                        if f.width != 0 {
                            let t = self.info(system, f.ty)?;
                            if t.size > self.xlen || flat.count == 2 {
                                return Ok(false);
                            }
                            let k = flat.count;
                            flat.offset[k] = base + f.offset / 8;
                            flat.size[k] = t.size;
                            flat.float[k] = false;
                            flat.signed[k] = t.shape == Shape::Signed;
                            flat.count += 1;
                        }
                        i += 1;
                        continue;
                    }
                    if !self.leaves(system, f.ty, base + f.offset / 8, flat, depth + 1)? {
                        return Ok(false);
                    }
                    i += 1;
                }
                Ok(true)
            }
            Shape::Array => {
                let element = self.info(system, info.element)?;
                if element.size == 0 {
                    return Ok(true);
                }
                if info.count > 2 {
                    return Ok(false);
                }
                let mut k = 0;
                while k < info.count {
                    let at = base + k * element.size;
                    if !self.leaves(system, info.element, at, flat, depth + 1)? {
                        return Ok(false);
                    }
                    k += 1;
                }
                Ok(true)
            }
            Shape::Float | Shape::Signed | Shape::Unsigned | Shape::Bool | Shape::Char => {
                let float = info.shape == Shape::Float;
                let limit = if float { self.abi_flen() } else { self.xlen };
                if info.size == 0 {
                    return Ok(true);
                }
                if info.size > limit || flat.count == 2 {
                    return Ok(false);
                }
                let k = flat.count;
                flat.offset[k] = base;
                flat.size[k] = info.size;
                flat.float[k] = float;
                flat.signed[k] = info.shape == Shape::Signed;
                flat.count += 1;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    pub(crate) fn choose(
        &mut self,
        system: &mut System,
        ty: Ty,
        counts: &mut Counts,
    ) -> Result<Choice, Error> {
        if self.abi_float(system, ty)? {
            if counts.floats < FLOAT_ARGUMENTS {
                counts.floats += 1;
                return Ok(Choice::Float);
            }
        } else if let Some(flat) = self.flatten(system, ty)? {
            let floats = flat.floats();
            let ints = flat.count - floats;
            if counts.floats + floats <= FLOAT_ARGUMENTS && counts.ints + ints <= 8 {
                counts.floats += floats;
                counts.ints += ints;
                return Ok(Choice::Flat(flat));
            }
        }
        let p = self.passing(system, ty)?;
        counts.ints += match p {
            b"int" | b"cap" | b"ref" => 1,
            b"pair" => 2,
            _ => 0,
        };
        Ok(Choice::Normal)
    }

    pub(crate) fn flat_class(flat: &Flat, offsets: bool, out: &mut Key) {
        out.put(b"(flat");
        let mut i = 0;
        while i < flat.count {
            out.put(if flat.float[i] {
                b" (float"
            } else if flat.cap[i] {
                b" (cap"
            } else {
                b" (int"
            });
            if offsets {
                out.put(b" ").number(flat.offset[i] as u128, false);
            }
            out.put(b" ").number(flat.size[i] as u128, false).put(b")");
            i += 1;
        }
        out.put(b")");
    }

    pub(crate) fn float_text(v: Value, size: u64, out: &mut Key) {
        out.put(b"(float ").number(size as u128, false);
        match v {
            Value::Reg(r) => {
                out.put(b" ");
                rd(r, out);
            }
            Value::Pair(l, h) => {
                out.put(b" ");
                rd(l, out);
                out.put(b" ");
                rd(h, out);
            }
            _ => {}
        }
        out.put(b")");
    }

    pub(crate) fn flat_values(
        &mut self,
        system: &mut System,
        out: &mut Output,
        flat: &Flat,
        src: u32,
    ) -> Result<[Value; 2], Error> {
        let mut values = [Value::Unit; 2];
        let mut i = 0;
        while i < flat.count {
            let (at, size) = (flat.offset[i], flat.size[i]);
            values[i] = if flat.cap[i] {
                Value::Reg(self.unit_load(system, out, true, size, src, at)?)
            } else if size > self.xlen {
                let l = self.raw_load(system, out, self.xlen, src, at)?;
                let h = self.raw_load(system, out, self.xlen, src, at + self.xlen)?;
                Value::Pair(l, h)
            } else if flat.float[i] {
                Value::Reg(self.raw_load(system, out, size, src, at)?)
            } else {
                Value::Reg(self.typed_load(system, out, size, flat.signed[i], src, at)?)
            };
            i += 1;
        }
        Ok(values)
    }

    pub(crate) fn flat_text(flat: &Flat, values: &[Value; 2], out: &mut Key) {
        out.put(b"(flat");
        let mut i = 0;
        while i < flat.count {
            out.put(b" ");
            if flat.float[i] {
                Lower::float_text(values[i], flat.size[i], out);
            } else {
                out.put(if flat.cap[i] { b"(cap" } else { b"(int" });
                if let Value::Reg(r) = values[i] {
                    out.put(b" ");
                    rd(r, out);
                }
                out.put(b")");
            }
            i += 1;
        }
        out.put(b")");
    }

    pub(crate) fn flat_registers(&mut self, flat: &Flat) -> [Value; 2] {
        let mut values = [Value::Unit; 2];
        let mut i = 0;
        while i < flat.count {
            values[i] = if flat.cap[i] {
                Value::Reg(self.cap_vreg())
            } else if flat.size[i] > self.xlen {
                let l = self.vreg();
                let h = self.vreg();
                Value::Pair(l, h)
            } else {
                Value::Reg(self.vreg())
            };
            i += 1;
        }
        values
    }

    pub(crate) fn flat_store_into(
        &mut self,
        system: &mut System,
        out: &mut Output,
        flat: &Flat,
        values: &[Value; 2],
        dst: u32,
    ) -> Result<(), Error> {
        let mut i = 0;
        while i < flat.count {
            match values[i] {
                Value::Reg(r) if flat.cap[i] => {
                    self.unit_store(system, out, true, flat.size[i], r, dst, flat.offset[i])?;
                }
                Value::Reg(r) => {
                    self.raw_store(system, out, flat.size[i], r, dst, flat.offset[i])?;
                }
                Value::Pair(l, h) => {
                    let x = self.xlen;
                    self.raw_store(system, out, x, l, dst, flat.offset[i])?;
                    self.raw_store(system, out, x, h, dst, flat.offset[i] + x)?;
                }
                _ => {}
            }
            i += 1;
        }
        Ok(())
    }

    pub(crate) fn flat_store(
        &mut self,
        system: &mut System,
        out: &mut Output,
        flat: &Flat,
        values: &[Value; 2],
        size: u64,
        align: u64,
    ) -> Result<u32, Error> {
        let t = self.temporary(system, out, size, align)?;
        self.flat_store_into(system, out, flat, values, t)?;
        Ok(t)
    }

    fn typed_load(
        &mut self,
        system: &mut System,
        out: &mut Output,
        unit: u64,
        signed: bool,
        base: u32,
        offset: u64,
    ) -> Result<u32, Error> {
        let op: &[u8] = match (unit, signed) {
            (1, true) => b"lb",
            (1, false) => b"lbu",
            (2, true) => b"lh",
            (2, false) => b"lhu",
            (4, _) => b"lw",
            _ => b"ld",
        };
        let d = self.vreg();
        let mut dk = Key::new();
        rd(d, &mut dk);
        let mut m = Key::new();
        self.mem_operand(system, out, base, offset, &mut m)?;
        self.line(system, out, &[op, dk.get(), m.get()])?;
        Ok(d)
    }
}
