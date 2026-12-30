// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod built;
pub mod pending;

pub use built::Built;
use cap_common::lisp::position::Position;
use cap_common::text::number::signed;
use cap_common_elf::field::Field;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_riscv::csr as csrs;
use cap_common_riscv::encoding::order::{self, Order, Role, SLOTS, SP, of};
use cap_common_riscv::encoding::pack;
use cap_common_riscv::encoding::registers;
use cap_common_riscv::encoding::word::{Refusal, place as place_word, values_of as word_values};
use cap_common_riscv::tables::operand::Class;
use cap_common_riscv::tables::row::NONE;
pub use pending::Pending;
use crate::assembler::{Assembler, PCREL, Pass, Place};
use crate::fault::Fault;
use crate::object::symbols::{GLOBAL, WEAK};
use crate::syntax::statement::{Expr, HERE, Kind, NO_SYMBOL, Operator, Statement};
use super::missing;

const ROUNDING: [(&[u8], i64); 6] = [
    (b"rne", 0),
    (b"rtz", 1),
    (b"rdn", 2),
    (b"rup", 3),
    (b"rmm", 4),
    (b"dyn", 7),
];

impl Assembler {
    pub fn build(&mut self, r: usize, s: &Statement, here: u64) -> Result<Built, Fault> {
        let order = of(&self.set, r);
        let mut built = Built {
            row: r,
            word: 0,
            values: [0; SLOTS],
            reloc: None,
            label: false,
            resolved: false,
        };
        let mut p = [0usize; 64];
        let mut count = 0;
        let mut i = 0;
        while i < s.count {
            if s.operands[i].key == NO_SYMBOL {
                p[count] = i;
                count += 1;
            }
            i += 1;
        }
        let mut pi = 0;
        let mut pending: Option<Expr> = None;
        let mut k = 0;
        while k < order.count {
            let slot = order.slots[k];
            if slot.role == Role::Base {
                if pi >= count {
                    return Err(self.count_fault(r, &order, s));
                }
                let o = s.operands[p[pi]];
                pi += 1;
                let base = if o.kind == Kind::Mem {
                    pending = Some(o.expr);
                    Expr::symbol(o.base)
                } else {
                    o.expr
                };
                let class = if slot.operand == SP {
                    Class::Integer
                } else {
                    self.set.operands[slot.operand as usize].class
                };
                let reg = self.register(class, &base, s)?;
                if slot.operand == SP && reg != 2 {
                    return Err(Assembler::at(
                        b"A002",
                        &[b"the base of this form must be sp"],
                        s,
                    ));
                }
                if order.no_offset
                    && let Some(e) = pending
                {
                    if !(e.is_number() && e.addend == 0) {
                        return Err(Assembler::at(
                            b"A002",
                            &[b"this instruction takes no offset"],
                            s,
                        ));
                    }
                    pending = None;
                }
                built.values[k] = reg as i64;
                k += 1;
                continue;
            }
            if slot.operand == SP {
                if pi >= count {
                    return Err(self.count_fault(r, &order, s));
                }
                let e = s.operands[p[pi]].expr;
                pi += 1;
                if self.register(Class::Integer, &e, s)? != 2 {
                    return Err(Assembler::at(b"A002", &[b"this operand must be sp"], s));
                }
                built.values[k] = 2;
                k += 1;
                continue;
            }
            let op = self.set.operands[slot.operand as usize];
            let name = op.name;
            let name = name.get();
            if slot.role == Role::Offset
                && let Some(e) = pending
            {
                pending = None;
                built.values[k] = self.immediate(name, &e, here, s, &mut built)?;
                k += 1;
                continue;
            }
            if pi >= count {
                if slot.optional {
                    built.values[k] = slot.default;
                    k += 1;
                    continue;
                }
                return Err(self.count_fault(r, &order, s));
            }
            let o = s.operands[p[pi]];
            if o.kind != Kind::Expr {
                return Err(Assembler::at(
                    b"E002",
                    &[b"operand ", name, b" cannot be a string or mem"],
                    s,
                ));
            }
            let e = o.expr;
            pi += 1;
            let mut w = [0u8; 32];
            let class = order::class_in(&self.set, r, slot.operand as usize);
            let v: i64 = if class.register() && class != Class::Special {
                self.register(class, &e, s)? as i64
            } else if op.class == Class::Csr {
                let n = self.word_of(&e, &mut w);
                if n > 0 {
                    match csrs::find(&w[..n]) {
                        Some(c) => c as i64,
                        None => {
                            return Err(Assembler::at(
                                b"A002",
                                &[b"unknown CSR `", &w[..n], b"`"],
                                s,
                            ));
                        }
                    }
                } else {
                    self.immediate(name, &e, here, s, &mut built)?
                }
            } else if op.class == Class::Special {
                let n = self.word_of(&e, &mut w);
                if n > 0 {
                    match self.scr(r, &w[..n]) {
                        Some(c) => c as i64,
                        None => {
                            return Err(Assembler::at(
                                b"A002",
                                &[b"unknown special capability register `", &w[..n], b"`"],
                                s,
                            ));
                        }
                    }
                } else {
                    self.immediate(name, &e, here, s, &mut built)?
                }
            } else if name == b"pred" || name == b"succ" {
                let n = self.word_of(&e, &mut w);
                if n > 0 {
                    let mut bits = 0i64;
                    let mut j = 0;
                    while j < n {
                        bits |= match w[j] {
                            b'i' => 8,
                            b'o' => 4,
                            b'r' => 2,
                            b'w' => 1,
                            _ => {
                                return Err(Assembler::at(
                                    b"A002",
                                    &[b"bad fence set `", &w[..n], b"`"],
                                    s,
                                ));
                            }
                        };
                        j += 1;
                    }
                    bits
                } else {
                    self.immediate(name, &e, here, s, &mut built)?
                }
            } else if name == b"rm" {
                let n = self.word_of(&e, &mut w);
                if n > 0 {
                    let mut found = None;
                    let mut j = 0;
                    while j < ROUNDING.len() {
                        if ROUNDING[j].0 == &w[..n] {
                            found = Some(ROUNDING[j].1);
                        }
                        j += 1;
                    }
                    match found {
                        Some(x) => x,
                        None => {
                            return Err(Assembler::at(
                                b"A002",
                                &[b"unknown rounding mode `", &w[..n], b"`"],
                                s,
                            ));
                        }
                    }
                } else {
                    self.immediate(name, &e, here, s, &mut built)?
                }
            } else if name == b"vm" {
                let n = self.word_of(&e, &mut w);
                if n > 0 {
                    if &w[..n] != b"v0.t" {
                        return Err(Assembler::at(b"A002", &[b"expected v0.t"], s));
                    }
                    0
                } else {
                    self.immediate(name, &e, here, s, &mut built)?
                }
            } else if name == b"zimm11" || name == b"zimm10" {
                let n = self.word_of(&e, &mut w);
                if n > 0 {
                    let mut vt = 0i64;
                    let mut j = pi - 1;
                    loop {
                        let x = s.operands[p[j]].expr;
                        let m = self.word_of(&x, &mut w);
                        let parsed = if m > 0 { vtype_word(&w[..m]) } else { None };
                        match parsed {
                            Some((mask, value)) => vt = (vt & !mask) | value,
                            None => break,
                        }
                        j += 1;
                        if j >= count {
                            break;
                        }
                    }
                    pi = j;
                    vt
                } else {
                    self.immediate(name, &e, here, s, &mut built)?
                }
            } else {
                self.immediate(name, &e, here, s, &mut built)?
            };
            built.values[k] = v;
            k += 1;
        }
        if pi < count {
            return Err(self.count_fault(r, &order, s));
        }
        built.word = self.place_values(r, &order, &built.values, s.at, s.length)?;
        Ok(built)
    }

    pub fn compress(&self, word: u32) -> Option<u32> {
        cap_common_riscv::compress::compress(&self.set, word)
    }

    fn count_fault(&self, r: usize, order: &Order, s: &Statement) -> Fault {
        let mut list = [0u8; 160];
        let mut n = 0;
        let mut k = 0;
        while k < order.count {
            let slot = order.slots[k];
            let t: &[u8] = if slot.operand == SP {
                b"sp"
            } else {
                self.set.operands[slot.operand as usize].name.get()
            };
            if n + t.len() + 4 < 160 {
                if n > 0 {
                    list[n] = b' ';
                    n += 1;
                }
                if slot.role == Role::Base {
                    list[n..n + 5].copy_from_slice(b"(mem ");
                    n += 5;
                }
                list[n..n + t.len()].copy_from_slice(t);
                n += t.len();
                if slot.optional {
                    list[n] = b'?';
                    n += 1;
                }
                if slot.role == Role::Offset || (slot.role == Role::Base && order.no_offset) {
                    list[n] = b')';
                    n += 1;
                }
            }
            k += 1;
        }
        Assembler::at(
            b"E002",
            &[
                b"`",
                self.set.rows[r].name.get(),
                b"` takes (",
                self.set.rows[r].name.get(),
                b" ",
                &list[..n],
                b")",
            ],
            s,
        )
    }

    fn immediate(
        &mut self,
        name: &[u8],
        e: &Expr,
        here: u64,
        s: &Statement,
        built: &mut Built,
    ) -> Result<i64, Fault> {
        if e.operator != Operator::None {
            if e.plus == NO_SYMBOL && e.minus == NO_SYMBOL {
                let v = e.addend;
                return match e.operator {
                    Operator::Hi => Ok(pack::hi20(v as u64) as i64),
                    Operator::Lo => Ok(pack::lo12(v as u64)),
                    _ => Err(Assembler::at(
                        b"A002",
                        &[b"this relocation operator needs a symbol"],
                        s,
                    )),
                };
            }
            let kind = match operator_kind(e.operator, name) {
                Some(RelocationType::Other(Number::CHERIOT_COMPARTMENT_DATA_HI))
                    if s.name() == b"auipcc" =>
                {
                    RelocationType::Other(Number::CHERIOT_COMPARTMENT_CODE_HI)
                }
                Some(k) => k,
                None => {
                    return Err(Assembler::at(
                        b"A002",
                        &[b"%", e.operator.name(), b" does not fit operand ", name],
                        s,
                    ));
                }
            };
            if e.minus != NO_SYMBOL || e.plus == HERE {
                return Err(Assembler::at(
                    b"A002",
                    &[b"a relocation names one symbol"],
                    s,
                ));
            }
            if !self.relax
                && let Some(v) = self.local_pcrel(kind, e, here)?
            {
                built.resolved = true;
                return Ok(v);
            }
            built.reloc = Some(Pending {
                kind,
                symbol: e.plus,
                addend: e.addend,
            });
            if self.stage == Pass::Size {
                self.place(e.plus)?;
            }
            return Ok(0);
        }
        if let Some(kind) = pc_relative(name) {
            if e.plus == NO_SYMBOL && e.minus == NO_SYMBOL {
                return Ok(e.addend);
            }
            if e.plus == HERE && e.minus == NO_SYMBOL {
                return Ok(e.addend);
            }
            if e.minus != NO_SYMBOL {
                return Err(Assembler::at(
                    b"A002",
                    &[b"a branch target is one symbol"],
                    s,
                ));
            }
            let (section, _) = self.here()?;
            match self.place(e.plus)? {
                Place::Defined(sec, v) if sec == section && !self.relax => {
                    built.label = true;
                    return Ok((v as i64).wrapping_add(e.addend).wrapping_sub(here as i64));
                }
                Place::Unknown => {
                    built.label = true;
                    return Ok(0);
                }
                Place::Absolute(_) => {
                    return Err(Assembler::at(
                        b"A002",
                        &[b"a branch to an absolute address"],
                        s,
                    ));
                }
                _ => {
                    built.reloc = Some(Pending {
                        kind,
                        symbol: e.plus,
                        addend: e.addend,
                    });
                    return Ok(0);
                }
            }
        }
        match self.constant(e)? {
            Some(v) => Ok(v),
            None => {
                if self.stage == Pass::Size {
                    return Ok(0);
                }
                Err(Assembler::at(
                    b"A002",
                    &[
                        b"operand ",
                        name,
                        b" needs a constant or a relocation operator",
                    ],
                    s,
                ))
            }
        }
    }

    pub fn instruction(&mut self, s: &Statement) -> Result<(), Fault> {
        let (_, here) = self.here()?;
        let index = self.instruction;
        self.instruction += 1;
        let long = self.long(index)?;
        let mut candidate = self.usable_row(s.name(), 0);
        if candidate.is_none() {
            self.emit(&[], 4)?;
            return Err(self.unusable(s.name(), s));
        }
        let mut first: Option<Fault> = None;
        let mut built: Option<Built> = None;
        while let Some(r) = candidate {
            match self.build(r, s, here) {
                Ok(b) => {
                    built = Some(b);
                    break;
                }
                Err(f) => {
                    let replace = match &first {
                        None => true,
                        Some(prev) => prev.code() == b"E002" && f.code() != b"E002",
                    };
                    if replace {
                        first = Some(f);
                    }
                }
            }
            candidate = self.usable_row(s.name(), r + 1);
        }
        let b = match built {
            Some(b) => b,
            None => {
                self.emit(&[], 4)?;
                return match first {
                    Some(f) => Err(f),
                    None => Err(self.unusable(s.name(), s)),
                };
            }
        };
        let mut word = b.word;
        let mut size = if self.set.rows[b.row].wide { 4 } else { 2 };
        let paired = self.paired;
        self.paired = match b.reloc {
            Some(p) => {
                p.kind == RelocationType::Call
                    || p.kind == RelocationType::CallPlt
                    || compartment_high(p.kind)
            }
            None => false,
        };
        if size == 4 && self.rvc && b.reloc.is_none() && !b.resolved && !long && !paired {
            match self.compress(word) {
                Some(short) => {
                    word = short;
                    size = 2;
                }
                None => {
                    if b.label && self.stage == Pass::Size {
                        self.grow(index)?;
                    }
                }
            }
        }
        if let Some(p) = b.reloc {
            if compartment(p.kind) && self.stage == Pass::Encode {
                let vendor = self.vendor_symbol(crate::syntax::directive::CHERIOT_VENDOR)?;
                self.relocate(here, RelocationType::Vendor, vendor, 0)?;
            }
            self.relocate(here, p.kind, p.symbol, p.addend)?;
        }
        let mut bytes = [0u8; 4];
        Field::put32(&mut bytes, 0, word);
        self.emit(&bytes[..size], size as u64)
    }

    fn local_pcrel(
        &mut self,
        kind: RelocationType,
        e: &Expr,
        here: u64,
    ) -> Result<Option<i64>, Fault> {
        let (section, _) = self.here()?;
        let sym = self.symbol(e.plus)?;
        let mut t = [0u8; 2];
        let n = self.text(e.plus, &mut t);
        let dot_l = n == 2 && t[0] == b'.' && t[1] == b'L';
        if sym.has(GLOBAL | WEAK) || (kind == RelocationType::PcrelHi20 && !dot_l) {
            return Ok(None);
        }
        match kind {
            RelocationType::PcrelHi20 => {
                if let Place::Defined(sec, v) = self.place(e.plus)?
                    && sec == section
                {
                    let delta = (v as i64).wrapping_add(e.addend).wrapping_sub(here as i64);
                    if self.pcrel_count == PCREL {
                        return Ok(None);
                    }
                    self.pcrel[self.pcrel_count] = (section, here, delta);
                    self.pcrel_count += 1;
                    if self.cheriot() {
                        return Ok(Some(pcc_split(delta).0));
                    }
                    return Ok(Some(pack::hi20(delta as u64) as i64));
                }
                Ok(None)
            }
            RelocationType::PcrelLo12I | RelocationType::PcrelLo12S => {
                if let Place::Defined(sec, at) = self.place(e.plus)? {
                    let mut i = 0;
                    while i < self.pcrel_count {
                        let (s2, a2, delta) = self.pcrel[i];
                        if s2 == sec && a2 == at {
                            return Ok(Some(self.pcrel_low(delta)));
                        }
                        i += 1;
                    }
                    i = 0;
                    while i < self.pcrel_last_count {
                        let (s2, a2, delta) = self.pcrel_last[i];
                        if s2 == sec && a2 == at {
                            return Ok(Some(self.pcrel_low(delta)));
                        }
                        i += 1;
                    }
                }
                Ok(None)
            }
            _ => Ok(None),
        }
    }

    fn pcrel_low(&self, delta: i64) -> i64 {
        if self.cheriot() {
            return pcc_split(delta).1;
        }
        pack::lo12(delta as u64)
    }

    pub fn place_values(
        &self,
        r: usize,
        order: &Order,
        values: &[i64; SLOTS],
        at: Position,
        length: u64,
    ) -> Result<u32, Fault> {
        let row = &self.set.rows[r];
        match place_word(&self.set, r, order, values) {
            Ok(word) => Ok(word),
            Err(Refusal::Register(slot)) => {
                let op = &self.set.operands[order.slots[slot].operand as usize];
                let mut d = [0u8; 24];
                let n = signed(values[slot], &mut d);
                Err(Fault::new(
                    b"A002",
                    &[
                        b"operand ",
                        op.name.get(),
                        b" of `",
                        row.name.get(),
                        b"` cannot be register ",
                        &d[..n],
                    ],
                    at,
                    length,
                ))
            }
            Err(Refusal::Range(slot)) => {
                let op = &self.set.operands[order.slots[slot].operand as usize];
                let mut d = [0u8; 24];
                let n = signed(values[slot], &mut d);
                let (lo, hi) = op.limits();
                let mut a = [0u8; 24];
                let an = signed(lo, &mut a);
                let mut b = [0u8; 24];
                let bn = signed(hi, &mut b);
                let range: &[u8] = if op.value_count > 0 {
                    b", one of its listed values"
                } else {
                    b""
                };
                Err(Fault::new(
                    b"A002",
                    &[
                        b"operand ",
                        op.name.get(),
                        b" of `",
                        row.name.get(),
                        b"` cannot hold ",
                        &d[..n],
                        b"; it takes ",
                        &a[..an],
                        b" to ",
                        &b[..bn],
                        range,
                    ],
                    at,
                    length,
                ))
            }
            Err(Refusal::Same(a, b)) => Err(Fault::new(
                b"A002",
                &[
                    b"`",
                    row.name.get(),
                    b"` needs ",
                    self.set.operands[a as usize].name.get(),
                    b" and ",
                    self.set.operands[b as usize].name.get(),
                    b" the same",
                ],
                at,
                length,
            )),
        }
    }

    fn register(&mut self, class: Class, e: &Expr, s: &Statement) -> Result<u8, Fault> {
        let mut t = [0u8; 32];
        let n = if e.is_name() {
            self.text(e.plus, &mut t)
        } else {
            0
        };
        if let Some(r) = registers::find(class, &t[..n]) {
            return Ok(r);
        }
        if self.y()
            && class == Class::Integer
            && let Some(r) = registers::find(Class::Capability, &t[..n])
        {
            return Ok(r);
        }
        let what: &[u8] = match class {
            Class::Float => b"a float register",
            Class::Vector => b"a vector register",
            Class::Capability => b"a capability register",
            _ => b"an integer register",
        };
        Err(Assembler::at(
            b"A002",
            &[b"expected ", what, b", not `", &t[..n], b"`"],
            s,
        ))
    }

    fn scr(&self, r: usize, name: &[u8]) -> Option<u32> {
        let row = self.set.rows[r].name.get();
        let mut i = 0;
        while i < self.set.scr_count {
            let x = &self.set.scrs[i];
            if x.insn.get() == row && x.name.get() == name {
                return Some(x.number);
            }
            i += 1;
        }
        None
    }

    fn unusable(&self, name: &[u8], s: &Statement) -> Fault {
        let mut r = 0;
        while r < self.set.row_count {
            let row = &self.set.rows[r];
            if row.usable && row.slot.get() == name {
                return Assembler::at(
                    b"A001",
                    &[
                        b"`",
                        name,
                        b"` is replaced by `",
                        row.name.get(),
                        b"` on this target",
                    ],
                    s,
                );
            }
            r += 1;
        }
        r = 0;
        while r < self.set.row_count {
            let row = &self.set.rows[r];
            if row.name.get() == name {
                if row.replaced_by != NONE {
                    let by = self.set.rows[row.replaced_by as usize].name.get();
                    return Assembler::at(
                        b"A001",
                        &[b"`", name, b"` is replaced by `", by, b"` on this target"],
                        s,
                    );
                }
                let t = &self.set.tables[row.table as usize];
                let module: &[u8] = if t.module_count > 0 {
                    t.modules[0].get()
                } else {
                    t.name.get()
                };
                if t.status.gated() {
                    return Assembler::at(
                        b"A001",
                        &[
                            b"`",
                            name,
                            b"` needs module ",
                            module,
                            b", which is ",
                            t.status.name(),
                            b"; enable it with --allow-draft ",
                            module,
                            b"=",
                            t.version(),
                        ],
                        s,
                    );
                }
                if !t.usable {
                    return Assembler::at(
                        b"A001",
                        &[
                            b"`",
                            name,
                            b"` needs module ",
                            module,
                            b" (table ",
                            t.name.get(),
                            b")",
                        ],
                        s,
                    );
                }
                return Assembler::at(
                    b"A001",
                    &[
                        b"`",
                        name,
                        b"` needs features this target lacks (table ",
                        t.name.get(),
                        b")",
                    ],
                    s,
                );
            }
            r += 1;
        }
        if let Some(table_name) =
            cap_common_riscv::tables::Tables::find_table_for_mnemonic(self.flavour, name)
        {
            return Assembler::at(
                b"A001",
                &[
                    b"`",
                    name,
                    b"` needs features this target lacks (table ",
                    table_name,
                    b")",
                ],
                s,
            );
        }
        if let Some(m) = missing::module(self.flavour, name) {
            return Assembler::at(
                b"A001",
                &[
                    b"`",
                    name,
                    b"` needs module ",
                    m,
                    b", which this assembler's tables do not have",
                ],
                s,
            );
        }
        Assembler::at(b"A004", &[b"unknown mnemonic `", name, b"`"], s)
    }

    pub fn usable_row(&self, name: &[u8], from: usize) -> Option<usize> {
        cap_common_riscv::compress::usable_row(&self.set, name, from)
    }

    pub fn values_of(&self, r: usize, order: &Order, word: u32) -> [i64; SLOTS] {
        word_values(&self.set, r, order, word)
    }

    fn word_of(&mut self, e: &Expr, out: &mut [u8; 32]) -> usize {
        if e.is_name() {
            self.text(e.plus, out)
        } else {
            0
        }
    }
}

impl Assembler {
    pub fn insn(&mut self, s: &Statement) -> Result<(), Fault> {
        Err(Assembler::at(b"A004", &[b".insn is not supported yet"], s))
    }
}

pub fn compartment(kind: RelocationType) -> bool {
    match kind {
        RelocationType::Other(n) => {
            n == Number::CHERIOT_COMPARTMENT_CODE_HI
                || n == Number::CHERIOT_COMPARTMENT_LO_I
                || n == Number::CHERIOT_COMPARTMENT_LO_S
                || n == Number::CHERIOT_COMPARTMENT_SIZE
                || n == Number::CHERIOT_COMPARTMENT_DATA_HI
        }
        _ => false,
    }
}

pub fn compartment_high(kind: RelocationType) -> bool {
    kind == RelocationType::Other(Number::CHERIOT_COMPARTMENT_CODE_HI)
        || kind == RelocationType::Other(Number::CHERIOT_COMPARTMENT_DATA_HI)
}

pub fn operator_kind(operator: Operator, name: &[u8]) -> Option<RelocationType> {
    let upper = name == b"imm20";
    let load = name == b"imm12";
    let store = name == b"imm12s";
    let k = match operator {
        Operator::Hi if upper => RelocationType::Hi20,
        Operator::Lo if load => RelocationType::Lo12I,
        Operator::Lo if store => RelocationType::Lo12S,
        Operator::PcrelHi if upper => RelocationType::PcrelHi20,
        Operator::PcrelLo if load => RelocationType::PcrelLo12I,
        Operator::PcrelLo if store => RelocationType::PcrelLo12S,
        Operator::CallPlt if upper => RelocationType::CallPlt,
        Operator::Call if upper => RelocationType::Call,
        Operator::GotPcrelHi if upper => RelocationType::GotHi20,
        Operator::TprelHi if upper => RelocationType::TprelHi20,
        Operator::TprelLo if load => RelocationType::TprelLo12I,
        Operator::TprelLo if store => RelocationType::TprelLo12S,
        Operator::TlsIePcrelHi if upper => RelocationType::TlsGotHi20,
        Operator::TlsGdPcrelHi if upper => RelocationType::TlsGdHi20,
        Operator::TlsdescHi if upper => RelocationType::TlsdescHi20,
        Operator::TlsdescLoadLo if load => RelocationType::TlsdescLoadLo12,
        Operator::TlsdescAddLo if load => RelocationType::TlsdescAddLo12,
        Operator::TlsdescCall if load => RelocationType::TlsdescCall,
        Operator::CheriotHi if upper => RelocationType::Other(Number::CHERIOT_COMPARTMENT_DATA_HI),
        Operator::CheriotLoI if load => RelocationType::Other(Number::CHERIOT_COMPARTMENT_LO_I),
        Operator::CheriotLoS if store => RelocationType::Other(Number::CHERIOT_COMPARTMENT_LO_S),
        Operator::CheriotSize if load => RelocationType::Other(Number::CHERIOT_COMPARTMENT_SIZE),
        _ => return None,
    };
    Some(k)
}

pub fn pc_relative(name: &[u8]) -> Option<RelocationType> {
    match name {
        b"jimm20" => Some(RelocationType::Jal),
        b"bimm12" => Some(RelocationType::Branch),
        b"c_bimm9" => Some(RelocationType::RvcBranch),
        b"c_imm12" => Some(RelocationType::RvcJump),
        _ => None,
    }
}

pub fn pcc_split(delta: i64) -> (i64, i64) {
    let rounded = if delta < 0 {
        (delta + 0x7ff) & !0x7ff
    } else {
        delta
    };
    let hi = (rounded >> 11) & 0xfffff;
    let lo = if delta >= 0 || delta & 0x7ff == 0 {
        delta & 0x7ff
    } else {
        !0x7ff | (delta & 0x7ff)
    };
    (hi, lo)
}

fn vtype_word(w: &[u8]) -> Option<(i64, i64)> {
    match w {
        b"e8" => Some((0x38, 0)),
        b"e16" => Some((0x38, 1 << 3)),
        b"e32" => Some((0x38, 2 << 3)),
        b"e64" => Some((0x38, 3 << 3)),
        b"m1" => Some((7, 0)),
        b"m2" => Some((7, 1)),
        b"m4" => Some((7, 2)),
        b"m8" => Some((7, 3)),
        b"mf8" => Some((7, 5)),
        b"mf4" => Some((7, 6)),
        b"mf2" => Some((7, 7)),
        b"tu" => Some((0x40, 0)),
        b"ta" => Some((0x40, 0x40)),
        b"mu" => Some((0x80, 0)),
        b"ma" => Some((0x80, 0x80)),
        _ => None,
    }
}
