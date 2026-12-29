// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::position::Position;
use cap_common::system::system::System;

use crate::codec::POSITION_WIDTH;
use crate::codec::put_position;
use crate::codec::take_position;
use crate::error::Error;
use crate::source::end;
use crate::source::get;
use crate::source::inside;
use crate::source::is_map;
use crate::text::Text;

use super::ABSENT;
use super::EMPTY;
use super::FULL;
use super::NOWHERE;

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Insert {
    pub position: Position,
    pub kind: u8,
}

impl Insert {
    pub fn at(
        system: &mut System,
        nodes: &mut Nodes,
        map: u32,
        after: u32,
    ) -> Result<Insert, Error> {
        if map != NO_NODE && is_map(system, nodes, map)? {
            let m = get(system, nodes, map)?;
            if m.synthetic || m.length == 0 {
                return Ok(Insert {
                    position: end(system, nodes, after)?,
                    kind: ABSENT,
                });
            }
            return Ok(Insert {
                position: inside(system, nodes, map)?,
                kind: if m.first == NO_NODE { EMPTY } else { FULL },
            });
        }
        if after == NO_NODE {
            return Ok(Insert::nowhere());
        }
        Ok(Insert {
            position: end(system, nodes, after)?,
            kind: ABSENT,
        })
    }

    pub fn nowhere() -> Insert {
        Insert {
            position: Position::new(),
            kind: NOWHERE,
        }
    }

    pub fn put(&self, b: &mut [u8], at: usize) {
        put_position(b, at, self.position);
        b[at + POSITION_WIDTH] = self.kind;
    }

    pub fn take(b: &[u8], at: usize) -> Insert {
        Insert {
            position: take_position(b, at),
            kind: b[at + POSITION_WIDTH],
        }
    }

    pub fn text(&self, entry: &[u8], out: &mut Text) {
        match self.kind {
            ABSENT => {
                out.put(b" {");
                out.put(entry);
                out.put(b"}");
            }
            EMPTY => out.put(entry),
            _ => {
                out.put(entry);
                out.put(b", ");
            }
        }
    }
}
