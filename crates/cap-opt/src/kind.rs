// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::NO_NODE;
use cap_common::lisp::nodes::Nodes;
use cap_common::system::system::System;

use crate::tree;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum InputKind {
    Source,
    Checked,
    Lowered,
    Assembly,
}

impl InputKind {
    pub fn number(self) -> u64 {
        match self {
            InputKind::Source => 0,
            InputKind::Checked => 1,
            InputKind::Lowered => 2,
            InputKind::Assembly => 3,
        }
    }

    pub fn name(self) -> &'static [u8] {
        match self {
            InputKind::Source => b"source",
            InputKind::Checked => b"checked",
            InputKind::Lowered => b"lowered",
            InputKind::Assembly => b"assembly",
        }
    }

    pub fn reader_stage(self) -> u64 {
        self.number()
    }

    pub fn detect(system: &mut System, nodes: &mut Nodes) -> Result<InputKind, Error> {
        if nodes.length() == 0 {
            return Ok(InputKind::Source);
        }
        let h = tree::head(system, nodes, 0)?;
        if h.get() != b"ns" {
            return Ok(InputKind::Assembly);
        }
        let mut i = 0;
        while i < nodes.length() {
            let n = nodes.get(system, i)?;
            if n.kind != Kind::List && nodes.is(system, &n, b":stage")? && n.next != NO_NODE {
                let v = tree::text(system, nodes, n.next)?;
                let v = v.get();
                if v == b":lowered" || v == b"lowered" {
                    return Ok(InputKind::Lowered);
                }
                if v == b":checked" || v == b"checked" {
                    return Ok(InputKind::Checked);
                }
            }
            i += 1;
        }
        Ok(InputKind::Source)
    }
}
