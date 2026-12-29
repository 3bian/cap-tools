// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::builtin::Builtin;
use crate::lisp::kind::Kind as Datum;
use crate::lisp::node::{NO_NODE, Node};
use crate::lisp::nodes::Nodes;
use crate::lisp::printer::Printer;
use crate::system::system::System;
use crate::text::number::decimal;
use crate::window::output::Output;

use super::error::Error;
use super::kind::Kind;
use super::origin::Origin;
use super::reader::Reader;
use super::relation::Relation;
use super::relations::{RELATIONS, Relations, TABLE};
use super::role::Role;
use super::source::Source;

const LINE: usize = 8192;

pub struct Writer {
    pub output: Output,
    pub relations: Relations,
    written: [bool; RELATIONS],
    current: Option<Relation>,
    column: usize,
    line: [u8; LINE],
    used: usize,
    pub next_origin: u64,
    counter: u64,
}

impl Writer {
    pub fn bool(&mut self, v: bool) -> Result<(), Error> {
        self.next(Kind::Bool)?;
        if v {
            self.put(b"true")
        } else {
            self.put(b"false")
        }
    }

    pub fn end(&mut self, system: &mut System) -> Result<(), Error> {
        let r = match self.current {
            Some(r) => r,
            None => return Err(Error::Shape),
        };
        if self.column != r.count {
            return Err(Error::Shape);
        }
        self.current = None;
        self.put(b"])\n")?;
        self.flush(system)
    }

    pub fn file(
        &mut self,
        system: &mut System,
        id: u64,
        path: &[u8],
        length: u64,
        hash: u64,
    ) -> Result<(), Error> {
        self.row(system, b"file")?;
        self.u64(id)?;
        self.str(path)?;
        self.u64(length)?;
        self.u64(hash)?;
        self.end(system)
    }

    pub fn finish(&mut self, system: &mut System) -> Result<u64, Error> {
        if self.current.is_some() {
            return Err(Error::Shape);
        }
        match self.output.finish(system) {
            Ok(n) => Ok(n),
            Err(e) => Err(window(e)),
        }
    }

    pub fn form(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        unit: u64,
        file: u64,
    ) -> Result<(), Error> {
        if nodes.length() > 0 {
            self.visit(system, nodes, unit, file, 0, None, 0)?;
        }
        let mut t = 0;
        while t < nodes.trivia_length() {
            let (kind, offset, length) = match nodes.trivia(system, t) {
                Ok(x) => x,
                Err(e) => return Err(lisp(e)),
            };
            self.row(system, b"trivia")?;
            self.u64(unit)?;
            self.u64(file)?;
            self.sym(kind.name().as_bytes())?;
            self.u64(offset)?;
            self.u64(offset + length)?;
            self.end(system)?;
            t += 1;
        }
        Ok(())
    }

    pub fn i64(&mut self, v: i64) -> Result<(), Error> {
        self.next(Kind::I64)?;
        if v < 0 {
            self.put(b"-")?;
        }
        self.number(v.unsigned_abs())
    }

    pub fn merge(&mut self, system: &mut System, reader: &mut Reader) -> Result<(), Error> {
        let mut printer = Printer::new();
        while let Some(schema) = reader.facts(system)? {
            if schema {
                let r = reader.schema(system)?;
                match self.relations.find(r.name()) {
                    Some(i) => {
                        if self.relations.get(i) != Some(r) {
                            return Err(Error::Unknown);
                        }
                    }
                    None => {
                        if !self.relations.add(r) {
                            return Err(Error::Unknown);
                        }
                    }
                }
                continue;
            }
            let mut name = [0u8; 32];
            let root = match reader.nodes.get(system, 0) {
                Ok(n) => n,
                Err(e) => return Err(lisp(e)),
            };
            let first = match reader.nodes.get(system, root.first) {
                Ok(n) => n,
                Err(e) => return Err(lisp(e)),
            };
            let second = match reader.nodes.get(system, first.next) {
                Ok(n) => n,
                Err(e) => return Err(lisp(e)),
            };
            let n = match super::reader::symbol(system, &mut reader.nodes, &second, &mut name)? {
                Some(n) => n,
                None => return Err(Error::Shape),
            };
            let index = match self.relations.find(&name[..n]) {
                Some(i) => i,
                None => return Err(Error::Unknown),
            };
            self.relation(system, index)?;
            if let Err(e) = printer.datum(system, &mut reader.nodes, 0, &mut self.output) {
                return Err(lisp(e));
            }
            self.put(b"\n")?;
            self.flush(system)?;
        }
        Ok(())
    }

    pub fn named(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        unit: u64,
        file: u64,
        index: u32,
        base: u64,
    ) -> Result<u64, Error> {
        let mut node = get(system, nodes, index)?;
        node.id += base;
        let mut parent = None;
        let mut ordinal = 0;
        if node.parent != NO_NODE {
            let p = get(system, nodes, node.parent)?;
            parent = Some(p.id + base);
            let mut at = p.first;
            while at != NO_NODE && at != index {
                at = get(system, nodes, at)?.next;
                ordinal += 1;
            }
        }
        let mut last = node;
        while last.kind == Datum::List && last.first != NO_NODE {
            let mut at = last.first;
            loop {
                let n = get(system, nodes, at)?;
                if n.next == NO_NODE {
                    last = n;
                    break;
                }
                at = n.next;
            }
        }
        let post = if last.id + base > node.id {
            last.id + base
        } else {
            node.id
        };
        self.node(system, nodes, unit, &node, parent, ordinal, node.id, post)?;
        self.span(system, unit, &node, file)?;
        Ok(node.id)
    }

    pub fn new(system: &mut System, directory: &[u8], output: Output) -> Result<Writer, Error> {
        let table = match Builtin::open(system, directory, TABLE) {
            Ok(r) => r,
            Err(e) => return Err(lisp(e)),
        };
        let nodes = match Nodes::new(system, directory, 2) {
            Ok(n) => n,
            Err(e) => return Err(lisp(e)),
        };
        let mut reader = Reader::new(table, nodes);
        while let Some(schema) = reader.facts(system)? {
            if !schema {
                return Err(Error::Shape);
            }
        }
        reader.finish(system);
        Ok(Writer {
            output,
            relations: reader.relations,
            written: [false; RELATIONS],
            current: None,
            column: 0,
            line: [0; LINE],
            used: 0,
            next_origin: 0,
            counter: 0,
        })
    }

    pub fn node_origin(
        &mut self,
        system: &mut System,
        unit: u64,
        node: u64,
        origin: u64,
        role: Role,
    ) -> Result<(), Error> {
        self.row(system, b"node_origin")?;
        self.u64(unit)?;
        self.u64(node)?;
        self.u64(origin)?;
        self.sym(role.name())?;
        self.end(system)
    }

    pub fn origin(
        &mut self,
        system: &mut System,
        unit: u64,
        origin: Origin,
        name: &[u8],
    ) -> Result<u64, Error> {
        let id = self.next_origin;
        self.next_origin += 1;
        let parent = if origin.source.ends() {
            id
        } else {
            origin.parent
        };
        self.row(system, b"origin")?;
        self.u64(unit)?;
        self.u64(id)?;
        self.sym(origin.source.name())?;
        self.u64(parent)?;
        self.u64(origin.file)?;
        self.u64(origin.start)?;
        self.u64(origin.end)?;
        self.str(name)?;
        self.end(system)?;
        Ok(id)
    }

    pub fn relation(&mut self, system: &mut System, index: usize) -> Result<Relation, Error> {
        let r = match self.relations.get(index) {
            Some(r) => r,
            None => return Err(Error::Unknown),
        };
        if self.written[index] {
            return Ok(r);
        }
        self.written[index] = true;
        self.put(b"(relation ")?;
        self.put(r.name())?;
        self.put(b" [")?;
        let mut i = 0;
        while i < r.count {
            if i > 0 {
                self.put(b", ")?;
            }
            self.put(r.columns[i].name())?;
            self.put(b" ")?;
            self.put(r.columns[i].kind.name())?;
            i += 1;
        }
        self.put(b"]")?;
        if r.key_count > 0 {
            self.put(b" {:key [")?;
            let mut k = 0;
            while k < r.key_count {
                if k > 0 {
                    self.put(b" ")?;
                }
                self.put(r.columns[r.keys[k] as usize].name())?;
                k += 1;
            }
            self.put(b"]}")?;
        }
        self.put(b")\n")?;
        self.flush(system)?;
        Ok(r)
    }

    pub fn row(&mut self, system: &mut System, name: &[u8]) -> Result<(), Error> {
        if self.current.is_some() {
            return Err(Error::Shape);
        }
        let index = match self.relations.find(name) {
            Some(i) => i,
            None => return Err(Error::Unknown),
        };
        let r = self.relation(system, index)?;
        self.current = Some(r);
        self.column = 0;
        self.put(b"(facts ")?;
        self.put(name)?;
        self.put(b" [")
    }

    pub fn str(&mut self, text: &[u8]) -> Result<(), Error> {
        self.next(Kind::Str)?;
        self.put(b"\"")?;
        let mut i = 0;
        while i < text.len() {
            let b = text[i];
            if b == b'"' {
                self.put(b"\\\"")?;
            } else if b == b'\\' {
                self.put(b"\\\\")?;
            } else if b == b'\n' {
                self.put(b"\\n")?;
            } else if b == b'\t' {
                self.put(b"\\t")?;
            } else if b == b'\r' {
                self.put(b"\\r")?;
            } else if b < 32 || b == 127 {
                let hex = b"0123456789abcdef";
                self.put(b"\\x")?;
                self.put(&[hex[(b >> 4) as usize], hex[(b & 15) as usize]])?;
                self.put(b";")?;
            } else {
                self.put(&[b])?;
            }
            i += 1;
        }
        self.put(b"\"")
    }

    pub fn sym(&mut self, text: &[u8]) -> Result<(), Error> {
        self.next(Kind::Sym)?;
        if !crate::lisp::atom::Atom::symbol(text) {
            return Err(Error::Shape);
        }
        self.put(text)
    }

    pub fn u32(&mut self, v: u32) -> Result<(), Error> {
        self.next(Kind::U32)?;
        self.number(v as u64)
    }

    pub fn u64(&mut self, v: u64) -> Result<(), Error> {
        self.next(Kind::U64)?;
        self.number(v)
    }

    fn flush(&mut self, system: &mut System) -> Result<(), Error> {
        let n = self.used;
        self.used = 0;
        match self.output.write(system, &self.line[..n]) {
            Ok(()) => Ok(()),
            Err(e) => Err(window(e)),
        }
    }

    fn next(&mut self, kind: Kind) -> Result<(), Error> {
        let r = match self.current {
            Some(r) => r,
            None => return Err(Error::Shape),
        };
        if self.column >= r.count || r.columns[self.column].kind != kind {
            return Err(Error::Shape);
        }
        if self.column > 0 {
            self.put(b" ")?;
        }
        self.column += 1;
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn node(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        unit: u64,
        node: &Node,
        parent: Option<u64>,
        ordinal: u32,
        pre: u64,
        post: u64,
    ) -> Result<(), Error> {
        let mut text = [0u8; 1024];
        let mut head = [0u8; 1024];
        let mut head_length = 0;
        if node.kind == Datum::List && node.first != NO_NODE {
            let first = match nodes.get(system, node.first) {
                Ok(f) => f,
                Err(e) => return Err(lisp(e)),
            };
            if first.kind == Datum::Symbol && first.text_length as usize <= head.len() {
                head_length = match nodes.text(system, &first, &mut head) {
                    Ok(n) => n,
                    Err(e) => return Err(lisp(e)),
                };
            }
        }
        if head_length == 0 {
            head[0] = b'_';
            head_length = 1;
        }
        let mut atom_length = 0;
        if node.kind != Datum::List && node.kind != Datum::Bytes {
            atom_length = match nodes.text(system, node, &mut text) {
                Ok(n) => n,
                Err(e) => return Err(lisp(e)),
            };
            if atom_length > text.len() {
                atom_length = text.len();
            }
        }
        self.row(system, b"node")?;
        self.u64(unit)?;
        self.u64(node.id)?;
        self.u64(match parent {
            Some(p) => p,
            None => node.id,
        })?;
        self.u32(ordinal)?;
        self.sym(node.kind.name().as_bytes())?;
        self.sym(&head[..head_length])?;
        self.str(&text[..atom_length])?;
        self.u64(pre)?;
        self.u64(post)?;
        self.end(system)
    }

    fn number(&mut self, v: u64) -> Result<(), Error> {
        let mut digits = [0u8; 20];
        let n = decimal(v, &mut digits);
        self.put(&digits[..n])
    }

    fn put(&mut self, bytes: &[u8]) -> Result<(), Error> {
        if self.used + bytes.len() > LINE {
            return Err(Error::Shape);
        }
        self.line[self.used..self.used + bytes.len()].copy_from_slice(bytes);
        self.used += bytes.len();
        Ok(())
    }

    fn span(
        &mut self,
        system: &mut System,
        unit: u64,
        node: &Node,
        file: u64,
    ) -> Result<(), Error> {
        let start = node.start.offset;
        self.row(system, b"span")?;
        self.u64(unit)?;
        self.u64(node.id)?;
        self.u64(file)?;
        self.u64(start)?;
        self.u64(start + node.length)?;
        self.end(system)
    }

    #[allow(clippy::too_many_arguments)]
    fn visit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        unit: u64,
        file: u64,
        index: u32,
        parent: Option<u64>,
        ordinal: u32,
    ) -> Result<(), Error> {
        let node = match nodes.get(system, index) {
            Ok(n) => n,
            Err(e) => return Err(lisp(e)),
        };
        let pre = self.counter;
        self.counter += 1;
        let mut at = node.first;
        let mut n = 0;
        while at != NO_NODE {
            self.visit(system, nodes, unit, file, at, Some(node.id), n)?;
            at = match nodes.get(system, at) {
                Ok(c) => c.next,
                Err(e) => return Err(lisp(e)),
            };
            n += 1;
        }
        let post = if node.kind == Datum::List {
            self.counter += 1;
            self.counter - 1
        } else {
            pre
        };
        self.node(system, nodes, unit, &node, parent, ordinal, pre, post)?;
        let start = node.start.offset;
        self.span(system, unit, &node, file)?;
        let (source, name): (Source, &[u8]) = if node.synthetic {
            (Source::Synthetic, b"reader")
        } else {
            (Source::Span, b"")
        };
        let origin = Origin::new(0, source, 0, file, start, start + node.length);
        let id = self.origin(system, unit, origin, name)?;
        self.node_origin(system, unit, node.id, id, Role::Primary)
    }
}

fn get(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Node, Error> {
    match nodes.get(system, index) {
        Ok(n) => Ok(n),
        Err(e) => Err(lisp(e)),
    }
}

fn lisp(e: crate::lisp::error::Error) -> Error {
    Error::Lisp(e)
}

fn window(e: crate::window::error::Error) -> Error {
    Error::Lisp(crate::lisp::error::Error::Window(e))
}
