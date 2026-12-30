// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::access::Access;
use cap_common_elf::flags::Flags;
use cap_common_elf::leb;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_elf::section_names::defaults;
use cap_common_elf::section_type::SectionType;
use crate::assembler::{Assembler, Pass};
use crate::fault::Fault;
use crate::object::symbols::{ABSOLUTE, DEFINED, GLOBAL, LOCAL, NAMED, USED, VARIANT, WEAK};
use crate::syntax::statement::{Expr, HERE, Kind, NO_SYMBOL, Operator, Statement};

pub const CHERIOT_VENDOR: &[u8] = b"CHERIOT1";

const NAMES: [(&[u8], Directive); 55] = [
    (b".2byte", Directive::Half),
    (b".4byte", Directive::Word),
    (b".8byte", Directive::Dword),
    (b".align", Directive::Align),
    (b".ascii", Directive::Ascii),
    (b".asciz", Directive::Asciz),
    (b".attribute", Directive::Attribute),
    (b".balign", Directive::Balign),
    (b".bss", Directive::Bss),
    (b".byte", Directive::Byte),
    (b".capability", Directive::Capability),
    (b".capability-ro", Directive::CapabilityReadOnly),
    (b".comm", Directive::Comm),
    (b".data", Directive::Data),
    (b".dword", Directive::Dword),
    (b".equ", Directive::Set),
    (b".file", Directive::File),
    (b".fill", Directive::Fill),
    (b".global", Directive::Globl),
    (b".globl", Directive::Globl),
    (b".half", Directive::Half),
    (b".hidden", Directive::Visibility),
    (b".hword", Directive::Half),
    (b".ident", Directive::Ident),
    (b".incbin", Directive::Incbin),
    (b".insn", Directive::Insn),
    (b".int", Directive::Word),
    (b".internal", Directive::Visibility),
    (b".lcomm", Directive::Lcomm),
    (b".loc", Directive::Loc),
    (b".local", Directive::Local),
    (b".long", Directive::Word),
    (b".option", Directive::Option),
    (b".p2align", Directive::P2align),
    (b".pointer-mode", Directive::PointerMode),
    (b".popsection", Directive::PopSection),
    (b".previous", Directive::Previous),
    (b".protected", Directive::Visibility),
    (b".pushsection", Directive::PushSection),
    (b".quad", Directive::Dword),
    (b".section", Directive::Section),
    (b".set", Directive::Set),
    (b".short", Directive::Half),
    (b".size", Directive::Size),
    (b".skip", Directive::Zero),
    (b".sleb128", Directive::Sleb128),
    (b".space", Directive::Zero),
    (b".string", Directive::Asciz),
    (b".subsection", Directive::Subsection),
    (b".symver", Directive::Symver),
    (b".text", Directive::Text),
    (b".type", Directive::Type),
    (b".uleb128", Directive::Uleb128),
    (b".variant-cc", Directive::VariantCc),
    (b".weak", Directive::Weak),
];

pub const VENDOR_SYMBOL: &[u8] = b"CAP";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Directive {
    Align,
    Ascii,
    Asciz,
    Attribute,
    Balign,
    Bss,
    Byte,
    Capability,
    CapabilityReadOnly,
    Comm,
    Lcomm,
    Cfi,
    Data,
    Dword,
    File,
    Fill,
    Globl,
    Half,
    Ident,
    Incbin,
    Insn,
    Local,
    Loc,
    Option,
    P2align,
    PointerMode,
    PopSection,
    Previous,
    PushSection,
    Section,
    Set,
    Size,
    Sleb128,
    Subsection,
    Symver,
    Text,
    Type,
    Uleb128,
    VariantCc,
    Visibility,
    Weak,
    Word,
    Zero,
}

impl Assembler {
    fn alignment(&mut self, s: &Statement, d: Directive) -> Result<(), Fault> {
        if s.count == 0 {
            return Err(Assembler::at(b"E002", &[b"expected an alignment"], s));
        }
        let n = self.integer(s, 0)?;
        let align = if d == Directive::Balign {
            if n <= 0 || n & (n - 1) != 0 {
                return Err(Assembler::at(
                    b"A002",
                    &[b"alignment must be a power of two"],
                    s,
                ));
            }
            n as u64
        } else {
            if n < 0 || n > 16 {
                return Err(Assembler::at(b"A002", &[b"alignment out of range"], s));
            }
            1u64 << n
        };
        let fill = if s.count > 1 && !s.operands[1].expr.is_number() {
            None
        } else if s.count > 1 {
            Some(self.integer(s, 1)? as u8)
        } else {
            None
        };
        self.align(align, fill)
    }

    fn ascii(&mut self, s: &Statement, zero: bool) -> Result<(), Fault> {
        let mut i = 0;
        while i < s.count {
            if s.operands[i].kind != Kind::Text {
                return Err(Assembler::at(b"E002", &[b"expected strings"], s));
            }
            let o = s.operands[i];
            let mut t = [0u8; 4096];
            t[..o.length].copy_from_slice(&s.text[o.start..o.start + o.length]);
            self.emit(&t[..o.length], o.length as u64)?;
            if zero {
                self.emit(&[0], 1)?;
            }
            i += 1;
        }
        Ok(())
    }

    fn assign(&mut self, s: &Statement) -> Result<(), Fault> {
        if s.count != 2 || !s.operands[0].expr.is_name() || s.operands[1].kind != Kind::Expr {
            return Err(Assembler::at(b"E002", &[b"expected (.set SYMBOL EXPR)"], s));
        }
        let id = s.operands[0].expr.plus;
        let e = s.operands[1].expr;
        if let Some(v) = self.constant(&e)? {
            let mut sym = self.symbol(id)?;
            let number = e.plus == NO_SYMBOL && e.minus == NO_SYMBOL;
            if sym.value != v as u64 && !number {
                self.changed = true;
            }
            sym.flags |= ABSOLUTE | DEFINED;
            sym.value = v as u64;
            sym.section = 0;
            sym.pass = self.pass;
            return self.set_symbol(id, &sym);
        }
        if e.is_name()
            || (e.minus == NO_SYMBOL && e.operator == Operator::None && e.plus != NO_SYMBOL)
        {
            if e.plus == HERE {
                let (section, v) = self.here()?;
                let mut sym = self.symbol(id)?;
                let value = (v as i64).wrapping_add(e.addend) as u64;
                if sym.value != value || sym.section != section as u16 + 1 {
                    self.changed = true;
                }
                sym.flags |= DEFINED;
                sym.value = value;
                sym.section = section as u16 + 1;
                sym.alias = NO_SYMBOL;
                sym.pass = self.pass;
                return self.set_symbol(id, &sym);
            }
            let mut target_id = e.plus;
            let mut hops = 0;
            while hops < 8 {
                let t = self.symbol(target_id)?;
                if !t.has(DEFINED) && t.alias != NO_SYMBOL && t.alias != target_id {
                    target_id = t.alias;
                    hops += 1;
                } else {
                    break;
                }
            }
            let target = self.symbol(target_id)?;
            if target.has(ABSOLUTE) {
                let mut sym = self.symbol(id)?;
                let value = (target.value as i64).wrapping_add(e.addend) as u64;
                if sym.value != value || !sym.has(ABSOLUTE) {
                    self.changed = true;
                }
                sym.flags |= ABSOLUTE | DEFINED;
                sym.value = value;
                sym.section = 0;
                sym.alias = NO_SYMBOL;
                sym.pass = self.pass;
                return self.set_symbol(id, &sym);
            }
            if target.has(DEFINED) && target.section > 0 {
                let mut sym = self.symbol(id)?;
                let value = (target.value as i64).wrapping_add(e.addend) as u64;
                if sym.value != value || sym.section != target.section || !sym.has(DEFINED) {
                    self.changed = true;
                }
                sym.flags |= DEFINED;
                sym.value = value;
                sym.section = target.section;
                sym.alias = NO_SYMBOL;
                sym.pass = self.pass;
                if e.addend == 0 {
                    if target.kind != 0 {
                        sym.kind = target.kind;
                    }
                    if target.sized {
                        sym.size = target.size;
                        sym.sized = true;
                    }
                }
                return self.set_symbol(id, &sym);
            }
            if self.pass == 1 {
                return Ok(());
            }
            if e.addend == 0 {
                let mut sym = self.symbol(id)?;
                sym.alias = target_id;
                return self.set_symbol(id, &sym);
            }
        }
        if self.stage == Pass::Size {
            return Ok(());
        }
        Err(Assembler::at(
            b"A002",
            &[b".set needs a constant or a defined symbol"],
            s,
        ))
    }

    fn capability(&mut self, s: &Statement, number: u32) -> Result<(), Fault> {
        if !self.capabilities() {
            return Err(Assembler::at(
                b"E002",
                &[b".capability needs capability hardware (a target with y or xcheriot)"],
                s,
            ));
        }
        if s.count != 1 || s.operands[0].kind == Kind::Text {
            return Err(Assembler::at(
                b"E002",
                &[b"expected (.capability SYM[+OFF])"],
                s,
            ));
        }
        let cap = 2 * (self.bits() as u64 / 8);
        let (_, here) = self.here()?;
        if !here.is_multiple_of(cap) {
            return Err(Assembler::at(
                b"A002",
                &[b".chericap is not capability-aligned; align the section first"],
                s,
            ));
        }
        let e = s.operands[0].expr;
        if e.operator == Operator::None && e.minus == NO_SYMBOL && e.plus == NO_SYMBOL {
            let mut bytes = [0u8; 16];
            let half = (cap / 2) as usize;
            let v = (e.addend as u64).to_le_bytes();
            bytes[..half].copy_from_slice(&v[..half]);
            return self.emit(&bytes[..cap as usize], cap);
        }
        if e.operator != Operator::None
            || e.minus != NO_SYMBOL
            || e.plus == NO_SYMBOL
            || e.plus == HERE
        {
            return Err(Assembler::at(
                b"A002",
                &[b".chericap takes a symbol and an offset"],
                s,
            ));
        }
        if self.stage == Pass::Encode {
            if number == Number::CAP_CAPABILITY_READ_ONLY {
                let vendor = self.vendor_symbol(VENDOR_SYMBOL)?;
                self.relocate(here, RelocationType::Vendor, vendor, 0)?;
            }
            self.relocate(here, RelocationType::Other(number), e.plus, e.addend)?;
        }
        let zero = [0u8; 16];
        self.emit(&zero[..cap as usize], cap)
    }

    fn common(&mut self, s: &Statement, lcomm: bool) -> Result<(), Fault> {
        if s.count < 2 || !s.operands[0].expr.is_name() {
            return Err(Assembler::at(
                b"E002",
                &[b"expected (.comm SYMBOL SIZE [ALIGN])"],
                s,
            ));
        }
        let id = s.operands[0].expr.plus;
        let sym = self.symbol(id)?;
        if !lcomm && (!sym.has(LOCAL) || sym.has(GLOBAL | WEAK)) {
            return Err(Assembler::at(
                b"A004",
                &[b"unknown directive .comm for a global symbol: common symbols are not supported; define it in .bss"],
                s,
            ));
        }
        let size = self.integer(s, 1)?;
        let align = if s.count > 2 { self.integer(s, 2)? } else { 1 };
        if size < 0 || align <= 0 || align & (align - 1) != 0 {
            return Err(Assembler::at(
                b"A002",
                &[b"a common size must not be negative and its alignment a power of two"],
                s,
            ));
        }
        let back = self.sections.current;
        let previous = self.sections.previous;
        let (flags, kind) = defaults(b".bss");
        let index = self.sections.add(&mut self.system, b".bss", flags, kind)?;
        self.sections.current = Some(index);
        self.align(align as u64, None)?;
        self.label(id, s)?;
        self.emit(&[], size as u64)?;
        let mut sym = self.symbol(id)?;
        sym.size = size as u64;
        sym.sized = true;
        if let Some(k) = Assembler::symbol_kind(b"object") {
            sym.kind = k;
        }
        self.set_symbol(id, &sym)?;
        self.sections.current = back;
        self.sections.previous = previous;
        Ok(())
    }

    fn data(&mut self, s: &Statement, width: u64) -> Result<(), Fault> {
        let mut i = 0;
        while i < s.count {
            let o = s.operands[i];
            if o.kind == Kind::Text {
                return Err(Assembler::at(b"E002", &[b"expected numbers"], s));
            }
            let (_, here) = self.here()?;
            let e = o.expr;
            let value = match self.constant(&e)? {
                Some(v) => v,
                None => {
                    if self.stage == Pass::Encode {
                        self.data_relocation(s, &e, width, here)?;
                    }
                    0
                }
            };
            let mut b = [0u8; 8];
            let mut k = 0;
            while k < width as usize {
                b[k] = (value >> (8 * k)) as u8;
                k += 1;
            }
            if width < 8 && self.stage == Pass::Encode {
                let top = value >> (8 * width - 1);
                if e.is_number() && top != 0 && top != -1 && (value as u64) >> (8 * width) != 0 {
                    return Err(Assembler::at(b"A002", &[b"value does not fit"], s));
                }
            }
            self.emit(&b[..width as usize], width)?;
            i += 1;
        }
        Ok(())
    }

    fn data_relocation(
        &mut self,
        s: &Statement,
        e: &Expr,
        width: u64,
        here: u64,
    ) -> Result<(), Fault> {
        if e.operator != Operator::None {
            return Err(Assembler::at(
                b"A002",
                &[b"a relocation operator in data"],
                s,
            ));
        }
        let (word, add, sub) = match width {
            8 => (
                RelocationType::Word64,
                RelocationType::Add64,
                RelocationType::Sub64,
            ),
            4 => (
                RelocationType::Word32,
                RelocationType::Add32,
                RelocationType::Sub32,
            ),
            2 => (
                RelocationType::None,
                RelocationType::Add16,
                RelocationType::Sub16,
            ),
            _ => (
                RelocationType::None,
                RelocationType::Add8,
                RelocationType::Sub8,
            ),
        };
        if e.minus == NO_SYMBOL {
            if word == RelocationType::None || e.plus == HERE {
                return Err(Assembler::at(
                    b"A002",
                    &[b"a symbol does not fit this width"],
                    s,
                ));
            }
            return self.relocate(here, word, e.plus, e.addend);
        }
        if e.minus == HERE && e.plus != NO_SYMBOL && e.plus != HERE {
            self.relocate(here, add, e.plus, e.addend)?;
            let (section, _) = self.here()?;
            if self.stage == Pass::Encode {
                let current = self.current()?;
                let r = crate::object::sections::Recorded {
                    offset: here,
                    target: section as u32,
                    section: true,
                    kind: sub,
                    addend: here as i64,
                };
                self.sections.relocate(&mut self.system, current, &r)?;
            }
            return Ok(());
        }
        if e.plus == NO_SYMBOL || e.plus == HERE || e.minus == HERE {
            return Err(Assembler::at(
                b"A002",
                &[b"cannot subtract this symbol here"],
                s,
            ));
        }
        self.relocate(here, add, e.plus, e.addend)?;
        self.relocate(here, sub, e.minus, 0)
    }

    pub fn directive(&mut self, s: &Statement) -> Result<(), Fault> {
        let d = match Directive::parse(s.name()) {
            Some(d) => d,
            None => {
                return Err(Assembler::at(
                    b"A004",
                    &[b"unknown directive ", s.name()],
                    s,
                ));
            }
        };
        match d {
            Directive::Section => self.section(s, false),
            Directive::PushSection => self.section(s, true),
            Directive::Text => self.named_section(b".text"),
            Directive::Data => self.named_section(b".data"),
            Directive::Bss => self.named_section(b".bss"),
            Directive::Comm => self.common(s, false),
            Directive::Lcomm => self.common(s, true),
            Directive::PopSection => {
                if self.sections.depth == 0 {
                    return Err(Assembler::at(
                        b"E002",
                        &[b".popsection without .pushsection"],
                        s,
                    ));
                }
                self.sections.depth -= 1;
                let to = self.sections.stack[self.sections.depth];
                self.sections.switch(to);
                Ok(())
            }
            Directive::Previous => {
                if let Some(p) = self.sections.previous {
                    self.sections.switch(p);
                }
                Ok(())
            }
            Directive::Globl => self.bind(s, GLOBAL),
            Directive::Local => self.bind(s, LOCAL),
            Directive::Weak => self.bind(s, WEAK),
            Directive::VariantCc => self.bind(s, VARIANT),
            Directive::Visibility => Ok(()),
            Directive::Type => self.kind(s),
            Directive::Size => self.size(s),
            Directive::Align | Directive::P2align | Directive::Balign => self.alignment(s, d),
            Directive::Byte => self.data(s, 1),
            Directive::Half => self.data(s, 2),
            Directive::Word => self.data(s, 4),
            Directive::Dword => self.data(s, 8),
            Directive::Capability => {
                let number = if self.cheriot() {
                    Number::CHERI_CAPABILITY
                } else {
                    Number::CHERI_CAPABILITY_Y
                };
                self.capability(s, number)
            }
            Directive::CapabilityReadOnly => self.capability(s, Number::CAP_CAPABILITY_READ_ONLY),
            Directive::Ascii => self.ascii(s, false),
            Directive::Asciz => self.ascii(s, true),
            Directive::Zero => {
                if s.count == 0 {
                    return Err(Assembler::at(
                        b"E002",
                        &[b"expected (.zero COUNT [FILL])"],
                        s,
                    ));
                }
                let n = self.integer(s, 0)?;
                if n < 0 {
                    return Err(Assembler::at(b"A002", &[b"a negative count"], s));
                }
                if s.count > 1 {
                    let f = self.integer(s, 1)? as u8;
                    let mut i = 0;
                    while i < n {
                        self.emit(&[f], 1)?;
                        i += 1;
                    }
                    return Ok(());
                }
                self.emit(&[], n as u64)
            }
            Directive::Fill => self.fill(s),
            Directive::Incbin => self.incbin(s),
            Directive::Option => self.option(s),
            Directive::Insn => self.insn(s),
            Directive::PointerMode => {
                if !self.y() {
                    return Err(Assembler::at(
                        b"A003",
                        &[b".pointer-mode is only for RVY targets"],
                        s,
                    ));
                }
                let mut t = [0u8; 8];
                let n = if s.count == 1 {
                    self.operand_name(s, 0, &mut t)
                } else {
                    0
                };
                if &t[..n] != b"cap" && &t[..n] != b"int" {
                    return Err(Assembler::at(
                        b"E002",
                        &[b"expected (.pointer-mode cap|int)"],
                        s,
                    ));
                }
                Ok(())
            }
            Directive::Set => self.assign(s),
            Directive::Subsection => {
                let n = if s.count > 0 { self.integer(s, 0)? } else { 0 };
                let current = self.current()?;
                let to = self.sections.subsection(&mut self.system, current, n)?;
                self.sections.switch(to);
                Ok(())
            }
            Directive::Symver => self.symver(s),
            Directive::Uleb128 | Directive::Sleb128 => self.leb128(s, d == Directive::Sleb128),
            Directive::Loc => self.line_loc(s),
            Directive::File => self.line_file(s),
            Directive::Cfi => self.cfi_directive(s),
            Directive::Ident | Directive::Attribute => Ok(()),
        }
    }

    fn fill(&mut self, s: &Statement) -> Result<(), Fault> {
        if s.count == 0 {
            return Err(Assembler::at(
                b"E002",
                &[b"expected .fill REPEAT [SIZE [VALUE]]"],
                s,
            ));
        }
        let repeat = self.integer(s, 0)?;
        let size = if s.count > 1 { self.integer(s, 1)? } else { 1 };
        let value = if s.count > 2 { self.integer(s, 2)? } else { 0 };
        if size < 0 || size > 8 || repeat < 0 {
            return Err(Assembler::at(b"A002", &[b"bad .fill"], s));
        }
        let mut b = [0u8; 8];
        let mut k = 0;
        while k < 8 {
            b[k] = if k < 4 { (value >> (8 * k)) as u8 } else { 0 };
            k += 1;
        }
        let mut i = 0;
        while i < repeat {
            self.emit(&b[..size as usize], size as u64)?;
            i += 1;
        }
        Ok(())
    }

    fn incbin(&mut self, s: &Statement) -> Result<(), Fault> {
        if s.count == 0 || s.operands[0].kind != Kind::Text {
            return Err(Assembler::at(b"E002", &[b"expected (.incbin \"FILE\")"], s));
        }
        let mut path = [0u8; 1024];
        let o = s.operands[0];
        let pn = if o.length > 1024 { 1024 } else { o.length };
        path[..pn].copy_from_slice(&s.text[o.start..o.start + pn]);
        let skip = if s.count > 1 {
            self.integer(s, 1)? as u64
        } else {
            0
        };
        let count = if s.count > 2 {
            Some(self.integer(s, 2)? as u64)
        } else {
            None
        };
        let file = match self.system.open(&path[..pn], Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Assembler::at(b"C006", &[b"cannot open ", &path[..pn]], s)),
        };
        let mut at = 0u64;
        let mut chunk = [0u8; 4096];
        let mut result = Ok(());
        loop {
            let n = match self.system.read(file, &mut chunk) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => {
                    result = Err(Assembler::at(b"C006", &[b"cannot read ", &path[..pn]], s));
                    break;
                }
            };
            let mut from = 0usize;
            if at < skip {
                let k = skip - at;
                from = if k > n as u64 { n } else { k as usize };
            }
            let mut to = n;
            if let Some(c) = count {
                let end = skip + c;
                if at + to as u64 > end {
                    to = if end > at { (end - at) as usize } else { 0 };
                }
            }
            if to > from {
                let mut part = [0u8; 4096];
                part[..to - from].copy_from_slice(&chunk[from..to]);
                if let Err(f) = self.emit(&part[..to - from], (to - from) as u64) {
                    result = Err(f);
                    break;
                }
            }
            at += n as u64;
        }
        self.system.close(file);
        result
    }

    fn integer(&mut self, s: &Statement, i: usize) -> Result<i64, Fault> {
        let o = s.operands[i];
        if o.kind != Kind::Expr {
            return Err(Assembler::at(b"E002", &[b"expected a number"], s));
        }
        match self.constant(&o.expr)? {
            Some(v) => Ok(v),
            None => {
                if self.stage == Pass::Size {
                    return Ok(0);
                }
                Err(Assembler::at(
                    b"A002",
                    &[b"expected a constant expression"],
                    s,
                ))
            }
        }
    }

    fn kind(&mut self, s: &Statement) -> Result<(), Fault> {
        if s.count != 2 || !s.operands[0].expr.is_name() {
            return Err(Assembler::at(
                b"E002",
                &[b"expected (.type SYMBOL KIND)"],
                s,
            ));
        }
        let mut w = [0u8; 32];
        let n = self.operand_name(s, 1, &mut w);
        let k = match Assembler::symbol_kind(&w[..n]) {
            Some(k) => k,
            None => {
                return Err(Assembler::at(
                    b"E002",
                    &[b"unknown symbol type ", &w[..n]],
                    s,
                ));
            }
        };
        let id = s.operands[0].expr.plus;
        let mut sym = self.symbol(id)?;
        sym.kind = k;
        self.set_symbol(id, &sym)
    }

    fn leb128(&mut self, s: &Statement, signed: bool) -> Result<(), Fault> {
        let mut i = 0;
        while i < s.count {
            let v = self.integer(s, i)?;
            let mut b = [0u8; leb::MOST];
            let n = if signed {
                leb::write_signed(v, &mut b)
            } else {
                leb::write_unsigned(v as u64, &mut b)
            };
            self.emit(&b[..n], n as u64)?;
            i += 1;
        }
        Ok(())
    }

    fn named_section(&mut self, name: &[u8]) -> Result<(), Fault> {
        let (flags, kind) = defaults(name);
        let i = self.sections.add(&mut self.system, name, flags, kind)?;
        self.sections.switch(i);
        Ok(())
    }

    fn option(&mut self, s: &Statement) -> Result<(), Fault> {
        let mut w = [0u8; 32];
        let n = if s.count > 0 {
            self.operand_name(s, 0, &mut w)
        } else {
            0
        };
        match &w[..n] {
            b"rvc" => self.rvc = self.compressed,
            b"norvc" => self.rvc = false,
            b"relax" => self.relax = true,
            b"norelax" => self.relax = false,
            b"pic" | b"nopic" | b"exact" | b"noexact" | b"csr-check" | b"no-csr-check"
            | b"capmode" | b"nocapmode" => {}
            b"push" => {
                if self.option_depth == 16 {
                    return Err(Assembler::at(b"R010", &[b".option push too deep"], s));
                }
                self.options[self.option_depth] = (self.rvc, self.relax);
                self.option_extensions[self.option_depth] = self.target.isa.extensions;
                self.option_depth += 1;
            }
            b"pop" => {
                if self.option_depth == 0 {
                    return Err(Assembler::at(b"E002", &[b".option pop without push"], s));
                }
                self.option_depth -= 1;
                let (rvc, relax) = self.options[self.option_depth];
                let extensions = self.option_extensions[self.option_depth];
                self.retarget(extensions)?;
                self.rvc = rvc;
                self.relax = relax;
            }
            b"arch" => {
                let mut target = self.target.isa.extensions;
                let mut i = 1;
                while i < s.count {
                    let mut e = [0u8; 32];
                    let k = self.operand_name(s, i, &mut e);
                    if k > 1 && e[0] == b'+' {
                        if !target.add(&e[1..k]) {
                            return Err(Assembler::at(
                                b"A003",
                                &[b"unknown extension ", &e[1..k]],
                                s,
                            ));
                        }
                    } else if k > 1 && e[0] == b'-' {
                        target.remove(&e[1..k]);
                    } else {
                        return Err(Assembler::at(
                            b"A003",
                            &[b".option arch takes +EXT and -EXT"],
                            s,
                        ));
                    }
                    i += 1;
                }
                let had = self.compressed;
                self.retarget(target)?;
                if self.compressed != had {
                    self.rvc = self.compressed;
                }
            }
            _ => return Err(Assembler::at(b"A004", &[b"unknown option ", &w[..n]], s)),
        }
        Ok(())
    }

    fn section(&mut self, s: &Statement, push: bool) -> Result<(), Fault> {
        let mut name = [0u8; crate::object::sections::SECTION_NAME];
        let first = match Assembler::positional(s, 0) {
            Some(i) => i,
            None => return Err(Assembler::at(b"E002", &[b"expected a section name"], s)),
        };
        let n = self.operand_name(s, first, &mut name);
        if n == 0 {
            return Err(Assembler::at(b"E002", &[b"expected a section name"], s));
        }
        let (mut flags, mut kind) = defaults(&name[..n]);
        let mut group = crate::object::sections::NO_GROUP;
        let mut comdat = false;
        let mut i = 0;
        while i < s.count {
            let o = s.operands[i];
            if o.key != NO_SYMBOL {
                let mut key = [0u8; 16];
                let kn = self.text(o.key, &mut key);
                let mut v = [0u8; 32];
                let vn = self.operand_name(s, i, &mut v);
                match &key[..kn] {
                    b":flags" => match Flags::parse(&v[..vn]) {
                        Some(f) => flags = f,
                        None => {
                            return Err(Assembler::at(
                                b"E002",
                                &[b"bad section flags ", &v[..vn]],
                                s,
                            ));
                        }
                    },
                    b":group" => {
                        let mut g = [0u8; 256];
                        let gn = self.operand_name(s, i, &mut g);
                        let id = self.intern(&g[..gn])?;
                        let mut sym = self.symbol(id)?;
                        if sym.flags == 0 {
                            sym.flags = NAMED | LOCAL;
                            self.set_symbol(id, &sym)?;
                        }
                        group = id;
                    }
                    b":comdat" => comdat = true,
                    b":type" => match section_type(&v[..vn]) {
                        Some(k) => kind = k,
                        None => {
                            return Err(Assembler::at(
                                b"E002",
                                &[b"bad section type ", &v[..vn]],
                                s,
                            ));
                        }
                    },
                    _ => {}
                }
            }
            i += 1;
        }
        let index = self
            .sections
            .add(&mut self.system, &name[..n], flags, kind)?;
        if group != crate::object::sections::NO_GROUP {
            let mut sec = self.sections.get(&mut self.system, index)?;
            sec.group = group;
            sec.comdat = comdat;
            self.sections.set(&mut self.system, index, &sec)?;
        }
        if push {
            if self.sections.depth == 16 {
                return Err(Assembler::at(b"R010", &[b"sections pushed too deep"], s));
            }
            let current = self.current()?;
            self.sections.stack[self.sections.depth] = current;
            self.sections.depth += 1;
        }
        self.sections.switch(index);
        Ok(())
    }

    fn size(&mut self, s: &Statement) -> Result<(), Fault> {
        if s.count != 2 || !s.operands[0].expr.is_name() {
            return Err(Assembler::at(
                b"E002",
                &[b"expected (.size SYMBOL EXPR)"],
                s,
            ));
        }
        let id = s.operands[0].expr.plus;
        let named = self.symbol(id)?;
        if !named.has(DEFINED) && self.stage == Pass::Encode {
            return Ok(());
        }
        if !named.has(DEFINED) && self.constant(&s.operands[1].expr)?.is_none() {
            return Ok(());
        }
        let v = self.integer(s, 1)?;
        let mut sym = self.symbol(id)?;
        sym.size = v as u64;
        sym.sized = true;
        self.set_symbol(id, &sym)
    }

    fn symver(&mut self, s: &Statement) -> Result<(), Fault> {
        if s.count < 2 || !s.operands[0].expr.is_name() {
            return Err(Assembler::at(
                b"E002",
                &[b"expected (.symver SYMBOL \"ALIAS@VERSION\" [remove])"],
                s,
            ));
        }
        let mut alias = [0u8; 512];
        let alen = self.operand_name(s, 1, &mut alias);
        if alen == 0 {
            return Err(Assembler::at(
                b"E002",
                &[b".symver needs a versioned symbol name containing @"],
                s,
            ));
        }
        let mut has_at = false;
        let mut i = 0;
        while i < alen {
            if alias[i] == b'@' {
                has_at = true;
                break;
            }
            i += 1;
        }
        if !has_at {
            return Err(Assembler::at(
                b"A002",
                &[b".symver alias must contain @version"],
                s,
            ));
        }
        let mut remove = false;
        if s.count >= 3 {
            let mut vis = [0u8; 32];
            let vn = self.operand_name(s, 2, &mut vis);
            if &vis[..vn] == b"remove" {
                remove = true;
            } else if &vis[..vn] != b"local" && &vis[..vn] != b"hidden" && &vis[..vn] != b"visibility"
            {
                return Err(Assembler::at(
                    b"A002",
                    &[b"unknown .symver visibility ", &vis[..vn]],
                    s,
                ));
            }
        }
        if self.stage != Pass::Encode {
            return Ok(());
        }
        let src_id = s.operands[0].expr.plus;
        let alias_id = self.intern(&alias[..alen])?;
        if self.symver_count == crate::assembler::SYMVERS {
            return Err(Assembler::at(b"R010", &[b"too many .symver directives"], s));
        }
        self.symvers[self.symver_count] = (src_id, alias_id, remove);
        self.symver_count += 1;
        Ok(())
    }

    pub fn vendor_symbol(&mut self, name: &[u8]) -> Result<u32, Fault> {
        let id = self.intern(name)?;
        let mut sym = self.symbol(id)?;
        sym.flags |= LOCAL | NAMED | USED;
        self.set_symbol(id, &sym)?;
        Ok(id)
    }
}

impl Directive {
    pub fn parse(name: &[u8]) -> Option<Directive> {
        if name.len() >= 4 && &name[..4] == b".cfi" {
            return Some(Directive::Cfi);
        }
        if name == b".variant_cc" {
            return Some(Directive::VariantCc);
        }
        if name == b".word" {
            return Some(Directive::Word);
        }
        if name == b".zero" {
            return Some(Directive::Zero);
        }
        let mut i = 0;
        while i < NAMES.len() {
            if NAMES[i].0 == name {
                return Some(NAMES[i].1);
            }
            i += 1;
        }
        None
    }
}

fn section_type(word: &[u8]) -> Option<SectionType> {
    let w = if !word.is_empty() && (word[0] == b'@' || word[0] == b'%') {
        &word[1..]
    } else {
        word
    };
    match w {
        b"progbits" => Some(SectionType::Progbits),
        b"nobits" => Some(SectionType::Nobits),
        b"note" => Some(SectionType::Note),
        b"init_array" => Some(SectionType::InitArray),
        b"fini_array" => Some(SectionType::FiniArray),
        b"preinit_array" => Some(SectionType::PreinitArray),
        _ => None,
    }
}
