// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::origin::Origin;
use cap_common::facts::role::Role;
use cap_common::facts::source::Source;
use cap_common::facts::stage;
use cap_common::facts::writer::Writer;
use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;
use cap_common::text::names::Names;

use crate::shape::shape::NAME_BYTES;
use crate::shape::word::Word;
use crate::types::key::Key;

pub const EXPANDED: u64 = 1 << 62;

const PATH: usize = 1024;
const SLOTS: usize = 512;
const STAGE_SHIFT: u32 = stage::SHIFT;

pub struct Facts {
    pub writer: Writer,
    pub unit: u64,
    pub stage: u64,
    file: u64,
    inputs: u64,
    path: [u8; PATH],
    path_length: usize,
    counter: u64,
    seen: Names,
    directory: [u8; PATH],
    directory_length: usize,
    function: [u8; NAME_BYTES],
    function_length: usize,
    slots: [(Word, u64); SLOTS],
    slot_count: usize,
}

impl Facts {
    pub fn begin(&mut self, stage: u64, path: &[u8]) {
        self.stage = stage;
        self.file = stage::file(self.unit, stage);
        self.inputs = 0;
        let pl = path.len().min(PATH);
        self.path[..pl].copy_from_slice(&path[..pl]);
        self.path_length = pl;
        self.counter = stage << STAGE_SHIFT;
        self.writer.next_origin = stage << STAGE_SHIFT;
        self.function_length = 0;
    }

    pub fn calls(&mut self, system: &mut System, node: &Node, callee: &[u8]) -> Result<(), Error> {
        let id = self.id(node);
        if !Facts::describes(node) || !self.first(system, b'c', id)? {
            return Ok(());
        }
        let caller = self.function;
        let cl = self.function_length;
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"calls").map_err(facts_error)?;
        w.u64(unit).map_err(facts_error)?;
        w.str(&caller[..cl]).map_err(facts_error)?;
        w.str(callee).map_err(facts_error)?;
        w.u64(id).map_err(facts_error)?;
        w.end(system).map_err(facts_error)
    }

    pub fn def(
        &mut self,
        system: &mut System,
        node: &Node,
        name: &[u8],
        kind: &[u8],
    ) -> Result<(), Error> {
        let id = self.id(node);
        if !Facts::describes(node) || !self.first(system, b'd', id)? {
            return Ok(());
        }
        let scope = self.function;
        let sl = self.function_length;
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"def").map_err(facts_error)?;
        w.u64(unit).map_err(facts_error)?;
        w.u64(id).map_err(facts_error)?;
        w.str(name).map_err(facts_error)?;
        w.sym(kind).map_err(facts_error)?;
        w.str(&scope[..sl]).map_err(facts_error)?;
        w.end(system).map_err(facts_error)
    }

    pub fn describes(node: &Node) -> bool {
        node.id < EXPANDED
    }

    pub fn end(&mut self, system: &mut System, length: u64, hash: u64) -> Result<(), Error> {
        let p = self.path;
        let pl = self.path_length;
        let file = self.file;
        self.writer
            .file(system, file, &p[..pl], length, hash)
            .map_err(facts_error)
    }

    pub fn finish(&mut self, system: &mut System) -> bool {
        self.seen.finish(system);
        self.writer.finish(system).is_ok()
    }

    fn first(&mut self, system: &mut System, letter: u8, id: u64) -> Result<bool, Error> {
        let mut k = Key::new();
        k.put(&[letter]).number(id as u128, false);
        if self
            .seen
            .find(system, k.get())
            .map_err(Error::Window)?
            .is_some()
        {
            return Ok(false);
        }
        let d = self.directory;
        let dl = self.directory_length;
        self.seen
            .add(system, &d[..dl], k.get())
            .map_err(Error::Window)?;
        Ok(true)
    }

    pub fn form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        if nodes.length() > 0 {
            self.visit(system, nodes, 0, None, 0)?;
        }
        let mut t = 0;
        while t < nodes.trivia_length() {
            let (kind, offset, length) = nodes.trivia(system, t)?;
            let unit = self.unit;
            let w = &mut self.writer;
            w.row(system, b"trivia").map_err(facts_error)?;
            w.u64(unit).map_err(facts_error)?;
            w.u64(self.file).map_err(facts_error)?;
            w.sym(kind.name().as_bytes()).map_err(facts_error)?;
            w.u64(offset).map_err(facts_error)?;
            w.u64(offset + length).map_err(facts_error)?;
            w.end(system).map_err(facts_error)?;
            t += 1;
        }
        Ok(())
    }

    pub fn id(&self, node: &Node) -> u64 {
        node.id + (self.stage << STAGE_SHIFT)
    }

    pub fn input(
        &mut self,
        system: &mut System,
        path: &[u8],
        length: u64,
        hash: u64,
    ) -> Result<(), Error> {
        self.inputs += 1;
        let id = self.file + self.inputs;
        self.writer
            .file(system, id, path, length, hash)
            .map_err(facts_error)
    }

    pub fn lowered(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        let root = nodes.get(system, 0)?;
        if root.kind != Kind::List || root.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, root.first)?;
        let mut h = [0u8; NAME_BYTES];
        let hl = nodes.text(system, &head, &mut h)?.min(NAME_BYTES);
        let name_at = head.next;
        let mut name = [0u8; NAME_BYTES];
        let mut nl = 0;
        let mut name_node = root;
        if name_at != NO_NODE {
            name_node = nodes.get(system, name_at)?;
            if name_node.kind == Kind::Symbol {
                nl = nodes.text(system, &name_node, &mut name)?.min(NAME_BYTES);
            }
        }
        let n = &name[..nl];
        match &h[..hl] {
            b"function" if nl > 0 => {
                self.set_function(b"");
                self.def(system, &name_node, n, b"function")?;
                self.set_function(n);
                self.slot_count = 0;
                return Ok(());
            }
            b"end-function" => {
                self.set_function(b"");
                return Ok(());
            }
            b"param" | b"slot" if nl > 0 => {
                let kind: &[u8] = if &h[..hl] == b"param" {
                    b"param"
                } else {
                    b"local"
                };
                self.def(system, &name_node, n, kind)?;
                if self.slot_count < SLOTS
                    && let Some(w) = Word::new(n)
                {
                    self.slots[self.slot_count] = (w, self.id(&name_node));
                    self.slot_count += 1;
                }
                return Ok(());
            }
            b"global" | b"declare" | b"extern" | b"import" | b"mmio-import" if nl > 0 => {
                let kind: &[u8] = if &h[..hl] == b"global" {
                    b"def"
                } else {
                    &h[..hl]
                };
                self.def(system, &name_node, n, kind)?;
                return Ok(());
            }
            _ => {}
        }
        self.operands(system, nodes, 0)
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        writer: Writer,
        unit: u64,
    ) -> Result<Facts, Error> {
        let seen = Names::new(system, directory, 2).map_err(Error::Window)?;
        let mut d = [0u8; PATH];
        let dl = directory.len().min(PATH);
        d[..dl].copy_from_slice(&directory[..dl]);
        Ok(Facts {
            writer,
            unit,
            stage: 0,
            file: 1,
            inputs: 0,
            path: [0; PATH],
            path_length: 0,
            counter: 0,
            seen,
            directory: d,
            directory_length: dl,
            function: [0; NAME_BYTES],
            function_length: 0,
            slots: [(Word::empty(), 0); SLOTS],
            slot_count: 0,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn node_row(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        node: &Node,
        id: u64,
        parent: Option<u64>,
        ordinal: u32,
        pre: u64,
        post: u64,
    ) -> Result<(), Error> {
        let mut head = [0u8; 256];
        let mut head_length = 0;
        if node.kind == Kind::List && node.first != NO_NODE {
            let first = nodes.get(system, node.first)?;
            if first.kind == Kind::Symbol && first.text_length as usize <= head.len() {
                head_length = nodes.text(system, &first, &mut head)?;
            }
        }
        if head_length == 0 {
            head[0] = b'_';
            head_length = 1;
        }
        let mut text = [0u8; 1024];
        let mut atom_length = 0;
        if node.kind != Kind::List && node.kind != Kind::Bytes {
            atom_length = nodes.text(system, node, &mut text)?.min(text.len());
        }
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"node").map_err(facts_error)?;
        w.u64(unit).map_err(facts_error)?;
        w.u64(id).map_err(facts_error)?;
        w.u64(parent.unwrap_or(id)).map_err(facts_error)?;
        w.u32(ordinal).map_err(facts_error)?;
        w.sym(node.kind.name().as_bytes()).map_err(facts_error)?;
        w.sym(&head[..head_length]).map_err(facts_error)?;
        w.str(&text[..atom_length]).map_err(facts_error)?;
        w.u64(pre).map_err(facts_error)?;
        w.u64(post).map_err(facts_error)?;
        w.end(system).map_err(facts_error)
    }

    fn operands(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.kind != Kind::List || node.first == NO_NODE {
            return Ok(());
        }
        let head = nodes.get(system, node.first)?;
        if head.kind == Kind::Symbol && head.next != NO_NODE {
            let mut h = [0u8; 16];
            let hl = if head.text_length <= 16 {
                nodes.text(system, &head, &mut h)?
            } else {
                0
            };
            let target = nodes.get(system, head.next)?;
            let mut t = [0u8; NAME_BYTES];
            let tl = if target.kind == Kind::Symbol {
                nodes.text(system, &target, &mut t)?.min(NAME_BYTES)
            } else {
                0
            };
            if tl > 0 {
                match &h[..hl] {
                    b"call" => {
                        self.calls(system, &node, &t[..tl])?;
                        self.reference(system, &target, &t[..tl], b"function", 0)?;
                    }
                    b"slot" => {
                        let def = self.slot_def(&t[..tl]);
                        self.reference(system, &target, &t[..tl], b"local", def)?;
                    }
                    b"global" => {
                        self.reference(system, &target, &t[..tl], b"global", 0)?;
                    }
                    _ => {}
                }
            }
        }
        let mut at = node.first;
        while at != NO_NODE {
            self.operands(system, nodes, at)?;
            at = nodes.get(system, at)?.next;
        }
        Ok(())
    }

    pub fn reference(
        &mut self,
        system: &mut System,
        node: &Node,
        name: &[u8],
        kind: &[u8],
        def: u64,
    ) -> Result<(), Error> {
        let id = self.id(node);
        if !Facts::describes(node) || !self.first(system, b'r', id)? {
            return Ok(());
        }
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"ref").map_err(facts_error)?;
        w.u64(unit).map_err(facts_error)?;
        w.u64(id).map_err(facts_error)?;
        w.str(name).map_err(facts_error)?;
        w.sym(kind).map_err(facts_error)?;
        w.u64(def).map_err(facts_error)?;
        w.end(system).map_err(facts_error)
    }

    pub fn set_function(&mut self, name: &[u8]) {
        let n = name.len().min(NAME_BYTES);
        self.function[..n].copy_from_slice(&name[..n]);
        self.function_length = n;
    }

    fn slot_def(&self, name: &[u8]) -> u64 {
        let mut i = self.slot_count;
        while i > 0 {
            i -= 1;
            if self.slots[i].0.get() == name {
                return self.slots[i].1;
            }
        }
        0
    }

    pub fn type_of(&mut self, system: &mut System, node: &Node, ty: &[u8]) -> Result<(), Error> {
        let id = self.id(node);
        if !Facts::describes(node) || !self.first(system, b't', id)? {
            return Ok(());
        }
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"type_of").map_err(facts_error)?;
        w.u64(unit).map_err(facts_error)?;
        w.u64(id).map_err(facts_error)?;
        w.str(ty).map_err(facts_error)?;
        w.end(system).map_err(facts_error)
    }

    fn visit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        parent: Option<u64>,
        ordinal: u32,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        let id = self.id(&node);
        let pre = self.counter;
        self.counter += 1;
        let mut at = node.first;
        let mut n = 0;
        while at != NO_NODE {
            self.visit(system, nodes, at, Some(id), n)?;
            at = nodes.get(system, at)?.next;
            n += 1;
        }
        let post = if node.kind == Kind::List {
            self.counter += 1;
            self.counter - 1
        } else {
            pre
        };
        self.node_row(system, nodes, &node, id, parent, ordinal, pre, post)?;
        let start = node.start.offset;
        let file = self.file;
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"span").map_err(facts_error)?;
        w.u64(unit).map_err(facts_error)?;
        w.u64(id).map_err(facts_error)?;
        w.u64(file).map_err(facts_error)?;
        w.u64(start).map_err(facts_error)?;
        w.u64(start + node.length).map_err(facts_error)?;
        w.end(system).map_err(facts_error)?;
        let (source, name): (Source, &[u8]) = if node.synthetic {
            (Source::Synthetic, b"reader")
        } else {
            (Source::Span, b"")
        };
        let origin = Origin::new(0, source, 0, file, start, start + node.length);
        let o = w.origin(system, unit, origin, name).map_err(facts_error)?;
        w.node_origin(system, unit, id, o, Role::Primary)
            .map_err(facts_error)
    }
}

fn facts_error(e: cap_common::facts::error::Error) -> Error {
    match e {
        cap_common::facts::error::Error::Lisp(l) => l,
        _ => Error::BadToken,
    }
}
