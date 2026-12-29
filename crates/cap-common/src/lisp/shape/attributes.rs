// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use crate::system::system::System;

use super::Attribute;
use super::is_map;
use super::is_vector;
use super::super::error::Error;
use super::super::kind::Kind;
use super::super::node::NO_NODE;
use super::super::nodes::Nodes;

#[derive(Clone, Copy)]
pub struct Attributes {
    pub(super) at: u32,
    pub(super) key: u32,
}

impl Attributes {
    pub fn new(at: u32) -> Attributes {
        Attributes { at, key: NO_NODE }
    }

    pub fn next(
        &mut self,
        system: &mut System,
        nodes: &mut Nodes,
    ) -> Result<Option<Attribute>, Error> {
        loop {
            if self.key != NO_NODE {
                let k = nodes.get(system, self.key)?;
                let mut a = Attribute {
                    key: [0; 32],
                    key_length: 0,
                    first: NO_NODE,
                    count: 0,
                    node: self.key,
                };
                if k.next == NO_NODE {
                    self.key = NO_NODE;
                    return Ok(Some(a));
                }
                let v = nodes.get(system, k.next)?;
                self.key = v.next;
                if k.kind == Kind::Symbol && k.text_length as usize <= a.key.len() {
                    a.key_length = nodes.text(system, &k, &mut a.key)?;
                }
                a.node = k.next;
                if is_vector(&v) {
                    a.first = v.first;
                    a.count = v.children;
                } else if v.kind != Kind::Boolean {
                    a.first = k.next;
                    a.count = 1;
                }
                return Ok(Some(a));
            }
            if self.at == NO_NODE {
                return Ok(None);
            }
            let n = nodes.get(system, self.at)?;
            let here = self.at;
            self.at = n.next;
            if is_map(&n) {
                self.key = n.first;
                continue;
            }
            return Ok(Some(Attribute {
                key: [0; 32],
                key_length: 0,
                first: NO_NODE,
                count: 0,
                node: here,
            }));
        }
    }
}
