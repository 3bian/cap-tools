// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

pub mod captures;
pub mod matcher;

use cap_common::lisp::kind::Kind as Datum;
use cap_common::lisp::node::Node;
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::quote::Quote;
use cap_common::system::system::System;

pub use crate::pattern::captures::Captures;
pub use crate::pattern::matcher::Matcher;
use crate::problem::{Problem, get};

pub const CAPTURES: usize = 16;
const ATOM: usize = 4096;
const PAGES: u32 = 4;

pub fn quoted(system: &mut System, nodes: &mut Nodes, index: u32) -> Result<Option<u32>, Problem> {
    let node = get(system, nodes, index)?;
    if node.kind != Datum::List || node.quote != Quote::Quote || node.children != 2 {
        return Ok(None);
    }
    let head = get(system, nodes, node.first)?;
    Ok(Some(head.next))
}

pub fn variable(system: &mut System, nodes: &mut Nodes, node: &Node) -> Result<u32, Problem> {
    if node.kind != Datum::Symbol || node.synthetic || node.text_length > 32 {
        return Ok(0);
    }
    let mut text = [0u8; 32];
    let n = match nodes.text(system, node, &mut text) {
        Ok(n) => n,
        Err(e) => return Err(Problem::lisp(e)),
    };
    if n == 1 && text[0] == b'_' {
        return Ok(2);
    }
    if n > 1 && text[0] == b'?' {
        return Ok(1);
    }
    Ok(0)
}
