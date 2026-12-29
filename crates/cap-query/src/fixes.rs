// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::form_stream::FormStream;
use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::limits::Limits;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::reader::Reader as Lisp;
use cap_common::lisp::shape;
use cap_common::system::access::Access;
use cap_common::system::system::System;
use cap_common::window::input::Input;

use crate::facts::TEXT;
use crate::problem::{Problem, get, window};
use crate::query::Query;
use crate::sources::PATH;

const PAGES: u32 = 4;

impl Query {
    pub fn apply_all(&mut self, system: &mut System) -> Result<(), Problem> {
        self.matcher.forget(system);
        let mut prepared: [Option<cap_common::system::file::File>; crate::sources::SOURCES] =
            [None; crate::sources::SOURCES];
        let mut result = Ok(());
        let mut unit = 0;
        while unit < self.sources.count && result.is_ok() {
            let lisp = self.sources.parsed(unit) || self.sources.path(unit).ends_with(b".lisp");
            match self
                .editor
                .prepare(system, &mut self.facts, &self.sources, unit, lisp)
            {
                Ok(t) => prepared[unit] = t,
                Err(p) => result = Err(p),
            }
            unit += 1;
        }
        unit = 0;
        while unit < self.sources.count {
            if let Some(t) = prepared[unit] {
                if result.is_ok() {
                    result = crate::editor::Editor::commit(system, &self.sources, unit, t);
                } else {
                    system.close(t);
                }
            }
            unit += 1;
        }
        result
    }

    fn diagnostic(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Problem> {
        let root = get(system, nodes, 0)?;
        let mut word = [0u8; 32];
        let n = head(system, nodes, &root, &mut word)?;
        if &word[..n] != b"diagnostic" {
            return Err(shape(b"the file holds something other than diagnostics"));
        }
        let h = get(system, nodes, root.first)?;
        let map = h.next;
        if map == NO_NODE || !shape::is_map(&get(system, nodes, map)?) {
            return Err(shape(
                b"a diagnostic is (diagnostic {:level ... :code ...})",
            ));
        }
        let mut file = [0u8; PATH];
        let mut file_length = 0;
        if let Some(f) = lookup(system, nodes, map, b":file")? {
            file_length = string(system, nodes, f, &mut file)?;
        }
        if let Some(fix) = lookup(system, nodes, map, b":fix")? {
            let mut stream = match FormStream::enter_vector(system, nodes, fix) {
                Ok(Some(s)) => s,
                Ok(None) => return Err(shape(b":fix is a vector of edits")),
                Err(e) => return Err(Problem::lisp(e)),
            };
            while let Some(e) = stream.next_node(system, nodes).map_err(Problem::lisp)? {
                self.fix_edit(system, nodes, e, &file[..file_length])?;
            }
        }
        Ok(())
    }

    fn fix_edit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        file: &[u8],
    ) -> Result<(), Problem> {
        let edit = get(system, nodes, index)?;
        if !shape::is_vector(&edit) {
            return Err(shape(b"an edit is [:delete PLACE], [:insert PLACE \"text\"] or [:replace PLACE \"text\"]"));
        }
        let mut word = [0u8; 32];
        let n = head(system, nodes, &edit, &mut word)?;
        let kind = match &word[..n] {
            b":delete" => 0,
            b":insert" => 1,
            b":replace" => 2,
            _ => return Err(shape(b"an edit is :delete, :insert or :replace")),
        };
        let h = get(system, nodes, edit.first)?;
        if h.next == NO_NODE {
            return Err(shape(b"an edit needs a place"));
        }
        let (unit, start, end) = self.place(system, nodes, h.next, file)?;
        let place = get(system, nodes, h.next)?;
        let first = self.editor.mark();
        let mut text = [0u8; TEXT];
        if kind != 0 {
            let t = string(system, nodes, place.next, &mut text)?;
            self.editor.literal(system, &text[..t])?;
        }
        let end = if kind == 1 { start } else { end };
        self.editor.add(system, unit, start, end, first)
    }

    pub fn fixes(&mut self, system: &mut System, path: &[u8]) -> Result<u64, Problem> {
        let file = match system.open(path, Access::Read) {
            Ok(f) => f,
            Err(_) => return Err(Problem::new(b"C006", &[b"cannot open `", path, b"`"])),
        };
        let input = match Input::new(system, file, None, PAGES) {
            Ok(i) => i,
            Err(e) => {
                system.close(file);
                return Err(window(e));
            }
        };
        let mut reader = Lisp::new(input, 0, Limits::new());
        let mut nodes = match Nodes::new(system, self.facts.directory(), PAGES) {
            Ok(n) => n,
            Err(e) => {
                reader.input.finish();
                system.close(file);
                return Err(Problem::lisp(e));
            }
        };
        let before = self.editor.length();
        let mut result = Ok(());
        loop {
            match reader.run(system, &mut nodes) {
                Ok(false) => break,
                Ok(true) => {}
                Err(e) => {
                    result = Err(Problem::lisp(e));
                    break;
                }
            }
            result = self.diagnostic(system, &mut nodes);
            if result.is_err() {
                break;
            }
        }
        nodes.finish(system);
        reader.input.finish();
        system.close(file);
        result?;
        Ok(self.editor.length() - before)
    }

    fn offset(
        &mut self,
        system: &mut System,
        unit: usize,
        line: u64,
        column: u64,
    ) -> Result<u64, Problem> {
        if line == 0 || column == 0 {
            return Err(shape(b"lines and columns count from 1"));
        }
        let mut at = 0u64;
        let mut l = 1u64;
        let mut b = [0u8; 1];
        while l < line {
            if self
                .matcher
                .bytes(system, &self.sources, unit, at, &mut b)?
                == 0
            {
                return Err(shape(b"a span's line is past the end of its file"));
            }
            if b[0] == b'\n' {
                l += 1;
            }
            at += 1;
        }
        let mut c = 1u64;
        while c < column {
            if self
                .matcher
                .bytes(system, &self.sources, unit, at, &mut b)?
                == 0
                || b[0] == b'\n'
            {
                return Err(shape(b"a span's column is past the end of its line"));
            }
            at += 1;
            c += 1;
        }
        Ok(at)
    }

    fn place(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        file: &[u8],
    ) -> Result<(usize, u64, u64), Problem> {
        if !shape::is_map(&get(system, nodes, index)?) {
            return Err(shape(
                b"a place is {:file ... :row ... :col ... :length ...} or {:node ID}",
            ));
        }
        if let Some(id) = lookup(system, nodes, index, b":node")? {
            let id = integer(system, nodes, id)?;
            if file.is_empty() {
                return Err(shape(
                    b"a node place needs the diagnostic's :file to name its file",
                ));
            }
            let unit = match self.sources.find(file) {
                Some(u) => u,
                None => self.sources.load(system, &mut self.facts, file)?,
            };
            if !self.sources.parsed(unit) {
                return Err(shape(b"a node place needs a LISP file"));
            }
            return match self.sources.span(system, unit, id)? {
                Some(s) => Ok((unit, s.start, s.start + s.length)),
                None => Err(shape(b"the file has no such node")),
            };
        }
        let (f, r, c, l) = (
            lookup(system, nodes, index, b":file")?,
            lookup(system, nodes, index, b":row")?,
            lookup(system, nodes, index, b":col")?,
            lookup(system, nodes, index, b":length")?,
        );
        let (f, r, c, l) = match (f, r, c, l) {
            (Some(f), Some(r), Some(c), Some(l)) => (f, r, c, l),
            _ => return Err(shape(b"a span place needs :file, :row, :col and :length")),
        };
        let mut path = [0u8; PATH];
        let p = string(system, nodes, f, &mut path)?;
        let line = integer(system, nodes, r)?;
        let column = integer(system, nodes, c)?;
        let length = integer(system, nodes, l)?;
        let unit = match self.sources.find(&path[..p]) {
            Some(u) => u,
            None => self.sources.register(system, &path[..p])?,
        };
        let start = self.offset(system, unit, line, column)?;
        if start + length > self.sources.lengths[unit] {
            return Err(shape(b"a span runs past the end of its file"));
        }
        Ok((unit, start, start + length))
    }
}

fn head(
    system: &mut System,
    nodes: &mut Nodes,
    n: &Node,
    out: &mut [u8; 32],
) -> Result<usize, Problem> {
    if n.kind != Datum::List || n.first == NO_NODE {
        return Ok(0);
    }
    let h = get(system, nodes, n.first)?;
    if h.kind != Datum::Symbol || h.text_length > 32 {
        return Ok(0);
    }
    match nodes.text(system, &h, out) {
        Ok(k) => Ok(k),
        Err(e) => Err(Problem::lisp(e)),
    }
}

fn integer(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<u64, Problem> {
    if index == NO_NODE {
        return Err(shape(b"missing a number"));
    }
    let n = get(system, nodes, index)?;
    if n.kind != Datum::Integer || n.negative || n.value > u64::MAX as u128 {
        return Err(shape(b"expected a number"));
    }
    Ok(n.value as u64)
}

fn lookup(
    system: &mut System,
    nodes: &mut Nodes,
    map: u32,
    key: &[u8],
) -> Result<Option<u32>, Problem> {
    match shape::get(system, nodes, map, key) {
        Ok(v) => Ok(v),
        Err(_) => Err(shape(b"the diagnostic could not be read")),
    }
}

fn shape(what: &[u8]) -> Problem {
    Problem::new(b"Q004", &[b"a fix cannot be applied: ", what])
}

fn string(
    system: &mut System,
    nodes: &mut Nodes,
    index: u32,
    out: &mut [u8],
) -> Result<usize, Problem> {
    if index == NO_NODE {
        return Err(shape(b"missing text"));
    }
    let n = get(system, nodes, index)?;
    if n.kind != Datum::Text || n.text_length as usize > out.len() {
        return Err(shape(b"expected a string"));
    }
    match nodes.text(system, &n, out) {
        Ok(k) => Ok(k),
        Err(e) => Err(Problem::lisp(e)),
    }
}
