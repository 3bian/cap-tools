// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::window::store::Store;
use cap_common_elf::field::Field;
use cap_common_elf::flags::Flags;
use cap_common_elf::leb;
use cap_common_elf::relocation_type::RelocationType;
use cap_common_elf::section_type::SectionType;

use crate::assembler::{Assembler, Pass};
use crate::fault::Fault;
use crate::object::sections::Recorded;
use crate::syntax::statement::{Kind, Statement};

pub const FILES: usize = 4096;
pub const DIRECTORIES: usize = 64;
const ROW: usize = 32;

const STMT: u8 = 1;
const PROLOGUE: u8 = 2;
const EPILOGUE: u8 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Loc {
    pub file: u32,
    pub line: u32,
    pub column: u32,
    pub flags: u8,
    pub discriminator: u32,
}

#[derive(Clone, Copy)]
struct Row {
    section: usize,
    offset: u64,
    loc: Loc,
}

pub struct Lines {
    pub rows: Option<Store>,
    pub count: u64,
    pub current: Loc,
    pub pending: bool,
    pub files: [(u32, u32); FILES],
    pub file_count: usize,
    pub directories: [u32; DIRECTORIES],
    pub directory_count: usize,
}

impl Lines {
    pub fn restart(&mut self) {
        self.pending = false;
        self.current = Loc {
            file: 1,
            line: 1,
            column: 0,
            flags: STMT,
            discriminator: 0,
        };
    }

    pub fn new() -> Lines {
        Lines {
            rows: None,
            count: 0,
            current: Loc {
                file: 1,
                line: 1,
                column: 0,
                flags: STMT,
                discriminator: 0,
            },
            pending: false,
            files: [(0, u32::MAX); FILES],
            file_count: 0,
            directories: [0; DIRECTORIES],
            directory_count: 0,
        }
    }
}

fn window(e: cap_common::window::error::Error) -> Fault {
    Fault::bare(e.code().as_bytes(), &[b"a window failed"])
}

struct Sink {
    write: bool,
    size: u64,
}

impl Assembler {
    pub fn line_file(&mut self, s: &Statement) -> Result<(), Fault> {
        if s.count < 2 || s.operands[0].kind != Kind::Expr || s.operands[1].kind != Kind::Text {
            return Ok(());
        }
        let n = match self.constant(&s.operands[0].expr)? {
            Some(v) => v,
            None => return Err(Assembler::at(b"E002", &[b"expected a file number"], s)),
        };
        if n < 0 || n as usize >= FILES {
            return Err(Assembler::at(
                b"A002",
                &[b"a .file number is from 0 to 255"],
                s,
            ));
        }
        if n == 0 {
            return Ok(());
        }
        let first = s.operands[1];
        let mut name = first;
        let mut directory = 0u32;
        if s.count > 2 && s.operands[2].kind == Kind::Text {
            name = s.operands[2];
            let d = self.intern(&s.text[first.start..first.start + first.length])?;
            let mut k = 0;
            while k < self.lines.directory_count && self.lines.directories[k] != d {
                k += 1;
            }
            if k == self.lines.directory_count {
                if k == DIRECTORIES {
                    return Err(Assembler::at(b"A002", &[b"too many .file directories"], s));
                }
                self.lines.directories[k] = d;
                self.lines.directory_count += 1;
            }
            directory = k as u32 + 1;
        }
        let id = self.intern(&s.text[name.start..name.start + name.length])?;
        self.lines.files[n as usize] = (directory, id);
        if n as usize >= self.lines.file_count {
            self.lines.file_count = n as usize + 1;
        }
        Ok(())
    }

    fn line_file_named(&mut self, s: &Statement, name: &[u8]) -> Result<i64, Fault> {
        let id = self.intern(name)?;
        let mut n = 1;
        while n < self.lines.file_count {
            if self.lines.files[n] == (0, id) {
                return Ok(n as i64);
            }
            n += 1;
        }
        let mut n = if self.lines.file_count < 1 {
            1
        } else {
            self.lines.file_count
        };
        while n < FILES && self.lines.files[n].1 != u32::MAX {
            n += 1;
        }
        if n == FILES {
            return Err(Assembler::at(
                b"A002",
                &[b"more than 4095 files in .loc"],
                s,
            ));
        }
        self.lines.files[n] = (0, id);
        self.lines.file_count = n + 1;
        Ok(n as i64)
    }

    pub fn line_loc(&mut self, s: &Statement) -> Result<(), Fault> {
        let mut numbers = [0i64; 3];
        let mut count = 0;
        let mut loc = self.lines.current;
        loc.flags &= STMT;
        loc.discriminator = 0;
        let mut i = 0;
        if s.count > 0 && s.operands[0].kind == Kind::Text {
            let o = s.operands[0];
            let mut name = [0u8; 1024];
            let n = if o.length > 1024 { 1024 } else { o.length };
            name[..n].copy_from_slice(&s.text[o.start..o.start + n]);
            numbers[0] = self.line_file_named(s, &name[..n])?;
            count = 1;
            i = 1;
        }
        while i < s.count {
            let o = s.operands[i];
            if o.kind != Kind::Expr {
                return Err(Assembler::at(
                    b"E002",
                    &[b"expected (.loc FILE LINE [COLUMN] ...)"],
                    s,
                ));
            }
            if o.expr.is_name() {
                let mut word = [0u8; 16];
                let n = self.text(o.expr.plus, &mut word);
                let w = &word[..n];
                if w == b"prologue_end" {
                    loc.flags |= PROLOGUE;
                } else if w == b"epilogue_begin" {
                    loc.flags |= EPILOGUE;
                } else if w == b"basic_block" {
                } else if (w == b"is_stmt" || w == b"isa" || w == b"discriminator" || w == b"view")
                    && i + 1 < s.count
                {
                    i += 1;
                    let value = if w == b"view" {
                        0
                    } else {
                        match self.constant(&s.operands[i].expr)? {
                            Some(v) => v,
                            None => return Err(Assembler::at(b"E002", &[b"expected a number"], s)),
                        }
                    };
                    if w == b"is_stmt" {
                        if value == 0 {
                            loc.flags &= !STMT;
                        } else {
                            loc.flags |= STMT;
                        }
                    } else if w == b"discriminator" {
                        loc.discriminator = value as u32;
                    }
                } else {
                    return Err(Assembler::at(b"E002", &[b"unknown .loc option"], s));
                }
            } else {
                let v = match self.constant(&o.expr)? {
                    Some(v) => v,
                    None => return Err(Assembler::at(b"E002", &[b"expected a number"], s)),
                };
                if count == 3 || v < 0 || v > u32::MAX as i64 {
                    return Err(Assembler::at(
                        b"A002",
                        &[b"a .loc number is out of range"],
                        s,
                    ));
                }
                numbers[count] = v;
                count += 1;
            }
            i += 1;
        }
        if count < 2 {
            return Err(Assembler::at(
                b"E002",
                &[b"expected (.loc FILE LINE [COLUMN] ...)"],
                s,
            ));
        }
        let file = numbers[0] as usize;
        if self.stage == Pass::Encode && (file >= FILES || self.lines.files[file].1 == u32::MAX) {
            return Err(Assembler::at(
                b"A002",
                &[b".loc names a file number no .file gave"],
                s,
            ));
        }
        if self.lines.pending {
            self.line_row()?;
        }
        loc.file = numbers[0] as u32;
        loc.line = numbers[1] as u32;
        loc.column = if count > 2 { numbers[2] as u32 } else { 0 };
        self.lines.current = loc;
        self.lines.pending = true;
        Ok(())
    }

    pub fn line_row(&mut self) -> Result<(), Fault> {
        self.lines.pending = false;
        if self.stage != Pass::Encode {
            return Ok(());
        }
        let current = match self.sections.current {
            Some(c) => c,
            None => return Ok(()),
        };
        let (section, offset) = self.sections.here(&mut self.system, current)?;
        self.line_record(section, offset)
    }

    pub fn line_record(&mut self, section: usize, offset: u64) -> Result<(), Fault> {
        self.lines.pending = false;
        if self.lines.current.line == 0 {
            self.lines.current.flags &= STMT;
            self.lines.current.discriminator = 0;
            return Ok(());
        }
        if self.lines.rows.is_none() {
            let d = self.directory;
            let dn = self.directory_length;
            match Store::new(&mut self.system, &d[..dn], ROW, self.pages) {
                Ok(s) => self.lines.rows = Some(s),
                Err(e) => return Err(window(e)),
            }
        }
        let l = self.lines.current;
        let mut b = [0u8; ROW];
        Field::put32(&mut b, 0, section as u32);
        Field::put64(&mut b, 4, offset);
        Field::put32(&mut b, 12, l.file);
        Field::put32(&mut b, 16, l.line);
        Field::put32(&mut b, 20, l.column);
        b[24] = l.flags;
        Field::put32(&mut b, 25, l.discriminator);
        if let Some(store) = &mut self.lines.rows
            && let Err(e) = store.add(&mut self.system, &b)
        {
            return Err(window(e));
        }
        self.lines.count += 1;
        self.lines.current.flags &= STMT;
        self.lines.current.discriminator = 0;
        Ok(())
    }

    fn line_get(&mut self, k: u64) -> Result<Row, Fault> {
        let mut b = [0u8; ROW];
        if let Some(store) = &mut self.lines.rows
            && let Err(e) = store.get(&mut self.system, k, &mut b)
        {
            return Err(window(e));
        }
        let section = Field::get32(&b, 0) as usize;
        let offset = Field::get64(&b, 4);
        let file = Field::get32(&b, 12);
        let line = Field::get32(&b, 16);
        let column = Field::get32(&b, 20);
        let discriminator = Field::get32(&b, 25);
        Ok(Row {
            section,
            offset,
            loc: Loc {
                file,
                line,
                column,
                flags: b[24],
                discriminator,
            },
        })
    }

    fn line_put(&mut self, sink: &mut Sink, data: &[u8]) -> Result<(), Fault> {
        if sink.write {
            self.emit(data, data.len() as u64)?;
        }
        sink.size += data.len() as u64;
        Ok(())
    }

    fn line_uleb(&mut self, sink: &mut Sink, v: u64) -> Result<(), Fault> {
        let mut b = [0u8; leb::MOST];
        let n = leb::write_unsigned(v, &mut b);
        self.line_put(sink, &b[..n])
    }

    fn line_sleb(&mut self, sink: &mut Sink, v: i64) -> Result<(), Fault> {
        let mut b = [0u8; leb::MOST];
        let n = leb::write_signed(v, &mut b);
        self.line_put(sink, &b[..n])
    }

    fn line_word(
        &mut self,
        sink: &mut Sink,
        width: usize,
        target: Option<usize>,
        addend: i64,
    ) -> Result<(), Fault> {
        let mut b = [0u8; 8];
        if let Some(t) = target {
            if sink.write {
                let current = self.current()?;
                let r = Recorded {
                    offset: self.sections.get(&mut self.system, current)?.offset,
                    target: t as u32,
                    section: true,
                    kind: if width == 8 {
                        RelocationType::Word64
                    } else {
                        RelocationType::Word32
                    },
                    addend,
                };
                self.sections.relocate(&mut self.system, current, &r)?;
            }
        } else {
            b.copy_from_slice(&(addend as u64).to_le_bytes());
        }
        self.line_put(sink, &b[..width])
    }

    fn line_name(&mut self, sink: &mut Sink, id: u32) -> Result<(), Fault> {
        let mut t = [0u8; 1024];
        let n = self.text(id, &mut t);
        self.line_put(sink, &t[..n])?;
        self.line_put(sink, &[0])
    }

    fn line_header(&mut self, sink: &mut Sink) -> Result<(), Fault> {
        self.line_put(
            sink,
            &[1, 1, 1, 0xfb, 14, 13, 0, 1, 1, 1, 1, 0, 0, 0, 1, 0, 0, 1],
        )?;
        let mut k = 0;
        while k < self.lines.directory_count {
            let d = self.lines.directories[k];
            self.line_name(sink, d)?;
            k += 1;
        }
        self.line_put(sink, &[0])?;
        let mut f = 1;
        while f < self.lines.file_count {
            let (directory, name) = self.lines.files[f];
            if name == u32::MAX {
                self.line_put(sink, b"<none>\0")?;
                self.line_put(sink, &[0, 0, 0])?;
            } else {
                self.line_name(sink, name)?;
                self.line_uleb(sink, directory as u64)?;
                self.line_put(sink, &[0, 0])?;
            }
            f += 1;
        }
        self.line_put(sink, &[0])
    }

    fn line_program(&mut self, sink: &mut Sink) -> Result<(), Fault> {
        let width = (self.bits() / 8) as usize;
        let mut p = 0;
        while p < self.sections.count {
            let sp = self.sections.get(&mut self.system, p)?;
            if sp.parent == p {
                let end = sp.total;
                let mut open = false;
                let mut last = 0u64;
                let mut state = Loc {
                    file: 1,
                    line: 1,
                    column: 0,
                    flags: STMT,
                    discriminator: 0,
                };
                let mut k = 0;
                while k < self.lines.count {
                    let r = self.line_get(k)?;
                    k += 1;
                    if r.section != p {
                        continue;
                    }
                    if open && r.offset < last {
                        self.line_end(sink, width, p, end)?;
                        open = false;
                    }
                    if !open {
                        state = Loc {
                            file: 1,
                            line: 1,
                            column: 0,
                            flags: STMT,
                            discriminator: 0,
                        };
                        open = true;
                    }
                    self.line_put(sink, &[0, width as u8 + 1, 2])?;
                    self.line_word(sink, width, Some(p), r.offset as i64)?;
                    if r.loc.file != state.file {
                        self.line_put(sink, &[4])?;
                        self.line_uleb(sink, r.loc.file as u64)?;
                    }
                    if r.loc.column != state.column {
                        self.line_put(sink, &[5])?;
                        self.line_uleb(sink, r.loc.column as u64)?;
                    }
                    if r.loc.line != state.line {
                        self.line_put(sink, &[3])?;
                        self.line_sleb(sink, r.loc.line as i64 - state.line as i64)?;
                    }
                    if (r.loc.flags & STMT) != (state.flags & STMT) {
                        self.line_put(sink, &[6])?;
                    }
                    if r.loc.flags & PROLOGUE != 0 {
                        self.line_put(sink, &[10])?;
                    }
                    if r.loc.flags & EPILOGUE != 0 {
                        self.line_put(sink, &[11])?;
                    }
                    if r.loc.discriminator != 0 {
                        let mut b = [0u8; leb::MOST];
                        let n = leb::write_unsigned(r.loc.discriminator as u64, &mut b);
                        self.line_put(sink, &[0])?;
                        self.line_uleb(sink, n as u64 + 1)?;
                        self.line_put(sink, &[4])?;
                        self.line_put(sink, &b[..n])?;
                    }
                    self.line_put(sink, &[1])?;
                    state = r.loc;
                    last = r.offset;
                }
                if open {
                    self.line_end(sink, width, p, end)?;
                }
            }
            p += 1;
        }
        Ok(())
    }

    fn line_end(&mut self, sink: &mut Sink, width: usize, p: usize, end: u64) -> Result<(), Fault> {
        self.line_put(sink, &[0, width as u8 + 1, 2])?;
        self.line_word(sink, width, Some(p), end as i64)?;
        self.line_put(sink, &[0, 1, 1])
    }

    fn debug_section(&mut self, name: &[u8]) -> Result<usize, Fault> {
        let i = self
            .sections
            .add(&mut self.system, name, Flags::new(0), SectionType::Progbits)?;
        let d = self.directory;
        let dn = self.directory_length;
        self.sections.open(&mut self.system, &d[..dn], self.pages)?;
        self.sections.current = Some(i);
        Ok(i)
    }

    pub fn debug_lines(&mut self) -> Result<(), Fault> {
        if self.lines.pending {
            self.line_row()?;
        }
        if self.lines.count == 0 {
            return Ok(());
        }
        let mut only: Option<usize> = None;
        let mut several = false;
        let mut k = 0;
        while k < self.lines.count {
            let r = self.line_get(k)?;
            match only {
                None => only = Some(r.section),
                Some(o) if o != r.section => several = true,
                _ => {}
            }
            k += 1;
        }
        let unit = self
            .sections
            .find(&mut self.system, b".debug_info")?
            .is_none();
        let line = self.debug_section(b".debug_line")?;
        let mut count = Sink {
            write: false,
            size: 0,
        };
        self.line_header(&mut count)?;
        let header = count.size;
        self.line_program(&mut count)?;
        let total = count.size;
        let mut sink = Sink {
            write: true,
            size: 0,
        };
        self.line_word(&mut sink, 4, None, (2 + 4 + total) as i64)?;
        self.line_put(&mut sink, &[4, 0])?;
        self.line_word(&mut sink, 4, None, header as i64)?;
        self.line_header(&mut sink)?;
        self.line_program(&mut sink)?;
        if unit {
            let range = match only {
                Some(o) if !several => Some(o),
                _ => None,
            };
            let abbrev = self.debug_section(b".debug_abbrev")?;
            let mut a = Sink {
                write: true,
                size: 0,
            };
            self.line_put(&mut a, &[1, 0x11, 0, 0x10, 0x17])?;
            if range.is_some() {
                self.line_put(&mut a, &[0x11, 0x01, 0x12, 0x06])?;
            }
            self.line_put(&mut a, &[0x03, 0x08, 0x25, 0x08, 0x13, 0x05, 0, 0, 0])?;
            self.debug_section(b".debug_info")?;
            let width = (self.bits() / 8) as usize;
            let mut die = Sink {
                write: false,
                size: 0,
            };
            self.unit_die(&mut die, width, line, range)?;
            let mut info = Sink {
                write: true,
                size: 0,
            };
            self.line_word(&mut info, 4, None, (2 + 4 + 1 + die.size) as i64)?;
            self.line_put(&mut info, &[4, 0])?;
            self.line_word(&mut info, 4, Some(abbrev), 0)?;
            self.line_put(&mut info, &[width as u8])?;
            self.unit_die(&mut info, width, line, range)?;
        }
        if self.sections.end(&mut self.system)? {
            return Err(Fault::bare(b"A002", &[b"the debug sections moved code"]));
        }
        Ok(())
    }

    fn unit_die(
        &mut self,
        sink: &mut Sink,
        width: usize,
        line: usize,
        range: Option<usize>,
    ) -> Result<(), Fault> {
        self.line_put(sink, &[1])?;
        self.line_word(sink, 4, Some(line), 0)?;
        if let Some(r) = range {
            let size = self.sections.get(&mut self.system, r)?.total;
            self.line_word(sink, width, Some(r), 0)?;
            self.line_word(sink, 4, None, size as i64)?;
        }
        let mut f = 1;
        while f < self.lines.file_count && self.lines.files[f].1 == u32::MAX {
            f += 1;
        }
        if f < self.lines.file_count {
            let name = self.lines.files[f].1;
            self.line_name(sink, name)?;
        } else {
            self.line_put(sink, &[0])?;
        }
        self.line_put(sink, b"cap-as\0")?;
        self.line_put(sink, &[0x01, 0x80])
    }
}
