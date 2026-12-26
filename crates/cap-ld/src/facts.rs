// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::reader::Reader as FactReader;
use cap_common::facts::writer::Writer;
use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::access::Access;
use cap_common::window::input::Input;
use cap_common::window::output::Output;

use crate::linker::{Linker, NAME, NONE, Stop};
use crate::options::{FACTS, INSN, PATH};

const TEXT: usize = 1024;

struct Insn {
    unit: u64,
    node: u64,
    object: [u8; TEXT],
    object_length: usize,
    section: [u8; NAME],
    section_length: usize,
    offset: u64,
}

impl Linker {
    pub fn write_facts(&mut self) -> Result<(), Stop> {
        let mut path = [0u8; PATH];
        let mut n = 0;
        let mut found = false;
        let mut e = 0;
        while e < self.options.list.length() {
            let entry = match self.options.get(&mut self.system, e) {
                Some(x) => x,
                None => return Err(self.window()),
            };
            e += 1;
            if entry.kind == FACTS {
                n = self
                    .options
                    .copy(&mut self.system, entry.name, entry.name_length, &mut path);
                found = true;
            }
        }
        if !found {
            return Ok(());
        }
        let file = match self.system.open(&path[..n], Access::Write) {
            Ok(f) => f,
            Err(_) => {
                self.error(b"C006", &[b"cannot write `", &path[..n], b"`"]);
                return Err(Stop);
            }
        };
        let output = match Output::new(&mut self.system, file, self.pages) {
            Ok(o) => o,
            Err(_) => return Err(self.window()),
        };
        let dir = self.dir();
        let mut writer = match Writer::new(&mut self.system, &dir[..self.directory_length], output)
        {
            Ok(w) => w,
            Err(_) => return Err(self.window()),
        };
        let result = self.facts_into(&mut writer);
        let finished = writer.finish(&mut self.system).is_ok();
        self.system.close(file);
        if result.is_ok() && !finished {
            return Err(self.window());
        }
        result
    }

    fn facts_into(&mut self, writer: &mut Writer) -> Result<(), Stop> {
        let mut pass = 0;
        while pass < 2 {
            let mut e = 0;
            while e < self.options.list.length() {
                let entry = match self.options.get(&mut self.system, e) {
                    Some(x) => x,
                    None => return Err(self.window()),
                };
                e += 1;
                if entry.kind != INSN {
                    continue;
                }
                let mut path = [0u8; PATH];
                let n =
                    self.options
                        .copy(&mut self.system, entry.name, entry.name_length, &mut path);
                self.stream(&path[..n], writer, pass == 1)?;
            }
            pass += 1;
        }
        if self.cheriot() {
            self.emit_cheriot_facts(writer)?;
        }
        Ok(())
    }

    fn emit_cheriot_facts(&mut self, writer: &mut Writer) -> Result<(), Stop> {
        let sec_count = self.sections.length() as u32;
        let mut s = 0u32;
        while s < sec_count {
            let sec = self.section(s)?;
            if sec.size > 0 {
                let mut name = [0u8; NAME];
                let n = self.section_name(s, &mut name);
                if n > 0 {
                    let ok = writer.row(&mut self.system, b"section_digest").is_ok()
                        && writer.u64(0).is_ok()
                        && writer.sym(b"post-link").is_ok()
                        && writer.str(&name[..n]).is_ok()
                        && writer.u64(sec.size).is_ok()
                        && writer.str(b"linked").is_ok()
                        && writer.end(&mut self.system).is_ok();
                    if !ok {
                        return Err(self.window());
                    }
                }
            }
            s += 1;
        }
        Ok(())
    }

    fn stream(&mut self, path: &[u8], writer: &mut Writer, rows: bool) -> Result<(), Stop> {
        let file = match self.system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => {
                self.error(b"C006", &[b"cannot read `", path, b"`"]);
                return Err(Stop);
            }
        };
        let input = match Input::new(&mut self.system, file, None, self.pages) {
            Ok(i) => i,
            Err(_) => return Err(self.window()),
        };
        let dir = self.dir();
        let nodes = match Nodes::new(&mut self.system, &dir[..self.directory_length], self.pages) {
            Ok(n) => n,
            Err(_) => return Err(self.window()),
        };
        let mut reader = FactReader::new(Lisp::new(input, 0, Limits::new()), nodes);
        let result = if rows {
            self.insn_rows(&mut reader, writer)
        } else {
            match writer.merge(&mut self.system, &mut reader) {
                Ok(()) => Ok(()),
                Err(_) => Err(Stop),
            }
        };
        reader.nodes.finish(&mut self.system);
        reader.lisp.input.finish();
        self.system.close(file);
        if result.is_err() {
            self.error(
                b"C006",
                &[b"`", path, b"` is not a fact stream with valid `insn` rows"],
            );
        }
        result
    }

    fn insn_rows(&mut self, reader: &mut FactReader, writer: &mut Writer) -> Result<(), Stop> {
        loop {
            let schema = match reader.facts(&mut self.system) {
                Ok(Some(s)) => s,
                Ok(None) => return Ok(()),
                Err(_) => return Err(Stop),
            };
            if schema {
                continue;
            }
            let root = node(self, reader, 0)?;
            let head = node(self, reader, root.first)?;
            let name = node(self, reader, head.next)?;
            let is_insn = match reader.nodes.is(&mut self.system, &name, b"insn") {
                Ok(b) => b,
                Err(_) => return Err(Stop),
            };
            if !is_insn {
                continue;
            }
            let mut at = name.next;
            while at != NO_NODE {
                let row = node(self, reader, at)?;
                at = row.next;
                let insn = self.insn(reader, &row)?;
                if let Some(address) = self.address_of(&insn)? {
                    let ok = writer.row(&mut self.system, b"addr_of").is_ok()
                        && writer.u64(insn.unit).is_ok()
                        && writer.u64(insn.node).is_ok()
                        && writer.u64(address).is_ok()
                        && writer.end(&mut self.system).is_ok();
                    if !ok {
                        return Err(self.window());
                    }
                }
            }
        }
    }

    fn insn(&mut self, reader: &mut FactReader, row: &Node) -> Result<Insn, Stop> {
        let mut insn = Insn {
            unit: 0,
            node: 0,
            object: [0; TEXT],
            object_length: 0,
            section: [0; NAME],
            section_length: 0,
            offset: 0,
        };
        let mut at = row.first;
        let mut column = 0;
        while at != NO_NODE {
            let v = node(self, reader, at)?;
            at = v.next;
            match column {
                0 => insn.unit = v.value as u64,
                1 => insn.node = v.value as u64,
                2 => insn.object_length = text(self, reader, &v, &mut insn.object)?,
                3 => insn.section_length = text(self, reader, &v, &mut insn.section)?,
                _ => insn.offset = v.value as u64,
            }
            column += 1;
        }
        Ok(insn)
    }

    fn address_of(&mut self, insn: &Insn) -> Result<Option<u64>, Stop> {
        let object = &insn.object[..insn.object_length];
        let section = &insn.section[..insn.section_length];
        let count = self.objects.length() as u32;
        let mut i = 0;
        while i < count {
            let o = self.object(i)?;
            i += 1;
            let mut name = [0u8; TEXT];
            let n = self.object_name(&o, &mut name);
            if &name[..n] != object {
                continue;
            }
            let reader = self.reader(&o)?;
            let names = self.elf_section(&o, &reader, o.names)?;
            let mut k = 1;
            while k < o.section_count {
                let s = self.elf_section(&o, &reader, k)?;
                let mut sn = [0u8; NAME];
                let l = self.elf_name(&o, &reader, &names, s.name, &mut sn)?;
                if &sn[..l] == section {
                    let part = o.parts as u32 + k;
                    if self.part(part)?.output == NONE {
                        return Ok(None);
                    }
                    return Ok(Some(self.relaxed_place(part, insn.offset)?));
                }
                k += 1;
            }
        }
        Ok(None)
    }
}

fn node(linker: &mut Linker, reader: &mut FactReader, index: u32) -> Result<Node, Stop> {
    match reader.nodes.get(&mut linker.system, index) {
        Ok(n) => Ok(n),
        Err(_) => Err(Stop),
    }
}

fn text(
    linker: &mut Linker,
    reader: &mut FactReader,
    v: &Node,
    out: &mut [u8],
) -> Result<usize, Stop> {
    if v.kind != Datum::Text || v.text_length as usize > out.len() {
        return Err(Stop);
    }
    match reader.nodes.text(&mut linker.system, v, out) {
        Ok(n) => Ok(n),
        Err(_) => Err(Stop),
    }
}
