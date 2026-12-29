// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::lisp::kind::Kind as Datum;
use crate::lisp::node::{NO_NODE, Node};
use crate::lisp::nodes::Nodes;
use crate::lisp::reader::Reader as Lisp;
use crate::lisp::shape;
use crate::system::system::System;

use super::column::Column;
use super::error::Error;
use super::kind::Kind;
use super::relation::Relation;
use super::relations::Relations;

pub struct Reader {
    pub lisp: Lisp,
    pub nodes: Nodes,
    pub relations: Relations,
    pub rows: u64,
}

impl Reader {
    pub fn facts(&mut self, system: &mut System) -> Result<Option<bool>, Error> {
        match self.lisp.run(system, &mut self.nodes) {
            Ok(false) => return Ok(None),
            Ok(true) => {}
            Err(e) => return Err(lisp(e)),
        }
        let mut head = [0u8; 16];
        let mut name = [0u8; 32];
        let (h, n) = self.heads(system, &mut head, &mut name)?;
        if &head[..h] == b"relation" {
            let r = self.schema(system)?;
            if !self.relations.add(r) {
                return Err(Error::Unknown);
            }
            return Ok(Some(true));
        }
        if &head[..h] != b"facts" {
            return Err(Error::Shape);
        }
        let index = match self.relations.find(&name[..n]) {
            Some(i) => i,
            None => return Err(Error::Unknown),
        };
        let relation = match self.relations.get(index) {
            Some(r) => r,
            None => return Err(Error::Unknown),
        };
        self.relation(system, &relation)?;
        Ok(Some(false))
    }

    pub fn finish(&mut self, system: &mut System) {
        self.nodes.finish(system);
        self.lisp.input.finish();
    }

    pub fn new(lisp: Lisp, nodes: Nodes) -> Reader {
        Reader {
            lisp,
            nodes,
            relations: Relations::new(),
            rows: 0,
        }
    }

    pub fn relation(&mut self, system: &mut System, relation: &Relation) -> Result<(), Error> {
        let root = get(system, &mut self.nodes, 0)?;
        let first = get(system, &mut self.nodes, root.first)?;
        let second = get(system, &mut self.nodes, first.next)?;
        let mut at = second.next;
        while at != NO_NODE {
            self.row(system, relation, at)?;
            self.rows += 1;
            at = get(system, &mut self.nodes, at)?.next;
        }
        Ok(())
    }

    pub fn row(
        &mut self,
        system: &mut System,
        relation: &Relation,
        index: u32,
    ) -> Result<(), Error> {
        let row = get(system, &mut self.nodes, index)?;
        if !shape::is_vector(&row) || row.children as usize != relation.count {
            return Err(Error::Shape);
        }
        let mut at = row.first;
        let mut i = 0;
        while at != NO_NODE {
            let value = get(system, &mut self.nodes, at)?;
            if !fits(&value, relation.columns[i].kind) {
                return Err(Error::Shape);
            }
            at = value.next;
            i += 1;
        }
        Ok(())
    }

    pub fn schema(&mut self, system: &mut System) -> Result<Relation, Error> {
        let root = get(system, &mut self.nodes, 0)?;
        let first = get(system, &mut self.nodes, root.first)?;
        let second = get(system, &mut self.nodes, first.next)?;
        let mut name = [0u8; 32];
        let n = self.word(system, first.next, &mut name)?;
        let mut relation = match Relation::new(&name[..n]) {
            Some(r) => r,
            None => return Err(Error::Shape),
        };
        let columns = get(system, &mut self.nodes, second.next)?;
        if second.next == NO_NODE || !shape::is_vector(&columns) || columns.children % 2 != 0 {
            return Err(Error::Shape);
        }
        let mut at = columns.first;
        while at != NO_NODE {
            let mut word = [0u8; 32];
            let w = self.word(system, at, &mut word)?;
            let t = get(system, &mut self.nodes, at)?.next;
            let mut tname = [0u8; 8];
            let tn = self.word(system, t, &mut tname)?;
            let kind = match Kind::parse(&tname[..tn]) {
                Some(k) => k,
                None => return Err(Error::Shape),
            };
            let column = match Column::new(&word[..w], kind) {
                Some(c) => c,
                None => return Err(Error::Shape),
            };
            if !relation.add(column) {
                return Err(Error::Shape);
            }
            at = get(system, &mut self.nodes, t)?.next;
        }
        let options = columns.next;
        if options != NO_NODE {
            let m = get(system, &mut self.nodes, options)?;
            if m.next != NO_NODE || !shape::is_map(&m) {
                return Err(Error::Shape);
            }
            if shape::fault(system, &mut self.nodes, options)
                .map_err(lisp)?
                .is_some()
            {
                return Err(Error::Shape);
            }
            if m.children != 2 && m.children != 0 {
                return Err(Error::Shape);
            }
            if let Some(keys) =
                shape::get(system, &mut self.nodes, options, b":key").map_err(lisp)?
            {
                let v = get(system, &mut self.nodes, keys)?;
                if !shape::is_vector(&v) {
                    return Err(Error::Shape);
                }
                let mut k = v.first;
                while k != NO_NODE {
                    let mut kname = [0u8; 32];
                    let kn = self.word(system, k, &mut kname)?;
                    if !relation.key(&kname[..kn]) {
                        return Err(Error::Shape);
                    }
                    k = get(system, &mut self.nodes, k)?.next;
                }
            } else if m.children != 0 {
                return Err(Error::Shape);
            }
        }
        if relation.count == 0 {
            return Err(Error::Shape);
        }
        Ok(relation)
    }

    fn heads(
        &mut self,
        system: &mut System,
        head: &mut [u8; 16],
        name: &mut [u8; 32],
    ) -> Result<(usize, usize), Error> {
        let root = get(system, &mut self.nodes, 0)?;
        if root.kind != Datum::List || root.children < 2 {
            return Err(Error::Shape);
        }
        let first = get(system, &mut self.nodes, root.first)?;
        let second = get(system, &mut self.nodes, first.next)?;
        let h = symbol(system, &mut self.nodes, &first, head)?;
        let n = symbol(system, &mut self.nodes, &second, name)?;
        match (h, n) {
            (Some(h), Some(n)) => Ok((h, n)),
            _ => Err(Error::Shape),
        }
    }

    fn word(&mut self, system: &mut System, index: u32, out: &mut [u8]) -> Result<usize, Error> {
        let node = get(system, &mut self.nodes, index)?;
        match symbol(system, &mut self.nodes, &node, out)? {
            Some(n) => Ok(n),
            None => Err(Error::Shape),
        }
    }
}

pub fn fits(node: &Node, kind: Kind) -> bool {
    match kind {
        Kind::Bool => node.kind == Datum::Boolean,
        Kind::Str => node.kind == Datum::Text,
        Kind::Sym => node.kind == Datum::Symbol,
        Kind::U32 => {
            node.kind == Datum::Integer && !node.negative && node.value <= u32::MAX as u128
        }
        Kind::U64 => {
            node.kind == Datum::Integer && !node.negative && node.value <= u64::MAX as u128
        }
        Kind::I64 => {
            node.kind == Datum::Integer
                && ((!node.negative && node.value <= i64::MAX as u128)
                    || (node.negative && node.value <= 1u128 << 63))
        }
    }
}

pub fn symbol(
    system: &mut System,
    nodes: &mut Nodes,
    node: &Node,
    out: &mut [u8],
) -> Result<Option<usize>, Error> {
    if node.kind != Datum::Symbol || node.text_length as usize > out.len() {
        return Ok(None);
    }
    match nodes.text(system, node, out) {
        Ok(n) => Ok(Some(n)),
        Err(e) => Err(lisp(e)),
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
