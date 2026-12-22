// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::bytes::Bytes;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::facts::Facts;
use crate::problem::{Problem, window};
use crate::sort::{By, sort};
use crate::sources::Sources;
use cap_common::text::field::Field;

const EDIT: usize = 48;
const PIECE: usize = 24;
const KEY: usize = 32;
const REGION: usize = 24;
const PAGES: u32 = 4;
const DEPTH: usize = 256;

#[derive(Clone, Copy)]
pub struct Edit {
    pub unit: u64,
    pub start: u64,
    pub end: u64,
    pub first: u64,
    pub count: u64,
    pub seq: u64,
}

fn store(system: &mut System, directory: &[u8], width: usize) -> Result<Store, Problem> {
    match Store::new(system, directory, width, PAGES) {
        Ok(s) => Ok(s),
        Err(e) => Err(window(e)),
    }
}

fn add(system: &mut System, s: &mut Store, record: &[u8]) -> Result<u64, Problem> {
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

pub struct Editor {
    edits: Store,
    pieces: Store,
    literal: Bytes,
    pub regions: Store,
}

impl Editor {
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

    pub fn finish(&mut self, system: &mut System) {
        self.edits.finish(system);
        self.pieces.finish(system);
        self.literal.finish(system);
        self.regions.finish(system);
    }

    pub fn length(&self) -> u64 {
        self.edits.length()
    }

    pub fn mark(&self) -> u64 {
        self.pieces.length()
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
        add(system, &mut self.pieces, &p)?;
        Ok(())
    }

    pub fn source(&mut self, system: &mut System, start: u64, end: u64) -> Result<(), Problem> {
        let mut p = [0u8; PIECE];
        Field::put64(&mut p, 0, 1);
        Field::put64(&mut p, 8, start);
        Field::put64(&mut p, 16, end);
        add(system, &mut self.pieces, &p)?;
        Ok(())
    }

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
        add(system, &mut self.edits, &e)?;
        Ok(())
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

    fn sorted(
        &mut self,
        system: &mut System,
        facts: &mut Facts,
        unit: usize,
    ) -> Result<Store, Problem> {
        let mut keys = store(system, facts.directory(), KEY)?;
        let mut i = 0;
        while i < self.edits.length() {
            let e = self.edit(system, i)?;
            if e.unit == unit as u64 {
                let mut k = [0u8; KEY];
                Field::put64(&mut k, 0, e.start);
                Field::put64(&mut k, 8, if e.start == e.end { 0 } else { 1 });
                Field::put64(&mut k, 16, u64::MAX - e.end);
                Field::put64(&mut k, 24, e.seq);
                add(system, &mut keys, &k)?;
            }
            i += 1;
        }
        let mut directory = [0u8; 1024];
        let n = facts.directory().len();
        directory[..n].copy_from_slice(facts.directory());
        sort(system, facts, By::Keys(4), &mut keys, &directory[..n])?;
        Ok(keys)
    }

    fn at(&mut self, system: &mut System, keys: &mut Store, i: u64) -> Result<Edit, Problem> {
        let mut k = [0u8; KEY];
        get(system, keys, i, &mut k)?;
        self.edit(system, Field::get64(&k, 24))
    }

    fn check(&mut self, system: &mut System, keys: &mut Store, path: &[u8]) -> Result<(), Problem> {
        let mut starts = [0u64; DEPTH];
        let mut ends = [0u64; DEPTH];
        let mut deletes = [false; DEPTH];
        let mut depth = 0;
        let mut i = 0;
        while i < keys.length() {
            let e = self.at(system, keys, i)?;
            while depth > 0 && e.start >= ends[depth - 1] {
                depth -= 1;
            }
            if depth > 0 {
                let d = depth - 1;
                if e.end > ends[d] {
                    return Err(Problem::new(
                        b"Q004",
                        &[
                            b"two edits to `",
                            path,
                            b"` overlap without one containing the other",
                        ],
                    ));
                }
                if e.start == starts[d]
                    && e.end == ends[d]
                    && e.start != e.end
                    && !(deletes[d] && e.count == 0)
                {
                    return Err(Problem::new(
                        b"Q004",
                        &[
                            b"two different edits change the same bytes of `",
                            path,
                            b"`",
                        ],
                    ));
                }
            }
            if e.start != e.end {
                if depth == DEPTH {
                    return Err(Problem::new(b"Q004", &[b"edits nest too deeply"]));
                }
                starts[depth] = e.start;
                ends[depth] = e.end;
                deletes[depth] = e.count == 0;
                depth += 1;
            }
            i += 1;
        }
        Ok(())
    }

    fn copy(
        system: &mut System,
        input: &mut Input,
        out: &mut Output,
        from: u64,
        to: u64,
    ) -> Result<(), Problem> {
        let mut buffer = [0u8; 4096];
        let mut at = from;
        while at < to {
            let want = if to - at > 4096 {
                4096
            } else {
                (to - at) as usize
            };
            let n = match input.history(system, at, at + want as u64, &mut buffer[..want]) {
                Ok(n) => n,
                Err(e) => return Err(window(e)),
            };
            if n == 0 {
                return Err(Problem::new(
                    b"Q004",
                    &[b"an edit lies past the end of its file"],
                ));
            }
            if let Err(e) = out.write(system, &buffer[..n]) {
                return Err(window(e));
            }
            at += n as u64;
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn render(
        &mut self,
        system: &mut System,
        input: &mut Input,
        out: &mut Output,
        keys: &mut Store,
        first: u64,
        from: u64,
        to: u64,
        outer: u64,
        top: bool,
    ) -> Result<(), Problem> {
        let mut pos = from;
        let mut i = first;
        while i < keys.length() {
            let e = self.at(system, keys, i)?;
            let zero = e.start == e.end;
            let inside =
                e.start >= from && e.end <= to && (!zero || e.start < to || to < outer || top);
            if !inside {
                if e.start >= to {
                    break;
                }
                i += 1;
                continue;
            }
            Editor::copy(system, input, out, pos, e.start)?;
            let out_start = out.length();
            let mut p = e.first;
            while p < e.first + e.count {
                let mut piece = [0u8; PIECE];
                get(system, &mut self.pieces, p, &mut piece)?;
                let (a, b) = (Field::get64(&piece, 8), Field::get64(&piece, 16));
                if Field::get64(&piece, 0) == 0 {
                    let mut k = 0;
                    while k < b {
                        let byte = match self.literal.get(system, a + k) {
                            Ok(x) => x,
                            Err(e) => return Err(window(e)),
                        };
                        if let Err(e) = out.write(system, &[byte]) {
                            return Err(window(e));
                        }
                        k += 1;
                    }
                } else {
                    self.render(system, input, out, keys, i + 1, a, b, e.end, false)?;
                }
                p += 1;
            }
            if top {
                let mut r = [0u8; REGION];
                Field::put64(&mut r, 0, e.unit);
                Field::put64(&mut r, 8, out_start);
                Field::put64(&mut r, 16, out.length());
                add(system, &mut self.regions, &r)?;
            }
            pos = e.end;
            i += 1;
            while i < keys.length() {
                let f = self.at(system, keys, i)?;
                if f.start < e.end {
                    i += 1;
                } else {
                    break;
                }
            }
        }
        Editor::copy(system, input, out, pos, to)
    }

    fn reads(
        system: &mut System,
        file: File,
        directory: &[u8],
    ) -> Result<Option<Problem>, Problem> {
        let input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => return Err(window(e)),
        };
        let mut reader = Lisp::new(input, 0, Limits::new());
        let mut nodes = match Nodes::new(system, directory, PAGES) {
            Ok(n) => n,
            Err(e) => return Err(Problem::lisp(e)),
        };
        let result = reader.file(system, &mut nodes);
        nodes.finish(system);
        reader.input.finish();
        match result {
            Ok(_) => Ok(None),
            Err(e) => Ok(Some(Problem::lisp(e))),
        }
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

    fn prepare_sorted(
        &mut self,
        system: &mut System,
        facts: &mut Facts,
        sources: &Sources,
        unit: usize,
        lisp: bool,
        keys: &mut Store,
    ) -> Result<Option<File>, Problem> {
        if keys.length() == 0 {
            return Ok(None);
        }
        let path = sources.path(unit);
        self.check(system, keys, path)?;
        let file = sources.open(system, unit)?;
        let temporary = match system.open(facts.directory(), Access::Temporary) {
            Ok(t) => t,
            Err(_) => {
                system.close(file);
                return Err(Problem::system());
            }
        };
        let result = self.write(system, facts, sources, unit, lisp, keys, file, temporary);
        system.close(file);
        match result {
            Ok(()) => Ok(Some(temporary)),
            Err(p) => {
                system.close(temporary);
                Err(p)
            }
        }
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

    #[allow(clippy::too_many_arguments)]
    fn write(
        &mut self,
        system: &mut System,
        facts: &mut Facts,
        sources: &Sources,
        unit: usize,
        lisp: bool,
        keys: &mut Store,
        file: File,
        temporary: File,
    ) -> Result<(), Problem> {
        let mut input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => return Err(window(e)),
        };
        let mut out = match Output::new(system, temporary, PAGES) {
            Ok(o) => o,
            Err(e) => {
                input.finish();
                return Err(window(e));
            }
        };
        let end = sources.lengths[unit];
        let regions = self.regions.length();
        let mut result = self.render(system, &mut input, &mut out, keys, 0, 0, end, end, true);
        input.finish();
        if let Err(e) = out.finish(system)
            && result.is_ok()
        {
            result = Err(window(e));
        }
        if result.is_ok()
            && lisp
            && let Some(mut p) = Editor::reads(system, temporary, facts.directory())?
        {
            let mut text = [0u8; 256];
            let n = p.length;
            text[..n].copy_from_slice(&p.text[..n]);
            p = Problem::new(
                b"Q004",
                &[
                    b"after the edit `",
                    sources.path(unit),
                    b"` would not read: ",
                    p.code,
                    b" ",
                    &text[..n],
                ],
            );
            result = Err(p);
        }
        if result.is_err() {
            self.regions.truncate(regions);
        }
        result
    }

    fn replace(system: &mut System, from: File, to: File) -> Result<(), Problem> {
        let mut input = match Input::new(system, from, None, PAGES) {
            Ok(i) => i,
            Err(e) => return Err(window(e)),
        };
        let mut out = match Output::new(system, to, PAGES) {
            Ok(o) => o,
            Err(e) => {
                input.finish();
                return Err(window(e));
            }
        };
        let mut buffer = [0u8; 4096];
        let mut at = 0u64;
        let mut result = Ok(());
        loop {
            let n = match input.history(system, at, at + 4096, &mut buffer) {
                Ok(n) => n,
                Err(e) => {
                    result = Err(window(e));
                    break;
                }
            };
            if n == 0 {
                break;
            }
            if let Err(e) = out.write(system, &buffer[..n]) {
                result = Err(window(e));
                break;
            }
            at += n as u64;
        }
        input.finish();
        if let Err(e) = out.finish(system)
            && result.is_ok()
        {
            result = Err(window(e));
        }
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
}
