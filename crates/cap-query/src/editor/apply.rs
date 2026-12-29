// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::limits::Limits;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::system::access::Access;
use cap_common::system::file::File;
use cap_common::system::system::System;
use cap_common::text::field::Field;
use cap_common::window::input::Input;
use cap_common::window::output::Output;
use cap_common::window::store::Store;

use crate::facts::Facts;
use crate::problem::{Problem, window};
use crate::sort::{By, sort};
use crate::sources::Sources;

use super::edit::Edit;
use super::{DEPTH, Editor, KEY, PAGES, PIECE, REGION, append, get, store};

impl Editor {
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

    pub(super) fn prepare_sorted(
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
                append(system, &mut self.regions, &r)?;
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

    pub(super) fn replace(system: &mut System, from: File, to: File) -> Result<(), Problem> {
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

    pub(super) fn sorted(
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
                append(system, &mut keys, &k)?;
            }
            i += 1;
        }
        let mut directory = [0u8; 1024];
        let n = facts.directory().len();
        directory[..n].copy_from_slice(facts.directory());
        sort(system, facts, By::Keys(4), &mut keys, &directory[..n])?;
        Ok(keys)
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
}
