// Copyright 3bian Limited and Contributors.
// SPDX-License-Identifier: MIT

use cap_common::lisp::error::Error;
use cap_common::lisp::kind::Kind;
use cap_common::lisp::node::{Bracket, NO_NODE, Node};
use cap_common::lisp::nodes::Nodes;
use cap_common::lisp::shape::is_map;
use cap_common::system::system::System;

pub const PAIRS: usize = 16;

fn keyword(system: &mut System, nodes: &mut Nodes, node: &Node) -> Result<bool, Error> {
    if node.kind != Kind::Symbol || node.text_length == 0 {
        return Ok(false);
    }
    Ok(nodes.value(system, node, 0)? == b':')
}

fn old_pair(system: &mut System, nodes: &mut Nodes, node: &Node) -> Result<bool, Error> {
    if node.kind != Kind::List || node.first == NO_NODE || node.children > 2 || is_map(node) {
        return Ok(false);
    }
    let head = nodes.get(system, node.first)?;
    keyword(system, nodes, &head)
}

pub fn old_shape(system: &mut System, nodes: &mut Nodes, node: u32) -> Result<bool, Error> {
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List || is_map(&n) || n.bracket != Bracket::Round {
        return Ok(false);
    }
    if n.first == NO_NODE || old_pair(system, nodes, &n)? {
        return Ok(true);
    }
    let first = nodes.get(system, n.first)?;
    old_pair(system, nodes, &first)
}

pub fn attributes(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
    out: &mut [(u32, u32); PAIRS],
) -> Result<Option<usize>, Error> {
    let n = nodes.get(system, node)?;
    if !is_map(&n) {
        return Ok(None);
    }
    let mut count = 0;
    let mut at = n.first;
    while at != NO_NODE {
        let k = nodes.get(system, at)?;
        if count == PAIRS {
            return Err(Error::Limit);
        }
        out[count] = (at, k.next);
        count += 1;
        if k.next == NO_NODE {
            break;
        }
        at = nodes.get(system, k.next)?.next;
    }
    Ok(Some(count))
}

pub fn first_operand(
    system: &mut System,
    nodes: &mut Nodes,
    node: u32,
) -> Result<Option<u32>, Error> {
    let n = nodes.get(system, node)?;
    if n.kind != Kind::List {
        return Ok(None);
    }
    Ok(Some(n.first))
}
