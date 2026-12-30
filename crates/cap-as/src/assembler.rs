// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod pass;
pub mod place;
pub mod source;

use cap_common::lisp::position::Position;
use cap_common::system::system::System;
use cap_common::target::extensions::Extensions;
use cap_common::target::target::Target;
use cap_common::text::names::Names;
use cap_common::window::store::Store;
use cap_common_elf::flags::Flags;
use cap_common_elf::relocation_type::{Number, RelocationType};
use cap_common_elf::section_names::defaults;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::symbol::Symbol as ElfSymbol;
use cap_common_riscv::flavour::{Flavour, RvyProfile};
use cap_common_riscv::tables::Tables;
use cap_common_riscv::tables::set::Set;
pub use pass::Pass;
pub use place::Place;
pub use source::Source;
use crate::fault::Fault;
use crate::object::cfi::Cfi;
use crate::object::lines::Lines;
use crate::object::sections::{Recorded, Sections};
use crate::object::symbols::{
    ABSOLUTE, DEFINED, GLOBAL, LOCAL, NAMED, Symbol, Symbols, USED, WEAK,
};
use crate::syntax::gnu::Gnu;
use crate::syntax::reader::intern;
use crate::syntax::statement::{
    Expr, Form, HERE, Kind, NO_NODE_ID, NO_SYMBOL, Operator, Statement,
};

pub const FAULTS: usize = 1000;
const PASSES: u32 = 24;
pub const PATH: usize = 1024;
pub const PCREL: usize = 256;
pub const SYMVERS: usize = 256;

pub struct Assembler {
    pub system: System,
    pub set: Set,
    pub target: Target,
    pub flavour: Flavour,
    pub rvy_profile: RvyProfile,
    pub embed_lisp: [u8; PATH],
    pub embed_lisp_length: usize,
    pub directory: [u8; PATH],
    pub directory_length: usize,
    pub pages: u32,
    pub names: Names,
    pub symbols: Symbols,
    pub sections: Sections,
    pub sizes: Store,
    pub pass: u32,
    pub stage: Pass,
    pub instruction: u64,
    pub changed: bool,
    pub rvc: bool,
    pub relax: bool,
    pub relax_default: bool,
    pub options: [(bool, bool); 16],
    pub option_depth: usize,
    pub compressed: bool,
    pub pcrel: [(usize, u64, i64); PCREL],
    pub pcrel_count: usize,
    pub pcrel_last: [(usize, u64, i64); PCREL],
    pub pcrel_last_count: usize,
    pub base_extensions: Extensions,
    pub option_extensions: [Extensions; 16],
    pub paired: bool,
    pub faults: [Fault; FAULTS],
    pub fault_count: usize,
    pub fault_total: u64,
    pub lines: Lines,
    pub cfi: Cfi,
    pub symvers: [(u32, u32, bool); SYMVERS],
    pub symver_count: usize,
    pub symver_renames: [(u32, u32); SYMVERS],
    pub symver_rename_count: usize,
    pub facts: Option<crate::facts::Facts>,
    pub lisp_out: Option<cap_common::window::output::Output>,
}

impl Assembler {
    pub fn align(&mut self, align: u64, fill: Option<u8>) -> Result<(), Fault> {
        let section = self.current()?;
        let mut sec = self.sections.get(&mut self.system, section)?;
        if align > sec.align {
            sec.align = align;
            self.sections.set(&mut self.system, section, &sec)?;
        }
        if align <= 1 {
            return Ok(());
        }
        let (_, offset) = self.sections.here(&mut self.system, section)?;
        let mut pad = (align - offset % align) % align;
        let code = sec.flags.has(Flags::EXECUTE) && fill.is_none();
        if !code {
            let b = match fill {
                Some(x) => x,
                None => 0,
            };
            while pad > 0 {
                self.emit(&[b], 1)?;
                pad -= 1;
            }
            return Ok(());
        }
        if pad % 2 == 1 {
            self.emit(&[0], 1)?;
            pad -= 1;
        }
        if pad % 4 == 2 {
            if self.rvc {
                self.emit(&[0x01, 0x00], 2)?;
            } else {
                self.emit(&[0, 0], 2)?;
            }
            pad -= 2;
        }
        while pad >= 4 {
            self.emit(&[0x13, 0, 0, 0], 4)?;
            pad -= 4;
        }
        Ok(())
    }

    fn asm_text(&mut self, gnu: &mut Gnu, s: &Statement) {
        let mut i = 0;
        while i < s.count {
            if s.operands[i].kind == Kind::Text && s.operands[i].key == NO_SYMBOL {
                let o = s.operands[i];
                if let Err(f) =
                    gnu.text(&mut self.system, &s.text[o.start..o.start + o.length], s.at)
                {
                    self.fault(f);
                    return;
                }
                let mut inner = Statement::new();
                loop {
                    match gnu.next(self, &mut inner) {
                        Ok(true) => self.process(&inner),
                        Ok(false) => break,
                        Err(f) => self.fault(f),
                    }
                }
            }
            i += 1;
        }
    }

    pub fn assemble(&mut self, source: &mut Source) -> Result<(), Fault> {
        loop {
            self.pass += 1;
            self.stage = Pass::Size;
            self.changed = false;
            self.run(source)?;
            if !self.changed {
                break;
            }
            if self.pass >= PASSES {
                return Err(Fault::bare(b"A002", &[b"label offsets do not settle"]));
            }
        }
        self.pass += 1;
        self.stage = Pass::Encode;
        let d = self.directory;
        let dn = self.directory_length;
        self.sections.open(&mut self.system, &d[..dn], self.pages)?;
        self.run(source)?;
        self.debug_lines()?;
        self.emit_eh_frame()
    }

    pub fn at(code: &'static [u8], parts: &[&[u8]], s: &Statement) -> Fault {
        Fault::new(code, parts, s.at, s.length)
    }

    pub fn bind(&mut self, s: &Statement, flag: u8) -> Result<(), Fault> {
        let mut i = 0;
        while i < s.count {
            let o = s.operands[i];
            if o.key == NO_SYMBOL {
                if !o.expr.is_name() {
                    return Err(Assembler::at(b"E002", &[b"expected symbol names"], s));
                }
                let mut sym = self.symbol(o.expr.plus)?;
                if flag == GLOBAL || flag == WEAK || flag == LOCAL {
                    sym.flags &= !(GLOBAL | WEAK | LOCAL);
                }
                sym.flags |= flag;
                self.set_symbol(o.expr.plus, &sym)?;
            }
            i += 1;
        }
        Ok(())
    }

    pub fn bits(&self) -> u32 {
        self.target.base.bits()
    }

    pub fn capabilities(&self) -> bool {
        self.y() || self.target.capabilities.cheriot_hardware() || self.flavour == Flavour::Cheriot
    }

    pub fn cheriot(&self) -> bool {
        self.target.capabilities.cheriot_hardware() || self.flavour == Flavour::Cheriot
    }

    pub fn constant(&mut self, e: &Expr) -> Result<Option<i64>, Fault> {
        if e.operator != crate::syntax::statement::Operator::None {
            return Ok(None);
        }
        let mut v = e.addend;
        let mut plus_section = None;
        if e.plus != NO_SYMBOL {
            match self.place(e.plus)? {
                Place::Absolute(x) => v = v.wrapping_add(x),
                Place::Defined(s, x) => {
                    v = v.wrapping_add(x as i64);
                    plus_section = Some(s);
                }
                Place::Unknown => {
                    if e.minus == NO_SYMBOL {
                        return Ok(None);
                    }
                    plus_section = Some(usize::MAX);
                }
                Place::Elsewhere => return Ok(None),
            }
        }
        if e.minus != NO_SYMBOL {
            let minus_place = match self.place(e.minus)? {
                Place::Elsewhere if e.plus == HERE => {
                    let sym = self.symbol(e.minus)?;
                    if sym.has(DEFINED) && sym.section > 0 && sym.has(WEAK) {
                        Place::Defined(sym.section as usize - 1, sym.value)
                    } else {
                        Place::Elsewhere
                    }
                }
                other => other,
            };
            match minus_place {
                Place::Absolute(x) => v = v.wrapping_sub(x),
                Place::Defined(s, x) => {
                    if self.relax && e.plus != HERE && e.minus != HERE {
                        return Ok(None);
                    }
                    match plus_section {
                        Some(p) if p == s => v = v.wrapping_sub(x as i64),
                        Some(p) if p == usize::MAX => return Ok(Some(0)),
                        _ => return Ok(None),
                    }
                    return Ok(Some(v));
                }
                Place::Unknown => return Ok(Some(0)),
                Place::Elsewhere => return Ok(None),
            }
        }
        if plus_section.is_some() {
            return Ok(None);
        }
        Ok(Some(v))
    }

    pub fn current(&mut self) -> Result<usize, Fault> {
        if let Some(c) = self.sections.current {
            return Ok(c);
        }
        let (flags, kind) = defaults(b".text");
        let i = self.sections.add(&mut self.system, b".text", flags, kind)?;
        self.sections.switch(i);
        Ok(i)
    }

    pub fn define(
        &mut self,
        name: u32,
        section: usize,
        value: u64,
        s: &Statement,
    ) -> Result<(), Fault> {
        let mut sym = self.symbol(name)?;
        if sym.has(DEFINED) && sym.pass == self.pass {
            let mut t = [0u8; 256];
            let n = self.text(name, &mut t);
            return Err(Fault::new(
                b"K002",
                &[b"`", &t[..n], b"` is defined twice"],
                s.at,
                s.length,
            ));
        }
        if sym.has(ABSOLUTE) {
            let mut t = [0u8; 256];
            let n = self.text(name, &mut t);
            return Err(Fault::new(
                b"K002",
                &[b"`", &t[..n], b"` is already set"],
                s.at,
                s.length,
            ));
        }
        if sym.value != value || sym.section != section as u16 + 1 {
            self.changed = true;
        }
        sym.previous = sym.value;
        sym.value = value;
        sym.section = section as u16 + 1;
        sym.flags |= DEFINED;
        sym.pass = self.pass;
        self.set_symbol(name, &sym)
    }

    pub fn directory(&self) -> &[u8] {
        &self.directory[..self.directory_length]
    }

    pub fn emit(&mut self, data: &[u8], n: u64) -> Result<(), Fault> {
        let section = self.current()?;
        let mut sec = self.sections.get(&mut self.system, section)?;
        if self.stage == Pass::Encode && sec.kind != SectionType::Nobits {
            if data.is_empty() {
                let zeros = [0u8; 256];
                let mut left = n;
                while left > 0 {
                    let k = if left > 256 { 256 } else { left as usize };
                    self.sections
                        .write(&mut self.system, section, &zeros[..k])?;
                    left -= k as u64;
                }
            } else {
                self.sections.write(&mut self.system, section, data)?;
            }
            sec = self.sections.get(&mut self.system, section)?;
        }
        sec.offset += n;
        self.sections.set(&mut self.system, section, &sec)?;
        Ok(())
    }

    pub fn fault(&mut self, f: Fault) {
        if self.stage != Pass::Encode {
            return;
        }
        if self.fault_count < FAULTS {
            self.faults[self.fault_count] = f;
            self.fault_count += 1;
        }
        self.fault_total += 1;
    }

    pub fn finish(&mut self) {
        self.sections.finish(&mut self.system);
        self.symbols.finish(&mut self.system);
        self.names.finish(&mut self.system);
        self.sizes.finish(&mut self.system);
        if let Some(r) = &mut self.lines.rows {
            r.finish(&mut self.system);
        }
        self.lines.rows = None;
        self.cfi.finish();
    }

    pub fn grow(&mut self, index: u64) -> Result<(), Fault> {
        while self.sizes.length() <= index {
            if let Err(e) = self.sizes.add(&mut self.system, &[0]) {
                return Err(system_fault(e));
            }
        }
        if let Err(e) = self.sizes.set(&mut self.system, index, &[1]) {
            return Err(system_fault(e));
        }
        self.changed = true;
        Ok(())
    }

    pub fn here(&mut self) -> Result<(usize, u64), Fault> {
        let section = self.current()?;
        self.sections.here(&mut self.system, section)
    }

    pub fn intern(&mut self, text: &[u8]) -> Result<u32, Fault> {
        let d = self.directory;
        let dn = self.directory_length;
        intern(&mut self.system, &mut self.names, &d[..dn], text)
    }

    pub fn label(&mut self, name: u32, s: &Statement) -> Result<(), Fault> {
        let section = self.current()?;
        let (parent, value) = self.sections.here(&mut self.system, section)?;
        self.define(name, parent, value, s)
    }

    pub fn long(&mut self, index: u64) -> Result<bool, Fault> {
        if index >= self.sizes.length() {
            return Ok(false);
        }
        let mut b = [0u8; 1];
        if let Err(e) = self.sizes.get(&mut self.system, index, &mut b) {
            return Err(system_fault(e));
        }
        Ok(b[0] != 0)
    }

    pub fn new(
        mut system: System,
        target: Target,
        flavour: Flavour,
        directory: &[u8],
        pages: u32,
    ) -> Result<Assembler, (System, Fault)> {
        let names = match Names::new(&mut system, directory, pages) {
            Ok(n) => n,
            Err(e) => return Err((system, system_fault(e))),
        };
        let symbols = match Symbols::new(&mut system, directory, pages) {
            Ok(s) => s,
            Err(f) => return Err((system, f)),
        };
        let sections = match Sections::new(&mut system, directory, pages) {
            Ok(s) => s,
            Err(f) => return Err((system, f)),
        };
        let sizes = match Store::new(&mut system, directory, 1, pages) {
            Ok(s) => s,
            Err(e) => return Err((system, system_fault(e))),
        };
        let mut d = [0u8; PATH];
        let dn = if directory.len() > PATH {
            PATH
        } else {
            directory.len()
        };
        d[..dn].copy_from_slice(&directory[..dn]);
        let compressed = target.isa.extensions.has(b"c") || target.isa.extensions.has(b"zca");
        let extensions = target.isa.extensions;
        let mut a = Assembler {
            system,
            set: Set::new(),
            target,
            flavour,
            rvy_profile: RvyProfile::DEFAULT,
            embed_lisp: [0; PATH],
            embed_lisp_length: 0,
            directory: d,
            directory_length: dn,
            pages,
            names,
            symbols,
            sections,
            sizes,
            pass: 0,
            stage: Pass::Size,
            instruction: 0,
            changed: false,
            rvc: compressed,
            relax: false,
            relax_default: false,
            options: [(false, false); 16],
            option_depth: 0,
            compressed,
            pcrel: [(0, 0, 0); PCREL],
            pcrel_count: 0,
            pcrel_last: [(0, 0, 0); PCREL],
            pcrel_last_count: 0,
            base_extensions: extensions,
            option_extensions: [extensions; 16],
            paired: false,
            faults: [Fault::bare(b"", &[]); FAULTS],
            fault_count: 0,
            fault_total: 0,
            lines: Lines::new(),
            cfi: Cfi::new(),
            symvers: [(0, 0, false); SYMVERS],
            symver_count: 0,
            symver_renames: [(0, 0); SYMVERS],
            symver_rename_count: 0,
            facts: None,
            lisp_out: None,
        };
        if let Err(p) = Tables::load_for_target(&mut a.system, &d[..dn], &a.target, &mut a.set) {
            return Err((a.system, Fault::bare(p.code, &[p.text()])));
        }
        if let Err(p) = a.set.select(&a.target) {
            return Err((a.system, Fault::bare(p.code, &[p.text()])));
        }
        if let Err(p) = a.set.validate() {
            return Err((a.system, Fault::bare(p.code, &[p.text()])));
        }
        Ok(a)
    }

    pub fn operand_name(&mut self, s: &Statement, i: usize, out: &mut [u8]) -> usize {
        let o = s.operands[i];
        if o.kind == Kind::Text {
            let t = s.text_of(i);
            let n = if t.len() > out.len() {
                out.len()
            } else {
                t.len()
            };
            out[..n].copy_from_slice(&t[..n]);
            return n;
        }
        if o.expr.is_name() {
            return self.text(o.expr.plus, out);
        }
        0
    }

    fn pad_code(&mut self) -> Result<(), Fault> {
        let mut i = 0;
        while i < self.sections.count {
            let si = self.sections.get(&mut self.system, i)?;
            if si.parent != i {
                i += 1;
                continue;
            }
            let mut last = i;
            let mut max_sub = si.sub;
            let mut align = si.align;
            let mut k = si.next_child;
            while k != crate::object::sections::NONE {
                let sk = self.sections.get(&mut self.system, k as usize)?;
                if sk.sub > max_sub {
                    max_sub = sk.sub;
                    last = k as usize;
                }
                if sk.align > align {
                    align = sk.align;
                }
                k = sk.next_child;
            }
            if si.flags.has(Flags::EXECUTE) && align > 1 {
                self.sections.current = Some(last);
                self.align(align, None)?;
            }
            i += 1;
        }
        Ok(())
    }

    pub fn place(&mut self, name: u32) -> Result<Place, Fault> {
        if name == HERE {
            let section = self.current()?;
            let (parent, offset) = self.sections.here(&mut self.system, section)?;
            return Ok(Place::Defined(parent, offset));
        }
        let mut target = name;
        let mut hops = 0;
        while hops < 8 {
            let sym = self.symbol(target)?;
            if !sym.has(DEFINED) && sym.alias != NO_SYMBOL && sym.alias != target {
                target = sym.alias;
                hops += 1;
            } else {
                break;
            }
        }
        let mut sym = self.symbol(target)?;
        if sym.flags & USED == 0 {
            sym.flags |= USED;
            self.set_symbol(target, &sym)?;
        }
        if sym.has(ABSOLUTE) {
            return Ok(Place::Absolute(sym.value as i64));
        }
        if sym.has(DEFINED) && sym.section > 0 {
            if sym.has(WEAK) {
                return Ok(Place::Elsewhere);
            }
            return Ok(Place::Defined(sym.section as usize - 1, sym.value));
        }
        if self.pass == 1 {
            return Ok(Place::Unknown);
        }
        Ok(Place::Elsewhere)
    }

    fn placed(&mut self, s: &Statement, section: usize, offset: u64) -> Result<(), Fault> {
        if self.lines.pending {
            self.line_record(section, offset)?;
        }
        if s.node != NO_NODE_ID {
            let sec = self.sections.get(&mut self.system, section)?;
            let mut name = [0u8; crate::object::sections::SECTION_NAME];
            let length = self.sections.name(&mut self.system, &sec, &mut name)?;
            if let Some(f) = &mut self.facts
                && f.insn(&mut self.system, s.node, &name[..length], offset)
                    .is_err()
            {
                return Err(Fault::bare(
                    b"C006",
                    &[b"the facts file could not be written"],
                ));
            }
        }
        Ok(())
    }

    pub fn position(&self) -> Position {
        Position::new()
    }

    pub fn positional(s: &Statement, index: usize) -> Option<usize> {
        let mut n = 0;
        let mut i = 0;
        while i < s.count {
            if s.operands[i].key == NO_SYMBOL {
                if n == index {
                    return Some(i);
                }
                n += 1;
            }
            i += 1;
        }
        None
    }

    pub fn process(&mut self, s: &Statement) {
        let code = s.form == Form::Instruction || s.name() == b".insn";
        let before = match self.sections.current {
            Some(c) if code && self.stage == Pass::Encode => {
                self.sections.here(&mut self.system, c).ok()
            }
            _ => None,
        };
        let mut r = match s.form {
            Form::Label => self.label(s.operands[0].expr.plus, s),
            Form::Directive => self.directive(s),
            Form::Instruction if tprel_add(s) => self.tprel_add(s),
            Form::Instruction => self.instruction(s),
            Form::AsmText => Ok(()),
        };
        if r.is_ok()
            && let Some((section, offset)) = before
        {
            r = self.placed(s, section, offset);
        }
        if let Err(mut f) = r {
            if f.length == 0 {
                f.at = s.at;
                f.length = s.length;
            }
            self.fault(f);
        }
    }

    pub fn relocate(
        &mut self,
        offset: u64,
        kind: RelocationType,
        symbol: u32,
        addend: i64,
    ) -> Result<(), Fault> {
        if self.stage != Pass::Encode {
            return Ok(());
        }
        let mut symbol = symbol;
        let mut hops = 0;
        while symbol != NO_SYMBOL && hops < 8 {
            let sym = self.symbol(symbol)?;
            if !sym.has(DEFINED) && sym.alias != NO_SYMBOL && sym.alias != symbol {
                symbol = sym.alias;
                hops += 1;
            } else {
                break;
            }
        }
        let section = self.current()?;
        let mut r = Recorded {
            offset,
            target: symbol,
            section: false,
            kind,
            addend,
        };
        if symbol == NO_SYMBOL {
            r.target = 0;
        } else {
            let mut sym = self.symbol(symbol)?;
            let label = kind == RelocationType::PcrelLo12I
                || kind == RelocationType::PcrelLo12S
                || kind == RelocationType::Other(Number::CHERIOT_COMPARTMENT_LO_I)
                || kind == RelocationType::Other(Number::CHERIOT_COMPARTMENT_LO_S)
                || kind == RelocationType::Other(Number::CHERIOT_COMPARTMENT_SIZE);
            let mut t = [0u8; 2];
            let n = self.text(symbol, &mut t);
            let dot_l = n == 2 && t[0] == b'.' && t[1] == b'L';
            if sym.has(DEFINED) && sym.section > 0 && !sym.has(GLOBAL | WEAK) && dot_l && !label {
                r.target = sym.section as u32 - 1;
                r.section = true;
                r.addend = addend.wrapping_add(sym.value as i64);
            } else {
                sym.flags |= NAMED | USED;
                self.set_symbol(symbol, &sym)?;
            }
        }
        self.sections.relocate(&mut self.system, section, &r)?;
        if self.relax && relaxable(kind) {
            let x = Recorded {
                offset,
                target: 0,
                section: false,
                kind: RelocationType::Relax,
                addend: 0,
            };
            self.sections.relocate(&mut self.system, section, &x)?;
        }
        Ok(())
    }

    pub fn retarget(&mut self, extensions: Extensions) -> Result<(), Fault> {
        if extensions == self.target.isa.extensions {
            return Ok(());
        }
        self.target.isa.extensions = extensions;
        self.compressed = extensions.has(b"c") || extensions.has(b"zca");
        let dn = self.directory_length;
        if let Err(p) = Tables::ensure_for_target(
            &mut self.system,
            &self.directory[..dn],
            &self.target,
            &mut self.set,
        ) {
            return Err(Fault::bare(p.code, &[p.text()]));
        }
        if let Err(p) = self.set.select(&self.target) {
            return Err(Fault::bare(p.code, &[p.text()]));
        }
        if let Err(p) = self.set.validate() {
            return Err(Fault::bare(p.code, &[p.text()]));
        }
        Ok(())
    }

    fn run(&mut self, source: &mut Source) -> Result<(), Fault> {
        self.sections.start(&mut self.system)?;
        self.lines.restart();
        let base = self.base_extensions;
        self.retarget(base)?;
        self.pcrel_last = self.pcrel;
        self.pcrel_last_count = self.pcrel_count;
        self.pcrel_count = 0;
        self.instruction = 0;
        self.rvc = self.compressed;
        self.relax = self.relax_default;
        self.paired = false;
        self.option_depth = 0;
        if self.stage == Pass::Encode {
            self.symver_count = 0;
            self.symver_rename_count = 0;
        }
        source.gnu.reset();
        let mut statement = Statement::new();
        if source.gnu_input {
            source.gnu.rewind(&mut self.system);
            loop {
                let more = match source.gnu.next(self, &mut statement) {
                    Ok(m) => m,
                    Err(f) => {
                        if f.code() == b"C003" || f.code() == b"C006" {
                            return Err(f);
                        }
                        self.fault(f);
                        continue;
                    }
                };
                if !more {
                    break;
                }
                if self.stage == Pass::Encode && self.lisp_out.is_some() {
                    self.write_lisp(&statement)?;
                }
                self.process(&statement);
                if self.fault_total >= FAULTS as u64 {
                    break;
                }
            }
        } else if let Some(reader) = &mut source.lisp {
            reader.rewind();
            loop {
                let d = self.directory;
                let dn = self.directory_length;
                let more = match reader.next(
                    &mut self.system,
                    &mut self.names,
                    &d[..dn],
                    &mut statement,
                ) {
                    Ok(m) => m,
                    Err(f) => {
                        if self.stage == Pass::Encode {
                            self.fault(f);
                            break;
                        }
                        return Err(f);
                    }
                };
                if !more {
                    break;
                }
                if self.stage == Pass::Encode
                    && let Some(f) = &mut self.facts
                    && f.form(&mut self.system, &mut reader.nodes).is_err()
                {
                    return Err(Fault::bare(
                        b"C006",
                        &[b"the facts file could not be written"],
                    ));
                }
                if statement.form == Form::AsmText {
                    self.asm_text(&mut source.gnu, &statement);
                } else {
                    self.process(&statement);
                }
                if self.fault_total >= FAULTS as u64 {
                    break;
                }
            }
        }
        self.pad_code()?;
        if self.sections.end(&mut self.system)? {
            self.changed = true;
        }
        if !source.replayable {
            let read = if source.gnu_input {
                source.gnu.position()
            } else {
                match &source.lisp {
                    Some(r) => r.lisp.input.position(),
                    None => 0,
                }
            };
            if read > source.window {
                return Err(Fault::bare(
                    b"C003",
                    &[b"piped input is read more than once; give --spill FILE"],
                ));
            }
        }
        Ok(())
    }

    pub fn set_symbol(&mut self, id: u32, s: &Symbol) -> Result<(), Fault> {
        self.symbols.set(&mut self.system, id, s)
    }

    pub fn symbol(&mut self, id: u32) -> Result<Symbol, Fault> {
        self.symbols.get(&mut self.system, id)
    }

    pub fn symbol_kind(word: &[u8]) -> Option<u8> {
        let w = if !word.is_empty() && (word[0] == b'@' || word[0] == b'%') {
            &word[1..]
        } else {
            word
        };
        match w {
            b"function" | b"STT_FUNC" => Some(ElfSymbol::FUNCTION),
            b"object" | b"STT_OBJECT" => Some(ElfSymbol::OBJECT),
            b"tls_object" | b"tls" | b"STT_TLS" => Some(ElfSymbol::TLS),
            b"notype" | b"STT_NOTYPE" => Some(ElfSymbol::NOTYPE),
            _ => None,
        }
    }

    pub fn text(&mut self, id: u32, out: &mut [u8]) -> usize {
        if id == NO_SYMBOL || id == HERE {
            return 0;
        }
        match self.names.get(
            &mut self.system,
            cap_common::text::name::Name { index: id },
            out,
        ) {
            Ok(n) => {
                if n > out.len() {
                    out.len()
                } else {
                    n
                }
            }
            Err(_) => 0,
        }
    }

    fn tprel_add(&mut self, s: &Statement) -> Result<(), Fault> {
        let mut t = Statement::new();
        t.form = s.form;
        t.name = s.name;
        t.name_length = s.name_length;
        t.operands = s.operands;
        t.count = 3;
        t.text = s.text;
        t.text_length = s.text_length;
        t.at = s.at;
        t.length = s.length;
        t.node = s.node;
        let (_, here) = self.here()?;
        let rvc = self.rvc;
        self.rvc = false;
        let r = self.instruction(&t);
        self.rvc = rvc;
        r?;
        let e = s.operands[3].expr;
        self.relocate(here, RelocationType::TprelAdd, e.plus, e.addend)
    }

    fn write_lisp(&mut self, s: &Statement) -> Result<(), Fault> {
        let mut line = [0u8; crate::syntax::printer::LINE];
        let n = match crate::syntax::printer::statement(self, s, &mut line) {
            Some(n) => n,
            None => {
                return Err(Fault::new(
                    b"A004",
                    &[b"the statement is too long to write as assembly LISP"],
                    s.at,
                    s.length,
                ));
            }
        };
        if n == 0 {
            return Ok(());
        }
        let system = &mut self.system;
        match &mut self.lisp_out {
            Some(out) => match out.write(system, &line[..n]) {
                Ok(()) => Ok(()),
                Err(_) => Err(Fault::bare(
                    b"C006",
                    &[b"the assembly LISP output could not be written"],
                )),
            },
            None => Ok(()),
        }
    }

    pub fn y(&self) -> bool {
        self.target.capabilities.y_hardware() || self.flavour == Flavour::Y
    }
}

fn relaxable(kind: RelocationType) -> bool {
    kind == RelocationType::Call
        || kind == RelocationType::CallPlt
        || kind == RelocationType::PcrelHi20
        || kind == RelocationType::PcrelLo12I
        || kind == RelocationType::PcrelLo12S
        || kind == RelocationType::Hi20
        || kind == RelocationType::Lo12I
        || kind == RelocationType::Lo12S
        || kind == RelocationType::GotHi20
        || kind == RelocationType::TprelHi20
        || kind == RelocationType::TprelLo12I
        || kind == RelocationType::TprelLo12S
        || kind == RelocationType::TprelAdd
        || kind == RelocationType::TlsGotHi20
        || kind == RelocationType::TlsGdHi20
}

fn system_fault(e: cap_common::window::error::Error) -> Fault {
    let mut detail = [0u8; 256];
    let dn = e.format_context(b"assemble", b"", 0, &mut detail);
    Fault::bare(e.code().as_bytes(), &[&detail[..dn]])
}

fn tprel_add(s: &Statement) -> bool {
    (s.name() == b"add" || s.name() == b"yadd")
        && s.count == 4
        && s.operands[3].kind == Kind::Expr
        && s.operands[3].expr.operator == Operator::TprelAdd
}
