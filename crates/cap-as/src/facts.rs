// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::facts::error::Error;
use cap_common::facts::origin::Origin;
use cap_common::facts::role::Role;
use cap_common::facts::source::Source;
use cap_common::facts::stage;
use cap_common::facts::writer::Writer;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

pub const STAGE: u64 = stage::SOURCE << stage::SHIFT;
const PATH: usize = 1024;

pub struct Facts {
    pub writer: Writer,
    pub unit: u64,
    object: [u8; PATH],
    object_length: usize,
    counter: u64,
}

impl Facts {
    pub fn new(mut writer: Writer, unit: u64, object: &[u8]) -> Facts {
        writer.next_origin = STAGE;
        let mut o = [0u8; PATH];
        let n = if object.len() > PATH {
            PATH
        } else {
            object.len()
        };
        o[..n].copy_from_slice(&object[..n]);
        Facts {
            writer,
            unit,
            object: o,
            object_length: n,
            counter: STAGE,
        }
    }

    pub fn file(&self) -> u64 {
        stage::file(self.unit, stage::SOURCE)
    }

    pub fn form(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        if nodes.length() > 0 {
            self.visit(system, nodes, 0, None, 0)?;
        }
        Ok(())
    }

    fn visit(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        index: u32,
        parent: Option<u64>,
        ordinal: u32,
    ) -> Result<(), Error> {
        let node = match nodes.get(system, index) {
            Ok(n) => n,
            Err(e) => return Err(Error::Lisp(e)),
        };
        let id = node.id + STAGE;
        let pre = self.counter;
        self.counter += 1;
        let mut at = node.first;
        let mut n = 0;
        while at != NO_NODE {
            self.visit(system, nodes, at, Some(id), n)?;
            at = match nodes.get(system, at) {
                Ok(c) => c.next,
                Err(e) => return Err(Error::Lisp(e)),
            };
            n += 1;
        }
        let post = if node.kind == Kind::List {
            self.counter += 1;
            self.counter - 1
        } else {
            pre
        };
        let mut head = [0u8; 64];
        let mut head_length = 0;
        if node.kind == Kind::List && node.first != NO_NODE {
            let first = match nodes.get(system, node.first) {
                Ok(f) => f,
                Err(e) => return Err(Error::Lisp(e)),
            };
            if first.kind == Kind::Symbol && first.text_length as usize <= head.len() {
                head_length = match nodes.text(system, &first, &mut head) {
                    Ok(k) => k,
                    Err(e) => return Err(Error::Lisp(e)),
                };
            }
        }
        if head_length == 0 {
            head[0] = b'_';
            head_length = 1;
        }
        let mut text = [0u8; 1024];
        let mut text_length = 0;
        if node.kind != Kind::List && node.kind != Kind::Bytes {
            text_length = match nodes.text(system, &node, &mut text) {
                Ok(k) => k,
                Err(e) => return Err(Error::Lisp(e)),
            };
            if text_length > text.len() {
                text_length = text.len();
            }
        }
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"node")?;
        w.u64(unit)?;
        w.u64(id)?;
        w.u64(match parent {
            Some(p) => p,
            None => id,
        })?;
        w.u32(ordinal)?;
        w.sym(node.kind.name().as_bytes())?;
        w.sym(&head[..head_length])?;
        w.str(&text[..text_length])?;
        w.u64(pre)?;
        w.u64(post)?;
        w.end(system)?;
        let file = self.file();
        let start = node.start.offset;
        let w = &mut self.writer;
        w.row(system, b"span")?;
        w.u64(unit)?;
        w.u64(id)?;
        w.u64(file)?;
        w.u64(start)?;
        w.u64(start + node.length)?;
        w.end(system)?;
        let origin = Origin::new(0, Source::Span, 0, file, start, start + node.length);
        let o = w.origin(system, unit, origin, b"")?;
        w.node_origin(system, unit, id, o, Role::Primary)
    }

    pub fn insn(
        &mut self,
        system: &mut System,
        node: u64,
        section: &[u8],
        offset: u64,
    ) -> Result<(), Error> {
        let unit = self.unit;
        let object = self.object;
        let n = self.object_length;
        let w = &mut self.writer;
        w.row(system, b"insn")?;
        w.u64(unit)?;
        w.u64(node + STAGE)?;
        w.str(&object[..n])?;
        w.str(section)?;
        w.u64(offset)?;
        w.end(system)
    }

    pub fn end(
        &mut self,
        system: &mut System,
        path: &[u8],
        length: u64,
        hash: u64,
    ) -> Result<(), Error> {
        let file = self.file();
        self.writer.file(system, file, path, length, hash)?;
        match self.writer.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(e),
        }
    }
}
