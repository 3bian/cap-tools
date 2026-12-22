// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::writer::Writer;
use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::facts::Facts;
use crate::problem::{Problem, facts, window};
use cap_common::text::field::Field;

pub const SOURCES: usize = 16;
pub const PATH: usize = 1024;
const SPAN: usize = 24;
const PAGES: u32 = 4;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub length: u64,
    pub kind: Datum,
    pub synthetic: bool,
}

pub struct Sources {
    paths: [[u8; PATH]; SOURCES],
    path_lengths: [usize; SOURCES],
    pub count: usize,
    parsed: [bool; SOURCES],
    bases: [u64; SOURCES],
    pub lengths: [u64; SOURCES],
    spans: Store,
}

impl Sources {
    pub fn new(system: &mut System, directory: &[u8]) -> Result<Sources, Problem> {
        let spans = match Store::new(system, directory, SPAN, PAGES) {
            Ok(s) => s,
            Err(e) => return Err(window(e)),
        };
        Ok(Sources {
            paths: [[0; PATH]; SOURCES],
            path_lengths: [0; SOURCES],
            count: 0,
            parsed: [false; SOURCES],
            bases: [0; SOURCES],
            lengths: [0; SOURCES],
            spans,
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.spans.finish(system);
    }

    pub fn parsed(&self, unit: usize) -> bool {
        self.parsed[unit]
    }

    pub fn register(&mut self, system: &mut System, path: &[u8]) -> Result<usize, Problem> {
        if self.count == SOURCES || path.len() > PATH {
            return Err(Problem::new(
                b"C006",
                &[b"too many files (16), or a path too long"],
            ));
        }
        let unit = self.count;
        self.paths[unit][..path.len()].copy_from_slice(path);
        self.path_lengths[unit] = path.len();
        self.bases[unit] = self.spans.length();
        self.count += 1;
        let file = match self.open(system, unit) {
            Ok(f) => f,
            Err(p) => {
                self.count -= 1;
                return Err(Problem::new(
                    b"Q004",
                    &[b"the fix names `", path, b"`, which cannot be opened"],
                )
                .with(p));
            }
        };
        let mut input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(window(e));
            }
        };
        let mut buffer = [0u8; 4096];
        let mut length = 0u64;
        loop {
            match input.history(system, length, length + 4096, &mut buffer) {
                Ok(0) => break,
                Ok(n) => length += n as u64,
                Err(e) => {
                    input.finish();
                    system.close(file);
                    return Err(window(e));
                }
            }
        }
        input.finish();
        system.close(file);
        self.lengths[unit] = length;
        Ok(unit)
    }

    pub fn path(&self, unit: usize) -> &[u8] {
        &self.paths[unit][..self.path_lengths[unit]]
    }

    pub fn find(&self, path: &[u8]) -> Option<usize> {
        let mut i = 0;
        while i < self.count {
            if self.path(i) == path {
                return Some(i);
            }
            i += 1;
        }
        None
    }

    pub fn span(
        &mut self,
        system: &mut System,
        unit: usize,
        id: u64,
    ) -> Result<Option<Span>, Problem> {
        if unit >= self.count {
            return Ok(None);
        }
        let end = if unit + 1 < self.count {
            self.bases[unit + 1]
        } else {
            self.spans.length()
        };
        let index = self.bases[unit] + id;
        if index >= end {
            return Ok(None);
        }
        let mut b = [0u8; SPAN];
        if let Err(e) = self.spans.get(system, index, &mut b) {
            return Err(window(e));
        }
        if b[17] == 0 {
            return Ok(None);
        }
        Ok(Some(Span {
            start: Field::get64(&b, 0),
            length: Field::get64(&b, 8),
            kind: Datum::from_number(b[16]),
            synthetic: b[18] != 0,
        }))
    }

    pub fn open(&self, system: &mut System, unit: usize) -> Result<File, Problem> {
        match system.open(self.path(unit), Access::Read) {
            Ok(f) => Ok(f),
            Err(_) => Err(Problem::new(
                b"C006",
                &[b"cannot open `", self.path(unit), b"`"],
            )),
        }
    }

    pub fn load(
        &mut self,
        system: &mut System,
        facts: &mut Facts,
        path: &[u8],
    ) -> Result<usize, Problem> {
        if self.count == SOURCES || path.len() > PATH {
            return Err(Problem::new(
                b"C006",
                &[b"too many sources (16), or a path too long"],
            ));
        }
        let unit = self.count;
        self.paths[unit][..path.len()].copy_from_slice(path);
        self.path_lengths[unit] = path.len();
        self.bases[unit] = self.spans.length();
        self.count += 1;
        let file = self.open(system, unit)?;
        let temporary = match system.open(facts.directory(), Access::Temporary) {
            Ok(f) => f,
            Err(_) => {
                system.close(file);
                return Err(Problem::system());
            }
        };
        let result = self.read(system, facts, unit, file, temporary);
        system.close(file);
        let result = match result {
            Ok(()) => facts.read_file(system, temporary),
            Err(p) => Err(p),
        };
        system.close(temporary);
        result?;
        self.parsed[unit] = true;
        Ok(unit)
    }

    fn read(
        &mut self,
        system: &mut System,
        facts: &Facts,
        unit: usize,
        file: File,
        temporary: File,
    ) -> Result<(), Problem> {
        let input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => return Err(window(e)),
        };
        let mut reader = Lisp::new(input, unit as u32, Limits::new());
        let mut nodes = match Nodes::new(system, facts.directory(), PAGES) {
            Ok(n) => n,
            Err(e) => return Err(Problem::lisp(e)),
        };
        let output = match Output::new(system, temporary, PAGES) {
            Ok(o) => o,
            Err(e) => return Err(window(e)),
        };
        let mut writer = match Writer::new(system, facts.directory(), output) {
            Ok(w) => w,
            Err(e) => return Err(facts_problem(e)),
        };
        let result = self.forms(system, &mut reader, &mut nodes, &mut writer, unit);
        nodes.finish(system);
        reader.input.finish();
        result?;
        let length = reader.position.offset;
        self.lengths[unit] = length;
        let path_length = self.path_lengths[unit];
        let mut path = [0u8; PATH];
        path[..path_length].copy_from_slice(&self.paths[unit][..path_length]);
        if let Err(e) = writer.file(
            system,
            unit as u64,
            &path[..path_length],
            length,
            reader.digest.finish(),
        ) {
            return Err(facts_problem(e));
        }
        match writer.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(facts_problem(e)),
        }
    }

    fn forms(
        &mut self,
        system: &mut System,
        reader: &mut Lisp,
        nodes: &mut Nodes,
        writer: &mut Writer,
        unit: usize,
    ) -> Result<(), Problem> {
        loop {
            let more = match reader.run(system, nodes) {
                Ok(m) => m,
                Err(e) => {
                    let mut p = Problem::lisp(e);
                    p.source = Some((unit, reader.at, 0));
                    return Err(p);
                }
            };
            if let Err(e) = writer.form(system, nodes, unit as u64, unit as u64) {
                return Err(facts_problem(e));
            }
            let mut i = 0;
            while i < nodes.length() {
                let node = match nodes.get(system, i) {
                    Ok(n) => n,
                    Err(e) => return Err(Problem::lisp(e)),
                };
                self.set(
                    system,
                    unit,
                    node.id,
                    node.start.offset,
                    node.length,
                    node.kind,
                    node.synthetic,
                )?;
                i += 1;
            }
            if !more {
                return Ok(());
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn set(
        &mut self,
        system: &mut System,
        unit: usize,
        id: u64,
        start: u64,
        length: u64,
        kind: Datum,
        synthetic: bool,
    ) -> Result<(), Problem> {
        let index = self.bases[unit] + id;
        let empty = [0u8; SPAN];
        while self.spans.length() <= index {
            if let Err(e) = self.spans.add(system, &empty) {
                return Err(window(e));
            }
        }
        let mut b = [0u8; SPAN];
        Field::put64(&mut b, 0, start);
        Field::put64(&mut b, 8, length);
        b[16] = kind.number();
        b[17] = 1;
        b[18] = synthetic as u8;
        match self.spans.set(system, index, &b) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }
}

fn facts_problem(e: cap_common::facts::error::Error) -> Problem {
    facts(e)
}
