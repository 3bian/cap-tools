// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod operation;

use cap_common::lisp::builtin::Builtin;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape;
use cap_common::lisp::shape::Attributes;
use cap_common::system::system::System;
use cap_common::window::output::Output;
use cap_common_riscv::capability::Format;
use cap_common_riscv::capability::cheriot::Capability as CheriotCapability;

use crate::emit::asm::pseudo::fits12;
pub use crate::emit::capabilities::operation::Operation;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::shape::word::Word;
use crate::types::info::Ty;
use crate::types::info::UNKNOWN;
use crate::types::key::Key;

use super::emit::CAP_BASE;
use super::emit::Lower;
use super::emit::NO_DESCRIPTOR;
use super::emit::Place;
use super::emit::Value;
use super::emit::rd;
use super::realisation::Realisation;
use super::trap::Trap;

pub const BOOL: u8 = 7;
pub const BYTES: u8 = 10;
pub const CAP: u8 = 1;
pub const CONTAINER: u8 = 9;
pub const INT: u8 = 3;
pub const LOADED: u8 = 4;
pub const NAME: u8 = 6;
pub const OPERANDS: usize = 4;
pub const OPERATIONS: usize = 64;
pub const PERMISSIONS: usize = 16;
pub const PERMS: u8 = 4;
pub const POINTER: u8 = 8;
pub const PRIVILEGED: u8 = 7;
pub const PTRADDR: u8 = 5;
pub const SAME: u8 = 1;
pub const SEALED: u8 = 3;
pub const SEALED_CAP: u8 = 2;
pub const TYPE: u8 = 5;
pub const UNIT: u8 = 8;
pub const UNSEALED: u8 = 2;
pub const USIZE: u8 = 6;

pub(crate) const FUNCTION: u8 = 2;
pub(crate) const GLOBAL: u8 = 1;
pub(crate) const STACK: u8 = 0;
const TABLE: &[u8] = include_bytes!("../../../../tables/capability/operations.lisp");

pub struct Capabilities {
    operations: [Operation; OPERATIONS],
    count: usize,
    permissions: [[(Word, u64); PERMISSIONS]; 4],
    permission_counts: [usize; 4],
    rodata_cap_relocs_forbidden: [bool; 4],
}

impl Capabilities {
    pub fn bit(&self, realisation: Realisation, name: &[u8]) -> Option<u64> {
        let r = realisation.rules().index();
        let mut i = 0;
        while i < self.permission_counts[r] {
            if self.permissions[r][i].0.get() == name {
                return Some(self.permissions[r][i].1);
            }
            i += 1;
        }
        None
    }

    pub fn count(&self) -> usize {
        self.count
    }

    fn encodable(&self, realisation: Realisation, bits: u64) -> bool {
        match realisation {
            Realisation::SoftY | Realisation::SoftCheriot => {
                self.encodable(realisation.rules(), bits)
            }
            Realisation::Plain => true,
            Realisation::Rvy => {
                let (w, lm, c, asr, x, r) = (
                    bits & 0x1 != 0,
                    bits & 0x2 != 0,
                    bits & 0x20 != 0,
                    bits & 0x10000 != 0,
                    bits & 0x20000 != 0,
                    bits & 0x40000 != 0,
                );
                (!c || r || w) && (!lm || (c && r)) && (!asr || x)
            }
            Realisation::Cheriot => cheriot_round_trip(bits) == bits,
        }
    }

    pub fn field<'a>(
        &self,
        realisation: Realisation,
        names: &[&'a [u8]],
    ) -> Result<u64, Option<&'a [u8]>> {
        let r = realisation.rules().index();
        let mut bits = 0u64;
        let mut wanted = 0u64;
        let mut i = 0;
        while i < names.len() {
            let mut j = 0;
            let mut found = false;
            while j < self.permission_counts[r] {
                if self.permissions[r][j].0.get() == names[i] {
                    bits |= self.permissions[r][j].1;
                    wanted |= 1 << j;
                    found = true;
                }
                j += 1;
            }
            if !found {
                return Err(Some(names[i]));
            }
            i += 1;
        }
        if self.granted(realisation, bits) != wanted || !self.encodable(realisation, bits) {
            return Err(None);
        }
        Ok(bits)
    }

    pub fn find(&self, name: &[u8]) -> Option<&Operation> {
        let mut i = 0;
        while i < self.count {
            if self.operations[i].name.get() == name {
                return Some(&self.operations[i]);
            }
            i += 1;
        }
        None
    }

    fn granted(&self, realisation: Realisation, bits: u64) -> u64 {
        let r = realisation.rules().index();
        let load = self.bit(realisation, b"load").unwrap_or(0);
        let store = self.bit(realisation, b"store").unwrap_or(0);
        let mut rows = 0u64;
        let mut i = 0;
        while i < self.permission_counts[r] {
            let (name, bit) = self.permissions[r][i];
            let mut has = bits & bit != 0;
            if realisation.rules().hardware() {
                if name.get() == b"load-cap" {
                    has = has && bits & load != 0;
                }
                if name.get() == b"store-cap" {
                    has = has && bits & store != 0;
                }
            }
            if has {
                rows |= 1 << i;
            }
            i += 1;
        }
        rows
    }

    pub fn is_permission(&self, name: &[u8]) -> bool {
        self.bit(Realisation::Cheriot, name).is_some()
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Capabilities, Error> {
        let mut c = Capabilities {
            operations: [Operation::empty(); OPERATIONS],
            count: 0,
            permissions: [[(Word::empty(), 0); PERMISSIONS]; 4],
            permission_counts: [0; 4],
            rodata_cap_relocs_forbidden: [false; 4],
        };
        let mut reader = Builtin::open(system, directory, TABLE)?;
        let mut nodes = Nodes::new(system, directory, 2)?;
        let result = c.read(system, &mut reader, &mut nodes);
        nodes.finish(system);
        reader.input.finish();
        system.close(reader.input.source());
        result?;
        Ok(c)
    }

    pub fn operation(&self, i: usize) -> &Operation {
        &self.operations[i]
    }

    pub fn rodata_cap_relocs_forbidden(&self, realisation: Realisation) -> bool {
        self.rodata_cap_relocs_forbidden[realisation.rules().index()]
    }

    fn read(
        &mut self,
        system: &mut System,
        reader: &mut cap_common::lisp::reader::Reader,
        nodes: &mut Nodes,
    ) -> Result<(), Error> {
        while reader.run(system, nodes)? {
            let root = nodes.get(system, 0)?;
            let head = nodes.get(system, root.first)?;
            let h = word(system, nodes, &head)?;
            let name = nodes.get(system, head.next)?;
            let n = word(system, nodes, &name)?;
            match h.get() {
                b"policy" => {
                    let r = match realisation_named(n.get()) {
                        Some(r) => r.index(),
                        None => return Err(Error::BadToken),
                    };
                    if name.next == NO_NODE {
                        return Err(Error::BadToken);
                    }
                    let m = nodes.get(system, name.next)?;
                    if !shape::is_map(&m) {
                        return Err(Error::BadToken);
                    }
                    let mut map = m.first;
                    while map != NO_NODE {
                        let k = nodes.get(system, map)?;
                        if k.next == NO_NODE {
                            return Err(Error::BadToken);
                        }
                        let v = nodes.get(system, k.next)?;
                        map = v.next;
                        let kw = word(system, nodes, &k)?;
                        let vw = word(system, nodes, &v)?;
                        if kw.get() == b":rodata-cap-relocs" {
                            match vw.get() {
                                b":forbidden" => self.rodata_cap_relocs_forbidden[r] = true,
                                b":loader" => self.rodata_cap_relocs_forbidden[r] = false,
                                _ => return Err(Error::BadToken),
                            }
                        } else {
                            return Err(Error::BadToken);
                        }
                    }
                }
                b"permissions" => {
                    let r = match realisation_named(n.get()) {
                        Some(r) => r.index(),
                        None => return Err(Error::BadToken),
                    };
                    if name.next == NO_NODE {
                        return Err(Error::BadToken);
                    }
                    let m = nodes.get(system, name.next)?;
                    if !shape::is_map(&m) {
                        return Err(Error::BadToken);
                    }
                    let mut map = m.first;
                    while map != NO_NODE {
                        let p = nodes.get(system, map)?;
                        if p.next == NO_NODE {
                            return Err(Error::BadToken);
                        }
                        let b = nodes.get(system, p.next)?;
                        map = b.next;
                        let mut pw = word(system, nodes, &p)?;
                        if pw.get().len() > 1 && pw.get()[0] == b':' {
                            pw = match Word::new(&pw.get()[1..]) {
                                Some(w) => w,
                                None => return Err(Error::BadToken),
                            };
                        }
                        let bw = word(system, nodes, &b)?;
                        let bit = match number(bw.get()) {
                            Some(v) => v,
                            None => return Err(Error::BadToken),
                        };
                        if self.permission_counts[r] == PERMISSIONS {
                            return Err(Error::BadToken);
                        }
                        self.permissions[r][self.permission_counts[r]] = (pw, bit);
                        self.permission_counts[r] += 1;
                    }
                }
                b"operation" => {
                    if self.count == OPERATIONS {
                        return Err(Error::BadToken);
                    }
                    let mut op = Operation::empty();
                    op.name = n;
                    let list = nodes.get(system, name.next)?;
                    let mut at = list.first;
                    while at != NO_NODE {
                        let o = nodes.get(system, at)?;
                        let kind = match word(system, nodes, &o)?.get() {
                            b"cap" => CAP,
                            b"sealed" => SEALED_CAP,
                            b"int" => INT,
                            b"perms" => PERMS,
                            b"type" => TYPE,
                            b"name" => NAME,
                            b"privileged" => PRIVILEGED,
                            b"pointer" => POINTER,
                            _ => return Err(Error::BadToken),
                        };
                        if op.operand_count == OPERANDS {
                            return Err(Error::BadToken);
                        }
                        op.operands[op.operand_count] = kind;
                        op.operand_count += 1;
                        at = o.next;
                    }
                    let result = nodes.get(system, list.next)?;
                    op.result = match word(system, nodes, &result)?.get() {
                        b"same" => SAME,
                        b"unsealed" => UNSEALED,
                        b"sealed" => SEALED,
                        b"loaded" => LOADED,
                        b"ptraddr" => PTRADDR,
                        b"usize" => USIZE,
                        b"bool" => BOOL,
                        b"unit" => UNIT,
                        b"container" => CONTAINER,
                        b"bytes" => BYTES,
                        _ => return Err(Error::BadToken),
                    };
                    let mut attributes = Attributes::new(result.next);
                    while let Some(entry) = attributes.next(system, nodes)? {
                        let r = match realisation_named(entry.key()) {
                            Some(r) => r.index(),
                            None => return Err(Error::BadToken),
                        };
                        let mut k = 0;
                        let mut m = entry.first;
                        let mut left = entry.count;
                        while left > 0 {
                            left -= 1;
                            let mn = nodes.get(system, m)?;
                            if k == 2 {
                                return Err(Error::BadToken);
                            }
                            op.how[r][k] = word(system, nodes, &mn)?;
                            k += 1;
                            m = mn.next;
                        }
                    }
                    self.operations[self.count] = op;
                    self.count += 1;
                }
                _ => return Err(Error::BadToken),
            }
        }
        Ok(())
    }
}

impl Lower {
    pub(super) fn address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
    ) -> Result<u32, Error> {
        if self.check.realisation == Realisation::Rvy {
            self.emit_int(system, out, b"mv", &[c])
        } else {
            self.emit_int(system, out, b"cgetaddr", &[c])
        }
    }

    pub(crate) fn borrow(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        place: u32,
        mutable: bool,
        report: &mut Report,
    ) -> Result<Value, Error> {
        self.borrow_wanted(system, nodes, out, place, mutable, UNKNOWN, report)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn borrow_wanted(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        place: u32,
        mutable: bool,
        want: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let pn = nodes.get(system, place)?;
        if pn.kind == Kind::List && pn.first != NO_NODE {
            let ph = nodes.get(system, pn.first)?;
            if nodes.is(system, &ph, b"subslice")? {
                let errors = report.errors;
                return match self.expression(system, nodes, out, place, UNKNOWN, report)? {
                    Value::Addr(t) if self.check.realisation == Realisation::Plain => {
                        Ok(Value::Reg(t))
                    }
                    Value::Addr(t) if self.check.realisation.hardware() && t >= CAP_BASE => {
                        if !mutable {
                            let st = self.type_of(system, nodes, place, UNKNOWN, report)?;
                            let element = self.info(system, st)?.element;
                            let pointer = self.check.types.pointer_to(system, element)?;
                            if let Value::Reg(e) =
                                self.load_place(system, out, Place::new(t, 0, pointer))?
                            {
                                let r = self.read_only(system, out, e)?;
                                self.store_place(
                                    system,
                                    out,
                                    Place::new(t, 0, pointer),
                                    Value::Reg(r),
                                )?;
                            }
                        }
                        let size = self.li(system, out, 2 * self.check.types.cap as i128)?;
                        let mut c = self.cap_bounds(system, out, t, size)?;
                        if !mutable {
                            c = self.read_only(system, out, c)?;
                        }
                        Ok(Value::Reg(c))
                    }
                    Value::Addr(t) if self.check.realisation.soft() => {
                        let store = self
                            .check
                            .capabilities
                            .bit(self.check.realisation, b"store")
                            .unwrap_or(0);
                        if !mutable {
                            let st = self.type_of(system, nodes, place, UNKNOWN, report)?;
                            let element = self.info(system, st)?.element;
                            let pointer = self.check.types.pointer_to(system, element)?;
                            if let Value::Pair(ea, ed) =
                                self.load_place(system, out, Place::new(t, 0, pointer))?
                            {
                                let mask = self.li(system, out, (!store) as i128)?;
                                let restricted = self.soft_helper(
                                    system,
                                    out,
                                    b"__cap_soft_restrict",
                                    &[Value::Pair(ea, ed), Value::Reg(mask)],
                                    true,
                                )?;
                                self.store_place(
                                    system,
                                    out,
                                    Place::new(t, 0, pointer),
                                    restricted,
                                )?;
                            }
                        }
                        let mut perms = self.root_perms(STACK);
                        if !mutable {
                            perms = legalise(self.check.realisation, perms & !store);
                        }
                        let size = 2 * self.check.types.cap;
                        let d = self.soft_descriptor(system, out, t, size, perms)?;
                        Ok(Value::Pair(t, d))
                    }
                    _ => {
                        if report.errors == errors {
                            self.unsupported(
                                system,
                                nodes,
                                report,
                                place,
                                b"a lease of this value",
                            )?;
                        }
                        Ok(Value::Unit)
                    }
                };
            }
        }
        let errors = report.errors;
        if !mutable
            && pn.kind == Kind::Bytes
            && let Some(v) = self.bytes_literal_ptr(system, nodes, out, place)?
        {
            return Ok(v);
        }
        let mut temporary = false;
        if pn.kind != Kind::Symbol {
            let is_place = pn.kind == Kind::List && pn.first != NO_NODE && {
                let ph = nodes.get(system, pn.first)?;
                nodes.is(system, &ph, b"field")?
                    || nodes.is(system, &ph, b"index")?
                    || nodes.is(system, &ph, b"deref")?
            };
            temporary = !is_place;
        }
        let elem_want = if want != UNKNOWN {
            let wi = self.info(system, want)?;
            if wi.shape == crate::types::info::Shape::Lease
                || wi.shape == crate::types::info::Shape::Ptr
            {
                wi.element
            } else {
                UNKNOWN
            }
        } else {
            UNKNOWN
        };
        let found = if temporary {
            match self.value_in_temporary(system, nodes, out, place, elem_want, report)? {
                Some((a, ty)) => Some((a, 0, NO_DESCRIPTOR, ty)),
                None => None,
            }
        } else {
            self.check.atom_place = place;
            match self.whole_place(system, nodes, out, place, report)? {
                Some(p) => Some(p),
                None if pn.kind == Kind::Symbol && report.errors == errors => {
                    temporary = true;
                    match self.value_in_temporary(system, nodes, out, place, elem_want, report)? {
                        Some((a, ty)) => Some((a, 0, NO_DESCRIPTOR, ty)),
                        None => None,
                    }
                }
                None => None,
            }
        };
        let p = match found {
            Some(p) => p,
            None => {
                if report.errors == errors {
                    self.unsupported(system, nodes, report, place, b"a lease of this form")?;
                }
                return Ok(Value::Unit);
            }
        };
        let c = self.add_offset(system, out, p.0, p.1)?;
        let narrow = if temporary {
            Some(self.info(system, p.3)?.size)
        } else {
            self.field_bounds(system, nodes, place, report)?
        };
        if self.check.realisation == Realisation::Plain {
            return Ok(Value::Reg(c));
        }
        if self.check.realisation.soft() {
            if p.2 != NO_DESCRIPTOR {
                return match narrow {
                    Some(size) => {
                        let n = self.li(system, out, size as i128)?;
                        self.soft_helper(
                            system,
                            out,
                            b"__cap_soft_narrow_round",
                            &[Value::Pair(c, p.2), Value::Reg(n)],
                            true,
                        )
                    }
                    None => Ok(Value::Pair(c, p.2)),
                };
            }
            let kind = if temporary {
                STACK
            } else {
                self.root_kind(system, nodes, place)?
            };
            let mut perms = self.root_perms(kind);
            if !mutable {
                let store = self
                    .check
                    .capabilities
                    .bit(self.check.realisation, b"store")
                    .unwrap_or(0);
                perms = legalise(self.check.realisation, perms & !store);
            }
            let exact = match narrow {
                Some(size) => {
                    (!representable_mask(self.check.realisation, size)).trailing_ones() == 0
                }
                None => true,
            };
            let d = match narrow {
                Some(size) if exact => self.soft_descriptor(system, out, c, size, perms)?,
                _ => match self.root_storage(system, nodes, out, place, report)? {
                    Some((base, size)) => self.soft_descriptor(system, out, base, size, perms)?,
                    None => {
                        let size = self.info(system, p.3)?.size;
                        self.soft_descriptor(system, out, c, size, perms)?
                    }
                },
            };
            if let (Some(size), false) = (narrow, exact) {
                let n = self.li(system, out, size as i128)?;
                return self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_narrow_round",
                    &[Value::Pair(c, d), Value::Reg(n)],
                    true,
                );
            }
            return Ok(Value::Pair(c, d));
        }
        if c < CAP_BASE {
            return Ok(Value::Reg(c));
        }
        let rvy = self.check.realisation == Realisation::Rvy;
        let mut c = c;
        if let Some(size) = narrow {
            let round: &[u8] = if rvy { b"ybndsrw" } else { b"csetbounds" };
            let n = self.li(system, out, size as i128)?;
            c = match self.emit(system, out, round, true, &[c, n])? {
                Value::Reg(r) => r,
                _ => return Ok(Value::Unit),
            };
        }
        if !mutable && !self.c_or_cpp {
            return Ok(Value::Reg(self.read_only(system, out, c)?));
        }
        Ok(Value::Reg(c))
    }

    pub(crate) fn bounded(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
        size: u64,
    ) -> Result<u32, Error> {
        if self.check.realisation == Realisation::Cheriot && size <= 4095 {
            let d = self.cap_vreg();
            let mut nk = Key::new();
            nk.number(size as u128, false);
            self.line(
                system,
                out,
                &[b"csetboundsimm", reg(d).get(), reg(c).get(), nk.get()],
            )?;
            return Ok(d);
        }
        let exact: &[u8] = if self.check.realisation == Realisation::Rvy {
            b"ybndsw"
        } else {
            b"csetboundsexact"
        };
        let n = self.li(system, out, size as i128)?;
        match self.emit(system, out, exact, true, &[c, n])? {
            Value::Reg(d) => Ok(d),
            _ => Err(Error::BadToken),
        }
    }

    pub(crate) fn cap_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
    ) -> Result<u32, Error> {
        self.address(system, out, c)
    }

    pub(crate) fn cap_bounds(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
        length: u32,
    ) -> Result<u32, Error> {
        let op: &[u8] = if self.check.realisation == Realisation::Rvy {
            b"ybndsrw"
        } else {
            b"csetbounds"
        };
        match self.emit(system, out, op, true, &[c, length])? {
            Value::Reg(d) => Ok(d),
            _ => Err(Error::BadToken),
        }
    }

    pub(crate) fn cap_offset(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
        offset: i128,
    ) -> Result<u32, Error> {
        let addi: &[u8] = if self.check.realisation == Realisation::Rvy {
            b"yaddi"
        } else {
            b"cincaddrimm"
        };
        if fits12(offset) {
            let d = self.cap_vreg();
            let mut n = Key::new();
            n.number(offset.unsigned_abs(), offset < 0);
            self.line(system, out, &[addi, reg(d).get(), reg(c).get(), n.get()])?;
            return Ok(d);
        }
        let k = self.li(system, out, offset)?;
        self.cap_step(system, out, c, k)
    }

    pub(crate) fn cap_step(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
        step: u32,
    ) -> Result<u32, Error> {
        let add: &[u8] = if self.check.realisation == Realisation::Rvy {
            b"yadd"
        } else {
            b"cincaddr"
        };
        match self.emit(system, out, add, true, &[c, step])? {
            Value::Reg(d) => Ok(d),
            _ => Err(Error::BadToken),
        }
    }

    pub(crate) fn capability(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        node: &Node,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let op = match self.check.capabilities.find(h) {
            Some(op) => *op,
            None => return Ok(Value::Unit),
        };
        let realisation = self.check.realisation;
        if !op.available(realisation) {
            return Ok(Value::Unit);
        }
        let head = nodes.get(system, node.first)?;
        if realisation.soft() {
            return self.soft_capability(system, nodes, out, node, h, &op, report);
        }
        if realisation == Realisation::Plain {
            return self.plain_capability(system, nodes, out, node, h, &op, report);
        }
        let r = realisation.index();
        let mut regs = [0u32; OPERANDS];
        let mut immediates = [None; OPERANDS];
        let mut types = [UNKNOWN; OPERANDS];
        let mut perms = 0u64;
        let mut container = UNKNOWN;
        let mut offset = 0u64;
        let mut at = head.next;
        let mut i = 0;
        while at != NO_NODE && i < op.operand_count {
            let n = nodes.get(system, at)?;
            match op.operands[i] {
                CAP | SEALED_CAP | POINTER => {
                    let ty = self.type_of(system, nodes, at, UNKNOWN, report)?;
                    types[i] = ty;
                    match self.expression(system, nodes, out, at, ty, report)? {
                        Value::Reg(v) => regs[i] = v,
                        _ => return Ok(Value::Unit),
                    }
                }
                INT => {
                    if n.kind == Kind::Integer && n.value < (1 << 63) {
                        let v = if n.negative {
                            (n.value as i128).wrapping_neg()
                        } else {
                            n.value as i128
                        };
                        if i == 1 && immediate_fits(op.how[r][1].get(), v) {
                            immediates[i] = Some(v);
                            at = n.next;
                            i += 1;
                            continue;
                        }
                    }
                    let ty = self.type_of(system, nodes, at, crate::types::types::USIZE, report)?;
                    match self.expression(system, nodes, out, at, ty, report)? {
                        Value::Reg(v) => regs[i] = v,
                        _ => return Ok(Value::Unit),
                    }
                }
                PERMS => {
                    perms = match self.permission_bits(system, nodes, &n, realisation)? {
                        Some(bits) => bits,
                        None => return Ok(Value::Unit),
                    };
                }
                TYPE => container = self.parse_type(system, nodes, at)?,
                NAME => offset = self.field_offset(system, nodes, &n, container)?,
                _ => {}
            }
            at = n.next;
            i += 1;
        }
        let first = op.how[r][0];
        let second = op.how[r][1];
        let rvy = realisation == Realisation::Rvy;
        match h {
            b"cap-pcc" | b"cap-csp" => {
                let d = self.cap_vreg();
                let (insn, source): (&[u8], &[u8]) = if h == b"cap-pcc" {
                    (if rvy { b"auipc" } else { first.get() }, b"0")
                } else {
                    (first.get(), b"sp")
                };
                self.line(system, out, &[insn, reg(d).get(), source])?;
                return Ok(Value::Reg(d));
            }
            b"cap-clear-tag" if rvy => {
                let hi = self.emit_int(system, out, b"yhir", &[regs[0]])?;
                let lo = self.address(system, out, regs[0])?;
                return self.emit(system, out, b"yhiw", true, &[lo, hi]);
            }
            b"cap-and-perms" if rvy => {
                let inv = self.emit_imm(system, out, b"xori", regs[1], -1)?;
                return self.emit(system, out, b"ypermc", true, &[regs[0], inv]);
            }
            b"cap-load" => {
                let d = self.cap_vreg();
                let mut m = Key::new();
                m.put(b"(mem ").put(reg(regs[0]).get()).put(b" 0)");
                self.line(system, out, &[first.get(), reg(d).get(), m.get()])?;
                return Ok(Value::Reg(d));
            }
            b"cap-store" => {
                let mut m = Key::new();
                m.put(b"(mem ").put(reg(regs[0]).get()).put(b" 0)");
                self.line(system, out, &[first.get(), reg(regs[1]).get(), m.get()])?;
                return Ok(Value::Unit);
            }
            b"cap-restrict" => {
                let mask = if rvy { !(perms as i128) } else { perms as i128 };
                let m = self.li(system, out, mask)?;
                return self.emit(system, out, first.get(), true, &[regs[0], m]);
            }
            b"cap-narrow" => {
                if !self.c_or_cpp {
                    self.representable(system, out, regs[0], regs[1])?;
                }
                return self.emit(system, out, first.get(), true, &[regs[0], regs[1]]);
            }
            b"cap-derive" => {
                let set = if rvy { b"yaddrw" as &[u8] } else { b"csetaddr" };
                let exact = if rvy {
                    b"ybndsw" as &[u8]
                } else {
                    b"csetboundsexact"
                };
                let c = match self.emit(system, out, set, true, &[regs[0], regs[1]])? {
                    Value::Reg(c) => c,
                    _ => return Ok(Value::Unit),
                };
                self.representable(system, out, c, regs[2])?;
                return self.emit(system, out, exact, true, &[c, regs[2]]);
            }
            b"representable-length" if rvy => {
                let m = self.emit_int(system, out, b"yamask", &[regs[0]])?;
                let nm = self.emit_imm(system, out, b"xori", m, -1)?;
                let t = self.emit_int(system, out, b"add", &[regs[0], nm])?;
                return Ok(Value::Reg(self.emit_int(system, out, b"and", &[t, m])?));
            }
            b"container-of" => {
                let base = regs[0];
                let delta = -(offset as i128);
                if base < CAP_BASE {
                    return Ok(Value::Reg(
                        self.emit_imm(system, out, b"addi", base, delta)?,
                    ));
                }
                let (add, addi) = if rvy {
                    (b"yadd" as &[u8], b"yaddi" as &[u8])
                } else {
                    (b"cincaddr" as &[u8], b"cincaddrimm" as &[u8])
                };
                if delta >= -2048 {
                    let d = self.cap_vreg();
                    let mut n = Key::new();
                    n.number(delta.unsigned_abs(), delta < 0);
                    self.line(system, out, &[addi, reg(d).get(), reg(base).get(), n.get()])?;
                    return Ok(Value::Reg(d));
                }
                let k = self.li(system, out, delta)?;
                return self.emit(system, out, add, true, &[base, k]);
            }
            b"cap-low-bits" => {
                let a = self.address(system, out, regs[0])?;
                let mut align = self.check.types.cap;
                if types[0] != UNKNOWN {
                    let e = self.info(system, types[0])?.element;
                    if e != UNKNOWN {
                        align = self.info(system, e)?.align;
                    }
                }
                return Ok(Value::Reg(self.emit_imm(
                    system,
                    out,
                    b"andi",
                    a,
                    align as i128 - 1,
                )?));
            }
            b"cap-global?" => {
                let p = self.emit_int(system, out, b"cgetperm", &[regs[0]])?;
                let bit = self
                    .check
                    .capabilities
                    .bit(realisation, b"global")
                    .unwrap_or(1) as i128;
                let m = self.emit_imm(system, out, b"andi", p, bit)?;
                let r = self.vreg();
                self.line(system, out, &[b"sltu", reg(r).get(), b"zero", reg(m).get()])?;
                return Ok(Value::Reg(r));
            }
            b"cap-store-local?" => {
                let p = self.emit_int(system, out, b"cgetperm", &[regs[0]])?;
                let bit = self
                    .check
                    .capabilities
                    .bit(realisation, b"store-local")
                    .unwrap_or(0x10) as i128;
                let m = self.emit_imm(system, out, b"andi", p, bit)?;
                let r = self.vreg();
                self.line(system, out, &[b"sltu", reg(r).get(), b"zero", reg(m).get()])?;
                return Ok(Value::Reg(r));
            }
            b"cap-revoked?" => {
                let tag = self.emit_int(system, out, b"cgettag", &[regs[0]])?;
                let r = self.emit_imm(system, out, b"xori", tag, 1)?;
                return Ok(Value::Reg(r));
            }
            b"cap-ddc" => {
                let d = self.cap_vreg();
                self.line(system, out, &[b"csrrs", reg(d).get(), b"ddc", b"zero"])?;
                return Ok(Value::Reg(d));
            }
            _ => {}
        }
        if first.get() == b"integer" {
            return Ok(Value::Reg(self.address(system, out, regs[0])?));
        }
        if !second.get().is_empty()
            && op.operand_count == 2
            && let Some(v) = immediates[1]
        {
            {
                let d = self.cap_vreg();
                let mut n = Key::new();
                n.number(v.unsigned_abs(), v < 0);
                self.line(
                    system,
                    out,
                    &[second.get(), reg(d).get(), reg(regs[0]).get(), n.get()],
                )?;
                return Ok(Value::Reg(d));
            }
        }
        let cap_result = match op.result {
            SAME | SEALED | UNSEALED | LOADED | CONTAINER => true,
            _ => false,
        };
        let mut operands = [0u32; OPERANDS];
        let mut count = 0;
        let mut k = 0;
        while k < op.operand_count {
            if regs[k] != 0 {
                operands[count] = regs[k];
                count += 1;
            }
            k += 1;
        }
        self.emit(system, out, first.get(), cap_result, &operands[..count])
    }

    pub(super) fn emit(
        &mut self,
        system: &mut System,
        out: &mut Output,
        mnemonic: &[u8],
        cap: bool,
        operands: &[u32],
    ) -> Result<Value, Error> {
        let d = if cap { self.cap_vreg() } else { self.vreg() };
        let mut keys = [Key::new(), Key::new(), Key::new(), Key::new()];
        keys[0] = reg(d);
        let mut i = 0;
        while i < operands.len() && i < 3 {
            keys[i + 1] = reg(operands[i]);
            i += 1;
        }
        let mut parts: [&[u8]; 5] = [mnemonic, b"", b"", b"", b""];
        let mut k = 0;
        while k <= operands.len() && k < 4 {
            parts[k + 1] = keys[k].get();
            k += 1;
        }
        self.line(system, out, &parts[..operands.len() + 2])?;
        Ok(Value::Reg(d))
    }

    pub(crate) fn emit_imm(
        &mut self,
        system: &mut System,
        out: &mut Output,
        mnemonic: &[u8],
        a: u32,
        n: i128,
    ) -> Result<u32, Error> {
        let d = self.vreg();
        let mut nk = Key::new();
        nk.number(n.unsigned_abs(), n < 0);
        self.line(
            system,
            out,
            &[mnemonic, reg(d).get(), reg(a).get(), nk.get()],
        )?;
        Ok(d)
    }

    fn emit_int(
        &mut self,
        system: &mut System,
        out: &mut Output,
        mnemonic: &[u8],
        operands: &[u32],
    ) -> Result<u32, Error> {
        match self.emit(system, out, mnemonic, false, operands)? {
            Value::Reg(d) => Ok(d),
            _ => Err(Error::BadToken),
        }
    }

    fn expression_value(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        ty: crate::types::info::Ty,
        report: &mut Report,
    ) -> Result<Option<u32>, Error> {
        if index == NO_NODE {
            return Ok(None);
        }
        match self.expression(system, nodes, out, index, ty, report)? {
            Value::Reg(r) => Ok(Some(r)),
            _ => Ok(None),
        }
    }

    fn field_bounds(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        place: u32,
        report: &mut Report,
    ) -> Result<Option<u64>, Error> {
        if self.c_or_cpp {
            return Ok(None);
        }
        let node = nodes.get(system, place)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(None);
        }
        let head = nodes.get(system, node.first)?;
        if nodes.is(system, &head, b"index")? && head.next != NO_NODE {
            let element = self.type_of(system, nodes, place, UNKNOWN, report)?;
            if element == UNKNOWN {
                return Ok(None);
            }
            return Ok(Some(self.info(system, element)?.size));
        }
        if !nodes.is(system, &head, b"field")? || head.next == NO_NODE {
            return Ok(None);
        }
        let e = head.next;
        let mut record = self.type_of(system, nodes, e, UNKNOWN, report)?;
        if record == UNKNOWN {
            return Ok(None);
        }
        let ri = self.info(system, record)?;
        if ri.shape != crate::types::info::Shape::Record && ri.element != UNKNOWN {
            record = ri.element;
        }
        let info = self.info(system, record)?;
        let name_index = nodes.get(system, e)?.next;
        let name = nodes.get(system, name_index)?;
        let mut t = [0u8; NAME_BYTES];
        let l = nodes.text(system, &name, &mut t)?.min(NAME_BYTES);
        let mut f = 0;
        while f < info.fields as u64 {
            let field = self.check.types.field(system, info.first + f)?;
            if field.name == self.check.types.find_word(system, &t[..l])? {
                if field.whole {
                    return Ok(None);
                }
                let finfo = self.info(system, field.ty)?;
                if finfo.shape == crate::types::info::Shape::Array && finfo.count == 0 {
                    return Ok(None);
                }
                return Ok(Some(finfo.size));
            }
            f += 1;
        }
        Ok(None)
    }

    fn field_offset(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        n: &Node,
        container: crate::types::info::Ty,
    ) -> Result<u64, Error> {
        let mut t = [0u8; NAME_BYTES];
        let l = nodes.text(system, n, &mut t)?;
        if container == UNKNOWN {
            return Ok(0);
        }
        let info = self.info(system, container)?;
        let mut f = 0;
        while f < info.fields as u64 {
            let field = self.check.types.field(system, info.first + f)?;
            if field.name == self.check.types.find_word(system, &t[..l])? {
                return Ok(field.offset / 8);
            }
            f += 1;
        }
        Ok(0)
    }

    pub(crate) fn memory_form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        h: &[u8],
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let head = nodes.get(system, node.first)?;
        let first = head.next;
        if first == NO_NODE {
            return Ok(Value::Unit);
        }
        let second = nodes.get(system, first)?.next;
        let usize_ty = crate::types::types::USIZE;
        if h == b"cap-alloc" {
            let ty = self.parse_type(system, nodes, first)?;
            let info = self.info(system, ty)?;
            let size = match self.expression_value(system, nodes, out, second, usize_ty, report)? {
                Some(n) => {
                    let s = self.li(system, out, info.size as i128)?;
                    self.multiply(system, out, n, s)?
                }
                None => self.li(system, out, info.size as i128)?,
            };
            let align = self.li(system, out, info.align as i128)?;
            let owner = self.check.types.owner(system, ty)?;
            let class = self.class(system, owner)?;
            let result = if class == b"pair" {
                Value::Pair(self.vreg(), self.vreg())
            } else if class == b"cap" {
                Value::Reg(self.cap_vreg())
            } else {
                Value::Reg(self.vreg())
            };
            self.helper_call(
                system,
                out,
                b"__cap_alloc",
                &[Value::Reg(size), Value::Reg(align)],
                result,
            )?;
            return Ok(result);
        }
        let ty = self.type_of(system, nodes, first, UNKNOWN, report)?;
        let v = self.expression(system, nodes, out, first, ty, report)?;
        if h == b"cap-free" {
            if v != Value::Unit {
                let pointee = if ty == UNKNOWN {
                    UNKNOWN
                } else {
                    self.info(system, ty)?.element
                };
                self.destroy(system, out, pointee, v)?;
                self.helper_call(system, out, b"__cap_free", &[v], Value::Unit)?;
            }
            return Ok(Value::Unit);
        }
        let st = self.type_of(system, nodes, second, UNKNOWN, report)?;
        let s = self.expression(system, nodes, out, second, st, report)?;
        let (d, dd, s, sd) = match (v, s) {
            (Value::Reg(d), Value::Reg(s)) => (d, NO_DESCRIPTOR, s, NO_DESCRIPTOR),
            (Value::Pair(d, dd), Value::Pair(s, sd)) => (d, dd, s, sd),
            (Value::Reg(d), Value::Pair(s, sd)) => (d, NO_DESCRIPTOR, s, sd),
            (Value::Pair(d, dd), Value::Reg(s)) => (d, dd, s, NO_DESCRIPTOR),
            (Value::Never, _) | (_, Value::Never) => return Ok(Value::Never),
            _ => {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"a copy not through two pointers",
                )?;
                return Ok(Value::Unit);
            }
        };
        let mut pointee = UNKNOWN;
        if st != UNKNOWN {
            pointee = self.info(system, st)?.element;
        }
        if pointee == UNKNOWN {
            return Ok(Value::Unit);
        }
        let info = self.info(system, pointee)?;
        let mut size = info.size;
        let bytes = nodes.get(system, second)?.next;
        if bytes != NO_NODE {
            let n = nodes.get(system, bytes)?;
            if n.kind != Kind::Integer || n.negative {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    bytes,
                    b"a copy whose length is not a constant",
                )?;
                return Ok(Value::Unit);
            }
            size = n.value as u64;
        }
        let caps = h == b"copy-caps";
        if sd != NO_DESCRIPTOR {
            let want = self
                .check
                .capabilities
                .field(self.check.realisation, &[b"load"])
                .unwrap_or(0);
            self.soft_check(system, out, s, sd, 0, size, want)?;
        }
        if dd != NO_DESCRIPTOR {
            let want = self
                .check
                .capabilities
                .field(self.check.realisation, &[b"store"])
                .unwrap_or(0);
            self.soft_check(system, out, d, dd, 0, size, want)?;
        }
        if caps && info.caps && (sd != NO_DESCRIPTOR || dd != NO_DESCRIPTOR) {
            let count = size.checked_div(info.size).unwrap_or(0);
            if info.size == 0 || size % info.size != 0 || count > 64 {
                self.unsupported(
                    system,
                    nodes,
                    report,
                    index,
                    b"copy-caps through an emulated capability of other than up to 64 whole values",
                )?;
                return Ok(Value::Unit);
            }
            let t = self.temporary(system, out, size, info.align)?;
            self.copy_with(system, out, t, s, size, info.align, caps)?;
            let mut k = 0;
            while k < count {
                let at = self.add_offset(system, out, t, k * info.size)?;
                if sd != NO_DESCRIPTOR {
                    self.filter_capabilities(system, out, at, pointee, sd, false)?;
                }
                if dd != NO_DESCRIPTOR {
                    self.filter_capabilities(system, out, at, pointee, dd, true)?;
                }
                k += 1;
            }
            self.copy_with(system, out, d, t, size, info.align, caps)?;
            return Ok(Value::Unit);
        }
        self.copy_with(system, out, d, s, size, info.align, caps)?;
        if !caps && self.check.realisation.soft() && info.caps && info.size > 0 {
            let count = size / info.size;
            let mut k = 0;
            while k < count {
                let at = self.add_offset(system, out, d, k * info.size)?;
                self.strip_soft_tags(system, out, at, pointee)?;
                k += 1;
            }
        }
        Ok(Value::Unit)
    }

    #[allow(clippy::too_many_arguments)]
    fn one_object_check(
        &mut self,
        system: &mut System,
        out: &mut Output,
        pa: u32,
        qa: u32,
        pb: u32,
        pt: u32,
        qb: u32,
        qt: u32,
    ) -> Result<(), Error> {
        let below_p = self.register_op(system, out, b"sltu", qa, pb)?;
        let above_p = self.register_op(system, out, b"sltu", pt, qa)?;
        let outside_p = self.register_op(system, out, b"or", below_p, above_p)?;
        let below_q = self.register_op(system, out, b"sltu", pa, qb)?;
        let above_q = self.register_op(system, out, b"sltu", qt, pa)?;
        let outside_q = self.register_op(system, out, b"or", below_q, above_q)?;
        let apart = self.register_op(system, out, b"and", outside_p, outside_q)?;
        self.trap_branch(system, out, b"bne", apart, 0, Trap::T01)
    }

    pub(crate) fn payload_lease(
        &mut self,
        system: &mut System,
        out: &mut Output,
        at: u32,
        size: u64,
        write: bool,
    ) -> Result<u32, Error> {
        if at < CAP_BASE {
            return Ok(at);
        }
        let rvy = self.check.realisation == Realisation::Rvy;
        let round: &[u8] = if rvy { b"ybndsrw" } else { b"csetbounds" };
        let n = self.li(system, out, size as i128)?;
        let c = match self.emit(system, out, round, true, &[at, n])? {
            Value::Reg(r) => r,
            _ => at,
        };
        if write {
            return Ok(c);
        }
        self.read_only(system, out, c)
    }

    fn permission_bits(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        n: &Node,
        realisation: Realisation,
    ) -> Result<Option<u64>, Error> {
        let mut words = [[0u8; NAME_BYTES]; 16];
        let mut lengths = [0usize; 16];
        let mut count = 0;
        let mut p = n.first;
        while p != NO_NODE && count < 16 {
            let pn = nodes.get(system, p)?;
            lengths[count] = nodes.text(system, &pn, &mut words[count])?;
            count += 1;
            p = pn.next;
        }
        let mut names: [&[u8]; 16] = [b""; 16];
        let mut k = 0;
        while k < count {
            names[k] = &words[k][..lengths[k]];
            k += 1;
        }
        Ok(self
            .check
            .capabilities
            .field(realisation, &names[..count])
            .ok())
    }

    #[allow(clippy::too_many_arguments)]
    fn plain_capability(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        node: &Node,
        h: &[u8],
        op: &Operation,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let head = nodes.get(system, node.first)?;
        let mut values = [Value::Unit; OPERANDS];
        let mut types = [UNKNOWN; OPERANDS];
        let mut container = UNKNOWN;
        let mut offset = 0u64;
        let mut at = head.next;
        let mut i = 0;
        while at != NO_NODE && i < op.operand_count {
            let n = nodes.get(system, at)?;
            match op.operands[i] {
                CAP | SEALED_CAP | POINTER | INT => {
                    let want = if op.operands[i] == INT {
                        crate::types::types::USIZE
                    } else {
                        UNKNOWN
                    };
                    let ty = self.type_of(system, nodes, at, want, report)?;
                    types[i] = ty;
                    values[i] = self.expression(system, nodes, out, at, ty, report)?;
                }
                TYPE => container = self.parse_type(system, nodes, at)?,
                NAME => offset = self.field_offset(system, nodes, &n, container)?,
                _ => {}
            }
            at = n.next;
            i += 1;
        }
        let a = match values[0] {
            Value::Reg(r) => r,
            _ => 0,
        };
        let one = match values[1] {
            Value::Reg(r) => r,
            _ => 0,
        };
        let x = self.xlen;
        match h {
            b"cap-address" | b"cap-move" => Ok(Value::Reg(a)),
            b"cap-with-address" => Ok(Value::Reg(one)),
            b"cap-add" => Ok(Value::Reg(self.register_op(system, out, b"add", a, one)?)),
            b"container-of" => {
                let k = self.li(system, out, offset as i128)?;
                Ok(Value::Reg(self.register_op(system, out, b"sub", a, k)?))
            }
            b"cap-low-bits" => {
                let mut align = x;
                if types[0] != UNKNOWN {
                    let e = self.info(system, types[0])?.element;
                    if e != UNKNOWN {
                        align = self.info(system, e)?.align;
                    }
                }
                Ok(Value::Reg(self.emit_imm(
                    system,
                    out,
                    b"andi",
                    a,
                    align as i128 - 1,
                )?))
            }
            b"cap-load" => Ok(Value::Reg(self.raw_load(system, out, x, a, 0)?)),
            b"cap-store" => {
                self.raw_store(system, out, x, one, a, 0)?;
                Ok(Value::Unit)
            }
            _ => Ok(Value::Unit),
        }
    }

    pub(crate) fn pointer_add(&self, p: u32) -> &'static [u8] {
        if p < CAP_BASE {
            b"add"
        } else if self.check.realisation == Realisation::Rvy {
            b"yadd"
        } else {
            b"cincaddr"
        }
    }

    pub(crate) fn pointer_copy(
        &mut self,
        system: &mut System,
        out: &mut Output,
        p: u32,
    ) -> Result<u32, Error> {
        if p >= CAP_BASE {
            return self.cap_offset(system, out, p, 0);
        }
        self.emit_imm(system, out, b"addi", p, 0)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pointer_order(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        index: u32,
        op: &[u8],
        operand: Ty,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let node = nodes.get(system, index)?;
        let first = nodes.get(system, node.first)?.next;
        if first == NO_NODE {
            return Ok(Value::Unit);
        }
        let second = nodes.get(system, first)?.next;
        if second == NO_NODE {
            return Ok(Value::Unit);
        }
        let hardware = self.check.realisation == Realisation::Rvy
            || self.check.realisation == Realisation::Cheriot;
        let left = self.expression(system, nodes, out, first, operand, report)?;
        let right = self.expression(system, nodes, out, second, operand, report)?;
        let x = self.xlen;
        let (a, b) = match (left, right) {
            (Value::Reg(p), Value::Reg(q)) if hardware && p >= CAP_BASE && q >= CAP_BASE => {
                let pa = self.address(system, out, p)?;
                let qa = self.address(system, out, q)?;
                if !self.c_or_cpp {
                    let rvy = self.check.realisation == Realisation::Rvy;
                    let (base, top): (&[u8], &[u8]) = if rvy {
                        (b"ybaser", b"ytopr")
                    } else {
                        (b"cgetbase", b"cgettop")
                    };
                    let pb = self.emit_int(system, out, base, &[p])?;
                    let pt = self.emit_int(system, out, top, &[p])?;
                    let qb = self.emit_int(system, out, base, &[q])?;
                    let qt = self.emit_int(system, out, top, &[q])?;
                    self.one_object_check(system, out, pa, qa, pb, pt, qb, qt)?;
                }
                (pa, qa)
            }
            (Value::Reg(p), Value::Reg(q)) => (p, q),
            (Value::Pair(pa, pd), Value::Pair(qa, qd)) => {
                if !self.c_or_cpp {
                    let pb = self.raw_load(system, out, x, pd, 0)?;
                    let pt = self.raw_load(system, out, x, pd, x)?;
                    let qb = self.raw_load(system, out, x, qd, 0)?;
                    let qt = self.raw_load(system, out, x, qd, x)?;
                    self.one_object_check(system, out, pa, qa, pb, pt, qb, qt)?;
                }
                (pa, qa)
            }
            _ => return Ok(Value::Unit),
        };
        let d = match op {
            b"lt" => self.register_op(system, out, b"sltu", a, b)?,
            b"gt" => self.register_op(system, out, b"sltu", b, a)?,
            b"le" => {
                let t = self.register_op(system, out, b"sltu", b, a)?;
                let one = self.li(system, out, 1)?;
                self.register_op(system, out, b"sltu", t, one)?
            }
            _ => {
                let t = self.register_op(system, out, b"sltu", a, b)?;
                let one = self.li(system, out, 1)?;
                self.register_op(system, out, b"sltu", t, one)?
            }
        };
        Ok(Value::Reg(d))
    }

    pub(crate) fn pointer_step(&self, p: u32) -> &'static [u8] {
        if p < CAP_BASE {
            b"addi"
        } else if self.check.realisation == Realisation::Rvy {
            b"yaddi"
        } else {
            b"cincaddrimm"
        }
    }

    pub(crate) fn read_only(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
    ) -> Result<u32, Error> {
        let rvy = self.check.realisation == Realisation::Rvy;
        let store = self
            .check
            .capabilities
            .bit(self.check.realisation, b"store")
            .unwrap_or(0);
        let (op, mask): (&[u8], i128) = if rvy {
            (b"ypermc", store as i128)
        } else {
            (b"candperm", (!store & 0xfff) as i128)
        };
        let m = self.li(system, out, mask)?;
        match self.emit(system, out, op, true, &[c, m])? {
            Value::Reg(d) => Ok(d),
            _ => Err(Error::BadToken),
        }
    }

    fn representable(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
        length: u32,
    ) -> Result<(), Error> {
        let rvy = self.check.realisation == Realisation::Rvy;
        let a = self.address(system, out, c)?;
        let m = self.emit_int(
            system,
            out,
            if rvy { b"yamask" } else { b"cram" },
            &[length],
        )?;
        let nm = self.emit_imm(system, out, b"xori", m, -1)?;
        let u = self.emit_int(system, out, b"or", &[a, length])?;
        let x = self.emit_int(system, out, b"and", &[u, nm])?;
        let mut l = Key::new();
        self.trap_label(Trap::T08, &mut l);
        self.traps |= 1 << (Trap::T08.number() - 1);
        self.line(system, out, &[b"bne", reg(x).get(), b"zero", l.get()])
    }

    fn root_kind(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        place: u32,
    ) -> Result<u8, Error> {
        let mut at = place;
        loop {
            let node = nodes.get(system, at)?;
            if node.kind != Kind::List || node.first == NO_NODE {
                break;
            }
            at = nodes.get(system, node.first)?.next;
            if at == NO_NODE {
                break;
            }
        }
        let node = nodes.get(system, at)?;
        let mut t = [0u8; NAME_BYTES];
        let n = if node.kind == Kind::Symbol {
            nodes.text(system, &node, &mut t)?
        } else {
            0
        };
        Ok(if n > 0 && self.scope_has(&t[..n]) {
            STACK
        } else {
            GLOBAL
        })
    }

    fn root_perms(&self, kind: u8) -> u64 {
        let r = self.check.realisation;
        let cheriot = r.rules() == Realisation::Cheriot;
        let names: &[&[u8]] = match (kind, cheriot) {
            (FUNCTION, false) => &[b"execute", b"load", b"load-cap"],
            (FUNCTION, true) => &[b"execute", b"load", b"load-cap", b"global"],
            (STACK, true) => &[
                b"load",
                b"store",
                b"load-cap",
                b"store-cap",
                b"load-mutable",
                b"load-global",
                b"store-local",
            ],
            (_, true) => &[
                b"load",
                b"store",
                b"load-cap",
                b"store-cap",
                b"load-mutable",
                b"load-global",
                b"global",
            ],
            (_, false) => &[
                b"load",
                b"store",
                b"load-cap",
                b"store-cap",
                b"load-mutable",
            ],
        };
        self.check.capabilities.field(r, names).unwrap_or(0)
    }

    fn root_storage(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        place: u32,
        report: &mut Report,
    ) -> Result<Option<(u32, u64)>, Error> {
        let mut at = place;
        loop {
            let node = nodes.get(system, at)?;
            if node.kind == Kind::Symbol {
                break;
            }
            if node.kind != Kind::List || node.first == NO_NODE {
                return Ok(None);
            }
            let head = nodes.get(system, node.first)?;
            let through =
                nodes.is(system, &head, b"field")? || nodes.is(system, &head, b"index")?;
            if !through || head.next == NO_NODE {
                return Ok(None);
            }
            let ty = self.type_of(system, nodes, head.next, UNKNOWN, report)?;
            if ty == UNKNOWN {
                return Ok(None);
            }
            match self.info(system, ty)?.shape {
                crate::types::info::Shape::Record
                | crate::types::info::Shape::Array
                | crate::types::info::Shape::Union
                | crate::types::info::Shape::Tuple => {}
                _ => return Ok(None),
            }
            at = head.next;
        }
        let ty = self.type_of(system, nodes, at, UNKNOWN, report)?;
        if ty == UNKNOWN {
            return Ok(None);
        }
        let size = self.info(system, ty)?.size;
        match self.whole_place(system, nodes, out, at, report)? {
            Some((base, 0, NO_DESCRIPTOR, _)) => Ok(Some((base, size))),
            _ => Ok(None),
        }
    }

    pub(crate) fn soft_access(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        d: u32,
        offset: u64,
        ty: crate::types::info::Ty,
        write: bool,
    ) -> Result<(), Error> {
        let info = self.info(system, ty)?;
        let names: [&[u8]; 2] = if write {
            [b"store", b"store"]
        } else {
            [b"load", b"load"]
        };
        let perms = self
            .check
            .capabilities
            .field(self.check.realisation, &names)
            .unwrap_or(0);
        self.soft_check(system, out, a, d, offset, info.size, perms)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn soft_address(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        place: u32,
        a: u32,
        descriptor: u32,
        report: &mut Report,
    ) -> Result<Value, Error> {
        if descriptor != NO_DESCRIPTOR {
            return Ok(Value::Pair(a, descriptor));
        }
        let kind = self.root_kind(system, nodes, place)?;
        match self.root_storage(system, nodes, out, place, report)? {
            Some((base, size)) => {
                let d = self.soft_root(system, out, base, size, kind)?;
                Ok(Value::Pair(a, d))
            }
            None => Ok(Value::Pair(a, 0)),
        }
    }

    fn soft_capability(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        out: &mut Output,
        node: &Node,
        h: &[u8],
        op: &Operation,
        report: &mut Report,
    ) -> Result<Value, Error> {
        let head = nodes.get(system, node.first)?;
        let mut values = [Value::Unit; OPERANDS];
        let mut types = [UNKNOWN; OPERANDS];
        let mut perms = 0u64;
        let mut container = UNKNOWN;
        let mut offset = 0u64;
        let mut at = head.next;
        let mut i = 0;
        while at != NO_NODE && i < op.operand_count {
            let n = nodes.get(system, at)?;
            match op.operands[i] {
                CAP | SEALED_CAP | POINTER | INT => {
                    let want = if op.operands[i] == INT {
                        crate::types::types::USIZE
                    } else {
                        UNKNOWN
                    };
                    let ty = self.type_of(system, nodes, at, want, report)?;
                    types[i] = ty;
                    values[i] = self.expression(system, nodes, out, at, ty, report)?;
                }
                PERMS => {
                    perms = match self.permission_bits(system, nodes, &n, self.check.realisation)? {
                        Some(bits) => bits,
                        None => return Ok(Value::Unit),
                    }
                }
                TYPE => container = self.parse_type(system, nodes, at)?,
                NAME => offset = self.field_offset(system, nodes, &n, container)?,
                _ => {}
            }
            at = n.next;
            i += 1;
        }
        let (a, d) = match values[0] {
            Value::Pair(a, d) => (a, d),
            Value::Reg(r) => (r, 0),
            _ => (0, 0),
        };
        let one = match values[1] {
            Value::Reg(r) => r,
            _ => 0,
        };
        let soft = match values[0] {
            Value::Pair(_, _) => true,
            _ => false,
        };
        match h {
            b"cap-address" => Ok(Value::Reg(a)),
            b"cap-move" => Ok(values[0]),
            b"cap-with-address" if soft => self.soft_helper(
                system,
                out,
                b"__cap_soft_set_address",
                &[values[0], values[1]],
                true,
            ),
            b"cap-with-address" => Ok(Value::Pair(one, d)),
            b"cap-add" if soft => {
                let moved = self.register_op(system, out, b"add", a, one)?;
                self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_set_address",
                    &[values[0], Value::Reg(moved)],
                    true,
                )
            }
            b"cap-add" => Ok(Value::Pair(
                self.register_op(system, out, b"add", a, one)?,
                d,
            )),
            b"cap-valid?" => {
                let r = self.vreg();
                self.line(system, out, &[b"sltu", reg(r).get(), b"zero", reg(d).get()])?;
                Ok(Value::Reg(r))
            }
            b"representable-mask" => {
                self.soft_helper(system, out, b"__cap_soft_mask", &[values[0]], false)
            }
            b"representable-length" => {
                let m = self.soft_mask(system, out, values[0])?;
                let nm = self.emit_imm(system, out, b"xori", m, -1)?;
                let t = self.register_op(system, out, b"add", one_of(values[0]), nm)?;
                Ok(Value::Reg(self.register_op(system, out, b"and", t, m)?))
            }
            b"container-of" => {
                let k = self.li(system, out, offset as i128)?;
                let c = self.register_op(system, out, b"sub", a, k)?;
                Ok(match values[0] {
                    Value::Pair(_, d) => Value::Pair(c, d),
                    _ => Value::Reg(c),
                })
            }
            b"cap-low-bits" => {
                let mut align = self.check.types.cap;
                if types[0] != UNKNOWN {
                    let e = self.info(system, types[0])?.element;
                    if e != UNKNOWN {
                        align = self.info(system, e)?.align;
                    }
                }
                Ok(Value::Reg(self.emit_imm(
                    system,
                    out,
                    b"andi",
                    a,
                    align as i128 - 1,
                )?))
            }
            b"cap-load" => {
                let x = self.xlen;
                let want = self
                    .check
                    .capabilities
                    .field(self.check.realisation, &[b"load"])
                    .unwrap_or(0);
                self.soft_check(system, out, a, d, 0, 2 * x, want)?;
                let lo = self.raw_load(system, out, x, a, 0)?;
                let hi = self.raw_load(system, out, x, a, x)?;
                self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_load_filter",
                    &[Value::Pair(lo, hi), Value::Reg(d)],
                    true,
                )
            }
            b"cap-store" => {
                let x = self.xlen;
                let want = self
                    .check
                    .capabilities
                    .field(self.check.realisation, &[b"store"])
                    .unwrap_or(0);
                self.soft_check(system, out, a, d, 0, 2 * x, want)?;
                if let Value::Pair(..) = values[1]
                    && let Value::Pair(lo, hi) = self.soft_helper(
                        system,
                        out,
                        b"__cap_soft_store_filter",
                        &[values[1], Value::Reg(d)],
                        true,
                    )?
                {
                    self.raw_store(system, out, x, lo, a, 0)?;
                    self.raw_store(system, out, x, hi, a, x)?;
                }
                Ok(Value::Unit)
            }
            b"cap-type" => self.soft_helper(system, out, b"__cap_soft_type", &[values[0]], false),
            b"cap-seal" => self.soft_helper(
                system,
                out,
                b"__cap_soft_seal",
                &[values[0], values[1]],
                true,
            ),
            b"cap-seal-entry" => {
                self.soft_helper(system, out, b"__cap_soft_seal_entry", &[values[0]], true)
            }
            b"cap-unseal" => self.soft_helper(
                system,
                out,
                b"__cap_soft_unseal",
                &[values[0], values[1]],
                true,
            ),
            b"cap-restrict" => {
                let m = self.li(system, out, perms as i128)?;
                self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_restrict",
                    &[values[0], Value::Reg(m)],
                    true,
                )
            }
            b"cap-narrow" => {
                self.soft_representable(system, out, a, one)?;
                self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_narrow",
                    &[values[0], values[1]],
                    true,
                )
            }
            b"cap-narrow-round" => self.soft_helper(
                system,
                out,
                b"__cap_soft_narrow_round",
                &[values[0], values[1]],
                true,
            ),
            b"cap-derive" => {
                self.soft_representable(system, out, one, one_of(values[2]))?;
                self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_derive",
                    &[values[0], values[1], values[2]],
                    true,
                )
            }
            b"cap-base" => self.soft_helper(system, out, b"__cap_soft_base", &[values[0]], false),
            b"cap-top" => self.soft_helper(system, out, b"__cap_soft_top", &[values[0]], false),
            b"cap-length" => {
                self.soft_helper(system, out, b"__cap_soft_length", &[values[0]], false)
            }
            b"cap-perms" => self.soft_helper(system, out, b"__cap_soft_perms", &[values[0]], false),
            b"cap-equal-exact" => self.soft_helper(
                system,
                out,
                b"__cap_soft_equal",
                &[values[0], values[1]],
                false,
            ),
            b"cap-subset?" => self.soft_helper(
                system,
                out,
                b"__cap_soft_subset",
                &[values[0], values[1]],
                false,
            ),
            b"cap-sentry-kind" => {
                self.soft_helper(system, out, b"__cap_soft_type", &[values[0]], false)
            }
            b"cap-global?" => {
                let p = match self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_perms",
                    &[values[0]],
                    false,
                )? {
                    Value::Reg(r) => r,
                    _ => return Ok(Value::Unit),
                };
                let bit = self
                    .check
                    .capabilities
                    .bit(self.check.realisation, b"global")
                    .unwrap_or(1) as i128;
                let m = self.emit_imm(system, out, b"andi", p, bit)?;
                let r = self.vreg();
                self.line(system, out, &[b"sltu", reg(r).get(), b"zero", reg(m).get()])?;
                Ok(Value::Reg(r))
            }
            b"cap-store-local?" => {
                let p = match self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_perms",
                    &[values[0]],
                    false,
                )? {
                    Value::Reg(r) => r,
                    _ => return Ok(Value::Unit),
                };
                let bit = self
                    .check
                    .capabilities
                    .bit(self.check.realisation, b"store-local")
                    .unwrap_or(0x10) as i128;
                let m = self.emit_imm(system, out, b"andi", p, bit)?;
                let r = self.vreg();
                self.line(system, out, &[b"sltu", reg(r).get(), b"zero", reg(m).get()])?;
                Ok(Value::Reg(r))
            }
            b"cap-revoked?" => {
                let p = match self.soft_helper(
                    system,
                    out,
                    b"__cap_soft_perms",
                    &[values[0]],
                    false,
                )? {
                    Value::Reg(r) => r,
                    _ => return Ok(Value::Unit),
                };
                let r = self.emit_imm(system, out, b"sltiu", p, 1)?;
                Ok(Value::Reg(r))
            }
            b"cap-mode" => {
                let m = if self.check.types.purecap { 1 } else { 0 };
                Ok(Value::Reg(self.li(system, out, m)?))
            }
            b"cap-set-mode" => Ok(values[0]),
            b"cap-seal-cond" => self.soft_helper(
                system,
                out,
                b"__cap_soft_seal",
                &[values[0], values[1]],
                true,
            ),
            b"cap-high-bits" => Ok(Value::Reg(d)),
            b"cap-set-high-bits" => Ok(Value::Pair(a, one)),
            _ => Ok(Value::Unit),
        }
    }

    pub(crate) fn soft_check(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        d: u32,
        offset: u64,
        size: u64,
        perms: u64,
    ) -> Result<(), Error> {
        let x = self.xlen;
        self.trap_branch(system, out, b"beq", d, 0, Trap::T02)?;
        let start = if offset == 0 {
            a
        } else {
            let o = self.li(system, out, offset as i128)?;
            self.register_op(system, out, b"add", a, o)?
        };
        let granted = self.raw_load(system, out, x, d, 2 * x)?;
        self.trap_branch(system, out, b"blt", granted, 0, Trap::T04)?;
        self.soft_span(system, out, start, d, size, u32::MAX, granted, perms)
    }

    pub(crate) fn soft_check_length(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        d: u32,
        n: u32,
        perms: u64,
    ) -> Result<(), Error> {
        let x = self.xlen;
        self.trap_branch(system, out, b"beq", d, 0, Trap::T02)?;
        let granted = self.raw_load(system, out, x, d, 2 * x)?;
        self.trap_branch(system, out, b"blt", granted, 0, Trap::T04)?;
        self.soft_span(system, out, a, d, 0, n, granted, perms)
    }

    pub(crate) fn soft_descriptor(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        size: u64,
        perms: u64,
    ) -> Result<u32, Error> {
        let x = self.xlen;
        let d = self.temporary(system, out, 4 * x, x)?;
        self.raw_store(system, out, x, a, d, 0)?;
        let n = self.li(system, out, size as i128)?;
        let top = self.register_op(system, out, b"add", a, n)?;
        self.raw_store(system, out, x, top, d, x)?;
        let p = self.li(system, out, perms as i128)?;
        self.raw_store(system, out, x, p, d, 2 * x)?;
        let zero = self.li(system, out, 0)?;
        self.raw_store(system, out, x, zero, d, 3 * x)?;
        Ok(d)
    }

    pub(crate) fn soft_helper(
        &mut self,
        system: &mut System,
        out: &mut Output,
        name: &[u8],
        args: &[Value],
        capability: bool,
    ) -> Result<Value, Error> {
        let result = if capability {
            Value::Pair(self.vreg(), self.vreg())
        } else {
            Value::Reg(self.vreg())
        };
        self.helper_call(system, out, name, args, result)?;
        Ok(result)
    }

    fn soft_mask(
        &mut self,
        system: &mut System,
        out: &mut Output,
        length: Value,
    ) -> Result<u32, Error> {
        match self.soft_helper(system, out, b"__cap_soft_mask", &[length], false)? {
            Value::Reg(r) => Ok(r),
            _ => Ok(0),
        }
    }

    pub(crate) fn soft_payload_lease(
        &mut self,
        system: &mut System,
        out: &mut Output,
        at: u32,
        d: u32,
        size: u64,
    ) -> Result<Value, Error> {
        let n = self.li(system, out, size as i128)?;
        self.soft_helper(
            system,
            out,
            b"__cap_soft_narrow_round",
            &[Value::Pair(at, d), Value::Reg(n)],
            true,
        )
    }

    pub(crate) fn soft_read_only(
        &mut self,
        system: &mut System,
        out: &mut Output,
        cap: Value,
    ) -> Result<Value, Error> {
        let store = self
            .check
            .capabilities
            .bit(self.check.realisation, b"store")
            .unwrap_or(0);
        let keep = if self.xlen == 4 {
            (!store) & 0xffff_ffff
        } else {
            !store
        };
        let m = self.li(system, out, keep as i128)?;
        self.soft_helper(
            system,
            out,
            b"__cap_soft_restrict",
            &[cap, Value::Reg(m)],
            true,
        )
    }

    fn soft_representable(
        &mut self,
        system: &mut System,
        out: &mut Output,
        a: u32,
        length: u32,
    ) -> Result<(), Error> {
        let m = self.soft_mask(system, out, Value::Reg(length))?;
        let nm = self.emit_imm(system, out, b"xori", m, -1)?;
        let u = self.register_op(system, out, b"or", a, length)?;
        let x = self.register_op(system, out, b"and", u, nm)?;
        self.trap_branch(system, out, b"bne", x, 0, Trap::T08)
    }

    pub(crate) fn soft_root(
        &mut self,
        system: &mut System,
        out: &mut Output,
        base: u32,
        size: u64,
        kind: u8,
    ) -> Result<u32, Error> {
        let perms = self.root_perms(kind);
        let size = if kind == FUNCTION {
            size
        } else {
            self.padded(size, 1).0
        };
        let n = self.li(system, out, size as i128)?;
        let p = self.li(system, out, perms as i128)?;
        let o = self.li(system, out, if kind == FUNCTION { 1 } else { 0 })?;
        match self.soft_helper(
            system,
            out,
            b"__cap_soft_root",
            &[
                Value::Reg(base),
                Value::Reg(n),
                Value::Reg(p),
                Value::Reg(o),
            ],
            false,
        )? {
            Value::Reg(d) => Ok(d),
            _ => Ok(0),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn soft_span(
        &mut self,
        system: &mut System,
        out: &mut Output,
        start: u32,
        d: u32,
        size: u64,
        n: u32,
        granted: u32,
        perms: u64,
    ) -> Result<(), Error> {
        let x = self.xlen;
        let base = self.raw_load(system, out, x, d, 0)?;
        self.trap_branch(system, out, b"bltu", start, base, Trap::T01)?;
        let n = if n == u32::MAX {
            self.li(system, out, size as i128)?
        } else {
            n
        };
        let end = self.register_op(system, out, b"add", start, n)?;
        self.trap_branch(system, out, b"bltu", end, start, Trap::T01)?;
        let top = self.raw_load(system, out, x, d, x)?;
        self.trap_branch(system, out, b"bltu", top, end, Trap::T01)?;
        let want = self.li(system, out, perms as i128)?;
        let has = self.register_op(system, out, b"and", granted, want)?;
        self.trap_branch(system, out, b"bne", has, want, Trap::T03)
    }

    pub(crate) fn trap_branch(
        &mut self,
        system: &mut System,
        out: &mut Output,
        op: &[u8],
        a: u32,
        b: u32,
        trap: Trap,
    ) -> Result<(), Error> {
        self.traps |= 1 << (trap.number() - 1);
        let mut l = Key::new();
        self.trap_label(trap, &mut l);
        let mut ak = Key::new();
        rd(a, &mut ak);
        let mut bk = Key::new();
        if b == 0 {
            bk.put(b"zero");
        } else {
            rd(b, &mut bk);
        }
        self.line(system, out, &[op, ak.get(), bk.get(), l.get()])
    }

    pub(crate) fn unit_load(
        &mut self,
        system: &mut System,
        out: &mut Output,
        cap_units: bool,
        unit: u64,
        base: u32,
        offset: u64,
    ) -> Result<u32, Error> {
        if !cap_units {
            return self.raw_load(system, out, unit, base, offset);
        }
        let load: &[u8] = if self.check.realisation == Realisation::Rvy {
            b"ly"
        } else {
            b"lc"
        };
        let d = self.cap_vreg();
        let mut m = Key::new();
        self.mem_operand(system, out, base, offset, &mut m)?;
        self.line(system, out, &[load, reg(d).get(), m.get()])?;
        Ok(d)
    }

    pub(crate) fn unit_store(
        &mut self,
        system: &mut System,
        out: &mut Output,
        cap_units: bool,
        unit: u64,
        value: u32,
        base: u32,
        offset: u64,
    ) -> Result<(), Error> {
        if !cap_units {
            return self.raw_store(system, out, unit, value, base, offset);
        }
        let store: &[u8] = if self.check.realisation == Realisation::Rvy {
            b"sy"
        } else {
            b"sc"
        };
        let mut m = Key::new();
        self.mem_operand(system, out, base, offset, &mut m)?;
        self.line(system, out, &[store, reg(value).get(), m.get()])
    }

    pub(crate) fn with_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        c: u32,
        a: u32,
    ) -> Result<Value, Error> {
        let set: &[u8] = if self.check.realisation == Realisation::Rvy {
            b"yaddrw"
        } else {
            b"csetaddr"
        };
        if c == 0 {
            if self.check.realisation.hardware() {
                let d = self.cap_vreg();
                self.line(system, out, &[set, reg(d).get(), b"zero", reg(a).get()])?;
                return Ok(Value::Reg(d));
            }
            return Ok(Value::Reg(a));
        }
        self.emit(system, out, set, true, &[c, a])
    }
}

pub fn cheriot_round_trip(bits: u64) -> u64 {
    let capability = CheriotCapability::null().with_permissions((bits & 0xfff) as u32);
    u64::from(CheriotCapability::decode(false, capability.encode()).permissions())
}

fn immediate_fits(mnemonic: &[u8], v: i128) -> bool {
    match mnemonic {
        b"yaddi" | b"cincaddrimm" => fits12(v),
        b"csetboundsimm" => (0..=4095).contains(&v),
        _ => false,
    }
}

pub fn legalise(realisation: Realisation, bits: u64) -> u64 {
    match realisation.rules() {
        Realisation::Rvy => {
            let mut b = bits;
            if b & 0x40001 == 0 {
                b &= !0x20;
            }
            if b & 0x20 == 0 || b & 0x40000 == 0 {
                b &= !0x2;
            }
            if b & 0x20000 == 0 {
                b &= !0x10000;
            }
            b
        }
        Realisation::Cheriot => cheriot_round_trip(bits),
        _ => bits,
    }
}

fn number(text: &[u8]) -> Option<u64> {
    let (digits, radix) = if text.len() > 2
        && ((text[0] == b'#' || text[0] == b'0') && (text[1] == b'x' || text[1] == b'X'))
    {
        (&text[2..], 16u64)
    } else {
        (text, 10u64)
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    let mut i = 0;
    while i < digits.len() {
        let d = match digits[i] {
            b'0'..=b'9' => (digits[i] - b'0') as u64,
            b'a'..=b'f' if radix == 16 => (digits[i] - b'a' + 10) as u64,
            b'A'..=b'F' if radix == 16 => (digits[i] - b'A' + 10) as u64,
            _ => return None,
        };
        v = v.checked_mul(radix)?.checked_add(d)?;
        i += 1;
    }
    Some(v)
}

fn one_of(v: Value) -> u32 {
    match v {
        Value::Reg(r) => r,
        _ => 0,
    }
}

fn realisation_named(name: &[u8]) -> Option<Realisation> {
    match name {
        b"rvy" | b":rvy" => Some(Realisation::Rvy),
        b"cheriot" | b":cheriot" => Some(Realisation::Cheriot),
        b"soft" | b":soft" => Some(Realisation::SoftY),
        b"none" | b":none" => Some(Realisation::Plain),
        _ => None,
    }
}

fn reg(r: u32) -> Key {
    let mut k = Key::new();
    rd(r, &mut k);
    k
}

pub fn representable_length(realisation: Realisation, length: u64) -> u64 {
    let m = representable_mask(realisation, length);
    (length.wrapping_add(!m)) & m
}

pub fn representable_mask(realisation: Realisation, length: u64) -> u64 {
    match realisation {
        Realisation::SoftY => representable_mask(Realisation::Rvy, length),
        Realisation::SoftCheriot => representable_mask(Realisation::Cheriot, length),
        Realisation::Plain => u64::MAX,
        Realisation::Cheriot => Format::Cheriot.representable_mask(length & 0xffff_ffff),
        Realisation::Rvy => Format::Y.representable_mask(length),
    }
}

fn word(system: &mut System, nodes: &mut Nodes, node: &Node) -> Result<Word, Error> {
    let mut t = [0u8; NAME_BYTES];
    let n = nodes.text(system, node, &mut t)?;
    if n > NAME_BYTES {
        return Err(Error::BadToken);
    }
    match Word::new(&t[..n]) {
        Some(w) => Ok(w),
        None => Err(Error::BadToken),
    }
}
