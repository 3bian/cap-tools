// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod stop;

use cap_common::report::codes::Codes;
use cap_common::report::diagnostic::Diagnostic;
use cap_common::report::reporter::Reporter;
use cap_common::report::severity::Severity;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::names::Names;
use cap_common::text::words::append;
use cap_common::window::input::Input;
use cap_common::window::store::Store;
use cap_common_elf::error::Error as ElfError;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation as ElfRelocation;
use cap_common_elf::section::Section as ElfSection;
use cap_common_elf::symbol::Symbol as ElfSymbol;
pub use stop::Stop;
use crate::object::{OBJECT, Object};
use crate::options::{Options, PATH};
use crate::part::{PART, Part};
use crate::placement::Layout;
use crate::section::{OUTPUT, Section};
use crate::symbols::Symbols;
use crate::table::Relocations;

const DETAIL: usize = 256;
pub const NAME: usize = 1024;
pub const NONE: u32 = u32::MAX;

pub struct Linker {
    pub system: System,
    pub reporter: Reporter,
    pub codes: Codes,
    pub options: Options,
    pub rows: Relocations,
    pub directory: [u8; PATH],
    pub directory_length: usize,
    pub pages: u32,
    pub open: u32,
    pub file: File,
    pub input: Option<Input>,
    pub objects: Store,
    pub parts: Store,
    pub map: Store,
    pub symbols: Symbols,
    pub section_names: Names,
    pub sections: Store,
    pub members: Names,
    pub texts: Bytes,
    pub comdats: Names,
    pub first: u32,
    pub bits: u32,
    pub flags: u32,
    pub cheri: [u8; crate::object::CAPABILITIES],
    pub cheri_length: usize,
    pub errors: u32,
    pub layout: Layout,
    pub merged: crate::merge::Merged,
    pub encodings: Option<crate::cheriot::Encodings>,
    pub firmware: Option<crate::firmware::Firmware>,
    pub versioning: crate::versioning::Versioning,
}

impl Linker {
    pub fn add_part(&mut self, p: &Part) -> Result<u32, Stop> {
        let mut b = [0u8; PART];
        p.write(&mut b);
        match self.parts.add(&mut self.system, &b) {
            Ok(i) => Ok(i as u32),
            Err(_) => Err(self.window()),
        }
    }

    pub fn bad_object(&mut self, o: &Object, e: ElfError) -> Stop {
        let mut name = [0u8; NAME];
        let n = self.object_name(o, &mut name);
        self.failed(e, &name[..n])
    }

    pub fn close_file(&mut self) {
        if let Some(mut i) = self.input.take() {
            i.finish();
            self.system.close(self.file);
        }
        self.open = NONE;
    }

    fn diagnose(&mut self, severity: Severity, code: &[u8], parts: &[&[u8]]) {
        let mut detail = [0u8; DETAIL];
        let mut n = 0;
        let mut i = 0;
        while i < parts.len() {
            n = append(&mut detail, n, parts[i]);
            i += 1;
        }
        if let Some(mut d) = Diagnostic::bare(&self.codes, severity, code) {
            d.detail(&detail[..n]);
            self.reporter.report(&mut self.system, &d, b"");
        }
    }

    pub fn dir(&self) -> [u8; PATH] {
        self.directory
    }

    pub fn elf_bytes(
        &mut self,
        o: &Object,
        reader: &Reader,
        offset: u64,
        out: &mut [u8],
    ) -> Result<(), Stop> {
        self.open_file(o.file)?;
        let result = match self.input.as_mut() {
            Some(input) => reader.bytes(&mut self.system, input, offset, out),
            None => return Err(self.window()),
        };
        match result {
            Ok(()) => Ok(()),
            Err(e) => Err(self.bad_object(o, e)),
        }
    }

    pub fn elf_name(
        &mut self,
        o: &Object,
        reader: &Reader,
        strings: &ElfSection,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Stop> {
        self.open_file(o.file)?;
        let result = match self.input.as_mut() {
            Some(input) => reader.name(&mut self.system, input, strings, offset, out),
            None => return Err(self.window()),
        };
        match result {
            Ok(n) => Ok(n),
            Err(e) => Err(self.bad_object(o, e)),
        }
    }

    pub fn elf_relocations(
        &mut self,
        o: &Object,
        reader: &Reader,
        table: &ElfSection,
        first: u64,
        out: &mut [ElfRelocation],
    ) -> Result<usize, Stop> {
        self.open_file(o.file)?;
        let result = match self.input.as_mut() {
            Some(input) => reader.relocations(&mut self.system, input, table, first, out),
            None => return Err(self.window()),
        };
        match result {
            Ok(n) => Ok(n),
            Err(e) => Err(self.bad_object(o, e)),
        }
    }

    pub fn elf_section(
        &mut self,
        o: &Object,
        reader: &Reader,
        index: u32,
    ) -> Result<ElfSection, Stop> {
        self.open_file(o.file)?;
        let result = match self.input.as_mut() {
            Some(input) => reader.section(&mut self.system, input, index),
            None => return Err(self.window()),
        };
        match result {
            Ok(s) => Ok(s),
            Err(e) => Err(self.bad_object(o, e)),
        }
    }

    pub fn elf_symbols(
        &mut self,
        o: &Object,
        reader: &Reader,
        table: &ElfSection,
        first: u64,
        out: &mut [ElfSymbol],
    ) -> Result<usize, Stop> {
        self.open_file(o.file)?;
        let result = match self.input.as_mut() {
            Some(input) => reader.symbols(&mut self.system, input, table, first, out),
            None => return Err(self.window()),
        };
        match result {
            Ok(n) => Ok(n),
            Err(e) => Err(self.bad_object(o, e)),
        }
    }

    pub fn error(&mut self, code: &[u8], parts: &[&[u8]]) -> Stop {
        self.diagnose(Severity::Error, code, parts);
        self.errors += 1;
        Stop
    }

    pub fn failed(&mut self, e: ElfError, what: &[u8]) -> Stop {
        let code: &[u8] = match e {
            ElfError::Archive | ElfError::Format | ElfError::Truncated => b"K007",
            _ => e.code().as_bytes(),
        };
        if let ElfError::Window(we) = e {
            let mut detail = [0u8; 320];
            let dn = we.format_context(b"elf", what, self.pages, &mut detail);
            return self.error(code, &[&detail[..dn]]);
        }
        let why: &[u8] = match e {
            ElfError::Archive => b": malformed archive",
            ElfError::Format => b": malformed ELF",
            ElfError::Limit => b": a name or table is too long",
            ElfError::Truncated => b": the file ends early",
            ElfError::Layout => b": the layout does not fit the ELF class",
            ElfError::Size => b": a section's size is wrong",
            ElfError::Window(_) => b": a window failed",
        };
        self.error(code, &[what, why])
    }

    pub fn finish(&mut self) {
        self.close_file();
        self.objects.finish(&mut self.system);
        self.parts.finish(&mut self.system);
        self.map.finish(&mut self.system);
        self.symbols.finish(&mut self.system);
        self.section_names.finish(&mut self.system);
        self.sections.finish(&mut self.system);
        self.members.finish(&mut self.system);
        self.comdats.finish(&mut self.system);
        self.texts.finish(&mut self.system);
        self.options.finish_windows(&mut self.system);
        self.layout.finish(&mut self.system);
        self.merged.finish(&mut self.system);
        self.versioning.finish();
    }

    pub fn has_dynamic(&self) -> bool {
        self.options.image.dynamic() || self.options.dynamic_linker_length > 0
    }

    pub fn mapped(&mut self, o: &Object, index: u32) -> Result<(u32, u32), Stop> {
        let mut b = [0u8; 12];
        if self
            .map
            .get(&mut self.system, o.map + index as u64, &mut b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok((
            cap_common_elf::field::Field::get(&b, 0, 4) as u32,
            cap_common_elf::field::Field::get(&b, 4, 4) as u32,
        ))
    }

    pub fn mapped_name(&mut self, o: &Object, index: u32) -> Result<u32, Stop> {
        let mut b = [0u8; 12];
        if self
            .map
            .get(&mut self.system, o.map + index as u64, &mut b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(cap_common_elf::field::Field::get(&b, 8, 4) as u32)
    }

    pub fn object(&mut self, index: u32) -> Result<Object, Stop> {
        let mut b = [0u8; OBJECT];
        if self
            .objects
            .get(&mut self.system, index as u64, &mut b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(Object::read(&b))
    }

    pub fn object_name(&mut self, o: &Object, out: &mut [u8]) -> usize {
        let mut path = [0u8; PATH];
        let n = self.options.input(&mut self.system, o.file, &mut path);
        let mut at = append(out, 0, &path[..n]);
        if o.member != 0 {
            at = append(out, at, b"(");
            let mut i = 0;
            while i < o.name_length as u64 && at < out.len() {
                match self.texts.get(&mut self.system, o.name + i) {
                    Ok(b) => out[at] = b,
                    Err(_) => break,
                }
                at += 1;
                i += 1;
            }
            at = append(out, at, b")");
        }
        at
    }

    pub fn open_file(&mut self, file: u32) -> Result<(), Stop> {
        if self.open == file && self.input.is_some() {
            return Ok(());
        }
        self.close_file();
        let mut path = [0u8; PATH];
        let n = self.options.input(&mut self.system, file, &mut path);
        let f = match self.system.open(&path[..n], Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(self.error(b"C006", &[&path[..n], b": cannot be opened"])),
        };
        match Input::new(&mut self.system, f, None, self.pages) {
            Ok(i) => {
                self.input = Some(i);
                self.file = f;
                self.open = file;
                Ok(())
            }
            Err(_) => {
                self.system.close(f);
                Err(self.error(b"C006", &[&path[..n], b": cannot be read"]))
            }
        }
    }

    pub fn output_section(&mut self, name: &[u8], make: &Section) -> Result<u32, Stop> {
        let dir = self.dir();
        let d = &dir[..self.directory_length];
        let id = match self.section_names.add(&mut self.system, d, name) {
            Ok(n) => n.index,
            Err(_) => return Err(self.window()),
        };
        if id as u64 >= self.sections.length() {
            let mut b = [0u8; OUTPUT];
            make.write(&mut b);
            if self.sections.add(&mut self.system, &b).is_err() {
                return Err(self.window());
            }
        }
        Ok(id)
    }

    pub fn part(&mut self, index: u32) -> Result<Part, Stop> {
        let mut b = [0u8; PART];
        if self
            .parts
            .get(&mut self.system, index as u64, &mut b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(Part::read(&b))
    }

    pub fn reader(&mut self, o: &Object) -> Result<Reader, Stop> {
        self.open_file(o.file)?;
        let result = match self.input.as_mut() {
            Some(input) => Reader::new(&mut self.system, input, o.base),
            None => return Err(self.window()),
        };
        match result {
            Ok(r) => Ok(r),
            Err(e) => {
                let mut name = [0u8; NAME];
                let n = self.object_name(o, &mut name);
                Err(self.failed(e, &name[..n]))
            }
        }
    }

    pub fn section(&mut self, id: u32) -> Result<Section, Stop> {
        let mut b = [0u8; OUTPUT];
        if self
            .sections
            .get(&mut self.system, id as u64, &mut b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(Section::read(&b))
    }

    pub fn section_name(&mut self, id: u32, out: &mut [u8]) -> usize {
        let name = cap_common::text::name::Name { index: id };
        match self.section_names.get(&mut self.system, name, out) {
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

    pub fn set_mapped(
        &mut self,
        o: &Object,
        index: u32,
        global: u32,
        out: u32,
        name: u32,
    ) -> Result<(), Stop> {
        let mut b = [0u8; 12];
        cap_common_elf::field::Field::set(&mut b, 0, 4, global as u64);
        cap_common_elf::field::Field::set(&mut b, 4, 4, out as u64);
        cap_common_elf::field::Field::set(&mut b, 8, 4, name as u64);
        if self
            .map
            .set(&mut self.system, o.map + index as u64, &b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(())
    }

    pub fn set_object(&mut self, index: u32, o: &Object) -> Result<(), Stop> {
        let mut b = [0u8; OBJECT];
        o.write(&mut b);
        if self
            .objects
            .set(&mut self.system, index as u64, &b)
            .is_err()
        {
            return Err(self.window());
        }
        Ok(())
    }

    pub fn set_part(&mut self, index: u32, p: &Part) -> Result<(), Stop> {
        let mut b = [0u8; PART];
        p.write(&mut b);
        if self.parts.set(&mut self.system, index as u64, &b).is_err() {
            return Err(self.window());
        }
        Ok(())
    }

    pub fn set_section(&mut self, id: u32, s: &Section) -> Result<(), Stop> {
        let mut b = [0u8; OUTPUT];
        s.write(&mut b);
        if self.sections.set(&mut self.system, id as u64, &b).is_err() {
            return Err(self.window());
        }
        Ok(())
    }

    pub fn warn(&mut self, code: &[u8], parts: &[&[u8]]) {
        self.diagnose(Severity::Warning, code, parts);
    }

    pub fn window(&mut self) -> Stop {
        self.error(b"C006", &[b"a table window failed"])
    }
}
