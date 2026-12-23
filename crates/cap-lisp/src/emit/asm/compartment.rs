// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::window::output::Output;

use super::asm::{COMPARTMENT_NAME, Emit, Linkage};
use crate::emit::emit::atomic_library::{LIBRARY_COMPARTMENT, is_library_call};
use crate::emit::emit::linker;
use crate::report::Report;
use crate::shape::shape::NAME_BYTES;
use crate::types::key::Key;

const CALLEES: usize = 128;
const IMPORTS: usize = 128;
const STACKED: usize = 256;
const CALLED_STACKED: u8 = 1;
const ADDRESSED: u8 = 2;
const SYMBOL: usize = 384;
const MANGLED: usize = 256;

const INTERRUPTS_ENABLED: u64 = 0x08;
const INTERRUPTS_DISABLED: u64 = 0x10;

#[derive(Clone, Copy)]
struct Callee {
    name: [u8; SYMBOL],
    name_length: usize,
    compartment: [u8; COMPARTMENT_NAME],
    compartment_length: usize,
    libcall: bool,
    callback: bool,
    defined: bool,
    symbol: [u8; MANGLED],
    symbol_length: usize,
}

impl Callee {
    const fn new() -> Callee {
        Callee {
            name: [0; SYMBOL],
            name_length: 0,
            compartment: [0; COMPARTMENT_NAME],
            compartment_length: 0,
            libcall: false,
            callback: false,
            defined: false,
            symbol: [0; MANGLED],
            symbol_length: 0,
        }
    }

    fn symbol(&self) -> &[u8] {
        if self.symbol_length > 0 {
            &self.symbol[..self.symbol_length]
        } else {
            &self.name[..self.name_length]
        }
    }

    fn set_symbol(&mut self, attrs: &Linkage) {
        let n = attrs.mangled_length;
        if n > 0 && n <= MANGLED {
            self.symbol[..n].copy_from_slice(&attrs.mangled[..n]);
            self.symbol_length = n;
        }
    }
}

pub struct Compartments {
    callees: [Callee; CALLEES],
    callee_count: usize,
    imports: [[u8; SYMBOL]; IMPORTS],
    import_lengths: [usize; IMPORTS],
    import_count: usize,
    unit: [u8; COMPARTMENT_NAME],
    unit_length: usize,
    stacked: [[u8; SYMBOL]; STACKED],
    stacked_lengths: [usize; STACKED],
    stacked_kinds: [u8; STACKED],
    stacked_count: usize,
    overflow: bool,
}

impl Compartments {
    pub fn new() -> Compartments {
        Compartments {
            callees: [Callee::new(); CALLEES],
            callee_count: 0,
            imports: [[0; SYMBOL]; IMPORTS],
            import_lengths: [0; IMPORTS],
            import_count: 0,
            unit: [0; COMPARTMENT_NAME],
            unit_length: 0,
            stacked: [[0; SYMBOL]; STACKED],
            stacked_lengths: [0; STACKED],
            stacked_kinds: [0; STACKED],
            stacked_count: 0,
            overflow: false,
        }
    }
}

impl Emit {
    pub(crate) fn note_declaration(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        report: &mut Report,
    ) -> Result<(), Error> {
        if !self.cheriot {
            return Ok(());
        }
        let root = nodes.get(system, 0)?;
        if root.first == NO_NODE {
            return Ok(());
        }
        let name_at = nodes.get(system, root.first)?.next;
        if name_at == NO_NODE {
            return Ok(());
        }
        let name_node = nodes.get(system, name_at)?;
        let attrs = Linkage::read(system, nodes, name_node.next)?;
        if !attrs.callback && (attrs.compartment_length == 0 || !(attrs.entry || attrs.libcall)) {
            return Ok(());
        }
        let mut name = [0u8; NAME_BYTES];
        let n = nodes.text(system, &name_node, &mut name)?.min(NAME_BYTES);
        let real = linker(&name[..n]);
        let c = &mut self.compartments;
        if c.callee_count == CALLEES || real.len() > SYMBOL {
            report.bare(
                system,
                b"F004",
                b"not emitted: more than 64 compartment callees in one unit, or a name longer than 192 bytes",
            );
            return Ok(());
        }
        let k = &mut c.callees[c.callee_count];
        k.name[..real.len()].copy_from_slice(real);
        k.name_length = real.len();
        k.compartment[..attrs.compartment_length]
            .copy_from_slice(&attrs.compartment[..attrs.compartment_length]);
        k.compartment_length = attrs.compartment_length;
        k.libcall = attrs.libcall;
        k.callback = attrs.callback;
        k.set_symbol(&attrs);
        c.callee_count += 1;
        Ok(())
    }

    pub(crate) fn note_function_compartment(&mut self) {
        let a = self.attrs;
        if !self.cheriot || (a.compartment_length == 0 && !a.callback) {
            return;
        }
        let mut name = [0u8; NAME_BYTES];
        let nl = self.name_length;
        name[..nl].copy_from_slice(&self.name[..nl]);
        let real = linker(&name[..nl]);
        let c = &mut self.compartments;
        if c.unit_length == 0 {
            c.unit[..a.compartment_length].copy_from_slice(&a.compartment[..a.compartment_length]);
            c.unit_length = a.compartment_length;
        }
        if !(a.entry || a.libcall || a.callback) {
            return;
        }
        let mut i = 0;
        while i < c.callee_count {
            if &c.callees[i].name[..c.callees[i].name_length] == real {
                c.callees[i].defined = true;
                return;
            }
            i += 1;
        }
        if c.callee_count == CALLEES || real.len() > SYMBOL {
            c.overflow = true;
            return;
        }
        let k = &mut c.callees[c.callee_count];
        k.name[..real.len()].copy_from_slice(real);
        k.name_length = real.len();
        k.compartment[..a.compartment_length]
            .copy_from_slice(&a.compartment[..a.compartment_length]);
        k.compartment_length = a.compartment_length;
        k.libcall = a.libcall;
        k.callback = a.callback;
        k.defined = true;
        k.set_symbol(&a);
        c.callee_count += 1;
    }

    fn note_stacked(&mut self, name: &[u8], kind: u8) {
        let c = &mut self.compartments;
        let mut i = 0;
        while i < c.stacked_count {
            if &c.stacked[i][..c.stacked_lengths[i]] == name {
                c.stacked_kinds[i] |= kind;
                return;
            }
            i += 1;
        }
        if c.stacked_count == STACKED || name.len() > SYMBOL {
            c.overflow = true;
            return;
        }
        c.stacked[c.stacked_count][..name.len()].copy_from_slice(name);
        c.stacked_lengths[c.stacked_count] = name.len();
        c.stacked_kinds[c.stacked_count] = kind;
        c.stacked_count += 1;
    }

    fn stacked_before(&self, name: &[u8], kind: u8) -> bool {
        let c = &self.compartments;
        if c.overflow {
            return true;
        }
        let mut i = 0;
        while i < c.stacked_count {
            if &c.stacked[i][..c.stacked_lengths[i]] == name {
                return c.stacked_kinds[i] & kind != 0;
            }
            i += 1;
        }
        false
    }

    fn known_entry(&self, name: &[u8]) -> bool {
        let c = &self.compartments;
        let mut i = 0;
        while i < c.callee_count {
            let k = &c.callees[i];
            if &k.name[..k.name_length] == name {
                return !k.libcall && !k.callback;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn refuse_entry_address(
        &mut self,
        system: &mut System,
        report: &mut Report,
        kind: &[u8],
        name: &[u8],
    ) -> bool {
        if !self.cheriot || (kind != b"function" && kind != b"entry") {
            return false;
        }
        if self.known_entry(name) {
            report.bare(
                system,
                b"F005",
                b"not emitted: the address of a compartment entry; call it by name",
            );
            return true;
        }
        self.note_stacked(name, ADDRESSED);
        false
    }

    pub(crate) fn compartment_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        symbol: &[u8],
        cgp: bool,
    ) -> Result<(), Error> {
        let mut l = Key::new();
        self.compartment_high(system, out, rd, symbol, cgp, &mut l)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"cincaddrimm")?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.atom(system, out, rd)?;
        self.low_operand(system, out, l.get())?;
        self.emitter.close(system, out)
    }

    pub(crate) fn compartment_load(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        symbol: &[u8],
    ) -> Result<(), Error> {
        let mut l = Key::new();
        self.compartment_high(system, out, rd, symbol, false, &mut l)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"lc")?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"mem")?;
        self.emitter.atom(system, out, rd)?;
        self.low_operand(system, out, l.get())?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }

    fn compartment_high(
        &mut self,
        system: &mut System,
        out: &mut Output,
        rd: &[u8],
        symbol: &[u8],
        cgp: bool,
        label: &mut Key,
    ) -> Result<(), Error> {
        self.labels += 1;
        label.put(b".Lpcrel.").number(self.labels as u128, false);
        self.label(system, out, label.get())?;
        let op: &[u8] = if cgp { b"auicgp" } else { b"auipcc" };
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, op)?;
        self.emitter.atom(system, out, rd)?;
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b"%cheriot_compartment_hi")?;
        self.emitter.atom(system, out, symbol)?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)?;
        self.immediate(system, out, b"addi", b"zero", b"zero", 0)
    }

    fn low_operand(
        &mut self,
        system: &mut System,
        out: &mut Output,
        label: &[u8],
    ) -> Result<(), Error> {
        self.emitter.open(system, out)?;
        self.emitter
            .atom(system, out, b"%cheriot_compartment_lo_i")?;
        self.emitter.atom(system, out, label)?;
        self.emitter.close(system, out)
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn mmio_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        rd: &[u8],
        name: &[u8],
        shared: bool,
        permissions: &[u8],
    ) -> Result<(), Error> {
        let prefix: &[u8] = if shared {
            b"__cheriot_shared_object_"
        } else {
            b"__export_mem_"
        };
        let mut import = Key::new();
        import
            .put(if shared {
                b"__import_cheriot_shared_object_".as_slice()
            } else {
                b"__import_mem_".as_slice()
            })
            .put(name);
        let letters: &[u8] = b"RWcmg";
        let mut bits: u64 = 0;
        let mut i = 0;
        while i < letters.len() {
            let mut has = false;
            let mut j = 0;
            while j < permissions.len() {
                if permissions[j] == letters[i] {
                    has = true;
                }
                j += 1;
            }
            import.put(if has {
                b"_1".as_slice()
            } else {
                b"_0".as_slice()
            });
            if has {
                bits |= 1u64 << (31 - i);
            }
            i += 1;
        }
        let mut digits = [0u8; 20];
        let mut n = 0;
        let mut v = bits;
        loop {
            digits[19 - n] = b'0' + (v % 10) as u8;
            n += 1;
            v /= 10;
            if v == 0 {
                break;
            }
        }
        let mut start = Key::new();
        start.put(prefix).put(name);
        let mut size = Key::new();
        size.put(b"(+ (- ")
            .put(prefix)
            .put(name)
            .put(b"_end ")
            .put(prefix)
            .put(name)
            .put(b") ")
            .put(&digits[20 - n..])
            .put(b")");
        let mut section = Key::new();
        section.put(b".compartment_imports.").put(name);
        self.import_entry(
            system,
            out,
            report,
            section.get(),
            import.get(),
            start.get(),
            size.get(),
        )?;
        self.compartment_load(system, out, rd, import.get())
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn sealed_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        rd: &[u8],
        name: &[u8],
        size: &[u8],
    ) -> Result<(), Error> {
        let mut import = Key::new();
        import.put(b"__import.sealed_object.").put(name);
        let mut section = Key::new();
        section.put(b".compartment_imports.").put(name);
        self.import_entry(system, out, report, section.get(), import.get(), name, size)?;
        self.compartment_load(system, out, rd, import.get())
    }

    pub(crate) fn set_unit_compartment(&mut self, name: &[u8]) {
        let n = name.len().min(COMPARTMENT_NAME);
        let c = &mut self.compartments;
        c.unit[..n].copy_from_slice(&name[..n]);
        c.unit_length = n;
    }

    fn known_callback(&self, name: &[u8]) -> bool {
        let c = &self.compartments;
        let mut i = 0;
        while i < c.callee_count {
            let k = &c.callees[i];
            if &k.name[..k.name_length] == name {
                return k.callback;
            }
            i += 1;
        }
        false
    }

    pub(crate) fn callback_address(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        rd: &[u8],
        name: &[u8],
    ) -> Result<bool, Error> {
        if !self.cheriot || !self.known_callback(name) {
            return Ok(false);
        }
        let mut sym = [0u8; MANGLED];
        let mut sl = 0;
        {
            let c = &self.compartments;
            let mut i = 0;
            while i < c.callee_count {
                let k = &c.callees[i];
                if &k.name[..k.name_length] == name {
                    let s = k.symbol();
                    sym[..s.len()].copy_from_slice(s);
                    sl = s.len();
                    break;
                }
                i += 1;
            }
        }
        let name = &sym[..sl];
        let (unit, ul) = self.current_compartment();
        let mut import = Key::new();
        import
            .put(b"__import_")
            .put(&unit[..ul])
            .put(b"_")
            .put(name);
        let mut export = Key::new();
        export
            .put(b"__export_")
            .put(&unit[..ul])
            .put(b"_")
            .put(name);
        let mut section = Key::new();
        section.put(b".compartment_imports.").put(import.get());
        self.import_entry(
            system,
            out,
            report,
            section.get(),
            import.get(),
            export.get(),
            b"0",
        )?;
        self.compartment_load(system, out, rd, import.get())?;
        Ok(true)
    }

    pub(crate) fn callback_call(
        &mut self,
        system: &mut System,
        out: &mut Output,
        n: u32,
        stack: u64,
    ) -> Result<(), Error> {
        self.stack_arguments(system, out, stack)?;
        self.load_capability(system, out, super::register::Register::T1, n)?;
        self.compartment_load(system, out, b"t2", b".compartment_switcher")?;
        self.immediate(system, out, b"cjalr", b"ra", b"t2", 0)
    }

    #[allow(clippy::too_many_arguments)]
    fn import_entry(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        section: &[u8],
        symbol: &[u8],
        first: &[u8],
        second: &[u8],
    ) -> Result<(), Error> {
        let c = &mut self.compartments;
        let mut i = 0;
        while i < c.import_count {
            if &c.imports[i][..c.import_lengths[i]] == symbol {
                return Ok(());
            }
            i += 1;
        }
        if c.import_count == IMPORTS || symbol.len() > SYMBOL {
            report.bare(
                system,
                b"F004",
                b"not emitted: more than 64 compartment imports in one unit, or a name longer than 192 bytes",
            );
            return Ok(());
        }
        c.imports[c.import_count][..symbol.len()].copy_from_slice(symbol);
        c.import_lengths[c.import_count] = symbol.len();
        c.import_count += 1;
        self.push_section(system, out, section)?;
        self.instruction(system, out, &[b".align", b"3"])?;
        self.instruction(system, out, &[b".type", symbol, b"object"])?;
        self.label(system, out, symbol)?;
        self.instruction(system, out, &[b".word", first])?;
        self.instruction(system, out, &[b".word", second])?;
        self.instruction(system, out, &[b".size", symbol, b"8"])?;
        self.instruction(system, out, &[b".popsection"])
    }

    fn push_section(
        &mut self,
        system: &mut System,
        out: &mut Output,
        name: &[u8],
    ) -> Result<(), Error> {
        self.emitter.open(system, out)?;
        self.emitter.atom(system, out, b".pushsection")?;
        self.emitter.text(system, out, name)?;
        self.emitter.open_map(system, out)?;
        self.emitter.atom(system, out, b":flags")?;
        self.emitter.text(system, out, b"a")?;
        self.emitter.close(system, out)?;
        self.emitter.close(system, out)
    }

    pub(crate) fn current_compartment(&self) -> ([u8; COMPARTMENT_NAME], usize) {
        if self.attrs.compartment_length > 0 {
            return (self.attrs.compartment, self.attrs.compartment_length);
        }
        (self.compartments.unit, self.compartments.unit_length)
    }

    pub(crate) fn compartment_call(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        name: &[u8],
        stack: u64,
    ) -> Result<bool, Error> {
        if !self.cheriot {
            return Ok(false);
        }
        let mut found: Option<Callee> = None;
        let mut i = 0;
        while i < self.compartments.callee_count {
            let k = self.compartments.callees[i];
            if &k.name[..k.name_length] == name {
                found = Some(k);
                break;
            }
            i += 1;
        }
        let k = match found {
            Some(k) if k.callback => return Ok(false),
            Some(k) => k,
            None if is_library_call(name)
                && name.len() <= SYMBOL
                && (name.starts_with(b"__atomic_") || self.compartments.unit_length > 0) =>
            {
                let mut k = Callee::new();
                k.name[..name.len()].copy_from_slice(name);
                k.name_length = name.len();
                k.compartment[..LIBRARY_COMPARTMENT.len()].copy_from_slice(LIBRARY_COMPARTMENT);
                k.compartment_length = LIBRARY_COMPARTMENT.len();
                k.libcall = true;
                k
            }
            None => {
                if stack > 0 {
                    self.note_stacked(name, CALLED_STACKED);
                }
                return Ok(false);
            }
        };
        let callee = &k.compartment[..k.compartment_length];
        let name = k.symbol();
        let (mine, ml) = self.current_compartment();
        if &mine[..ml] == callee && (!k.libcall || callee != LIBRARY_COMPARTMENT || k.defined) {
            if !k.libcall {
                self.stack_arguments(system, out, stack)?;
            }
            return Ok(false);
        }
        if k.libcall {
            let mut import = Key::new();
            import
                .put(b"__library_import_")
                .put(callee)
                .put(b"_")
                .put(name);
            let mut export = Key::new();
            export
                .put(b"(+ __library_export_")
                .put(callee)
                .put(b"_")
                .put(name)
                .put(b" 1)");
            let mut section = Key::new();
            section.put(b".compartment_imports.").put(import.get());
            self.import_entry(
                system,
                out,
                report,
                section.get(),
                import.get(),
                export.get(),
                b"0",
            )?;
            self.compartment_load(system, out, b"t2", import.get())?;
            self.immediate(system, out, b"cjalr", b"ra", b"t2", 0)?;
            return Ok(true);
        }
        self.stack_arguments(system, out, stack)?;
        let mut import = Key::new();
        import.put(b"__import_").put(callee).put(b"_").put(name);
        let mut export = Key::new();
        export.put(b"__export_").put(callee).put(b"_").put(name);
        let mut section = Key::new();
        section.put(b".compartment_imports.").put(import.get());
        self.import_entry(
            system,
            out,
            report,
            section.get(),
            import.get(),
            export.get(),
            b"0",
        )?;
        self.compartment_load(system, out, b"t1", import.get())?;
        self.compartment_load(system, out, b"t2", b".compartment_switcher")?;
        self.immediate(system, out, b"cjalr", b"ra", b"t2", 0)?;
        Ok(true)
    }

    fn stack_arguments(
        &mut self,
        system: &mut System,
        out: &mut Output,
        stack: u64,
    ) -> Result<(), Error> {
        if stack == 0 {
            return Ok(());
        }
        if stack <= 0xfff {
            return self.immediate(system, out, b"csetboundsimm", b"t0", b"sp", stack as i128);
        }
        self.li(system, out, b"t1", stack as i128)?;
        self.instruction(system, out, &[b"csetboundsexact", b"t0", b"sp", b"t1"])
    }

    pub(crate) fn compartment_incoming(&self) -> Option<(&'static [u8], u64)> {
        let a = self.attrs;
        if self.cheriot && a.compartment_length > 0 && a.entry && !a.libcall {
            return Some((b"t0", 0));
        }
        None
    }

    pub(crate) fn export_entry(
        &mut self,
        system: &mut System,
        out: &mut Output,
        report: &mut Report,
        registers: u64,
    ) -> Result<(), Error> {
        let a = self.attrs;
        if !self.cheriot || !(a.callback || (a.compartment_length > 0 && (a.entry || a.libcall))) {
            return Ok(());
        }
        let (unit, unit_length) = self.current_compartment();
        if a.callback && unit_length == 0 {
            report.bare(
                system,
                b"F004",
                b"not emitted: a callback in a unit with no compartment; give `(ns NAME {:compartment \"C\"})`",
            );
            return Ok(());
        }
        let mut bytes = if a.libcall {
            a.min_stack
        } else {
            self.layout.size
        };
        if a.min_stack > bytes {
            bytes = a.min_stack;
        }
        let units = bytes.div_ceil(8).min(255);
        if a.entry && !a.libcall {
            let mut name = [0u8; NAME_BYTES];
            let nl = self.name_length;
            name[..nl].copy_from_slice(&self.name[..nl]);
            let real = linker(&name[..nl]);
            if self.stacked_before(real, ADDRESSED) {
                report.bare(
                    system,
                    b"F005",
                    b"not emitted: a compartment entry whose address was taken earlier in the unit; call it by name",
                );
                return Ok(());
            }
            if registers == 7 && self.stacked_before(real, CALLED_STACKED) {
                report.bare(
                    system,
                    b"F004",
                    b"not emitted: a compartment entry with stack arguments called earlier in the unit without them in ct0 (declare it before the call)",
                );
                return Ok(());
            }
        }
        if a.callback {
            let mut name = [0u8; NAME_BYTES];
            let nl = self.name_length;
            name[..nl].copy_from_slice(&self.name[..nl]);
            if self.stacked_before(linker(&name[..nl]), ADDRESSED) {
                report.bare(
                    system,
                    b"F005",
                    b"not emitted: a callback whose address was taken earlier in the unit; declare it before taking its address",
                );
                return Ok(());
            }
        }
        let mut flags = registers & 7;
        if a.interrupts == 1 {
            flags |= INTERRUPTS_ENABLED;
        } else if a.interrupts == 2 {
            flags |= INTERRUPTS_DISABLED;
        } else if !a.libcall {
            flags |= INTERRUPTS_ENABLED;
        }
        let mut name = [0u8; NAME_BYTES];
        let nl = self.name_length;
        name[..nl].copy_from_slice(&self.name[..nl]);
        let name = &name[..nl];
        let compartment = if a.callback {
            &unit[..unit_length]
        } else {
            &a.compartment[..a.compartment_length]
        };
        let mut symbol = Key::new();
        if a.libcall {
            symbol.put(b"__library_export_");
        } else {
            symbol.put(b"__export_");
        }
        let exported: &[u8] = if a.mangled_length > 0 {
            &a.mangled[..a.mangled_length]
        } else {
            name
        };
        symbol.put(compartment).put(b"_").put(exported);
        let mut start = Key::new();
        start
            .put(b"(- ")
            .put(name)
            .put(b" __compartment_pcc_start)");
        let mut stack = Key::new();
        stack.number(units as u128, false);
        let mut bits = Key::new();
        bits.number(flags as u128, false);
        self.push_section(system, out, b".compartment_exports")?;
        self.instruction(system, out, &[b".align", b"2"])?;
        self.instruction(system, out, &[b".globl", symbol.get()])?;
        self.instruction(system, out, &[b".type", symbol.get(), b"object"])?;
        self.label(system, out, symbol.get())?;
        self.instruction(system, out, &[b".half", start.get()])?;
        self.instruction(system, out, &[b".byte", stack.get()])?;
        self.instruction(system, out, &[b".byte", bits.get()])?;
        self.instruction(system, out, &[b".size", symbol.get(), b"4"])?;
        self.instruction(system, out, &[b".popsection"])
    }

    pub(crate) fn export_alias(
        &mut self,
        system: &mut System,
        out: &mut Output,
        alias: &[u8],
        target: &[u8],
    ) -> Result<(), Error> {
        if !self.cheriot {
            return Ok(());
        }
        let mut found = None;
        let mut i = 0;
        while i < self.compartments.callee_count {
            let k = &self.compartments.callees[i];
            let kname = &k.name[..k.name_length];
            let matches_alias = kname == alias
                || (kname.len() > 2 && &kname[..2] == b"c/" && &kname[2..] == alias)
                || k.symbol() == alias;
            let matches_target = kname == target
                || (kname.len() > 2 && &kname[..2] == b"c/" && &kname[2..] == target)
                || k.symbol() == target;
            if (matches_alias || matches_target) && k.libcall {
                found = Some((k.compartment, k.compartment_length));
                if matches_alias {
                    break;
                }
            }
            i += 1;
        }
        let (comp, cl) = match found {
            Some(v) => v,
            None => return Ok(()),
        };
        let mut symbol = Key::new();
        symbol
            .put(b"__library_export_")
            .put(&comp[..cl])
            .put(b"_")
            .put(alias);
        let mut start = Key::new();
        start
            .put(b"(- ")
            .put(alias)
            .put(b" __compartment_pcc_start)");
        self.push_section(system, out, b".compartment_exports")?;
        self.instruction(system, out, &[b".align", b"2"])?;
        self.instruction(system, out, &[b".globl", symbol.get()])?;
        self.instruction(system, out, &[b".type", symbol.get(), b"object"])?;
        self.label(system, out, symbol.get())?;
        self.instruction(system, out, &[b".half", start.get()])?;
        self.instruction(system, out, &[b".byte", b"0"])?;
        self.instruction(system, out, &[b".byte", b"3"])?;
        self.instruction(system, out, &[b".size", symbol.get(), b"4"])?;
        self.instruction(system, out, &[b".popsection"])
    }
}
