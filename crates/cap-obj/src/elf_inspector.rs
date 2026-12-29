// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common_elf::error::Error;
use cap_common_elf::header::Header;
use cap_common_elf::note::Note;
use cap_common_elf::reader::Reader;
use cap_common_elf::relocation::Relocation;
use cap_common_elf::section::Section;
use cap_common_elf::section_type::SectionType;
use cap_common_elf::segment::Segment;
use cap_common_elf::symbol::Symbol;

use crate::elf_summary::ElfSummary;

pub struct ElfInspector {
    header: Header,
    reader: Reader,
    shstrtab: Option<Section>,
}

impl ElfInspector {
    pub fn bits(&self) -> u32 {
        self.header.bits
    }

    pub fn find_cap_lisp(&self, system: &mut System, input: &mut Input) -> Option<u64> {
        let idx = match self.reader.find(system, input, b".cap.lisp") {
            Ok(Some(i)) => i,
            _ => return None,
        };
        match self.reader.section(system, input, idx) {
            Ok(sec) => Some(sec.size),
            Err(_) => None,
        }
    }

    pub fn header(&self) -> Header {
        self.header
    }

    pub fn name(
        &self,
        system: &mut System,
        input: &mut Input,
        strings: &Section,
        offset: u32,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        self.reader.name(system, input, strings, offset, out)
    }

    pub fn open(system: &mut System, input: &mut Input, base: u64) -> Result<ElfInspector, Error> {
        let reader = Reader::new(system, input, base)?;
        let header = reader.header();
        let shstrtab = if header.section_count > 0 {
            Some(reader.section(system, input, header.names)?)
        } else {
            None
        };
        Ok(ElfInspector {
            header,
            reader,
            shstrtab,
        })
    }

    pub fn relocation_count(&self, sec: &Section) -> u64 {
        let size = Relocation::size(self.header.bits) as u64;
        sec.size.checked_div(size).unwrap_or(0)
    }

    pub fn relocations(
        &self,
        system: &mut System,
        input: &mut Input,
        sec: &Section,
        first: u64,
        out: &mut [Relocation],
    ) -> Result<usize, Error> {
        self.reader.relocations(system, input, sec, first, out)
    }

    pub fn section(
        &self,
        system: &mut System,
        input: &mut Input,
        index: u32,
    ) -> Result<Section, Error> {
        self.reader.section(system, input, index)
    }

    pub fn section_name(
        &self,
        system: &mut System,
        input: &mut Input,
        sec: &Section,
        out: &mut [u8],
    ) -> Result<usize, Error> {
        match &self.shstrtab {
            Some(names) => self.reader.name(system, input, names, sec.name, out),
            None => Ok(0),
        }
    }

    pub fn segment(
        &self,
        system: &mut System,
        input: &mut Input,
        index: u32,
    ) -> Result<Segment, Error> {
        self.reader.segment(system, input, index)
    }

    pub fn shstrtab(&self) -> Option<Section> {
        self.shstrtab
    }

    pub fn summarize(&self, system: &mut System, input: &mut Input) -> Result<ElfSummary, Error> {
        let mut summary = ElfSummary::new(self.header);
        let mut idx = 1u32;
        while idx < self.header.section_count {
            let sec = self.reader.section(system, input, idx)?;
            if let Some(names) = &self.shstrtab {
                let mut nbuf = [0u8; 256];
                if let Ok(n) = self.reader.name(system, input, names, sec.name, &mut nbuf) {
                    let sname = &nbuf[..n];
                    if sname == b".cap.lisp" {
                        summary.cap_lisp_size = Some(sec.size);
                    }
                    if ElfSummary::is_capability_section(sname) {
                        summary.capability_sections += 1;
                    }
                }
            }
            if (sec.kind == SectionType::Symtab || sec.kind == SectionType::Dynsym)
                && sec.entry_size > 0
            {
                summary.symbol_count += sec.size / sec.entry_size;
            }
            idx += 1;
        }
        let mut tbuf = [0u8; 256];
        if let Some(n) = self.target_note(system, input, &mut tbuf) {
            let _ = summary.target_note.set(&tbuf[..n]);
        }
        Ok(summary)
    }

    pub fn symbol_table(
        &self,
        system: &mut System,
        input: &mut Input,
        index: u32,
    ) -> Result<Option<(Section, Section, u64)>, Error> {
        let sec = self.reader.section(system, input, index)?;
        if (sec.kind != SectionType::Symtab && sec.kind != SectionType::Dynsym)
            || sec.link >= self.header.section_count
        {
            return Ok(None);
        }
        let strs = self.reader.section(system, input, sec.link)?;
        let size = Symbol::size(self.header.bits) as u64;
        let count = sec.size.checked_div(size).unwrap_or(0);
        Ok(Some((sec, strs, count)))
    }

    pub fn symbols(
        &self,
        system: &mut System,
        input: &mut Input,
        sec: &Section,
        first: u64,
        out: &mut [Symbol],
    ) -> Result<usize, Error> {
        self.reader.symbols(system, input, sec, first, out)
    }

    pub fn target_note(
        &self,
        system: &mut System,
        input: &mut Input,
        out: &mut [u8],
    ) -> Option<usize> {
        let note_idx = match self.reader.find(system, input, Note::SECTION) {
            Ok(Some(idx)) => idx,
            _ => return None,
        };
        let sec = match self.reader.section(system, input, note_idx) {
            Ok(s) => s,
            Err(_) => return None,
        };
        let note = match self.reader.note(system, input, &sec, 0) {
            Ok(n) if n.is_target() => n,
            _ => return None,
        };
        let desc = note.description();
        let n = if desc.len() <= out.len() {
            desc.len()
        } else {
            out.len()
        };
        out[..n].copy_from_slice(&desc[..n]);
        Some(n)
    }
}
