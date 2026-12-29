// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod provenance;
pub mod record;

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
use cap_common::window::output::Output;

use crate::kind::InputKind;
use crate::rules::Names;
pub use crate::trace::provenance::Provenance;
pub use crate::trace::record::Record;

pub const COPY: u8 = 0;
pub const INLINE: u8 = 2;
pub const NEW: u8 = 1;

const LINK: usize = 24;
const MADE: u64 = 1 << 39;
const NONE: u32 = u32::MAX;
const STAGE_SHIFT: u32 = stage::SHIFT;

pub struct Trace {
    pub writer: Writer,
    unit: u64,
    input: u64,
    output: u64,
    written: u64,
    made: u64,
    counter: u64,
    file: u64,
}

impl Trace {
    pub fn end(
        &mut self,
        system: &mut System,
        path: &[u8],
        length: u64,
        hash: u64,
    ) -> Result<(), Error> {
        let file = self.file;
        self.writer
            .file(system, file, path, length, hash)
            .map_err(facts)
    }

    pub fn finish(&mut self, system: &mut System) -> Result<(), Error> {
        match self.writer.finish(system) {
            Ok(_) => Ok(()),
            Err(e) => Err(facts(e)),
        }
    }

    pub fn input(&mut self, system: &mut System, nodes: &mut Nodes) -> Result<(), Error> {
        if nodes.length() > 0 {
            self.visit(system, nodes, 0, None, 0)?;
        }
        Ok(())
    }

    pub fn new(
        system: &mut System,
        directory: &[u8],
        output: Output,
        unit: u64,
    ) -> Result<Trace, Error> {
        let writer = match Writer::new(system, directory, output) {
            Ok(w) => w,
            Err(e) => return Err(facts(e)),
        };
        Ok(Trace {
            writer,
            unit,
            input: 0,
            output: 0,
            written: 0,
            made: 0,
            counter: 0,
            file: 0,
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
            atom_length = nodes.text(system, node, &mut text)?;
            if atom_length > text.len() {
                atom_length = text.len();
            }
        }
        let unit = self.unit;
        let w = &mut self.writer;
        w.row(system, b"node").map_err(facts)?;
        w.u64(unit).map_err(facts)?;
        w.u64(id).map_err(facts)?;
        w.u64(match parent {
            Some(p) => p,
            None => id,
        })
        .map_err(facts)?;
        w.u32(ordinal).map_err(facts)?;
        w.sym(node.kind.name().as_bytes()).map_err(facts)?;
        w.sym(&head[..head_length]).map_err(facts)?;
        w.str(&text[..atom_length]).map_err(facts)?;
        w.u64(pre).map_err(facts)?;
        w.u64(post).map_err(facts)?;
        w.end(system).map_err(facts)
    }

    fn origin(
        &mut self,
        system: &mut System,
        source: Source,
        parent: u64,
        name: &[u8],
    ) -> Result<u64, Error> {
        let unit = self.unit;
        self.writer.next_origin = self.made;
        self.made += 1;
        let origin = Origin::new(0, source, parent, 0, 0, 0);
        self.writer
            .origin(system, unit, origin, name)
            .map_err(facts)
    }

    pub fn output(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
        provenance: &mut Provenance,
        index: u32,
        names: &mut Names,
    ) -> Result<(), Error> {
        let node = nodes.get(system, index)?;
        if node.synthetic && node.kind == Kind::List && node.children == 0 {
            return Ok(());
        }
        let out = self.output + self.written;
        self.written += 1;
        let r = provenance.get(system, nodes, index)?;
        let unit = self.unit;
        if r.base == COPY {
            let input = self.input + r.a;
            self.writer
                .node_origin(system, unit, out, input, Role::Contributing)
                .map_err(facts)?;
        } else if r.base == INLINE {
            let call = self.input + r.call;
            let o = self.origin(system, Source::Inline, call, b"")?;
            self.writer
                .node_origin(system, unit, out, o, Role::Contributing)
                .map_err(facts)?;
            let callee = self.input + r.a;
            self.writer
                .node_origin(system, unit, out, callee, Role::Contributing)
                .map_err(facts)?;
        }
        let mut rows = [0u32; 8];
        let mut row_count = 0;
        if r.fired != 0 {
            rows[0] = r.fired;
            row_count = 1;
        }
        let mut at = r.link;
        while at != NONE {
            let (rule, role, from, next) = provenance.link_at(system, at)?;
            if role == Role::Merged && row_count < rows.len() {
                let mut seen = false;
                let mut i = 0;
                while i < row_count {
                    seen = seen || rows[i] == rule;
                    i += 1;
                }
                if !seen {
                    rows[row_count] = rule;
                    row_count += 1;
                }
            }
            let mut name = [0u8; 64];
            let nl = names.name(system, rule, &mut name)?;
            let parent = self.input + from;
            let o = self.origin(system, Source::Rule, parent, &name[..nl])?;
            self.writer
                .node_origin(system, unit, out, o, role)
                .map_err(facts)?;
            at = next;
        }
        let mut i = 0;
        while i < row_count {
            let mut name = [0u8; 64];
            let nl = names.name(system, rows[i], &mut name)?;
            let w = &mut self.writer;
            w.row(system, b"rule_fired").map_err(facts)?;
            w.u64(unit).map_err(facts)?;
            w.u64(out).map_err(facts)?;
            w.str(&name[..nl]).map_err(facts)?;
            w.sym(names.table(rows[i])).map_err(facts)?;
            w.end(system).map_err(facts)?;
            i += 1;
        }
        let mut c = node.first;
        while c != NO_NODE {
            self.output(system, nodes, provenance, c, names)?;
            c = nodes.get(system, c)?.next;
        }
        Ok(())
    }

    pub fn start(&mut self, kind: InputKind) {
        let k = kind.number();
        self.input = (4 + k) << STAGE_SHIFT;
        self.output = kind.reader_stage() << STAGE_SHIFT;
        self.made = self.input + MADE;
        self.counter = self.input;
        self.file = stage::unit_bits(self.unit) | self.input | (MADE - 1);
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
        let id = self.input + node.id;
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
        let unit = self.unit;
        let start = node.start.offset;
        let w = &mut self.writer;
        w.row(system, b"span").map_err(facts)?;
        w.u64(unit).map_err(facts)?;
        w.u64(id).map_err(facts)?;
        w.u64(self.file).map_err(facts)?;
        w.u64(start).map_err(facts)?;
        w.u64(start + node.length).map_err(facts)?;
        w.end(system).map_err(facts)?;
        let (source, name): (Source, &[u8]) = if node.synthetic {
            (Source::Synthetic, b"reader")
        } else {
            (Source::Span, b"")
        };
        let origin = Origin::new(0, source, 0, self.file, start, start + node.length);
        w.next_origin = id;
        let o = w.origin(system, unit, origin, name).map_err(facts)?;
        w.node_origin(system, unit, id, o, Role::Primary)
            .map_err(facts)
    }
}

fn facts(e: cap_common::facts::error::Error) -> Error {
    match e {
        cap_common::facts::error::Error::Lisp(l) => l,
        _ => Error::BadToken,
    }
}
