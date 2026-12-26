// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

//! Profile names (`rva23u64`, ...): the built-in `tables/profiles.lisp`.

use super::isa::Isa;
use crate::lisp::builtin::Builtin;
use crate::lisp::error::Error;
use crate::lisp::kind::Kind;
use crate::lisp::node::NO_NODE;
use crate::lisp::nodes::Nodes;
use crate::system::system::System;

const TABLE: &[u8] = include_bytes!("../../../../tables/profiles.lisp");

pub struct Profiles {}

impl Profiles {
    /// The ISA of profile `name`, or `None` if there is no such profile.
    /// Each form is `(profile NAME rv32|rv64 (EXTENSION...))`.
    pub fn find(system: &mut System, directory: &[u8], name: &[u8]) -> Result<Option<Isa>, Error> {
        let mut reader = Builtin::open(system, directory, TABLE)?;
        let mut nodes = Nodes::new(system, directory, 2)?;
        let mut found = None;
        while reader.run(system, &mut nodes)? {
            let root = nodes.get(system, 0)?;
            if root.kind != Kind::List || root.children != 4 {
                return Err(Error::BadToken);
            }
            let head = nodes.get(system, root.first)?;
            let id = nodes.get(system, head.next)?;
            if !nodes.is(system, &id, name)? {
                continue;
            }
            let base = nodes.get(system, id.next)?;
            let mut isa = if nodes.is(system, &base, b"rv32")? {
                Isa::new(32)
            } else {
                Isa::new(64)
            };
            // `[EXTENSION...]` (task 7.19.1).
            let list = nodes.get(system, base.next)?;
            if !crate::lisp::shape::is_vector(&list) {
                return Err(Error::BadToken);
            }
            let mut at = list.first;
            while at != NO_NODE {
                let e = nodes.get(system, at)?;
                let mut text = [0u8; 32];
                let n = nodes.text(system, &e, &mut text)?;
                if e.kind != Kind::Symbol || n > 32 || !isa.extension(&text[..n]) {
                    return Err(Error::BadToken);
                }
                at = e.next;
            }
            found = Some(isa);
            break;
        }
        nodes.finish(system);
        reader.input.finish();
        system.close(reader.input.source());
        Ok(found)
    }
}
