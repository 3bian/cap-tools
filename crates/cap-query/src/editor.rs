// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod edit;

mod apply;

use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::text::field::Field;
use cap_common::window::store::Store;

pub use crate::editor::edit::Edit;
use crate::facts::Facts;
use crate::problem::{Problem, window};
use crate::sources::Sources;

const DEPTH: usize = 256;
const EDIT: usize = 48;
const KEY: usize = 32;
const PAGES: u32 = 4;
const PIECE: usize = 24;
const REGION: usize = 24;

pub struct Editor {
    edits: Store,
    pieces: Store,
    literal: Bytes,
    pub regions: Store,
}

impl Editor {
    pub fn add(
        &mut self,
        system: &mut System,
        unit: usize,
        start: u64,
        end: u64,
        first: u64,
    ) -> Result<(), Problem> {
        let mut e = [0u8; EDIT];
        Field::put64(&mut e, 0, unit as u64);
        Field::put64(&mut e, 8, start);
        Field::put64(&mut e, 16, end);
        Field::put64(&mut e, 24, first);
        Field::put64(&mut e, 32, self.pieces.length() - first);
        Field::put64(&mut e, 40, self.edits.length());
        append(system, &mut self.edits, &e)?;
        Ok(())
    }

    pub fn commit(
        system: &mut System,
        sources: &Sources,
        unit: usize,
        temporary: File,
    ) -> Result<(), Problem> {
        let target = match system.open(sources.path(unit), Access::Write) {
            Ok(f) => f,
            Err(_) => {
                system.close(temporary);
                return Err(Problem::new(
                    b"C006",
                    &[b"cannot write `", sources.path(unit), b"`"],
                ));
            }
        };
        let result = Editor::replace(system, temporary, target);
        system.close(target);
        system.close(temporary);
        result
    }

    pub fn edit(&mut self, system: &mut System, index: u64) -> Result<Edit, Problem> {
        let mut e = [0u8; EDIT];
        get(system, &mut self.edits, index, &mut e)?;
        Ok(Edit {
            unit: Field::get64(&e, 0),
            start: Field::get64(&e, 8),
            end: Field::get64(&e, 16),
            first: Field::get64(&e, 24),
            count: Field::get64(&e, 32),
            seq: Field::get64(&e, 40),
        })
    }

    pub fn finish(&mut self, system: &mut System) {
        self.edits.finish(system);
        self.pieces.finish(system);
        self.literal.finish(system);
        self.regions.finish(system);
    }

    pub fn length(&self) -> u64 {
        self.edits.length()
    }

    pub fn literal(&mut self, system: &mut System, bytes: &[u8]) -> Result<(), Problem> {
        let at = match self.literal.add(system, bytes) {
            Ok(a) => a,
            Err(e) => return Err(window(e)),
        };
        let mut p = [0u8; PIECE];
        Field::put64(&mut p, 0, 0);
        Field::put64(&mut p, 8, at);
        Field::put64(&mut p, 16, bytes.len() as u64);
        append(system, &mut self.pieces, &p)?;
        Ok(())
    }

    pub fn mark(&self) -> u64 {
        self.pieces.length()
    }

    pub fn new(system: &mut System, directory: &[u8]) -> Result<Editor, Problem> {
        let literal = match Bytes::new(system, directory, PAGES) {
            Ok(b) => b,
            Err(e) => return Err(window(e)),
        };
        Ok(Editor {
            edits: store(system, directory, EDIT)?,
            pieces: store(system, directory, PIECE)?,
            literal,
            regions: store(system, directory, REGION)?,
        })
    }

    pub fn prepare(
        &mut self,
        system: &mut System,
        facts: &mut Facts,
        sources: &Sources,
        unit: usize,
        lisp: bool,
    ) -> Result<Option<File>, Problem> {
        let mut keys = self.sorted(system, facts, unit)?;
        let result = self.prepare_sorted(system, facts, sources, unit, lisp, &mut keys);
        keys.finish(system);
        result
    }

    pub fn region(&mut self, system: &mut System, index: u64) -> Result<(u64, u64, u64), Problem> {
        let mut r = [0u8; REGION];
        get(system, &mut self.regions, index, &mut r)?;
        Ok((
            Field::get64(&r, 0),
            Field::get64(&r, 8),
            Field::get64(&r, 16),
        ))
    }

    pub fn source(&mut self, system: &mut System, start: u64, end: u64) -> Result<(), Problem> {
        let mut p = [0u8; PIECE];
        Field::put64(&mut p, 0, 1);
        Field::put64(&mut p, 8, start);
        Field::put64(&mut p, 16, end);
        append(system, &mut self.pieces, &p)?;
        Ok(())
    }
}

fn append(system: &mut System, s: &mut Store, record: &[u8]) -> Result<u64, Problem> {
    match s.add(system, record) {
        Ok(i) => Ok(i),
        Err(e) => Err(window(e)),
    }
}

fn get(system: &mut System, s: &mut Store, index: u64, out: &mut [u8]) -> Result<(), Problem> {
    match s.get(system, index, out) {
        Ok(()) => Ok(()),
        Err(e) => Err(window(e)),
    }
}

fn store(system: &mut System, directory: &[u8], width: usize) -> Result<Store, Problem> {
    match Store::new(system, directory, width, PAGES) {
        Ok(s) => Ok(s),
        Err(e) => Err(window(e)),
    }
}
