// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::system::system::System;
use cap_common::text::number::align_up;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::error::Error;
use crate::flags::Flags;
use crate::header::Header;
use crate::note::Note;
use crate::relocation::Relocation;
use crate::section::Section;
use crate::section_type::SectionType;
use crate::segment::Segment;
use crate::strings::Strings;
use crate::symbol::Symbol;

const DECLARING: u32 = 0;
const FILLING: u32 = 1;
const FINISHED: u32 = 2;

pub struct Writer {
    base: u64,
    current: u32,
    end: u64,
    filled: u64,
    header: Header,
    sections: Store,
    segments: Store,
    stage: u32,
}

impl Writer {
    pub fn bytes(
        &mut self,
        system: &mut System,
        output: &mut Output,
        data: &[u8],
    ) -> Result<(), Error> {
        if self.stage != FILLING || self.current == 0 {
            return Err(Error::Layout);
        }
        let section = self.get(system, self.current)?;
        if self.filled + data.len() as u64 > section.size {
            return Err(Error::Size);
        }
        window(output.write(system, data))?;
        self.filled += data.len() as u64;
        Ok(())
    }

    pub fn discard(&mut self, system: &mut System) {
        if self.stage != FINISHED {
            self.stage = FINISHED;
            self.sections.finish(system);
            self.segments.finish(system);
        }
    }

    pub fn finish(&mut self, system: &mut System, output: &mut Output) -> Result<u64, Error> {
        if self.stage != FILLING {
            return Err(Error::Layout);
        }
        let count = self.sections.length() as u32;
        self.check_filled(system, count)?;
        self.pad(system, output, self.header.sections)?;
        let bits = self.header.bits;
        let mut bytes = [0u8; 64];
        let mut index = 0;
        while index < count {
            let mut section = self.get(system, index)?;
            if index == 0 {
                if self.header.section_count >= Header::EXTENDED {
                    section.size = self.header.section_count as u64;
                }
                if self.header.names >= Header::EXTENDED {
                    section.link = self.header.names;
                }
                if self.header.segment_count >= Header::PN_XNUM {
                    section.info = self.header.segment_count;
                }
            }
            let n = section.write(bits, &mut bytes)?;
            window(output.write(system, &bytes[..n]))?;
            index += 1;
        }
        self.stage = FINISHED;
        self.sections.finish(system);
        self.segments.finish(system);
        Ok(output.length() - self.base)
    }

    pub fn get(&mut self, system: &mut System, index: u32) -> Result<Section, Error> {
        if index as u64 >= self.sections.length() {
            return Err(Error::Layout);
        }
        let mut bytes = [0u8; 64];
        if let Err(e) = self.sections.get(system, index as u64, &mut bytes) {
            return Err(Error::Window(e));
        }
        Ok(Section::read(64, &bytes))
    }

    pub fn header(&mut self, system: &mut System, output: &mut Output) -> Result<(), Error> {
        if self.stage != DECLARING {
            return Err(Error::Layout);
        }
        let bits = self.header.bits;
        let count = self.sections.length() as u32;
        self.header.section_count = count;
        self.header.sections = align_up(self.end, if bits == 64 { 8 } else { 4 });
        self.header.segments = if self.header.segment_count == 0 {
            0
        } else {
            Header::size(bits) as u64
        };
        if count > 1 && (self.header.names == 0 || self.header.names >= count) {
            return Err(Error::Layout);
        }
        let mut bytes = [0u8; 64];
        let n = self.header.write(&mut bytes)?;
        self.base = output.length();
        window(output.write(system, &bytes[..n]))?;
        let mut index = 0;
        while index < self.header.segment_count {
            if let Err(e) = self.segments.get(system, index as u64, &mut bytes) {
                return Err(Error::Window(e));
            }
            let segment = Segment::read(64, &bytes);
            let n = segment.write(bits, &mut bytes)?;
            window(output.write(system, &bytes[..n]))?;
            index += 1;
        }
        self.stage = FILLING;
        Ok(())
    }

    pub fn length(&self) -> u64 {
        let bits = self.header.bits;
        align_up(self.end, if bits == 64 { 8 } else { 4 })
            + self.sections.length() * Section::size(bits) as u64
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        pages: u32,
        header: Header,
    ) -> Result<Writer, Error> {
        if header.bits != 32 && header.bits != 64 {
            return Err(Error::Format);
        }
        let mut sections = match Store::new(system, directory, 64, pages) {
            Ok(store) => store,
            Err(e) => return Err(Error::Window(e)),
        };
        let mut segments = match Store::new(system, directory, 56, pages) {
            Ok(store) => store,
            Err(e) => {
                sections.finish(system);
                return Err(Error::Window(e));
            }
        };
        let mut bytes = [0u8; 64];
        let null = Section::new(0, SectionType::Null, Flags::new(0), 0, 0);
        let mut result = null.write(64, &mut bytes);
        if result.is_ok()
            && let Err(e) = sections.add(system, &bytes)
        {
            result = Err(Error::Window(e));
        }
        let mut index = 0;
        while result.is_ok() && index < header.segment_count {
            if let Err(e) = segments.add(system, &[0u8; 56]) {
                result = Err(Error::Window(e));
            }
            index += 1;
        }
        if let Err(e) = result {
            sections.finish(system);
            segments.finish(system);
            return Err(e);
        }
        let end = Header::size(header.bits) as u64
            + header.segment_count as u64 * Segment::size(header.bits) as u64;
        Ok(Writer {
            base: 0,
            current: 0,
            end,
            filled: 0,
            header,
            sections,
            segments,
            stage: DECLARING,
        })
    }

    pub fn note(
        &mut self,
        system: &mut System,
        output: &mut Output,
        note: &Note,
    ) -> Result<(), Error> {
        let mut bytes = [0u8; 12 + 68 + 4096];
        let n = note.write(&mut bytes)?;
        self.bytes(system, output, &bytes[..n])
    }

    pub fn relocations(
        &mut self,
        system: &mut System,
        output: &mut Output,
        relocations: &[Relocation],
    ) -> Result<(), Error> {
        let mut bytes = [0u8; 24];
        let mut i = 0;
        while i < relocations.len() {
            let n = relocations[i].write(self.header.bits, &mut bytes)?;
            self.bytes(system, output, &bytes[..n])?;
            i += 1;
        }
        Ok(())
    }

    pub fn section(&mut self, system: &mut System, section: &Section) -> Result<u32, Error> {
        if self.stage != DECLARING || self.sections.length() >= u32::MAX as u64 {
            return Err(Error::Layout);
        }
        let mut placed = *section;
        if placed.offset == 0 {
            placed.offset = align_up(self.end, placed.align);
        } else if placed.offset < self.end {
            return Err(Error::Layout);
        }
        if placed.kind != SectionType::Nobits {
            self.end = placed.offset + placed.size;
        }
        let mut bytes = [0u8; 64];
        placed.write(self.header.bits, &mut bytes)?;
        placed.write(64, &mut bytes)?;
        match self.sections.add(system, &bytes) {
            Ok(index) => Ok(index as u32),
            Err(e) => Err(Error::Window(e)),
        }
    }

    pub fn segment(
        &mut self,
        system: &mut System,
        index: u32,
        segment: &Segment,
    ) -> Result<(), Error> {
        if self.stage != DECLARING || index >= self.header.segment_count {
            return Err(Error::Layout);
        }
        let mut bytes = [0u8; 56];
        segment.write(self.header.bits, &mut bytes)?;
        segment.write(64, &mut bytes)?;
        if let Err(e) = self.segments.set(system, index as u64, &bytes) {
            return Err(Error::Window(e));
        }
        Ok(())
    }

    pub fn start(
        &mut self,
        system: &mut System,
        output: &mut Output,
        index: u32,
    ) -> Result<(), Error> {
        if self.stage != FILLING || index <= self.current {
            return Err(Error::Layout);
        }
        self.check_filled(system, index)?;
        let section = self.get(system, index)?;
        if section.kind == SectionType::Nobits {
            return Err(Error::Layout);
        }
        self.pad(system, output, section.offset)?;
        self.current = index;
        self.filled = 0;
        Ok(())
    }

    pub fn strings(
        &mut self,
        system: &mut System,
        output: &mut Output,
        strings: &mut Strings,
    ) -> Result<(), Error> {
        let mut chunk = [0u8; 1024];
        let mut at = 0u64;
        while at < strings.length() {
            let n = strings.copy(system, at, &mut chunk)?;
            if n == 0 {
                return Err(Error::Truncated);
            }
            self.bytes(system, output, &chunk[..n])?;
            at += n as u64;
        }
        Ok(())
    }

    pub fn symbols(
        &mut self,
        system: &mut System,
        output: &mut Output,
        symbols: &[Symbol],
    ) -> Result<(), Error> {
        let mut bytes = [0u8; 24];
        let mut i = 0;
        while i < symbols.len() {
            let n = symbols[i].write(self.header.bits, &mut bytes)?;
            self.bytes(system, output, &bytes[..n])?;
            i += 1;
        }
        Ok(())
    }

    fn check_filled(&mut self, system: &mut System, index: u32) -> Result<(), Error> {
        if self.current != 0 {
            let section = self.get(system, self.current)?;
            if section.kind != SectionType::Nobits && self.filled != section.size {
                return Err(Error::Size);
            }
        }
        let mut skipped = self.current + 1;
        while skipped < index {
            let section = self.get(system, skipped)?;
            if section.kind != SectionType::Nobits && section.size != 0 {
                return Err(Error::Size);
            }
            skipped += 1;
        }
        Ok(())
    }

    fn pad(&mut self, system: &mut System, output: &mut Output, to: u64) -> Result<(), Error> {
        let zeros = [0u8; 256];
        let at = output.length() - self.base;
        if at > to {
            return Err(Error::Layout);
        }
        let mut left = to - at;
        while left > 0 {
            let n = if left < 256 { left as usize } else { 256 };
            window(output.write(system, &zeros[..n]))?;
            left -= n as u64;
        }
        Ok(())
    }
}

fn window(result: Result<(), cap_common::window::error::Error>) -> Result<(), Error> {
    match result {
        Ok(()) => Ok(()),
        Err(e) => Err(Error::Window(e)),
    }
}
